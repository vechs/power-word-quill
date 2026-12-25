//! Source tracking and journal replay. Never derive a session from its public feed.
use super::*;
use crate::{archive::line_id, classification};
use ring::digest::{digest, SHA256};
use rusqlite::OptionalExtension;
use serde_json::json;
use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::PathBuf,
};

const JOURNAL: &str = "feed-journal.jsonl";
const META: &[&str] = &[
    "session-name.json",
    "recording-start.json",
    "binned-entries.json",
    "highlights.json",
    "chapters.json",
];

struct Source {
    id: Uuid,
    items: Vec<PathBuf>,
    package: PathBuf,
}

fn sources(folder: &Path, scope: Option<Uuid>) -> StorageResult<BTreeMap<Uuid, Source>> {
    let mut sources = BTreeMap::new();
    for child in fs::read_dir(folder)? {
        let path = child?.path();
        match path.extension().and_then(|s| s.to_str()) {
            Some("session") if path.is_dir() => {}
            Some("jsonl") if path.is_file() => {}
            _ => continue,
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()?.parse().ok()) else {
            if scope.is_some() {
                continue;
            }
            return Err(invalid("Legacy archive requires full replay."));
        };
        if scope.is_some_and(|s| s != id) {
            continue;
        }
        if path.is_symlink() {
            return Err(invalid("Linked session cannot be indexed."));
        }
        let source = sources.entry(id).or_insert_with(|| Source {
            id,
            items: Vec::new(),
            package: archive::package(folder, id),
        });
        if path.is_dir() {
            source.package = path.clone();
        }
        source.items.push(path);
    }
    Ok(sources)
}

/// Fingerprint the campaign reference collection without reading its contents.
/// An empty stamp means that no collection has been saved.
///
/// # Errors
/// Rejects linked or inaccessible files.
pub fn reference_revision(folder: &Path) -> StorageResult<String> {
    stamp(&folder.join("References.json"))
}

/// Fingerprint all private sessions in a single directory walk, without
/// refreshing or creating the index. These stamps may contain local filesystem
/// identifiers. Keep them private when sharing session revisions.
///
/// # Errors
/// Fails if the archive or its metadata cannot be inspected safely.
pub fn session_revisions(folder: &Path) -> StorageResult<BTreeMap<Uuid, String>> {
    sources(folder, None)?
        .into_iter()
        .map(|(id, source)| Ok((id, source.stamp()?)))
        .collect()
}

/// Fingerprint the selected private archive and its metadata using the same
/// rules as [`Index::revisions`], without refreshing or creating a database.
///
/// # Errors
/// Fails if the session is missing or its sources cannot be inspected.
pub fn session_revision(folder: &Path, session: Uuid) -> StorageResult<String> {
    sources(folder, Some(session))?
        .get(&session)
        .ok_or_else(|| invalid("This session is no longer available."))?
        .stamp()
}

fn stamp(path: &Path) -> StorageResult<String> {
    let meta = match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        other => other?,
    };
    if !meta.is_file() {
        return Err(invalid("Expected an ordinary archive file."));
    }
    let time = meta
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!(
            "{time}:{}:{}:{}:{}",
            meta.len(),
            meta.ino(),
            meta.ctime(),
            meta.ctime_nsec()
        ))
    }
    #[cfg(not(unix))]
    Ok(format!("{time}:{}", meta.len()))
}

impl Source {
    fn stamp(&self) -> StorageResult<String> {
        let mut files = vec![stamp(&self.package.join(JOURNAL))?];
        for name in [
            "transcript.jsonl",
            "removed-entries.json",
            "merged-session.json",
        ] {
            files.push(stamp(&self.package.join(name))?);
        }
        for legacy in self
            .items
            .iter()
            .filter(|p| p.extension().is_some_and(|s| s == "jsonl"))
        {
            files.push(stamp(legacy)?);
        }
        for name in META {
            files.push(stamp(&self.package.join(name))?);
        }
        Ok(files.join("|"))
    }

    fn metadata(&self) -> StorageResult<Value> {
        let read = |name: &str| archive::read_json(&self.package.join(name));
        let array = |name: &str| -> StorageResult<Value> {
            let v = read(name)?;
            Ok(if v.is_null() { json!([]) } else { v })
        };
        let notes = crate::chapters::Notes::read(&self.package)?;
        Ok(json!({"id":self.id,"name":read("session-name.json")?,
            "start":read("recording-start.json")?,"merged":read("merged-session.json")?,
            "binned":array("binned-entries.json")?, "highlights":array("highlights.json")?,
            "markers":notes.markers}))
    }

    fn update(&self, conn: &Connection, old: Option<&str>, current: &str) -> StorageResult<()> {
        let session = self.id.to_string();
        let mut meta = self.metadata()?;
        let mut replayed = false;
        let same_data = old.is_some_and(|s| {
            fn base(v: &str) -> Option<&str> {
                v.split_once('|')?
                    .1
                    .rsplitn(META.len() + 1, '|')
                    .nth(META.len())
            }
            base(s) == base(current)
        });
        let metadata_only =
            same_data && old.and_then(|s| s.split('|').next()) == current.split('|').next();
        if !metadata_only {
            let bytes = match fs::read(self.package.join(JOURNAL)) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
                other => other?,
            };
            // Leave an incomplete tail unconsumed. Verify the *entire* previous
            // prefix before interpreting the suffix as a pure append.
            let end = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |p| p + 1);
            let bytes = &bytes[..end];
            let mut appended = false;
            if same_data
                && meta["merged"].is_null()
                && !self.package.join("removed-entries.json").exists()
            {
                let (offset, hash): (i64, Vec<u8>) = conn.query_row(
                    "SELECT journal_end,prefix FROM sessions WHERE id=?",
                    [&session],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                let offset = usize::try_from(offset)?;
                if offset <= end && digest(&SHA256, &bytes[..offset]).as_ref() == hash {
                    appended = append(conn, &session, &bytes[offset..])?;
                }
            }
            if !appended {
                // Complex operations (splits, manual anchors, folds, timing edits)
                // use the exact same replay as recovery. Replace just this session.
                conn.execute("DELETE FROM sessions WHERE id=?", [&session])?;
                conn.execute(
                    "INSERT INTO sessions VALUES(?, '{}', '', 0, X'')",
                    [&session],
                )?;
                replayed = true;
                let mut inserted = HashMap::new();
                let lines = archive::replay(&self.items, Some(self.id), &mut inserted)?;
                if !meta["merged"].is_null()
                    && lines.iter().any(|line| line["originLineID"].is_null())
                {
                    meta["inferOrigins"] = json!(true);
                }
                for (pos, line) in lines.into_iter().enumerate() {
                    let id = line_id(&line, "id").ok_or_else(|| invalid("Missing archive ID."))?;
                    let sort_time = inserted
                        .get(&id)
                        .copied()
                        .or_else(|| line["time"].as_f64())
                        .ok_or_else(|| invalid("Missing entry time."))?;
                    insert(conn, &session, pos.try_into()?, sort_time, line)?;
                }
            }
            conn.execute(
                "UPDATE sessions SET journal_end=?,prefix=? WHERE id=?",
                params![
                    i64::try_from(end)?,
                    digest(&SHA256, bytes).as_ref(),
                    session
                ],
            )?;
        }
        let mut refresh_notes = replayed;
        if !replayed {
            let raw: String = conn.query_row(
                "SELECT metadata FROM sessions WHERE id=?",
                [&session],
                |r| r.get(0),
            )?;
            let previous: Value = serde_json::from_str(&raw)?;
            if previous["inferOrigins"] == true {
                meta["inferOrigins"] = json!(true);
            }
            refresh_notes = previous["highlights"] != meta["highlights"]
                || previous["binned"] != meta["binned"]
                || !meta["binned"].as_array().is_some_and(Vec::is_empty);
        }
        if refresh_notes {
            sync_notes(conn, &session, &meta)?;
        }
        if self.stamp()? != current {
            return Err(invalid("Session changed while indexing."));
        }
        conn.execute(
            "UPDATE sessions SET metadata=?,stamp=? WHERE id=?",
            params![serde_json::to_string(&meta)?, current, session],
        )?;
        Ok(())
    }
}

fn insert(
    conn: &Connection,
    session: &str,
    pos: i64,
    sort_time: f64,
    mut line: Value,
) -> StorageResult<()> {
    let id = line_id(&line, "id").ok_or_else(|| invalid("Missing entry ID."))?;
    if line_id(&line, "session").is_none_or(|s| s.to_string() != session) {
        return Err(invalid("Unexpected entry session."));
    }
    let words = line.as_object_mut().and_then(|row| row.remove("words"));
    let confidence = words.as_ref().and_then(Value::as_array).and_then(|items| {
        crate::timing::mean(
            items
                .iter()
                .filter(|w| w["corrected"] != true)
                .filter_map(|w| w["confidence"].as_f64().map(|score| score as f32)),
        )
    });
    // Compact rows use a mean score to signal that words must be fetched.
    // When every word was corrected, retain its timing inline instead of
    // inventing a confidence score or making the row appear untimed.
    if let Some(items) = words
        .as_ref()
        .filter(|v| confidence.is_none() && v.as_array().is_some_and(|a| !a.is_empty()))
    {
        line["words"] = items.clone();
    }
    let text = line["text"].as_str().unwrap_or_default();
    let speaker = line["speaker"].as_str().unwrap_or_default();
    let actor = line["actor"].as_str();
    let tag = line["foundry"]
        .is_null()
        .then(|| classification::tag(&line));
    conn.prepare_cached("INSERT INTO entries(id,session,position,sort_time,time,source,speaker,actor,tag,speaker_key,actor_key,text_key,text,confidence,binned,data,words)
        VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,0,?,?)")?.execute(params![id.to_string(),session,pos,sort_time,
        line["time"].as_f64(),line["source"].as_str().unwrap_or_default(),speaker,actor,tag,
        speaker.to_lowercase(),actor.map(str::to_lowercase),text.to_lowercase(),text,confidence,
        serde_json::to_string(&line)?,words.map(|v|v.to_string())])?;
    Ok(())
}

fn append(conn: &Connection, session: &str, bytes: &[u8]) -> StorageResult<bool> {
    let (mut pos, mut last) = conn
        .query_row(
            "SELECT position,sort_time FROM entries WHERE session=? ORDER BY position DESC LIMIT 1",
            [session],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?)),
        )
        .optional()?
        .unwrap_or((-1, f64::NEG_INFINITY));
    for bytes in bytes.split(|b| *b == b'\n').filter(|b| !b.is_empty()) {
        let mut item: Value = serde_json::from_slice(bytes)?;
        let Some(id) = line_id(&item, "lineID") else {
            return Ok(false);
        };
        let record = &item["record"];
        if item["line"].is_object()
            && matches!(record["type"].as_str(), Some("speech" | "foundry"))
            && record["manual"].is_null()
        {
            let time = item["line"]["time"].as_f64().unwrap_or(f64::NEG_INFINITY);
            if time <= last || line_id(&item["line"], "id") != Some(id) {
                return Ok(false);
            }
            pos += 1;
            insert(conn, session, pos, time, item["line"].take())?;
            last = time;
        } else if item["line"].is_null()
            && record["type"] == "correction"
            && record.as_object().is_some_and(|m| {
                m.keys().all(|k| {
                    matches!(
                        k.as_str(),
                        "type"
                            | "ref"
                            | "seq"
                            | "tag"
                            | "actor"
                            | "speaker"
                            | "edit_source"
                            | "text"
                            | "words"
                    )
                })
            })
        {
            let Some(data) = conn
                .query_row(
                    "SELECT data FROM entries WHERE session=? AND id=?",
                    params![session, id.to_string()],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
            else {
                return Ok(false);
            };
            let mut line: Value = serde_json::from_str(&data)?;
            if line["source"] == "Foundry"
                || !line["foundry"].is_null()
                || !classification::valid(record)
            {
                return Ok(false);
            }
            archive::apply_fields(&mut line, record);
            if record.get("text").is_some() || record.get("words").is_some() {
                let (position, sort_time, words): (i64, f64, Option<String>) = conn.query_row(
                    "SELECT position,sort_time,words FROM entries WHERE session=? AND id=?",
                    params![session, id.to_string()],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )?;
                if line.get("words").is_none() {
                    if let Some(words) = words {
                        line["words"] = serde_json::from_str(&words)?;
                    }
                }
                conn.execute(
                    "DELETE FROM entries WHERE session=? AND id=?",
                    params![session, id.to_string()],
                )?;
                insert(conn, session, position, sort_time, line)?;
                continue;
            }
            let actor = line["actor"].as_str();
            let speaker = line["speaker"].as_str().unwrap_or_default();
            conn.prepare_cached("UPDATE entries SET data=?,speaker=?,actor=?,tag=?,speaker_key=?,actor_key=? WHERE session=? AND id=?")?.execute(
                params![line.to_string(),speaker,actor,classification::tag(&line),speaker.to_lowercase(),actor.map(str::to_lowercase),session,id.to_string()])?;
        } else {
            return Ok(false);
        }
    }
    Ok(true)
}

fn sync_notes(conn: &Connection, session: &str, meta: &Value) -> StorageResult<()> {
    conn.execute(
        "UPDATE entries SET binned=0 WHERE session=? AND binned=1",
        [session],
    )?;
    let mut mark = conn.prepare_cached("UPDATE entries SET binned=1 WHERE session=? AND id=?")?;
    for id in meta["binned"]
        .as_array()
        .ok_or_else(|| invalid("Invalid binned entries."))?
    {
        mark.execute(params![
            session,
            id.as_str().unwrap_or_default().to_ascii_lowercase()
        ])?;
    }
    conn.execute("DELETE FROM highlights WHERE session=?", [session])?;
    let highlights = meta["highlights"]
        .as_array()
        .ok_or_else(|| invalid("Invalid highlights."))?;
    if highlights.is_empty() {
        return Ok(());
    }
    let mut parents = HashMap::new();
    let mut stmt=conn.prepare("SELECT id,json_extract(data,'$.absorbedIDs') FROM entries WHERE session=? AND json_type(data,'$.absorbedIDs')='array'")?;
    let mut rows = stmt.query([session])?;
    while let Some(row) = rows.next()? {
        for child in serde_json::from_str::<Vec<Uuid>>(row.get_ref(1)?.as_str()?)? {
            parents.insert(child, row.get::<_, String>(0)?);
        }
    }
    let mut insert = conn.prepare_cached("INSERT INTO highlights VALUES(?,?,?)")?;
    for note in highlights {
        if let Some(id) = line_id(note, "lineID") {
            let effective = parents.get(&id).cloned().unwrap_or_else(|| id.to_string());
            insert.execute(params![session, effective, note["colour"].as_i64()])?;
        }
    }
    Ok(())
}

pub(super) fn refresh(
    conn: &mut Connection,
    folder: &Path,
    scope: Option<Uuid>,
) -> StorageResult<()> {
    let sources = sources(folder, scope)?;
    let tx = conn.transaction()?;
    let mut known = BTreeMap::new();
    {
        let mut stmt = tx.prepare("SELECT id, stamp FROM sessions WHERE ?1 IS NULL OR id=?1")?;
        let mut rows = stmt.query([scope.map(|s| s.to_string())])?;
        while let Some(row) = rows.next()? {
            known.insert(
                row.get_ref(0)?.as_str()?.parse::<Uuid>()?,
                row.get::<_, String>(1)?,
            );
        }
    }
    for id in known.keys().filter(|id| !sources.contains_key(id)) {
        tx.execute("DELETE FROM sessions WHERE id=?", [id.to_string()])?;
    }
    // Project previously unseen packages in bulk. Never rebuild the entire
    // FTS index on a scoped open, even when that scope has no prior rows.
    // The trigger and the data change in one transaction.
    let fresh = sources
        .iter()
        .filter(|(id, _)| !known.contains_key(*id))
        .collect::<Vec<_>>();
    if !fresh.is_empty() {
        tx.execute_batch("DROP TRIGGER transcript_insert")?;
        let cold = scope.is_none() && known.is_empty();
        for (id, source) in fresh {
            source.update(&tx, None, &source.stamp()?)?;
            if !cold {
                tx.execute(
                    "INSERT INTO transcript_fts(rowid,text_key,speaker_key,actor_key)
                     SELECT rowid,text_key,speaker_key,actor_key FROM entries WHERE session=?",
                    [id.to_string()],
                )?;
            }
        }
        if cold {
            tx.execute(
                "INSERT INTO transcript_fts(transcript_fts) VALUES('rebuild')",
                [],
            )?;
        }
        tx.execute_batch(search::TRIGGERS)?;
    }
    for (id, old) in known {
        if let Some(source) = sources.get(&id) {
            let stamp = source.stamp()?;
            if old != stamp {
                source.update(&tx, Some(&old), &stamp)?;
            }
        }
    }
    tx.commit()?;
    Ok(())
}
