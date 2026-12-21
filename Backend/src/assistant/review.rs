//! Paid reviews use a snapshot. Only the current batch has addressable lines.
use super::{keywords, propose, reference_parts, Job, Row, GUIDE};
use crate::{invalid, references, StorageResult};
use serde_json::{json, Value};
use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
};
use uuid::Uuid;

const BATCH: usize = 80;
const NEIGHBOURS: usize = 4;

// These words are common in dialogue and review instructions. They should not
// by themselves bring unrelated material into the provider's context.
fn terms(text: &str) -> HashSet<String> {
    let mut terms = keywords(text);
    const COMMON: &str = "are can could should would will you your our their they them she him his her have has had been were there here when how why where who which want just like yeah okay not but all about into out then than now and also one some these those let going get say said please review check correct fix transcript transcription mistakes errors names speakers actors article articles section sections chapter chapters";
    for word in COMMON.split_whitespace() {
        terms.remove(word);
    }
    terms
}

// Build once per review, even for multi-hour campaigns. Score each distinct
// matching term once per field, favouring rarer terms and explicit instructions.
#[derive(Default)]
struct Index(HashMap<String, Vec<(usize, usize)>>);

impl Index {
    fn add(&mut self, id: usize, text: &str, weight: usize) {
        for term in keywords(text) {
            self.0.entry(term).or_default().push((id, weight));
        }
    }

    fn scores(&self, prompt: &HashSet<String>, batch: &HashSet<String>) -> HashMap<usize, usize> {
        let mut scores = HashMap::new();
        for term in prompt.union(batch) {
            if let Some(hits) = self.0.get(term) {
                let weight = if prompt.contains(term) { 4 } else { 1 };
                let rarity = 1 + 64 / hits.len();
                for &(id, field) in hits {
                    *scores.entry(id).or_default() += weight * field * rarity;
                }
            }
        }
        scores
    }
}

#[derive(Default)]
struct Sessions(Vec<Uuid>);

impl Sessions {
    fn row(&mut self, row: &Row, line: Option<usize>) -> Value {
        let session = self
            .0
            .iter()
            .position(|&id| id == row.session)
            .unwrap_or_else(|| {
                self.0.push(row.session);
                self.0.len() - 1
            });
        json!([line, session, row.time, row.speaker, row.actor, row.text])
    }

    fn context(&mut self, rows: &[Row]) -> Vec<Value> {
        rows.iter().map(|row| self.row(row, None)).collect()
    }
}

fn proposals(folder: &Path, chunk: &[Row], first: usize, answer: &str) -> StorageResult<usize> {
    let answer = answer
        .trim()
        .trim_start_matches("```json")
        .trim_matches('`')
        .trim();
    let mut value: Value = serde_json::from_str(answer)
        .map_err(|_| invalid("The provider returned invalid suggestion JSON."))?;
    // Never accept a provider-supplied UUID, a neighbour or a previous batch's
    // line number. Resolve against the exact snapshot sent for this request.
    if let Some(changes) = value["suggestions"].as_array_mut() {
        changes.retain_mut(|change| {
            let Some(row) = change["line"]
                .as_u64()
                .and_then(|id| usize::try_from(id).ok())
                .and_then(|id| id.checked_sub(first))
                .and_then(|index| chunk.get(index))
            else {
                return false;
            };
            change["line"] = json!(row.id);
            true
        });
    }
    propose(folder, chunk, &value["suggestions"], false)
}

pub(super) fn run(
    folder: &Path,
    prompt: &str,
    campaign: &Value,
    selected: &[Row],
    related: &[Row],
    library: &references::Library,
    mut complete: impl FnMut(&str, Value) -> StorageResult<String>,
) -> StorageResult<Value> {
    if selected.is_empty() {
        return Err(invalid("No entries to review."));
    }
    let job = Job::start(folder, selected.len(), None)?;
    let system = format!(
        r#"{GUIDE} Find likely transcription mistakes. Preserve wording and meaning.
Dialogue rows are [line, zero-based index into sessions, time, speaker, actor, text].
Propose text changes only for entries. Copy the exact integer line from each entry. Never edit context.
Return only JSON in this format: {{"suggestions":[{{"line":1,"after":"complete replacement text","reason":"brief evidence"}}]}}.
Return an empty suggestions array when uncertain."#
    );
    let instructions = terms(prompt);
    let mut history = Index::default();
    if !related.is_empty() {
        let origins: HashSet<_> = selected.iter().map(|r| r.origin.unwrap_or(r.id)).collect();
        for (id, r) in related.iter().enumerate() {
            if origins.contains(&r.origin.unwrap_or(r.id)) {
                continue;
            }
            history.add(id, &r.text, 1);
            history.add(id, &r.speaker, 1);
            if let Some(actor) = &r.actor {
                history.add(id, actor, 1);
            }
        }
    }
    let parts = reference_parts(library);
    let mut documents = Index::default();
    for (id, part) in parts.iter().enumerate() {
        documents.add(id, part.document, 1);
        documents.add(id, part.heading, 5);
        documents.add(id, part.text, 1);
    }

    let requested: BTreeSet<_> = library.matches(prompt).into_iter().collect();
    let mut count = 0;
    let mut reviewed: usize = 0;
    for chunk in selected.chunks(BATCH) {
        if !job.proceed(reviewed) {
            return Ok(
                json!({"answer":format!("Stopped after {reviewed} entries. {count} new suggestions.")}),
            );
        }
        let mut sessions = Sessions::default();
        let entries: Vec<_> = chunk
            .iter()
            .enumerate()
            .map(|(i, r)| sessions.row(r, Some(reviewed + i + 1)))
            .collect();
        let end = reviewed + chunk.len();
        let preceding = sessions.context(&selected[reviewed.saturating_sub(NEIGHBOURS)..reviewed]);
        let following = sessions.context(&selected[end..(end + NEIGHBOURS).min(selected.len())]);
        let context = if history.0.is_empty() && parts.is_empty() {
            String::new()
        } else {
            chunk
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        };
        let batch = terms(&context);
        let mut ranked: Vec<_> = history.scores(&instructions, &batch).into_iter().collect();
        ranked.sort_unstable_by_key(|&(id, score)| Reverse((score, related[id].time as i64, id)));
        ranked.truncate(45);
        ranked.sort_unstable_by_key(|&(id, _)| id);
        let other: Vec<_> = ranked
            .iter()
            .map(|&(id, _)| sessions.row(&related[id], None))
            .collect();

        // Explicit citations (including spoken numbers) outrank keyword matches.
        let scores = documents.scores(&instructions, &batch);
        let mut cited = requested.clone();
        if !parts.is_empty() {
            cited.extend(library.matches(&context));
        }
        let mut references: Vec<_> = parts
            .iter()
            .enumerate()
            .filter_map(|(id, part)| {
                let direct = cited.contains(&part.citation);
                let rank = scores.get(&id).copied().unwrap_or(0);
                (direct || rank > 0).then_some(((direct, rank), part))
            })
            .collect();
        references.sort_by_key(|r| Reverse(r.0));
        let references: Vec<_> = references
            .into_iter()
            .take(10)
            .map(|(_, part)| part)
            .collect();

        let body = json!({"request":prompt,"campaign":campaign,"sessions":sessions.0,
            "entries":entries,"otherSessionExcerpts":other,"preceding":preceding,
            "following":following,"references":references});
        count += complete(&system, body)
            .and_then(|answer| proposals(folder, chunk, reviewed + 1, &answer))
            .map_err(|error| {
                invalid(format!(
                    "Reviewed {reviewed} of {} entries. {error}",
                    selected.len()
                ))
            })?;
        reviewed = end;
    }
    Ok(json!({"answer":format!("Reviewed {reviewed} entries. {count} new suggestions.")}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        archive,
        assistant::{ask, provider::Client},
    };

    #[test]
    fn thousand_entries_round_trip_across_sessions_in_thirteen_requests() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let sessions = [Uuid::new_v4(), Uuid::new_v4()];
        let rows: Vec<_> = (0..1000)
            .map(|i| Row {
                id: Uuid::new_v4(),
                session: sessions[i / 500],
                time: 787012345.0 + i as f64 * 4.15791,
                speaker: "June".into(),
                actor: (i % 2 == 0).then(|| "Orson".into()),
                text: format!("Line {i} — What's next?\nYes."),
                origin: None,
            })
            .collect();
        let (mut calls, mut seen, mut neighbours, mut bytes) = (0, 0, 0, 0);
        run(
            tmp.path(),
            "",
            &json!({}),
            &rows,
            &[],
            &Default::default(),
            |_, body| {
                calls += 1;
                bytes += body.to_string().len();
                let entries = body["entries"].as_array().unwrap();
                let before = body["preceding"].as_array().unwrap();
                let after = body["following"].as_array().unwrap();
                neighbours += before.len() + after.len();
                for (offset, compact) in before.iter().chain(entries).chain(after).enumerate() {
                    let i = seen + offset - before.len();
                    let row = &rows[i];
                    let session = compact[1].as_u64().unwrap() as usize;
                    assert_eq!(body["sessions"][session], json!(row.session));
                    let line = (seen..seen + entries.len()).contains(&i).then_some(i + 1);
                    assert_eq!(
                        compact,
                        &json!([line, session, row.time, row.speaker, row.actor, row.text])
                    );
                }
                seen += entries.len();
                Ok(json!({"suggestions":[]}).to_string())
            },
        )?;
        assert_eq!((calls, seen, neighbours), (13, 1000, 96));
        // Even with neighbouring context and request headers, the compact JSON
        // should be smaller than half the original rows for this short dialogue.
        assert!(2 * bytes < serde_json::to_vec(&rows)?.len());
        Ok(())
    }

    #[test]
    fn review_ranks_history_and_active_references_per_batch_and_reports_usage() -> StorageResult<()>
    {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        let previous = Uuid::new_v4();
        for (id, count) in [(session, 81), (previous, 50)] {
            archive::prepare_package(&folder, id)?;
            for i in 0..count {
                let text = match (id == session, i) {
                    (true, 80) => "Zephyr, article seven",
                    (true, _) => "Cobalt",
                    (false, 0) => "Zephyr",
                    (false, 1) => "Cobalt",
                    _ => "Just some unrelated material",
                };
                archive::append_line(
                    &folder,
                    id,
                    &json!({"id":Uuid::new_v4(),"session":id,
                    "time":i as f64+0.125,"speaker":"June","actor":"Orson","text":text}),
                )?;
            }
        }
        let doc = |active: bool, heading: &str, body: &str, citation: Option<&str>| {
            json!({
                "id":Uuid::new_v4(),"active":active,"title":"Book",
                "sections":[{"heading":heading,"title":heading,"citation":citation,"body":body,"depth":1}]
            })
        };
        archive::write_json(
            &folder.join("References.json"),
            &json!([
                doc(true, "Gem", "Cobalt", None),
                doc(true, "Article 7", "Wind", Some("article 7")),
                doc(
                    true,
                    "Article 8",
                    "Just some irrelevant text",
                    Some("article 8")
                ),
                doc(false, "Cobalt", "Zephyr", None)
            ]),
        )?;
        let input = json!({"provider":"openai","model":"gpt-6.2-sol","key":"dummy",
            "session":session,"review":true,"history":true,"references":true});
        let mut calls = 0;
        let result = Client::new(&input)?.run(&folder,&input,|payload| {
            assert_eq!(payload["model"],"gpt-6.2-sol");
            assert_eq!(payload["store"],false);
            assert!(payload.get("tools").is_none() && payload.get("reasoning").is_none());
            let body: Value = serde_json::from_str(payload["input"][0]["content"].as_str().unwrap())?;
            assert_eq!(body["sessions"],json!([session,previous]));
            let (time,word,reference) = if calls==0 {(1.125,"Cobalt","Gem")} else {(0.125,"Zephyr","Article 7")};
            assert_eq!(body["otherSessionExcerpts"],json!([[null,1,time,"June","Orson",word]]));
            assert_eq!(body["references"].as_array().unwrap().len(),1);
            assert_eq!(body["references"][0]["heading"],reference);
            calls+=1;
            Ok(json!({"output":[{"type":"message","content":[{"type":"output_text","text":"{\"suggestions\":[]}"}]}],
                "usage":{"input_tokens":1000,"output_tokens":100,"input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},
                    "output_tokens_details":{"reasoning_tokens":50}}}))
        })?;
        assert_eq!(calls, 2);
        let answer = result["answer"].as_str().unwrap();
        assert!(answer.contains("2000 input tokens") && answer.contains("$0.0060"));
        ask(
            &folder,
            &json!({"review":true,"session":session}),
            |_, body| {
                assert_eq!(body["otherSessionExcerpts"], json!([]));
                assert_eq!(body["references"], json!([]));
                Ok(json!({"suggestions":[]}).to_string())
            },
        )?;
        Ok(())
    }
}
