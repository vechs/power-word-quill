//! Paid reviews use a snapshot. Only the current batch has addressable lines.
use super::{keywords, proposals::propose_highlights, propose, reference_parts, Job, Row, GUIDE};
use crate::{invalid, references, StorageResult};
use serde_json::{json, Value};
use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap, HashSet},
    path::Path,
};
use uuid::Uuid;

const BATCH: usize = 80;
pub(super) const NEIGHBOURS: usize = 4;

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
pub(super) struct Sessions {
    pub(super) ids: Vec<Uuid>,
    indices: std::collections::BTreeMap<&'static str, Vec<usize>>,
}

impl Sessions {
    pub(super) fn row(&mut self, group: &'static str, row: &Row, line: Option<usize>) -> Value {
        let session = self
            .ids
            .iter()
            .position(|&id| id == row.session)
            .unwrap_or_else(|| {
                self.ids.push(row.session);
                self.ids.len() - 1
            });
        self.indices.entry(group).or_default().push(session);
        row.evidence(line)
    }

    // Keep attribution across session boundaries without exporting UUIDs.
    // Compact local models can discard optional context at the end of a list.
    pub(super) fn annotate(mut self, body: &mut Value) {
        if self.ids.len() > 1 {
            for (group, slots) in &mut self.indices {
                slots.truncate(body[*group].as_array().map_or(0, Vec::len));
            }
            body["sessionIndices"] = json!(self.indices);
        }
    }
}

fn proposals(folder: &Path, chunk: &[&Row], first: usize, answer: &str) -> StorageResult<usize> {
    let answer = answer
        .trim()
        .trim_start_matches("```json")
        .trim_matches('`')
        .trim();
    let mut value: Value = serde_json::from_str(answer)
        .map_err(|_| invalid("The provider returned invalid suggestion JSON."))?;
    // Never accept a provider-supplied UUID, a neighbour or a previous batch's
    // line number. Resolve against the exact snapshot sent for this request.
    if !value["suggestions"].is_array() || value.get("highlights").is_some_and(|v| !v.is_array()) {
        return Err(invalid("The provider returned invalid suggestion JSON."));
    }
    for field in ["suggestions", "highlights"] {
        let Some(changes) = value.get_mut(field).and_then(Value::as_array_mut) else {
            continue;
        };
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
    let mut queued = propose(folder, chunk, &value["suggestions"], false)?;
    if let Some(marks) = value.get("highlights") {
        queued += propose_highlights(folder, chunk, marks, false)?;
    }
    Ok(queued)
}

pub(super) fn run(
    folder: &Path,
    input: &Value,
    campaign: &Value,
    mut selected: Vec<Row>,
    related: &[Row],
    library: &references::Library,
    mut complete: impl FnMut(&str, Value) -> StorageResult<String>,
) -> StorageResult<Value> {
    let local = super::local_request(input);
    let batch_size = if local { 12 } else { BATCH };
    let preview = input["action"] == "reviewPlan";
    let prompt = input["prompt"].as_str().unwrap_or_default().trim();
    let saved = crate::review::reviewed(folder)?;
    let pending = |r: &Row| {
        !saved
            .get(&r.id)
            .is_some_and(|v| v.matches(&r.speaker, r.actor.as_deref(), &r.text))
    };
    selected.retain(pending);
    let job = if preview {
        None
    } else {
        Some(Job::start(folder, selected.len(), None)?)
    };
    let mut system = format!(
        r#"{GUIDE} Find likely transcription mistakes. Preserve wording and meaning.
Queue entries may have gaps. Do not assume consecutive lines are adjacent dialogue.
Dialogue rows are [line or null, UTC Unix milliseconds or null, speaker, actor, tag, text]. sessionIndices, when present, gives the zero-based session for each row in each list. Otherwise all rows belong to session 0.
Only propose changes for entries. Copy the exact integer line. Never edit context. Combine all changes to a line in one suggestion. Omit unchanged fields.
Tag clear unclassified speech (ic = in character, ooc = out of character, narration = GM narration, rules = rules discussion, table = table talk). Preserve existing tags unless asked. For ic only, fill a missing actor if supported by evidence, using a campaign default or that session's current cast (sessionCasts indexed by session). Distinguish GM narration from speaking as a character.
Return only JSON: {{"suggestions":[{{"line":1,"after":"complete replacement text","tag":"ic","actor":"actor name","reason":"brief evidence"}}],"highlights":[]}}.
Only when requested, propose highlights as {{"line":1,"quote":"exact substring","colour":"theme","reason":"brief evidence"}} using the requested topic mapping (theme or 1 to 10: yellow, orange, red, pink, purple, indigo, blue, turquoise, green, lime). Include one-based occurrence for a repeated quote and note only if requested.
Use empty arrays when uncertain."#
    );
    if selected.iter().any(|r| !r.nearby.is_empty()) {
        system.push_str(" Public Foundry events are context only. Each row is [session index,UTC Unix milliseconds or null,kind,user,character,description]. Use these to check names and game terms. Never assume the player spoke a roll total.");
    }
    let eligible: Vec<_> = related.iter().filter(|row| pending(row)).collect();
    let roster = json!({
        "speakers":campaign["party"]["channelMembers"], "gm":campaign["party"]["gm"],
        "defaults":campaign["party"]["defaultActors"], "current":campaign["cast"]["current"]
    });
    let mut context = roster.clone();
    let casts = if input["session"].is_null() {
        let mut stages = crate::actors::state(folder, None, None, "", "", "")?.stages;
        let selected_sessions: HashSet<_> = selected.iter().map(|row| row.session).collect();
        stages.retain(|id, _| selected_sessions.contains(id));
        if !stages.is_empty() {
            context["sessionCasts"] = json!(stages);
        }
        stages
    } else {
        Default::default()
    };
    let mut receipts = super::checkpoint::Checkpoint::load(
        folder, input, &system, &context, &selected, &eligible, library,
    )?;
    // Keep the queue's original order for read-only boundary context on
    // resume. Only pending rows get line numbers and may receive proposals.
    let queue = selected;
    let positions: HashMap<Uuid, usize> = queue
        .iter()
        .enumerate()
        .map(|(i, row)| (row.id, i))
        .collect();
    let mut selected: Vec<_> = queue.iter().filter(|row| receipts.pending(row)).collect();
    if input["confirmedEntries"]
        .as_u64()
        .is_some_and(|n| selected.len() as u64 > n)
    {
        return Err(invalid(
            "Review scope changed. Recalculate the estimate and confirm the new entry count.",
        ));
    }
    let skipped = queue.len() - selected.len();
    if preview {
        let entries = selected.len();
        let mut answer = format!(
            "{entries} entries · {} requests",
            entries.div_ceil(batch_size)
        );
        if skipped > 0 {
            answer.push_str(&format!(" Skipped {skipped} unchanged AI reviews."));
        }
        return Ok(json!({"answer":answer,"entries":entries,"skipped":skipped}));
    }
    let instructions = terms(prompt);
    let mut history = Index::default();
    for (id, r) in related.iter().enumerate().filter(|(_, r)| pending(r)) {
        history.add(id, &r.text, 1);
        history.add(id, &r.speaker, 1);
        if let Some(actor) = &r.actor {
            history.add(id, actor, 1);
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
    while reviewed < selected.len() {
        // A manual save in the popup may resolve a later entry while a
        // provider request is in flight. Keep issued line numbers stable.
        let current = if reviewed > 0 {
            Some(crate::review::reviewed(folder)?)
        } else {
            None
        };
        let unchanged = |r: &Row| {
            current
                .as_ref()
                .is_none_or(|now| now.get(&r.id) == saved.get(&r.id))
        };
        if current.as_ref().is_some_and(|now| *now != saved) {
            let remaining = selected.split_off(reviewed);
            selected.extend(remaining.into_iter().filter(|row| unchanged(row)));
            if reviewed == selected.len() {
                break;
            }
        }
        if job
            .as_ref()
            .is_some_and(|job| !job.proceed(reviewed, selected.len()))
        {
            return Ok(
                json!({"answer":format!("Stopped after {reviewed} entries. {count} new suggestions.")}),
            );
        }
        let chunk = &selected[reviewed..(reviewed + batch_size).min(selected.len())];
        let mut sessions = Sessions::default();
        let entries: Vec<_> = chunk
            .iter()
            .enumerate()
            .map(|(i, r)| sessions.row("entries", r, Some(reviewed + i + 1)))
            .collect();
        let end = reviewed + chunk.len();
        let first = positions[&chunk[0].id];
        let last = positions[&chunk[chunk.len() - 1].id] + 1;
        let preceding: Vec<_> = queue[first.saturating_sub(NEIGHBOURS)..first]
            .iter()
            .filter(|row| unchanged(row))
            .map(|row| sessions.row("preceding", row, None))
            .collect();
        let following: Vec<_> = queue[last..(last + NEIGHBOURS).min(queue.len())]
            .iter()
            .filter(|row| unchanged(row))
            .map(|row| sessions.row("following", row, None))
            .collect();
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
        ranked.retain(|&(id, _)| unchanged(&related[id]));
        ranked.sort_unstable_by_key(|&(id, score)| Reverse((score, related[id].time as i64, id)));
        ranked.truncate(45);
        ranked.sort_unstable_by_key(|&(id, _)| id);
        let other: Vec<_> = ranked
            .iter()
            .map(|&(id, _)| sessions.row("otherSessionExcerpts", &related[id], None))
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

        let mut body = json!({"request":prompt,"campaign":roster,
            "entries":entries,"otherSessionExcerpts":other,"preceding":preceding,
            "following":following,"references":references});
        if !casts.is_empty() {
            body["sessionCasts"] = json!(sessions
                .ids
                .iter()
                .map(|id| casts.get(id))
                .collect::<Vec<_>>());
        }
        let mut evidence = Vec::new();
        for row in chunk {
            for item in &row.nearby {
                let Some(mut event) = item.as_array().cloned() else {
                    continue;
                };
                event.insert(
                    0,
                    json!(sessions.ids.iter().position(|s| *s == row.session)),
                );
                let event = Value::Array(event);
                if evidence.len() < (if local { 4 } else { 24 }) && !evidence.contains(&event) {
                    evidence.push(event);
                }
            }
        }
        if !evidence.is_empty() {
            body["foundryEvents"] = json!(evidence);
        }
        if local {
            super::ollama::compact(&mut body);
        }
        sessions.annotate(&mut body);
        count += complete(&system, body)
            .and_then(|answer| proposals(folder, chunk, reviewed + 1, &answer))
            .map_err(|error| {
                invalid(format!(
                    "Reviewed {reviewed} of {} entries. {error}",
                    selected.len()
                ))
            })?;
        receipts.commit(chunk)?;
        reviewed = end;
    }
    let mut answer = if reviewed == 0 {
        "No queued entries left to review. No requests sent.".into()
    } else {
        format!("Reviewed {reviewed} entries. {count} new suggestions.")
    };
    if skipped > 0 {
        answer.push_str(&format!(" Skipped {skipped} unchanged AI reviews."));
    }
    Ok(json!({"answer":answer,"entries":reviewed,"skipped":skipped}))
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
                source: "Discord".into(),
                duration_ms: None,
                recording_offset: None,
                audio_session: None,
                overlap: false,
                tag: crate::classification::unclassified(),
                words: Vec::new(),
                indexed_confidence: None,
                actor: (i % 2 == 0).then(|| "Orson".into()),
                text: format!("Line {i} — What's next?\nYes."),
                origin: None,
                foundry: None,
                nearby: Vec::new(),
                absorbed: Vec::new(),
            })
            .collect();
        let (mut calls, mut seen, mut neighbours, mut bytes) = (0, 0, 0, 0);
        run(
            tmp.path(),
            &json!({}),
            &json!({"name":"PRIVATE","party":{"id":sessions[0],"serverName":"PRIVATE"},"cast":{"actors":["PRIVATE"]}}),
            rows.clone(),
            &[],
            &Default::default(),
            |_, body| {
                calls += 1;
                bytes += body.to_string().len();
                let entries = body["entries"].as_array().expect("JSON array");
                let before = body["preceding"].as_array().expect("JSON array");
                let after = body["following"].as_array().expect("JSON array");
                neighbours += before.len() + after.len();
                let raw = body.to_string();
                assert!(!raw.contains("PRIVATE"));
                assert!(sessions.iter().all(|id| !raw.contains(&id.to_string())));
                if seen < 500 && seen + entries.len() > 500 {
                    assert_eq!(body["sessionIndices"]["entries"][499 - seen], 0);
                    assert_eq!(body["sessionIndices"]["entries"][500 - seen], 1);
                }
                for (offset, compact) in before.iter().chain(entries).chain(after).enumerate() {
                    let i = seen + offset - before.len();
                    let row = &rows[i];
                    let line = (seen..seen + entries.len()).contains(&i).then_some(i + 1);
                    assert_eq!(
                        compact,
                        &json!([
                            line,
                            super::super::archive_utc_ms(row.time),
                            row.speaker,
                            row.actor,
                            row.tag,
                            row.text
                        ])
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
    fn only_remaining_queue_entries_are_sent_even_with_a_stale_snapshot() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        let pkg = archive::prepare_package(&folder, session)?;
        let mut transcript = String::new();
        let mut saved = json!({});
        let mut ids = Vec::new();
        for i in 0..1000 {
            let id = Uuid::new_v4();
            let line = json!({"id":id,"session":session,"time":i,"speaker":"June","actor":"Mira","text":format!("Line {i}")});
            transcript.push_str(&line.to_string());
            transcript.push('\n');
            if i % 2 == 0 {
                saved[id.to_string()] = line;
            }
            ids.push(id);
        }
        std::fs::write(pkg.join("transcript.jsonl"), transcript)?;
        archive::write_json(&folder.join("ReviewedEntries.json"), &saved)?;
        let mut sent = Vec::new();
        let mut calls = 0;
        let input = json!({"session":session,"review":true,"reviewIds":ids});
        ask(&folder, &input, |_, body| {
            calls += 1;
            for key in ["entries", "preceding", "following"] {
                for row in body[key].as_array().expect("JSON array") {
                    let time = ((row[1].as_i64().expect("numeric timestamp") - 978_307_200_000)
                        / 1000) as usize;
                    assert_eq!(time % 2, 1);
                    if key == "entries" {
                        sent.push(time);
                    }
                }
            }
            Ok(json!({"suggestions":[]}).to_string())
        })?;
        assert_eq!(calls, 7);
        assert_eq!(sent, (1..1000).step_by(2).collect::<Vec<_>>());

        // A new edit invalidates a saved review. Missing and empty queues
        // never fall back to whole-session review, even with a valid prompt.
        saved[ids[0].to_string()]["actor"] = json!("Old actor");
        archive::write_json(&folder.join("ReviewedEntries.json"), &saved)?;
        ask(
            &folder,
            &json!({"review":true,"reviewIds":[ids[0],ids[2],ids[5],ids[5]]}),
            |_, body| {
                assert_eq!(body["entries"].as_array().expect("JSON array").len(), 2);
                assert_eq!(body["entries"][0][5], "Line 0");
                assert_eq!(body["entries"][1][5], "Line 5");
                assert_eq!(body["following"], json!([]));
                Ok(json!({"suggestions":[]}).to_string())
            },
        )?;
        for empty in [json!([]), json!([ids[2], Uuid::new_v4()])] {
            ask(
                &folder,
                &json!({"review":true,"reviewIds":empty}),
                |_, _| panic!("empty queue sent"),
            )?;
        }
        assert!(ask(
            &folder,
            &json!({"review":true,"prompt":"Check"}),
            |_, _| panic!("missing queue sent")
        )
        .is_err());
        Ok(())
    }

    #[test]
    fn local_findings_scope_paid_review_across_sessions() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        let (older, newer) = (Uuid::new_v4(), Uuid::new_v4());
        let mut entries = Vec::new();
        for (session, time, speaker, text) in [
            (newer, 500, "Discord speaker", "Second"),
            (older, 100, "Discord speaker", "First"),
            (older, 101, "June", "Unflagged"),
        ] {
            archive::prepare_package(&folder, session)?;
            let row = json!({"id":Uuid::new_v4(),"session":session,"time":time,"speaker":speaker,"text":text});
            archive::append_line(&folder, session, &row)?;
            entries.push(serde_json::from_value(row)?);
        }
        let findings = crate::review::scan(&folder, &entries, &[], &[], &Default::default())?;
        let ids: Vec<_> = findings.iter().map(|f| f.id).collect();
        assert_eq!(ids, vec![entries[1].id, entries[0].id]);
        for (scope, expected) in [
            (None, vec!["First", "Second"]),
            (Some(older), vec!["First"]),
        ] {
            let input = json!({"review":true,"session":scope,"reviewIds":ids});
            let mut sent = Vec::new();
            ask(&folder, &input, |_, body| {
                for row in body["entries"].as_array().expect("JSON array") {
                    sent.push(row[5].as_str().expect("JSON string").to_owned());
                }
                assert!(!body.to_string().contains("Unflagged"));
                Ok(json!({"suggestions":[]}).to_string())
            })?;
            assert_eq!(sent, expected);
        }
        Ok(())
    }

    #[test]
    fn manual_save_during_first_batch_cancels_last_paid_request() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        archive::prepare_package(&folder, session)?;
        let mut ids = Vec::new();
        for i in 0..81 {
            let id = Uuid::new_v4();
            ids.push(id);
            archive::append_line(
                &folder,
                session,
                &json!({"id":id,"session":session,
                "time":i,"speaker":"June","text":"Line"}),
            )?;
        }
        let mut calls = 0;
        let result = ask(&folder, &json!({"review":true,"reviewIds":ids}), |_, _| {
            calls += 1;
            crate::review::mark(
                &folder,
                &serde_json::from_value(json!({"id":ids[80],"session":session,
                "time":80,"speaker":"June","text":"Manual correction"}))?,
            )?;
            Ok(json!({"suggestions":[]}).to_string())
        })?;
        assert_eq!(calls, 1);
        assert!(result["answer"]
            .as_str()
            .expect("JSON string")
            .contains("Reviewed 80 entries"));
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
        let ids: Vec<_> = crate::assistant::rows(&folder, Some(session))?
            .iter()
            .map(|r| r.id)
            .collect();
        let input = json!({"provider":"openai","model":"gpt-6.2-sol","key":"dummy",
            "session":session,"review":true,"reviewIds":ids,"history":true,"references":true});
        let mut calls = 0;
        let response = json!({
            "output":[{"type":"message","content":[{"type":"output_text","text":"{\"suggestions\":[]}"}]}],
            "usage":{"input_tokens":1000,"output_tokens":100,
                "input_tokens_details":{"cached_tokens":0,"cache_write_tokens":0},
                "output_tokens_details":{"reasoning_tokens":50}}
        });
        let result = Client::new(&input)?.run(&folder, &input, |payload| {
            assert_eq!(payload["model"], "gpt-6.2-sol");
            assert_eq!(payload["store"], false);
            assert!(payload.get("tools").is_none() && payload.get("reasoning").is_none());
            let body: Value = serde_json::from_str(
                payload["input"][0]["content"]
                    .as_str()
                    .expect("JSON string"),
            )?;
            assert_eq!(body["sessionIndices"]["otherSessionExcerpts"], json!([1]));
            assert_eq!(body["sessionIndices"]["entries"][0], 0);
            for id in [session, previous] {
                assert!(!body.to_string().contains(&id.to_string()));
            }
            let (time, word, reference) = if calls == 0 {
                (1.125, "Cobalt", "Gem")
            } else {
                (0.125, "Zephyr", "Article 7")
            };
            assert_eq!(
                body["otherSessionExcerpts"],
                json!([[
                    null,
                    super::super::archive_utc_ms(time),
                    "June",
                    "Orson",
                    "unclassified",
                    word
                ]])
            );
            assert_eq!(body["references"].as_array().expect("JSON array").len(), 1);
            assert_eq!(body["references"][0]["heading"], reference);
            calls += 1;
            Ok(response.clone())
        })?;
        assert_eq!(calls, 2);
        let answer = result["answer"].as_str().expect("JSON string");
        assert!(answer.contains("2000 input tokens") && !answer.contains('$'));
        ask(
            &folder,
            &json!({"review":true,"session":session,"reviewIds":ids}),
            |_, body| {
                assert_eq!(body["otherSessionExcerpts"], json!([]));
                assert_eq!(body["references"], json!([]));
                Ok(json!({"suggestions":[]}).to_string())
            },
        )?;
        Ok(())
    }
}
