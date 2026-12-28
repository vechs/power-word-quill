//! Private replication state and deliberately narrow projections. The sync
//! database is independent of the disposable transcript search index.
use crate::{StorageResult, actors, archive, campaigns, chapters, invalid, references};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use uuid::Uuid;

/// One link's durable checkpoints and unsent operations.
pub struct Ledger(Connection);
impl std::fmt::Debug for Ledger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Ledger")
    }
}
/// Last common revision and optional review or pending write.
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct State {
    /// Last acknowledged server version.
    pub version: u64,
    /// Last common value.
    pub base: Option<Value>,
    /// A stable operation id and exact payload for retries.
    pub pending: Option<(Uuid, Value)>,
    /// New server revision, local value at comparison, and server value.
    pub review: Option<(u64, Value, Value)>,
}
debug_summary!(State, "version"=>version);
impl Ledger {
    /// Open a ledger under an origin/account/workspace/campaign directory.
    ///
    /// # Errors
    /// Reports filesystem or SQLite failures. Never reset an unreadable queue.
    pub fn open(dir: &Path) -> StorageResult<Self> {
        archive::directory(dir)?;
        let conn = Connection::open(dir.join("replication.sqlite3"))?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        conn.execute_batch("PRAGMA synchronous=FULL; PRAGMA secure_delete=ON;
         CREATE TABLE IF NOT EXISTS checkpoint(kind TEXT PRIMARY KEY,generation INTEGER NOT NULL,state BLOB NOT NULL);
         CREATE TABLE IF NOT EXISTS previous(kind TEXT PRIMARY KEY,body BLOB NOT NULL);")?;
        Ok(Self(conn))
    }
    /// Read an optimistic generation and its payload.
    ///
    /// # Errors
    /// Reports database errors or a damaged record.
    pub fn read(&self, kind: &str) -> StorageResult<(i64, State)> {
        let row: Option<(i64, Vec<u8>)> = self
            .0
            .query_row(
                "SELECT generation,state FROM checkpoint WHERE kind=?",
                [kind],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match row {
            Some((v, data)) => Ok((v, serde_json::from_slice(&data)?)),
            None => Ok((0, State::default())),
        }
    }
    /// Persist the exact request before transmission. Reject stale UI decisions.
    ///
    /// # Errors
    /// Returns an error on concurrent replacement or storage failure.
    pub fn save(&self, kind: &str, generation: i64, state: &State) -> StorageResult<i64> {
        let data = serde_json::to_vec(state)?;
        let changed = if generation == 0 {
            self.0.execute(
                "INSERT OR IGNORE INTO checkpoint VALUES(?1,1,?2)",
                params![kind, data],
            )?
        } else {
            self.0.execute("UPDATE checkpoint SET state=?1,generation=generation+1 WHERE kind=?2 AND generation=?3",params![data,kind,generation])?
        };
        if changed != 1 {
            return Err(invalid("Campaign data changed. Reopen the comparison."));
        }
        Ok(generation + 1)
    }
    /// Preserve the last overwritten local value before installing a selection.
    ///
    /// # Errors
    /// Fails before editing if a backup cannot be saved.
    pub fn backup(&self, kind: &str, local: &Value) -> StorageResult<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO previous VALUES(?1,?2)",
            params![kind, serde_json::to_vec(local)?],
        )?;
        Ok(())
    }
}
/// Produce only explicitly selected session metadata. No vault paths, secrets,
/// recording configuration, reference editions or generated notes are sent.
///
/// # Errors
/// Reports malformed or inaccessible local files.
pub fn snapshot(
    c: &campaigns::Campaign,
    folder: &Path,
    selected: &BTreeSet<Uuid>,
    kind: &str,
) -> StorageResult<Value> {
    match kind {
        "roster" => Ok(json!({"members":c.channel_members,"defaults":c.default_actors,"gm":c.gm})),
        "actors" => {
            let mut s = actors::state(folder, None, None, "", "", "")?;
            s.stages.retain(|id, _| selected.contains(id));
            Ok(json!({"actors":s.actors,"groups":s.groups,"stages":s.stages}))
        }
        "references" => {
            let docs = references::Library::load(folder)?.documents;
            let mut data = json!({});
            for doc in docs.into_iter().filter(|doc| doc.vault.is_none()) {
                data[doc.id.to_string()] =
                    json!({"title":doc.title,"active":doc.active,"sections":doc.sections});
            }
            Ok(data)
        }
        "chapters" => {
            let mut data = json!({});
            for &id in selected {
                let markers = chapters::Notes::read(&archive::package(folder, id))?.markers;
                if !markers.is_empty() {
                    data[id.to_string()] = serde_json::to_value(markers)?;
                }
            }
            Ok(data)
        }
        _ => Err(invalid("Unknown campaign data")),
    }
}
/// Apply a reviewed snapshot. Keep device-local fields and unselected casts.
///
/// # Errors
/// Rejects invalid references, locked packages and stale local selections.
pub fn apply(
    root: &Path,
    c: &campaigns::Campaign,
    folder: &Path,
    selected: &BTreeSet<Uuid>,
    kind: &str,
    body: &Value,
) -> StorageResult<()> {
    let fields = body
        .as_object()
        .ok_or_else(|| invalid("Invalid campaign data"))?;
    match kind {
        "roster" => {
            let members = serde_json::from_value(body["members"].clone())?;
            let defaults = serde_json::from_value(body["defaults"].clone())?;
            let gm: Option<String> = serde_json::from_value(body["gm"].clone())?;
            campaigns::update_speakers(
                root,
                c.id,
                &c.name,
                &c.server_name,
                members,
                &defaults,
                gm.as_deref(),
            )?;
        }
        "actors" => {
            let names: Vec<String> = serde_json::from_value(body["actors"].clone())?;
            let groups: BTreeMap<String, Vec<String>> =
                serde_json::from_value(body["groups"].clone())?;
            let incoming: BTreeMap<Uuid, Vec<String>> =
                serde_json::from_value(body["stages"].clone())?;
            let mut old = actors::state(folder, None, None, "", "", "")?;
            let _guard = archive::session_edits(folder, selected.iter().copied())?;
            old.stages.retain(|id, _| !selected.contains(id));
            old.stages
                .extend(incoming.into_iter().filter(|(id, _)| selected.contains(id)));
            if names
                .iter()
                .any(|n| n.trim().is_empty() || n.chars().any(char::is_control))
                || groups
                    .values()
                    .chain(old.stages.values())
                    .flatten()
                    .any(|name| !names.contains(name))
            {
                return Err(invalid("Invalid actor catalogue or cast"));
            }
            let path = folder.join("actors.json");
            archive::write_json(&path, &json!(names))?;
            if let Err(error) = archive::write_json(
                &folder.join("Cast.json"),
                &json!({"groups":groups,"stages":old.stages}),
            ) {
                archive::write_json(&path, &json!(old.actors))?;
                return Err(error);
            }
        }
        "references" => {
            let mut docs = references::Library::load(folder)?.documents;
            docs.retain(|d| d.vault.is_some());
            for (key, value) in fields {
                let id = Uuid::parse_str(key)?;
                if id.is_nil() || docs.iter().any(|d| d.id == id) {
                    return Err(invalid("Reference conflict"));
                }
                let doc = serde_json::from_value(
                    json!({"id":id,"title":value["title"],"active":value["active"],"sections":value["sections"]}),
                )?;
                docs.push(doc);
            }
            references::Library::save(folder, &docs)?;
        }
        "chapters" => {
            let mut writes = vec![];
            for &sid in selected {
                let package = archive::package(folder, sid);
                let mut notes = chapters::Notes::read(&package)?;
                let markers = fields
                    .get(&sid.to_string())
                    .cloned()
                    .unwrap_or_else(|| json!([]));
                if markers != serde_json::to_value(&notes.markers)? {
                    notes.markers = serde_json::from_value(markers)?;
                    notes.validate()?;
                    writes.push((sid, package, notes));
                }
            }
            let _guard = archive::session_edits(folder, writes.iter().map(|(sid, _, _)| *sid))?;
            for (_, path, notes) in writes {
                notes.write(&path)?;
            }
        }
        _ => return Err(invalid("Unknown campaign data")),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retry_survives_restart_and_stale_choices_fail() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let op = Uuid::new_v4();
        let state = State {
            pending: Some((op, json!({"members":["Jo"]}))),
            ..State::default()
        };
        Ledger::open(dir.path())?.save("roster", 0, &state)?;
        let db = Ledger::open(dir.path())?;
        assert_eq!(db.read("roster")?.1.pending, state.pending);
        db.save("roster", 1, &State::default())?;
        assert!(db.save("roster", 1, &state).is_err());
        Ok(())
    }
    #[test]
    fn private_campaign_projection_preserves_device_fields() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let c = campaigns::create(dir.path(), "Demo", "Device only")?;
        let folder = dir.path().join(&c.name).join(".callnotes");
        let ids = BTreeSet::new();
        let body = json!({"members":["Jo"],"gm":"Jo","defaults":{"Jo":"Alex"}});
        apply(dir.path(), &c, &folder, &ids, "roster", &body)?;
        let saved = campaigns::load(dir.path())?.remove(0);
        assert_eq!(saved.server_name, c.server_name);
        assert_eq!(snapshot(&saved, &folder, &ids, "roster")?, body);
        Ok(())
    }
}
