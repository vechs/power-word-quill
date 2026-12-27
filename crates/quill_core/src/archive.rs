mod lock;
pub use crate::bin_cleanup::{binned_sessions, empty_bin, empty_bin_with_notes};
use crate::{exists, invalid, StorageResult};
pub use lock::{session_edit, session_edits, session_locked, set_session_locked, SessionEdit};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Ensure that the archive directory exists.
///
/// # Errors
/// Returns an I/O error if the directory or a missing parent cannot be created.
pub fn directory(path: &Path) -> StorageResult<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)?;
    Ok(())
}

/// Read JSON, returning null for a missing file.
///
/// # Errors
/// Returns an error for unreadable or malformed JSON. A missing file is treated as null.
pub fn read_json(path: &Path) -> StorageResult<Value> {
    let input = match File::open(path) {
        Ok(input) => input,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Value::Null),
        Err(error) => return Err(error.into()),
    };
    Ok(serde_json::from_reader(input)?)
}

/// Publish a complete JSON file using a temporary sibling.
///
/// # Errors
/// Fails if the parent directory is unavailable or the value cannot be encoded, synced or
/// published.
pub fn write_json(path: &Path, value: &Value) -> StorageResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| invalid("Storage path requires a parent directory."))?;
    directory(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer(temporary.as_file_mut(), value)?;
    temporary.as_file_mut().sync_all()?;
    temporary.persist(path)?;
    Ok(())
}

/// Read newline-terminated records, ignoring an incomplete tail.
///
/// # Errors
/// Returns an error if an existing file cannot be read or a complete line is invalid UTF-8.
pub fn read_complete_lines(path: &Path) -> StorageResult<Vec<String>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let Some(end) = bytes.iter().rposition(|&byte| byte == b'\n') else {
        return Ok(Vec::new());
    };
    bytes[..end]
        .split(|&byte| byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| Ok(String::from_utf8(line.to_vec())?))
        .collect()
}

pub(crate) fn line_id(record: &Value, key: &str) -> Option<Uuid> {
    record.get(key)?.as_str()?.parse().ok()
}

fn legacy_path(folder: &Path, session: Uuid) -> PathBuf {
    folder.join(format!("{}.jsonl", session.to_string().to_uppercase()))
}

/// Resolve the live package path for a session.
pub fn package(folder: &Path, session: Uuid) -> PathBuf {
    folder.join(format!("{}.session", session.to_string().to_uppercase()))
}

/// A display label never changes a session UUID, merge priority or media paths.
/// Clearing it restores the date (or the name supplied when merging).
///
/// # Errors
/// Rejects control characters, names longer than 160 characters and missing sessions.
/// Saving the label may also fail.
pub fn rename_session(folder: &Path, session: Uuid, name: &str) -> StorageResult<Option<String>> {
    let _edit = session_edit(folder, session)?;
    let name = name.trim();
    if name.chars().any(char::is_control) || name.chars().count() > 160 {
        return Err(invalid(
            "Use a session name of up to 160 characters on one line.",
        ));
    }
    if !package(folder, session).is_dir() && !legacy_path(folder, session).is_file() {
        return Err(invalid("This session is no longer available."));
    }
    let label = (!name.is_empty()).then(|| name.to_owned());
    let path = prepare_package(folder, session)?.join("session-name.json");
    write_json(&path, &serde_json::to_value(&label)?)?;
    Ok(label)
}

/// Ensure a session package is ready for writing.
///
/// # Errors
/// Fails if the package cannot be created or a legacy transcript cannot be moved without
/// overwriting another transcript.
pub fn prepare_package(folder: &Path, session: Uuid) -> StorageResult<PathBuf> {
    let destination = package(folder, session);
    directory(&destination)?;
    let original = legacy_path(folder, session);
    if exists(&original)? {
        let new_document = destination.join("transcript.jsonl");
        if exists(&new_document)? {
            return Err(invalid("The session already contains a transcript."));
        }
        fs::rename(original, new_document)?;
    }
    Ok(destination)
}

fn children(path: &Path) -> StorageResult<Vec<PathBuf>> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    Ok(entries
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<io::Result<_>>()?)
}

fn extension(path: &Path) -> &str {
    path.extension()
        .and_then(|value| value.to_str())
        .unwrap_or("")
}

/// List session packages outside the Bin.
///
/// # Errors
/// Returns an error if the campaign directory cannot be enumerated.
pub fn list_packages(folder: &Path) -> StorageResult<Vec<PathBuf>> {
    Ok(children(folder)?
        .into_iter()
        .filter(|file| extension(file) == "session" && file.is_dir())
        .collect())
}

/// Load archived entries and replay journal edits in display order.
///
/// # Errors
/// Fails if a session file cannot be read or its records cannot be decoded and replayed.
pub fn load(folder: &Path) -> StorageResult<Vec<Value>> {
    load_scope(folder, None)
}

/// Replay private journals after legacy records, optionally for just one session.
///
/// # Errors
/// Returns an error if records cannot be read or replayed.
pub fn load_scope(folder: &Path, session: Option<Uuid>) -> StorageResult<Vec<Value>> {
    replay(&children(folder)?, session, &mut HashMap::new())
}

// Replay and highlight lookup both rely on each fragment having one owner.
pub(crate) fn merge_parents(
    folds: &HashMap<Uuid, Vec<Uuid>>,
) -> StorageResult<HashMap<Uuid, Uuid>> {
    let mut parents = HashMap::new();
    for (&parent, children) in folds {
        for &child in children {
            if *parents.entry(child).or_insert(parent) != parent {
                return Err(invalid(
                    "A transcript fragment belongs to more than one active merge.",
                ));
            }
        }
    }
    // A cycle has no root, so root-only replay would silently hide every
    // member. Mark each chain by its starting fragment. Earlier walks have
    // already reached a root, and each edge is followed at most once.
    let mut visited = HashMap::new();
    for &start in parents.keys() {
        let mut node = start;
        while let Some(&parent) = parents.get(&node) {
            match visited.entry(node) {
                std::collections::hash_map::Entry::Occupied(mark) => {
                    if *mark.get() == start {
                        return Err(invalid("A transcript merge contains a cycle."));
                    }
                    break;
                }
                std::collections::hash_map::Entry::Vacant(mark) => {
                    mark.insert(start);
                }
            }
            node = parent;
        }
    }
    Ok(parents)
}

pub(crate) fn replay(
    items: &[PathBuf],
    session: Option<Uuid>,
    anchors: &mut HashMap<Uuid, f64>,
) -> StorageResult<Vec<Value>> {
    let mut lines = HashMap::<Uuid, Value>::new();
    let mut packages = Vec::new();
    for item in items {
        if let Some(id) = session {
            if item
                .file_stem()
                .and_then(|s| s.to_str()?.parse::<Uuid>().ok())
                != Some(id)
            {
                continue;
            }
        }
        let transcript = match extension(item) {
            "jsonl" if item.is_file() => item.clone(),
            "session" if item.is_dir() => {
                packages.push(item);
                item.join("transcript.jsonl")
            }
            _ => continue,
        };
        let file = match fs::read(&transcript) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for bytes in file.split(|&byte| byte == b'\n') {
            let Ok(line) = serde_json::from_slice::<Value>(bytes) else {
                continue;
            };
            if let Some(id) = line_id(&line, "id") {
                lines.entry(id).or_insert(line);
            }
        }
    }
    let mut removed = HashSet::new();
    let mut merged = HashSet::new();
    let mut insertions = HashMap::<Uuid, Vec<Uuid>>::new();
    let mut sequence_order = HashMap::new();
    for item in packages {
        removed.extend(crate::bin_cleanup::ids(&item.join("removed-entries.json"))?);
        if exists(&item.join("merged-session.json"))? {
            if let Some(session) = item
                .file_stem()
                .and_then(|name| name.to_str())
                .and_then(|name| Uuid::parse_str(name).ok())
            {
                merged.insert(session);
            }
        }
        // Keep grouping separate from manual positioning. A later correction
        // can restore an earlier grouping without touching original records.
        let mut folds = HashMap::<Uuid, Vec<Uuid>>::new();
        let mut original_durations = HashMap::<Uuid, Value>::new();
        let mut sequences = HashMap::new();
        let mut manual_ids = HashMap::new();
        let bytes = match fs::read(item.join("feed-journal.jsonl")) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        // Ignore a writer's incomplete tail. Parse complete lines directly from
        // the file buffer, without a second String and Value copy per row.
        for bytes in bytes
            .split_inclusive(|b| *b == b'\n')
            .filter(|line| line.len() > 1 && line.ends_with(b"\n"))
        {
            let mut entry: Value = serde_json::from_slice(bytes)?;
            let Some(id) = line_id(&entry, "lineID") else {
                continue;
            };
            if !entry["line"].is_null() {
                let record = &entry["record"];
                if let Some(manual) = record["manual"].as_u64() {
                    let anchors = if record["after_type"] == "manual" {
                        &manual_ids
                    } else {
                        &sequences
                    };
                    if let Some(anchor) = record["after"]
                        .as_u64()
                        .and_then(|after| anchors.get(&after))
                    {
                        insertions.entry(*anchor).or_default().push(id);
                    }
                    manual_ids.insert(manual, id);
                }
                if let Some(seq) = record["seq"].as_u64() {
                    sequences.insert(seq, id);
                    sequence_order.insert(id, seq);
                }
                lines.insert(id, entry["line"].take());
            } else if entry["record"]["type"] == "correction" {
                let Some(line) = lines.get_mut(&id) else {
                    continue;
                };
                if line["source"] == "Foundry" {
                    return Err(invalid("A Foundry event cannot be corrected."));
                }
                let correction = &entry["record"];
                if let Some(refs) = correction["merged_refs"].as_array() {
                    let children = refs
                        .iter()
                        .map(|r| {
                            r.as_u64()
                                .and_then(|seq| sequences.get(&seq).copied())
                                .filter(|child| *child != id)
                                .ok_or_else(|| invalid("Invalid merged transcript reference."))
                        })
                        .collect::<StorageResult<Vec<_>>>()?;
                    let duration = original_durations
                        .entry(id)
                        .or_insert_with(|| line["durationMs"].clone());
                    if children.is_empty() {
                        folds.remove(&id);
                        line["durationMs"] = duration.clone();
                    } else {
                        folds.insert(id, children);
                        line["durationMs"] = correction["merged_duration_ms"].clone();
                    }
                }
                if let Some(start) = correction["timeline_ms"].as_u64() {
                    line["time"] = serde_json::json!(
                        line["sessionStart"].as_f64().unwrap_or_default() + start as f64 / 1000.
                    );
                    line["durationMs"] = correction["duration_ms"].clone();
                    line["recordingOffset"] = correction["recording_offset_ms"]
                        .as_u64()
                        .map_or(Value::Null, |ms| serde_json::json!(ms as f64 / 1000.));
                    if !folds.contains_key(&id) {
                        original_durations.insert(id, line["durationMs"].clone());
                    }
                }
                apply_fields(line, correction);
            }
        }
        // Validate the final grouping before expanding any root. With one
        // parent per fragment, root traversals cannot share descendants.
        let parents = merge_parents(&folds)?;
        for (&root, ids) in &folds {
            if parents.contains_key(&root) {
                continue;
            }
            let mut members = Vec::new();
            let mut pending = ids.clone();
            let mut seen = HashSet::new();
            while let Some(child) = pending.pop() {
                if seen.insert(child) {
                    members.push(child);
                    if let Some(nested) = folds.get(&child) {
                        pending.extend(nested);
                    }
                }
            }
            if let Some(line) = lines.get_mut(&root) {
                line["absorbedIDs"] = serde_json::to_value(members)?;
            }
        }
        removed.extend(parents.into_keys());
    }
    let mut ordered: Vec<Value> = lines.into_values().collect();
    if session.is_none() && !merged.is_empty() {
        identify_legacy_copies(&mut ordered, &merged);
    }
    ordered.sort_by(|first, second| {
        first["time"]
            .as_f64()
            .unwrap_or_default()
            .total_cmp(&second["time"].as_f64().unwrap_or_default())
            // A session merge flattens insertions into records at the same
            // timestamp. Preserve journal order instead of sorting random IDs.
            .then_with(|| line_id(first, "session").cmp(&line_id(second, "session")))
            .then_with(|| {
                let seq = |line: &Value| line_id(line, "id").and_then(|id| sequence_order.get(&id));
                seq(first).cmp(&seq(second))
            })
            .then_with(|| first["id"].as_str().cmp(&second["id"].as_str()))
    });
    let visible = |line: &Value| {
        removed.is_empty() || line_id(line, "id").is_none_or(|id| !removed.contains(&id))
    };
    if insertions.is_empty() {
        ordered.retain(visible);
        return Ok(ordered);
    }
    let inserted: HashSet<_> = insertions.values().flatten().copied().collect();
    let mut by_id = HashMap::with_capacity(inserted.len());
    let mut positioned = Vec::with_capacity(ordered.len());
    ordered.retain_mut(|line| {
        if let Some(id) = line_id(line, "id").filter(|id| inserted.contains(id)) {
            by_id.insert(id, line.take());
            return false;
        }
        true
    });
    for line in ordered {
        let id = line_id(&line, "id").unwrap_or_default();
        let anchor_time = line["time"].as_f64().unwrap_or_default();
        positioned.push(line);
        let mut pending = insertions.remove(&id).unwrap_or_default();
        while let Some(id) = pending.pop() {
            if let Some(line) = by_id.remove(&id) {
                anchors.insert(id, anchor_time);
                positioned.push(line);
                pending.extend(insertions.remove(&id).unwrap_or_default());
            }
        }
    }
    positioned.retain(visible);
    Ok(positioned)
}

/// Shared by authoritative replay and incremental projection.
pub(crate) fn apply_fields(line: &mut Value, correction: &Value) {
    if let Some(words) = correction.get("words").filter(|words| words.is_array()) {
        line["words"] = words.clone();
    } else if correction
        .get("text")
        .is_some_and(|text| *text != line["text"])
    {
        line["words"] = Value::Array(vec![]);
    }
    if let Some(text) = correction.get("text").filter(|value| value.is_string()) {
        if line["originalText"].is_null() {
            line["originalText"] = line["text"].clone();
        }
        line["text"] = text.clone();
    }
    if let Some(speaker) = correction.get("speaker").filter(|value| value.is_string()) {
        line["speaker"] = speaker.clone();
    }
    if correction.get("tag").is_some() && crate::classification::valid(correction) {
        line["tag"] = correction["tag"].clone();
    }
    if let Some(actor) = correction.get("actor") {
        line["actor"] = actor.clone();
    }
}

fn identify_legacy_copies(lines: &mut [Value], merged: &HashSet<Uuid>) {
    fn session(line: &Value) -> Option<Uuid> {
        Uuid::parse_str(line["session"].as_str()?).ok()
    }
    fn timing(line: &Value) -> Option<(u64, Option<u64>, &str)> {
        Some((
            line["time"].as_f64()?.to_bits(),
            line["durationMs"].as_u64(),
            line["source"].as_str()?,
        ))
    }
    fn texts(line: &Value) -> impl Iterator<Item = &str> {
        [line["text"].as_str(), line["originalText"].as_str()]
            .into_iter()
            .flatten()
    }

    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Identity<'a> {
        Recording(Uuid),
        Text(&'a str),
    }

    // Summarize each timing/identity key as one original or ambiguous (None).
    // A copy probes at most three keys, regardless of how many rows share its timing.
    let mut originals = HashMap::<_, Option<usize>>::new();
    for (index, line) in lines.iter().enumerate() {
        let Some(id) = session(line).filter(|id| !merged.contains(id)) else {
            continue;
        };
        let Some(timing) = timing(line) else {
            continue;
        };
        for identity in
            std::iter::once(Identity::Recording(id)).chain(texts(line).map(Identity::Text))
        {
            let candidate = originals.entry((timing, identity)).or_insert(Some(index));
            if *candidate != Some(index) {
                *candidate = None;
            }
        }
    }
    let inferred: Vec<_> = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            if !line["originLineID"].is_null() || !merged.contains(&session(line)?) {
                return None;
            }
            let timing = timing(line)?;
            let recording = line_id(line, "audioSessionID").map(Identity::Recording);
            let mut original = None;
            for identity in recording.into_iter().chain(texts(line).map(Identity::Text)) {
                if let Some(&candidate) = originals.get(&(timing, identity)) {
                    let candidate = candidate?;
                    // Matches through several keys still count as one if they name the same row.
                    if original.is_some_and(|other| other != candidate) {
                        return None;
                    }
                    original = Some(candidate);
                }
            }
            Some((index, lines[original?]["id"].clone()))
        })
        .collect();
    for (index, origin) in inferred {
        lines[index]["originLineID"] = origin;
    }
}

pub(crate) const WITHDRAWN: &str = "withdrawn-feed.jsonl";

// Withdraw the public file with its session. Keep the exact published prefix
// for restore, including the case where the journal has unpublished records.
/// Move a session and its public feed into or out of the Bin.
///
/// # Errors
/// Fails on conflicting paths or if the package and feed cannot be moved together.
pub fn move_session(folder: &Path, session: Uuid, to_bin: bool) -> StorageResult<()> {
    let _edit = session_edit(folder, session)?;
    let bin = folder.join("Bin");
    if to_bin {
        directory(&bin)?;
    }
    let (source, target) = if to_bin {
        (folder, bin.as_path())
    } else {
        (bin.as_path(), folder)
    };
    let destination = package(target, session);
    let legacy = legacy_path(target, session);
    if exists(&destination)? || exists(&legacy)? {
        return Err(invalid(
            "A transcript with the same ID already exists at the destination.",
        ));
    }
    if !exists(&package(source, session))? && !exists(&legacy_path(source, session))? {
        return Err(invalid("This session is no longer available."));
    }
    if folder.is_symlink() || bin.is_symlink() || package(source, session).is_symlink() {
        return Err(invalid("Cannot move a linked session."));
    }
    let original = prepare_package(source, session)?;
    if crate::recording::pending(&original) {
        return Err(invalid(
            "Finish recording recovery before moving this session.",
        ));
    }
    let Some(parent) = folder.parent().filter(|_| folder.ends_with(".callnotes")) else {
        return Ok(fs::rename(original, destination)?);
    };
    let feed = legacy_path(parent, session);
    let held = original.join(WITHDRAWN);
    if held.is_symlink() || feed.is_symlink() || (held.exists() && feed.exists()) {
        return Err(invalid(
            "Session feed conflict. Check the campaign folder before retrying.",
        ));
    }
    let (from, to) = if to_bin {
        (&feed, &held)
    } else {
        (&held, &feed)
    };
    let transfer = exists(from)?;
    if transfer {
        if !from.is_file() {
            return Err(invalid("Expected a regular session feed."));
        }
        fs::rename(from, to)?;
    }
    if let Err(error) = fs::rename(&original, &destination) {
        if transfer {
            fs::rename(to, from)?;
        }
        return Err(error.into());
    }
    Ok(())
}

/// Append one entry to the session transcript or its legacy file.
///
/// # Errors
/// Fails if the entry cannot be encoded or appended to its session file.
pub fn append_line(folder: &Path, session: Uuid, line: &Value) -> StorageResult<()> {
    let _edit = session_edit(folder, session)?;
    let session_package = package(folder, session);
    let legacy = legacy_path(folder, session);
    let path = if exists(&session_package)? && !exists(&legacy)? {
        session_package.join("transcript.jsonl")
    } else {
        legacy
    };
    let mut bytes = serde_json::to_vec(line)?;
    bytes.push(b'\n');
    append(&path, &bytes, false)
}

/// Append bytes, trimming an incomplete final record first for private journals.
///
/// # Errors
/// Returns an I/O error if opening, repairing the journal tail or appending fails.
pub fn append(path: &Path, bytes: &[u8], journal: bool) -> StorageResult<()> {
    let mut file = OpenOptions::new()
        .read(journal)
        .append(true)
        .create(true)
        .open(path)?;
    if journal {
        let end = file.seek(SeekFrom::End(0))?;
        if end > 0 {
            file.seek(SeekFrom::End(-1))?;
            let mut last = [0_u8; 1];
            file.read_exact(&mut last)?;
            if last[0] != b'\n' {
                let existing = fs::read(path)?;
                let boundary = existing
                    .iter()
                    .rposition(|&byte| byte == b'\n')
                    .map_or(0, |offset| offset + 1);
                file.set_len(boundary as u64)?;
            }
        }
    }
    file.write_all(bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn legacy_merge_infers_only_a_unique_original_across_all_keys() {
        let a = Uuid::from_u128(1);
        let b = Uuid::from_u128(2);
        let c = Uuid::from_u128(3);
        let merged = Uuid::from_u128(4);
        let row = |id, session, text, original| {
            json!({
                "id": Uuid::from_u128(id), "session": session, "time": 12.5,
                "source": "Discord", "durationMs": 700, "text": text, "originalText": original
            })
        };
        let mut rows = vec![
            row(11, a, "alpha", "earlier"),
            row(12, b, "beta", "shared"),
            row(13, c, "gamma", "shared"),
            row(14, c, "delta", "delta"),
        ];
        let cases = [
            // Several keys naming the same row still give a unique match.
            (Some(a), "alpha", "earlier", Some(11)),
            (None, "delta", "delta", Some(14)),
            (Some(b), "different", "different", Some(12)),
            (None, "different", "alpha", Some(11)),
            // Recording and text, or the two text fields, name distinct rows.
            (Some(a), "beta", "different", None),
            (None, "alpha", "beta", None),
            // One key alone can already be ambiguous.
            (Some(c), "gamma", "different", None),
            (Some(b), "shared", "different", None),
            (None, "different", "different", None),
        ];
        let first_copy = rows.len();
        for (i, (recording, text, original, _)) in cases.iter().copied().enumerate() {
            let mut copy = row(20 + i as u128, merged, text, original);
            copy["audioSessionID"] = json!(recording);
            rows.push(copy);
        }
        let mut linked = row(99, merged, "alpha", "earlier");
        linked["originLineID"] = json!(Uuid::from_u128(77));
        rows.push(linked);

        identify_legacy_copies(&mut rows, &HashSet::from([merged]));

        for (copy, (_, _, _, expected)) in rows[first_copy..].iter().zip(cases) {
            assert_eq!(copy["originLineID"], json!(expected.map(Uuid::from_u128)));
        }
        assert_eq!(
            rows.last().expect("the pre-linked row was appended")["originLineID"],
            json!(Uuid::from_u128(77))
        );
    }

    #[test]
    fn legacy_merge_links_to_corrected_original_without_rewriting_history() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let original = Uuid::new_v4();
        let merged = Uuid::new_v4();
        let id = Uuid::new_v4();
        let copy = Uuid::new_v4();
        let repeat = Uuid::new_v4();
        let speech = |id, session, time| {
            json!({
                "id": id, "session": session, "time": time, "source": "Discord",
                "text": "Yes.", "durationMs": 700
            })
        };
        let original_package = prepare_package(root.path(), original)?;
        append_line(root.path(), original, &speech(id, original, 101.25))?;
        append_line(root.path(), original, &speech(repeat, original, 105.25))?;
        let edit =
            json!({"lineID": id, "record": {"type": "correction", "text": "That's correct."}});
        append(
            &original_package.join("feed-journal.jsonl"),
            format!("{edit}\n").as_bytes(),
            true,
        )?;
        let merged_package = prepare_package(root.path(), merged)?;
        write_json(
            &merged_package.join("merged-session.json"),
            &json!({"name": "Combined"}),
        )?;
        append_line(root.path(), merged, &speech(copy, merged, 101.25))?;
        let merge_transcript = merged_package.join("transcript.jsonl");
        let before = fs::read(&merge_transcript)?;

        let rows = load(root.path())?;
        assert_eq!(rows.len(), 3);
        let row = |id: Uuid| {
            rows.iter()
                .find(|line| line["id"] == json!(id))
                .expect("matching archive entry")
        };
        assert_eq!(row(copy)["originLineID"], json!(id));
        assert_eq!(row(id)["text"], "That's correct.");
        assert!(row(repeat)["originLineID"].is_null());
        assert_eq!(fs::read(merge_transcript)?, before);
        Ok(())
    }
}
