//! Private replication state and deliberately narrow projections. The sync
//! database is independent of the disposable transcript search index.
mod attribution;
use crate::review::learning::Memory;
use crate::{actors, archive, campaigns, chapters, invalid, references, StorageResult};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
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
        "pins" => references::Library::preferences(folder),
        "searches" => {
            let queries = crate::search::saved(folder)?;
            let value = Value::Object(
                queries
                    .into_iter()
                    .map(|q| (q, Value::Bool(true)))
                    .collect(),
            );
            validate_searches(&value)?;
            Ok(value)
        }
        "vocabulary" => Memory::load(folder)?.approved(),
        "attribution" => attribution::snapshot(folder, selected),
        "roster" => {
            let mut body =
                json!({"members":c.channel_members,"defaults":c.default_actors,"gm":c.gm});
            if !c.character_levels.is_empty() {
                body["character_levels"] = json!(c.character_levels);
            }
            Ok(body)
        }
        "actors" => {
            let mut s = actors::state(folder, None, None, "", "", "")?;
            s.stages.retain(|id, _| selected.contains(id));
            Ok(json!({"actors":s.actors,"groups":s.groups,"stages":s.stages}))
        }
        "references" => {
            let docs = references::Library::for_replication(folder)?;
            let mut data = json!({});
            for doc in docs.into_iter().filter(|doc| doc.replaceable()) {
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
fn validate_searches(value: &Value) -> StorageResult<()> {
    if value.as_object().is_some_and(|queries| {
        queries.len() <= 250
            && queries.iter().all(|(q, v)| {
                v == true
                    && !q.is_empty()
                    && q.trim() == q
                    && q.len() <= 512
                    && !q.chars().any(char::is_control)
                    && crate::search::Query::parse(q).is_some()
            })
    }) {
        Ok(())
    } else {
        Err(invalid("Check saved search syntax or limits"))
    }
}

fn install_searches(folder: &Path, value: &Value) -> StorageResult<()> {
    validate_searches(value)?;
    let mut queries = crate::search::saved(folder)?;
    queries.retain(|q| value.get(q).is_some());
    for q in value
        .as_object()
        .ok_or_else(|| invalid("Invalid saved searches"))?
        .keys()
    {
        if !queries.contains(q) {
            queries.push(q.clone());
        }
    }
    archive::write_json(&folder.join("saved-searches.json"), &json!(queries))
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
        "pins" => references::Library::apply_preferences(folder, body)?,
        "searches" => install_searches(folder, body)?,
        "vocabulary" => Memory::load(folder)?.replace_approved(folder, body)?,
        "attribution" => attribution::apply(folder, selected, body)?,
        "roster" => {
            let members = serde_json::from_value(body["members"].clone())?;
            let defaults = serde_json::from_value(body["defaults"].clone())?;
            let gm: Option<String> = serde_json::from_value(body["gm"].clone())?;
            let levels = body
                .get("character_levels")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or_default();
            campaigns::save_roster(
                root,
                c.id,
                &c.name,
                &c.server_name,
                members,
                campaigns::RosterAssignments {
                    default_actors: Some(&defaults),
                    gm: Some(gm.as_deref()),
                    character_levels: Some(&levels),
                },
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
            let _guard = references::writer()?;
            let originals = references::Library::for_replication(folder)?;
            let mut docs = Vec::new();
            // Preserve vault mappings, archived editions, local order and
            // edition pins. A remote deletion cannot break an edition chain.
            for mut doc in originals {
                if !doc.replaceable() {
                    docs.push(doc);
                } else if let Some(value) = fields.get(&doc.id.to_string()) {
                    doc.title = serde_json::from_value(value["title"].clone())?;
                    doc.active = serde_json::from_value(value["active"].clone())?;
                    doc.sections = serde_json::from_value(value["sections"].clone())?;
                    docs.push(doc);
                } else if doc.edition().is_some() {
                    return Err(invalid(
                        "Cannot remove a reference edition by synchronisation",
                    ));
                }
            }
            for (key, value) in fields {
                let id = Uuid::parse_str(key)?;
                if let Some(existing) = docs.iter().find(|d| d.id == id) {
                    if existing.replaceable() {
                        continue;
                    }
                    return Err(invalid("Reference conflict"));
                }
                if id.is_nil() || id.to_string() != *key {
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
            let _chapter_guard = chapters::WRITER
                .lock()
                .map_err(|_| invalid("Cannot save session notes."))?;
            let _guard = archive::session_edits(folder, selected.iter().copied())?;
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
    fn references_never_publish_archived_editions_or_drop_saved_pins() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let c = campaigns::create(dir.path(), "Gate", "Example")?;
        let folder = dir.path().join(&c.name).join(".callnotes");
        let ids = BTreeSet::new();
        let old = Uuid::new_v4();
        let current = Uuid::new_v4();
        let document = |id: Uuid, number: u8, successor: Option<Uuid>| {
            json!({"id":id,"title":"Maps","active":true,"sections":[],
            "edition":{"number":number,"successor":successor,"pinned":{}}})
        };
        archive::write_json(
            &folder.join("References.json"),
            &json!([document(old, 1, Some(current)), document(current, 2, None)]),
        )?;
        let mut data = snapshot(&c, &folder, &ids, "references")?;
        assert_eq!(
            data,
            json!({current.to_string():{"title":"Maps","active":true,"sections":[]}})
        );
        data[current.to_string()]["title"] = json!("Atlas");
        apply(dir.path(), &c, &folder, &ids, "references", &data)?;
        let docs = references::Library::for_replication(&folder)?;
        assert!(docs[0].archived());
        assert_eq!(docs[1].edition(), Some(2));
        assert_eq!(docs[1].title, "Atlas");
        assert!(apply(dir.path(), &c, &folder, &ids, "references", &json!({})).is_err());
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
        let mut upgraded = body.clone();
        upgraded["character_levels"] = json!({"Jo":20});
        apply(dir.path(), &saved, &folder, &ids, "roster", &upgraded)?;
        let leveled = campaigns::load(dir.path())?.remove(0);
        assert_eq!(snapshot(&leveled, &folder, &ids, "roster")?, upgraded);
        for invalid in [
            json!({"Jo":0}),
            json!({"Jo":21}),
            json!({"Jo":"1"}),
            json!({"Other":2}),
            Value::Null,
        ] {
            let mut broken = upgraded.clone();
            broken["character_levels"] = invalid;
            assert!(apply(dir.path(), &leveled, &folder, &ids, "roster", &broken).is_err());
            assert_eq!(campaigns::load(dir.path())?[0], leveled);
        }
        apply(dir.path(), &leveled, &folder, &ids, "roster", &body)?;
        assert_eq!(campaigns::load(dir.path())?[0], saved);
        Ok(())
    }
}
