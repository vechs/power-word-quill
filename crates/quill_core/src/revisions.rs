//! A merge is one correction to the first line. Its children remain in the
//! journal, with their own timing, manual anchors and revision histories.
use crate::{archive, bin_cleanup, invalid, StorageResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    mem::size_of,
    path::Path,
};
use uuid::Uuid;

/// Join adjacent speech fragments with natural spacing and punctuation.
pub fn join(parts: &[String]) -> String {
    let mut result = String::new();
    for part in parts.iter().map(|s| s.trim()) {
        let Some(first) = part.chars().next() else {
            continue;
        };
        let previous = result.split_whitespace().last().unwrap_or("");
        let abbreviation = matches!(
            previous,
            "Dr." | "Mr." | "St." | "Ms." | "Mrs." | "e.g." | "i.e."
        ) || (previous.ends_with('.') && previous.chars().count() == 2);
        let contraction = part.strip_prefix(['\'', '’']).is_some_and(|tail| {
            matches!(
                tail.split(|c: char| !c.is_alphabetic()).next(),
                Some("s" | "re" | "ll" | "ve" | "m" | "d" | "t")
            )
        });
        let continuation = first.is_lowercase() || ",.;:!?".contains(first) || contraction;
        if continuation && !abbreviation {
            if result.ends_with("...") || result.ends_with('…') {
                result.truncate(result.trim_end_matches(['.', '…']).len());
            } else if result.ends_with('.') {
                result.pop();
            }
            if first == ',' && result.ends_with(',') {
                result.pop();
            }
        }
        if !result.is_empty()
            && !result.ends_with([' ', '(', '[', '—', '-', '‘', '“'])
            && !",.!?:;)]".contains(first)
            && !contraction
        {
            result.push(' ');
        }
        result.push_str(part);
    }
    if result.ends_with(char::is_alphanumeric) {
        result.push('.');
    }
    result
}

/// Entry state after a published record.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Version {
    /// Sequence that produced this version.
    pub seq: u64,
    /// Timestamp associated with this revision.
    pub time: f64,
    /// Speaker attribution at this revision.
    pub speaker: String,
    /// Character assignment at this revision.
    pub actor: Option<String>,
    /// Classification at this revision, independent of turn grouping.
    #[serde(default = "crate::classification::unclassified")]
    pub tag: String,
    /// Dialogue at this revision.
    pub text: String,
    /// Original sequences absorbed by an explicit merge.
    pub merged_refs: Vec<u64>,
    /// Combined playback duration in milliseconds when merged.
    pub merged_duration_ms: Option<u64>,
    /// Wall offset, playback offset and duration in milliseconds.
    #[serde(default)]
    pub timing: (u64, Option<u64>, Option<u64>),
    /// Optional word alignment at this revision.
    #[serde(default)]
    pub words: Vec<crate::timing::Word>,
    /// Origin of the edit.
    pub source: String,
    /// Identifier shared by edits that undo together.
    pub batch: Option<Uuid>,
}

// Limit the expanded history of one entry, independently of the encoded journal size.
const MAX_REVISION_BYTES: usize = 32 << 20;

fn history_too_large() -> Box<dyn std::error::Error> {
    invalid("This entry's revision history is too large to replay.")
}

impl Version {
    // Charge owned buffers, including the word alternatives and their strings.
    // Allocator overhead and temporary JSON values are outside this estimate.
    fn retained_bytes(&self) -> usize {
        let mut bytes = [
            size_of::<Self>(),
            self.text.capacity(),
            self.speaker.capacity(),
            self.actor.as_ref().map_or(0, String::capacity),
            self.tag.capacity(),
            self.source.capacity(),
            self.merged_refs.capacity().saturating_mul(size_of::<u64>()),
            self.words
                .capacity()
                .saturating_mul(size_of::<crate::timing::Word>()),
        ]
        .into_iter()
        .fold(0usize, usize::saturating_add);
        for word in &self.words {
            bytes = bytes.saturating_add(word.text.capacity()).saturating_add(
                word.alternatives
                    .capacity()
                    .saturating_mul(size_of::<String>()),
            );
            for alternative in &word.alternatives {
                bytes = bytes.saturating_add(alternative.capacity());
            }
        }
        bytes
    }

    /// Build the changed fields needed to restore this version from the previous state.
    pub fn patch(&self, previous: &Version, source: &str) -> Value {
        let mut patch = json!({"edit_source":source});
        if self.text != previous.text {
            patch["text"] = json!(self.text);
        }
        if self.timing != previous.timing {
            patch["timeline_ms"] = json!(self.timing.0);
            patch["recording_offset_ms"] = json!(self.timing.1);
            patch["duration_ms"] = json!(self.timing.2);
        }
        if self.words != previous.words {
            patch["words"] = json!(self.words);
        }
        if self.tag != previous.tag {
            patch["tag"] = json!(self.tag);
        }
        if self.actor != previous.actor {
            patch["actor"] = json!(self.actor);
        }
        if self.speaker != previous.speaker {
            patch["speaker"] = json!(self.speaker);
        }
        if self.merged_refs != previous.merged_refs {
            patch["merged_refs"] = json!(self.merged_refs);
            if let Some(duration) = self.merged_duration_ms {
                patch["merged_duration_ms"] = json!(duration);
            }
        }
        patch
    }
}

/// Replay revisions of one entry in publication order.
///
/// # Errors
/// Returns an error if the journal cannot be read or the entry history cannot be
/// reconstructed within the replay limit.
pub fn history(folder: &Path, session: Uuid, id: Uuid) -> StorageResult<Vec<Version>> {
    Ok(journal(folder, session, id)?.versions)
}

#[derive(Default)]
struct Journal {
    versions: Vec<Version>,
    refs: HashMap<Uuid, u64>,
    latest: HashMap<Uuid, u64>,
    split_tails: HashMap<u64, Uuid>,
}

fn journal(folder: &Path, session: Uuid, id: Uuid) -> StorageResult<Journal> {
    replay(folder, session, id, MAX_REVISION_BYTES)
}

fn replay(folder: &Path, session: Uuid, id: Uuid, mut remaining: usize) -> StorageResult<Journal> {
    let path = archive::package(folder, session).join("feed-journal.jsonl");
    let mut previous_bytes = 0;
    let mut state = Journal::default();
    let mut base_duration = None;
    for bytes in archive::read_complete_lines(&path)? {
        let entry: Value = serde_json::from_str(&bytes)?;
        let Some(line) = archive::line_id(&entry, "lineID") else {
            continue;
        };
        let record = &entry["record"];
        let seq = record["seq"]
            .as_u64()
            .ok_or_else(|| invalid("Missing sequence."))?;
        if !entry["line"].is_null() {
            state.refs.insert(line, seq);
        }
        state.latest.insert(line, seq);
        if line != id {
            // Each split journals its insertion immediately after the patch.
            if record["edit_source"] == "Split"
                && record["manual"].is_u64()
                && state
                    .versions
                    .last()
                    .is_some_and(|v| v.source == "Split" && v.seq.checked_add(1) == Some(seq))
            {
                state.split_tails.insert(seq, line);
            }
            continue;
        }
        if record["type"] == "foundry" {
            return Err(invalid("Foundry events are read-only."));
        }
        let mut v = if let Some(previous) = state.versions.last() {
            // Check the transient clone as well as what the new version retains.
            if previous_bytes > remaining {
                return Err(history_too_large());
            }
            previous.clone()
        } else {
            Version {
                seq,
                time: 0.,
                speaker: String::new(),
                actor: None,
                tag: crate::classification::unclassified(),
                text: String::new(),
                merged_refs: vec![],
                merged_duration_ms: None,
                timing: (
                    record["start_ms"].as_u64().unwrap_or_else(|| {
                        let line = &entry["line"];
                        ((line["time"].as_f64().unwrap_or_default()
                            - line["sessionStart"].as_f64().unwrap_or_default())
                            * 1000.)
                            .round() as u64
                    }),
                    record["recording_offset_ms"].as_u64(),
                    entry["line"]["durationMs"].as_u64(),
                ),
                words: vec![],
                source: String::new(),
                batch: None,
            }
        };
        v.seq = seq;
        v.batch = archive::line_id(&entry, "editGroup");
        v.time = entry["publishAt"].as_f64().unwrap_or_default();
        v.source = record["edit_source"]
            .as_str()
            .unwrap_or_else(|| {
                if state.versions.is_empty() {
                    "Original"
                } else if v.batch.is_some() {
                    "Bulk edit"
                } else {
                    "Edit"
                }
            })
            .to_owned();
        if let Some(s) = record["text"].as_str() {
            if s != v.text {
                v.words = Vec::new();
            }
            v.text = s.into();
        }
        if let Some(s) = record["speaker"].as_str() {
            v.speaker = s.into();
        }
        if record.get("tag").is_some() {
            v.tag = crate::classification::tag(record).to_owned();
        }
        if let Some(actor) = record.get("actor") {
            v.actor = actor.as_str().map(str::to_owned);
        }
        if let Some(children) = record.get("merged_refs") {
            if v.merged_refs.is_empty() {
                base_duration = v.timing.2;
            }
            v.merged_refs = serde_json::from_value(children.clone())?;
            v.merged_duration_ms = record["merged_duration_ms"].as_u64();
            // Match archive replay. A trim of a merged entry must undo to
            // the full merged span, not the length of its first fragment.
            v.timing.2 = if v.merged_refs.is_empty() {
                base_duration
            } else {
                v.merged_duration_ms
            };
        }
        if let Some(start) = record["timeline_ms"].as_u64() {
            v.timing = (
                start,
                record["recording_offset_ms"].as_u64(),
                record["duration_ms"].as_u64(),
            );
        }
        if let Some(words) = record.get("words") {
            v.words = serde_json::from_value(words.clone())?;
        }
        previous_bytes = v.retained_bytes();
        remaining = remaining
            .checked_sub(previous_bytes)
            .ok_or_else(history_too_large)?;
        state.versions.push(v);
    }
    Ok(state)
}

// Return the ordered IDs only after checking the actual archive, so a search
// filter cannot accidentally join two lines across intervening dialogue.
fn block(folder: &Path, session: Uuid, ids: &[Uuid]) -> StorageResult<Vec<Value>> {
    let binned = bin_cleanup::ids(&archive::package(folder, session).join("binned-entries.json"))?;
    let rows = archive::load_scope(folder, Some(session))?;
    let visible: Vec<_> = rows
        .iter()
        .filter(|r| archive::line_id(r, "id").is_some_and(|id| !binned.contains(&id)))
        .collect();
    if ids.len() < 2 || ids.iter().collect::<HashSet<_>>().len() != ids.len() {
        return Err(invalid("Select at least two different entries."));
    }
    let block = visible
        .windows(ids.len())
        .find(|block| {
            block
                .iter()
                .zip(ids)
                .all(|(r, id)| archive::line_id(r, "id") == Some(*id))
        })
        .ok_or_else(|| {
            invalid("Select consecutive entries from one session, including any hidden by search.")
        })?;
    if block
        .iter()
        .any(|r| crate::classification::tag(r) != crate::classification::tag(block[0]))
    {
        return Err(invalid(
            "Select entries with the same classification before merging.",
        ));
    }
    if block.iter().any(|r| {
        r["source"] == "Foundry"
            || r["speaker"] != block[0]["speaker"]
            || r["actor"] != block[0]["actor"]
            || r["audioSessionID"] != block[0]["audioSessionID"]
    }) {
        return Err(invalid(
            "Merge entries from one speaker, actor and recording. Adjust the selection first.",
        ));
    }
    Ok(block.iter().map(|row| (*row).clone()).collect())
}

/// Prepare a combined version for adjacent compatible entries.
///
/// # Errors
/// Rejects incompatible or nonadjacent entries, missing or inconsistent journal records,
/// and histories that exceed the replay limit.
pub fn merge(folder: &Path, session: Uuid, ids: &[Uuid]) -> StorageResult<Version> {
    let rows = block(folder, session, ids)?;
    let mut state = journal(folder, session, ids[0])?;
    let mut next = state
        .versions
        .pop()
        .ok_or_else(|| invalid("No original speech."))?;
    let mut parts = Vec::new();
    let mut span = 0;
    let anchor = &rows[0];
    for (&id, row) in ids.iter().zip(&rows) {
        parts.push(row["text"].as_str().unwrap_or_default().to_string());
        let delta = match (
            row["recordingOffset"].as_f64(),
            anchor["recordingOffset"].as_f64(),
        ) {
            (Some(a), Some(b)) => a - b,
            _ => {
                row["time"].as_f64().unwrap_or_default()
                    - anchor["time"].as_f64().unwrap_or_default()
            }
        };
        span = span.max(
            ((delta * 1000.).round() as u64)
                .saturating_add(row["durationMs"].as_u64().unwrap_or_default()),
        );
        if id != ids[0] {
            next.merged_refs.push(
                *state
                    .refs
                    .get(&id)
                    .ok_or_else(|| invalid("Missing entry sequence."))?,
            );
        }
    }
    next.merged_duration_ms = Some(span);
    next.text = join(&parts);
    if next.text.is_empty() {
        return Err(invalid("Select at least one non-empty entry."));
    }
    Ok(next)
}

/// Redoing a merge must not hide a newer edit, an unrelated intervening
/// line, or a fragment that has since been independently removed.
///
/// # Errors
/// Fails if the current revision has changed, the requested version is unavailable or the
/// merge can no longer be restored safely or exceeds the replay limit.
pub fn restore(
    folder: &Path,
    session: Uuid,
    id: Uuid,
    seq: u64,
    expected: u64,
) -> StorageResult<Version> {
    restore_pair(folder, session, id, seq, expected).map(|(_, restored)| restored)
}

/// Resolve both sides of a restore from a single session journal snapshot.
///
/// # Errors
/// Rejects stale, missing or binned entries, unsafe changes to fragment groups,
/// and histories that exceed the replay limit.
pub fn restore_pair(
    folder: &Path,
    session: Uuid,
    id: Uuid,
    seq: u64,
    expected: u64,
) -> StorageResult<(Version, Version)> {
    if bin_cleanup::ids(&archive::package(folder, session).join("binned-entries.json"))?
        .contains(&id)
    {
        return Err(invalid("This entry changed. Reopen its history."));
    }
    let state = journal(folder, session, id)?;
    let current = state
        .versions
        .last()
        .filter(|v| v.seq == expected)
        .ok_or_else(|| invalid("This entry changed. Reopen its history."))?;
    let desired = state
        .versions
        .iter()
        .find(|v| v.seq == seq)
        .ok_or_else(|| invalid("The chosen version no longer exists."))?;
    // Restore a pre-split version by folding its untouched right-hand
    // entries. The same append-only merge mechanism lets Redo release them.
    let mut restored = desired.clone();
    let mut block_ids = vec![id];
    for split in state
        .versions
        .iter()
        .rev()
        .filter(|v| v.seq > seq && v.source == "Split")
    {
        let child_seq = split.seq.saturating_add(1);
        let Some(child) = state.split_tails.get(&child_seq) else {
            return Err(invalid(
                "A split entry changed. Select the entries and merge again.",
            ));
        };
        if !current.merged_refs.contains(&child_seq) {
            if state.latest.get(child) != Some(&child_seq)
                && !reverted_since(folder, session, *child, child_seq)?
            {
                return Err(invalid(
                    "A split entry changed. Select the entries and merge again.",
                ));
            }
            block_ids.push(*child);
        }
        if !restored.merged_refs.contains(&child_seq) {
            restored.merged_refs.push(child_seq);
            // Legacy speech may have no known length. Its feed already
            // represents that as a zero-length clip.
            restored
                .merged_duration_ms
                .get_or_insert_with(|| restored.timing.2.unwrap_or_default());
        }
    }
    if block_ids.len() > 1 {
        block(folder, session, &block_ids)?;
    }
    // A later split folded by Undo is invisible to the earlier merge being
    // replayed. Compare only the children that existed at the requested step.
    let active: Vec<_> = current
        .merged_refs
        .iter()
        .copied()
        .filter(|child| *child <= seq || !state.split_tails.contains_key(child))
        .collect();
    if !active.starts_with(&desired.merged_refs) {
        let extra = desired
            .merged_refs
            .strip_prefix(&active[..])
            .ok_or_else(|| invalid("Restore the unmerged version first."))?;
        let reverse: HashMap<_, _> = state.refs.iter().map(|(&id, &seq)| (seq, id)).collect();
        let mut ids = vec![id];
        for child in extra {
            let child = reverse
                .get(child)
                .ok_or_else(|| invalid("Missing merged entry."))?;
            if state.latest[child] > seq && !reverted_since(folder, session, *child, seq)? {
                return Err(invalid(
                    "A fragment was edited. Select the entries and merge again.",
                ));
            }
            ids.push(*child);
        }
        block(folder, session, &ids)?;
    }
    Ok((current.clone(), restored))
}

// An edit followed by its undo still has a newer sequence. Compare the
// actual content before letting a parent cut hide that child again.
fn reverted_since(folder: &Path, session: Uuid, id: Uuid, at: u64) -> StorageResult<bool> {
    let history = journal(folder, session, id)?;
    let Some(previous) = history.versions.iter().rev().find(|v| v.seq <= at) else {
        return Ok(false);
    };
    Ok(history.versions.last().is_some_and(|v| {
        (v.source.starts_with("Undo #")
            || v.source.starts_with("Redo #")
            || matches!(v.source.as_str(), "Undo group" | "Redo group"))
            && v.text == previous.text
            && v.tag == previous.tag
            && v.actor == previous.actor
            && v.speaker == previous.speaker
            && v.words == previous.words
            && v.timing == previous.timing
            && v.merged_refs
                .iter()
                .filter(|&&child| child <= at || !history.split_tails.contains_key(&child))
                .eq(&previous.merged_refs)
    }))
}

/// Group identity is private journal metadata. External consumers still get
/// exactly one ordinary field correction per affected sequence.
#[derive(Serialize)]
pub struct Inverse {
    /// Entry to restore.
    pub id: Uuid,
    /// Field to restore.
    pub field: String,
    /// Previous value, or no value to clear the field.
    pub value: Option<String>,
}

debug_summary!(Inverse, "id" => id, "field" => field);

/// Prepare inverse edits for a batch after checking for subsequent changes.
///
/// # Errors
/// Rejects missing or stale batches and reports failures reading the session journal.
pub fn undo_group(folder: &Path, session: Uuid, group: Uuid) -> StorageResult<Vec<Inverse>> {
    let pkg = archive::package(folder, session);
    let binned = bin_cleanup::ids(&pkg.join("binned-entries.json"))?;
    let mut visible: HashSet<_> = archive::load_scope(folder, Some(session))?
        .iter()
        .filter_map(|line| archive::line_id(line, "id"))
        .collect();
    let mut result = Vec::new();
    let mut values = HashMap::new();
    let mut changed = HashSet::new();
    for bytes in archive::read_complete_lines(&pkg.join("feed-journal.jsonl"))? {
        let entry: Value = serde_json::from_str(&bytes)?;
        let Some(id) = archive::line_id(&entry, "lineID") else {
            continue;
        };
        if changed.contains(&id) {
            return Err(invalid(
                "A later change affects this group. Restore individual versions instead.",
            ));
        }
        let record = &entry["record"];
        let matches = archive::line_id(&entry, "editGroup") == Some(group);
        if entry["line"].is_object() {
            values.insert((id, "tag"), Some(crate::classification::unclassified()));
        }
        for field in ["actor", "speaker", "text", "tag"] {
            let Some(value) = record.get(field) else {
                continue;
            };
            let old = values.insert((id, field), value.as_str().map(str::to_owned));
            if matches {
                if !visible.remove(&id) || binned.contains(&id) || !changed.insert(id) {
                    return Err(invalid(
                        "One or more entries in this edit are no longer available.",
                    ));
                }
                let value = old.ok_or_else(|| invalid("No previous value in the journal."))?;
                result.push(Inverse {
                    id,
                    field: field.to_string(),
                    value,
                });
            }
        }
    }
    if result.is_empty() {
        return Err(invalid("This edit group was not found."));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn joins_contractions_and_respects_sentence_breaks() {
        assert_eq!(
            join(&["  We.", "’ll", "ask Dr.", "Jones", "?", "I", "'m ready!"].map(String::from)),
            "We’ll ask Dr. Jones? I'm ready!"
        );
    }
    #[test]
    fn replay_checks_the_combined_size_of_saved_versions() -> StorageResult<()> {
        let folder = tempfile::tempdir()?;
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        let path = archive::prepare_package(folder.path(), session)?.join("feed-journal.jsonl");
        let original = json!({
            "lineID": id, "line": {"time": 1.0}, "record": {"seq": 1, "text": "Hello."}
        });
        let correction = json!({"lineID": id, "record": {"seq": 2, "tag": "ic"}});
        std::fs::write(&path, format!("{original}\n"))?;
        let first = history(folder.path(), session, id)?;
        let one_version = first[0].retained_bytes();
        assert_eq!(
            replay(folder.path(), session, id, one_version)?.versions,
            first
        );

        std::fs::write(path, format!("{original}\n{correction}\n"))?;
        let versions = history(folder.path(), session, id)?;
        assert_eq!(versions.len(), 2);
        assert_eq!(versions[1].text, "Hello.");
        assert_eq!(versions[1].tag, "ic");
        let error = replay(folder.path(), session, id, one_version).err();
        assert_eq!(
            error.map(|e| e.to_string()),
            Some(history_too_large().to_string())
        );
        Ok(())
    }

    #[test]
    fn travel_fragments() {
        let parts = [
            "Tickets.",
            "and...",
            "confirmations that we printed for the trip.",
            "The team has prepared the",
            "schedule",
            "and I will share the details tomorrow.",
            "We should thank the volunteers.",
            "and their families.",
            "as they helped us set up the meeting room",
        ];
        assert_eq!(join(&parts.map(String::from)),"Tickets and confirmations that we printed for the trip. The team has prepared the schedule and I will share the details tomorrow. We should thank the volunteers and their families as they helped us set up the meeting room.");
    }
}
