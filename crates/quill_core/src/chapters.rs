//! Private session metadata. Markers point to stable transcript IDs, including
//! manual inserts. Never use wall time or a display index as the identity.
use crate::{archive, bin_cleanup, invalid, obsidian, StorageResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
};
use uuid::Uuid;

mod legacy;

const FILE: &str = "chapters.json";
pub(crate) static WRITER: Mutex<()> = Mutex::new(());

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Marker {
    pub id: Uuid,
    #[serde(rename = "lineID")]
    pub line: Uuid,
    pub kind: String,
    pub title: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Notes {
    pub markers: Vec<Marker>,
    #[serde(skip_serializing_if = "Option::is_none")]
    report: Option<legacy::Report>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    knowledge: Vec<legacy::Fact>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    provider: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    fingerprint: String,
}

impl Notes {
    pub fn read(package: &Path) -> StorageResult<Self> {
        Ok(
            serde_json::from_value::<Option<Self>>(archive::read_json(&package.join(FILE))?)?
                .unwrap_or_default(),
        )
    }
    pub fn write(&self, package: &Path) -> StorageResult<()> {
        // Unlike the general archive writer, never recreate a moved or
        // permanently deleted session after an asynchronous generation.
        let mut temp = tempfile::NamedTempFile::new_in(package)?;
        serde_json::to_writer(temp.as_file_mut(), self)?;
        temp.as_file().sync_all()?;
        temp.persist(package.join(FILE))?;
        Ok(())
    }
    pub fn retain(&mut self, keep: impl Fn(Uuid) -> bool) {
        self.markers.retain(|m| keep(m.line));
        self.knowledge.retain(|f| keep(f.line));
        let Some(report) = self.report.as_mut() else {
            return;
        };
        for items in [
            &mut report.summary,
            &mut report.npcs,
            &mut report.locations,
            &mut report.factions,
            &mut report.items,
            &mut report.lore,
            &mut report.quests,
        ] {
            items.retain(|f| keep(f.line_id));
        }
    }
    pub fn validate(&self) -> StorageResult<()> {
        legacy::validate(&self.knowledge)?;
        let mut seen = HashSet::new();
        if self
            .markers
            .iter()
            .any(|m| !valid(&m.title, &m.kind) || !seen.insert(m.id))
        {
            return Err(invalid("Invalid scene or chapter in this session."));
        }
        Ok(())
    }
    // Project onto merged entries without changing stored anchors. Undoing a
    // merge or restoring an entry restores its original markers, too.
    pub(crate) fn project(&mut self, rows: &[Value]) {
        let mut positions = HashMap::new();
        for (i, row) in rows.iter().enumerate() {
            if let Some(id) = archive::line_id(row, "id") {
                positions.insert(id, (i, id));
                if let Some(ids) = row["absorbedIDs"].as_array() {
                    for original in ids
                        .iter()
                        .flat_map(Value::as_str)
                        .filter_map(|s| s.parse::<Uuid>().ok())
                    {
                        positions.insert(original, (i, id));
                    }
                }
            }
        }
        self.retain(|id| positions.contains_key(&id));
        for m in &mut self.markers {
            m.line = positions[&m.line].1;
        }
        self.markers
            .sort_by_key(|m| (positions[&m.line].0, m.kind == "scene"));
    }
}

fn valid(title: &str, kind: &str) -> bool {
    matches!(kind, "chapter" | "scene")
        && !title.trim().is_empty()
        && title.chars().count() <= 160
        && !title.chars().any(char::is_control)
}

pub(crate) fn visible(folder: &Path, session: Uuid) -> StorageResult<Vec<Value>> {
    let package = archive::package(folder, session);
    if !package.is_dir()
        && !folder
            .join(format!("{}.jsonl", session.to_string().to_uppercase()))
            .is_file()
    {
        return Err(invalid("This session is no longer available."));
    }
    let binned = bin_cleanup::ids(&package.join("binned-entries.json"))?;
    let mut rows = crate::storage::load(folder, Some(session))?;
    rows.retain(|r| archive::line_id(r, "id").is_some_and(|id| !binned.contains(&id)));
    Ok(rows)
}

#[derive(Deserialize)]
struct Command {
    folder: PathBuf,
    session: Uuid,
    action: String,
    id: Option<Uuid>,
    #[serde(rename = "lineID")]
    line: Option<Uuid>,
    title: Option<String>,
    kind: Option<String>,
}

/// Dispatch session marker operations, capture bootstrap or local Foundry review.
///
/// # Errors
/// Rejects invalid commands and stale markers. Reading the session, creating
/// paired notes or saving chapters can also fail.
pub fn request(input: Value) -> StorageResult<Value> {
    if input["action"] == "live" {
        let path = obsidian::bootstrap(input)?;
        return Ok(json!({"markers": [], "exported":path}));
    }
    let cmd: Command = serde_json::from_value(input)?;
    let (folder, session) = (&cmd.folder, cmd.session);
    let rows = visible(folder, session)?;
    if cmd.action == "finish" {
        crate::assistant::foundry::queue(folder, &rows)?;
    }
    let guard = WRITER
        .lock()
        .map_err(|_| invalid("Cannot save session notes."))?;
    let package = archive::package(folder, session);
    let mut notes = Notes::read(&package)?;
    let mut persist = true;
    match cmd.action.as_str() {
        "load" | "finish" => persist = false,
        "save" => {
            let title = cmd.title.unwrap_or_default().trim().to_owned();
            let kind = cmd.kind.unwrap_or_default();
            let line = cmd
                .line
                .filter(|id| rows.iter().any(|r| archive::line_id(r, "id") == Some(*id)))
                .ok_or_else(|| invalid("Select a visible transcript entry."))?;
            if !valid(&title, &kind) {
                return Err(invalid(
                    "Choose a chapter or scene and a title of up to 160 characters.",
                ));
            }
            if let Some(id) = cmd.id {
                let marker = notes
                    .markers
                    .iter_mut()
                    .find(|m| m.id == id)
                    .ok_or_else(|| invalid("This marker has already been removed."))?;
                marker.title = title;
                marker.kind = kind;
                if marker.line != line
                    && !rows.iter().any(|r| {
                        archive::line_id(r, "id") == Some(line)
                            && r["absorbedIDs"]
                                .as_array()
                                .is_some_and(|ids| ids.contains(&json!(marker.line)))
                    })
                {
                    marker.line = line;
                }
            } else {
                notes.markers.push(Marker {
                    id: Uuid::new_v4(),
                    line,
                    kind,
                    title,
                });
            }
        }
        "remove" => {
            let old = notes.markers.len();
            notes.markers.retain(|m| Some(m.id) != cmd.id);
            if notes.markers.len() == old {
                return Err(invalid("This marker has already been removed."));
            }
        }
        _ => return Err(invalid("Unknown chapter action.")),
    }
    if persist {
        let _edit = archive::session_edit(folder, session)?;
        if !package.exists()
            && folder
                .join(format!("{}.jsonl", session.to_string().to_uppercase()))
                .is_file()
        {
            archive::prepare_package(folder, session)?;
        }
        notes.write(&package)?;
    }
    drop(guard);
    notes.project(&rows);
    Ok(json!({"markers":notes.markers}))
}

/// A merged session owns its own markers. Map from the immediate source row,
/// as originLineID may refer to a much earlier session in the merge tree.
///
/// # Errors
/// Fails if source markers or staged entries cannot be read, or the merged markers cannot be saved.
pub fn inherit(
    folder: &Path,
    sources: &[Uuid],
    staged: &Path,
    session: Uuid,
    remapped: &std::collections::BTreeMap<Uuid, Uuid>,
) -> StorageResult<()> {
    let mut notes = Notes::default();
    for &source in sources {
        let mut original = Notes::read(&archive::package(folder, source))?;
        if original.markers.is_empty() {
            continue;
        }
        original.project(&visible(folder, source)?);
        for marker in original.markers {
            if let Some(&line) = remapped.get(&marker.line) {
                notes.markers.push(Marker {
                    id: Uuid::new_v4(),
                    line,
                    ..marker
                });
            }
        }
    }
    notes.write(&archive::package(staged, session))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn existing_vault_keeps_its_embeds_and_references() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("Game/.callnotes");
        let vault = root.path().join("Vault");
        let previous = vault.join(crate::obsidian::LEGACY.folder);
        let refs = previous.join("References");
        archive::directory(&folder)?;
        archive::directory(&refs)?;
        fs::write(refs.join("Travel.md"), "# Travel\nA long journey.")?;
        crate::obsidian::initialize(&vault)?;
        let _ =
            crate::vault_refs::Inventory::scan(Some(&vault))?.sync(&folder, |_| unreachable!())?;
        assert_eq!(
            crate::references::Library::load(&folder)?.documents.len(),
            1
        );
        let session = Uuid::new_v4();
        archive::prepare_package(&folder, session)?;
        let publish = |number: usize| {
            request(json!({"action":"live","folder":folder,
            "session":session,"vault":vault,"campaign":"Game","number":number,
            "start":3.0,"date":"2026-12-03"}))
        };
        let file = previous.join("Sessions/Session 001 - 2026-12-03.md");
        assert_eq!(publish(1)?["exported"], json!(file));
        assert!(fs::read_to_string(&file)?.starts_with("---\ncall_notes_session:"));
        let player = vault.join("Player Notes/Sessions/Session 001 - 2026-12-03.md");
        let edited = fs::read_to_string(&player)? + "\nKeep my notes.";
        assert!(edited.contains("![[Call Notes/Sessions/Session 001"));
        fs::write(&player, &edited)?;
        assert_eq!(publish(2)?["exported"], json!(file));
        assert_eq!(fs::read_to_string(&player)?, edited);
        assert!(!vault.join(crate::obsidian::CURRENT.folder).exists());
        Ok(())
    }

    #[test]
    fn old_reports_survive_edits_but_do_not_reappear_or_regenerate() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("Game/.callnotes");
        let session = Uuid::new_v4();
        let package = archive::prepare_package(&folder, session)?;
        let line = Uuid::new_v4();
        archive::append_line(
            &folder,
            session,
            &json!({"id":line,"session":session,"sessionStart":0.,"time":1.,"speaker":"A","text":"We must find the ship."}),
        )?;
        let report = json!({"summary":[{"lineID":line,"text":"Legacy summary."}]});
        archive::write_json(&package.join(FILE), &json!({"report":report}))?;
        let command = |action: &str| json!({"action":action,"folder":folder,"session":session,"lineID":line,"kind":"chapter","title":"The ship"});
        assert!(request(command("generate")).is_err());
        assert!(request(command("export")).is_err());
        assert!(request(command("finish"))?.get("report").is_none());
        let snapshot = request(command("save"))?;
        assert_eq!(snapshot["markers"][0]["lineID"], json!(line));
        assert_eq!(
            archive::read_json(&package.join(FILE))?["report"]["summary"],
            report["summary"]
        );
        archive::write_json(&package.join("binned-entries.json"), &json!([line]))?;
        assert_eq!(request(command("load"))?["markers"], json!([]));
        archive::empty_bin(&folder)?;
        let notes = Notes::read(&package)?;
        assert!(notes.markers.is_empty());
        assert!(notes.report.is_none_or(|r| r.summary.is_empty()));
        Ok(())
    }
}
