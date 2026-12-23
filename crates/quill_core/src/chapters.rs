//! Private session metadata. Markers point to stable transcript IDs, including
//! manual inserts. Never use wall time or a display index as the identity.
use crate::{
    archive, bin_cleanup,
    intelligence::{self, Report},
    invalid, obsidian, StorageResult,
};
use ring::digest::{Context, SHA256};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::Mutex,
};
use uuid::Uuid;

pub mod knowledge;

const FILE: &str = "chapters.json";
static WRITER: Mutex<()> = Mutex::new(());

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
    pub report: Report,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub knowledge: Vec<knowledge::Fact>,
    pub model: Option<String>,
    pub provider: Option<String>,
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
        for items in [
            &mut self.report.summary,
            &mut self.report.npcs,
            &mut self.report.locations,
            &mut self.report.factions,
            &mut self.report.items,
            &mut self.report.lore,
            &mut self.report.quests,
        ] {
            items.retain(|f| keep(f.line_id));
        }
    }
    pub fn validate(&self) -> StorageResult<()> {
        knowledge::validate(&self.knowledge)?;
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
    fn project(&mut self, rows: &[Value]) {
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
    let mut rows = archive::load_scope(folder, Some(session))?;
    rows.retain(|r| archive::line_id(r, "id").is_some_and(|id| !binned.contains(&id)));
    Ok(rows)
}

fn fingerprint(rows: &[Value]) -> String {
    let mut digest = Context::new(&SHA256);
    for row in rows {
        // Keep hashes for untagged legacy transcripts stable.
        if let Some(tag) = row["tag"].as_str().filter(|tag| *tag != "unclassified") {
            digest.update(b"tag:");
            digest.update(tag.as_bytes());
        }
        for key in ["id", "text", "speaker", "actor"] {
            let value = row[key].as_str().unwrap_or("");
            digest.update(&(value.len() as u64).to_le_bytes());
            digest.update(value.as_bytes());
        }
    }
    digest
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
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
    model: Option<String>,
    provider: Option<String>,
    #[serde(rename = "localPort")]
    local_port: Option<std::num::NonZeroU16>,
    vault: Option<PathBuf>,
    campaign: Option<String>,
    number: Option<usize>,
    date: Option<String>,
    start: Option<f64>,
}

/// Dispatch a session chapter or note operation.
///
/// # Errors
/// Rejects invalid commands and stale markers. Reading the session, generating a report or
/// saving the notes can also fail.
pub fn request(input: Value) -> StorageResult<Value> {
    let cmd: Command = serde_json::from_value(input)?;
    let (folder, session) = (&cmd.folder, cmd.session);
    let rows = visible(folder, session)?;
    let hash = fingerprint(&rows);
    let model = cmd.model.filter(|m| !m.trim().is_empty());
    let generated = if cmd.action == "generate" {
        let report = intelligence::generate_local(
            &rows,
            model.as_deref(),
            cmd.provider.as_deref().unwrap_or("ollama"),
            cmd.local_port.map(std::num::NonZeroU16::get),
        )?;
        if fingerprint(&visible(folder, session)?) != hash {
            return Err(invalid(
                "The transcript changed during generation. Try again.",
            ));
        }
        Some(report)
    } else {
        None
    };
    let guard = WRITER
        .lock()
        .map_err(|_| invalid("Cannot save session notes."))?;
    let package = archive::package(folder, session);
    let mut notes = Notes::read(&package)?;
    let first_summary = notes.fingerprint.is_empty();
    let mut persist = true;
    match cmd.action.as_str() {
        "load" | "export" | "live" => persist = false,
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
        "generate" => {
            notes.report = generated.ok_or_else(|| invalid("Missing generated report."))?;
            notes.provider = model.as_ref().and(cmd.provider);
            notes.model = model;
            notes.fingerprint = hash.clone();
            knowledge::extract(&mut notes, session, &rows);
        }
        _ => return Err(invalid("Unknown chapter action.")),
    }
    if persist {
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
    if first_summary && cmd.action == "generate" {
        crate::assistant::foundry::queue(folder, &rows)?;
    }
    let stale = notes.fingerprint != hash;
    if stale {
        // Don't display or export outdated dialogue after edits or binning.
        notes.report = Report::default();
        notes.model = None;
        notes.provider = None;
    }
    notes.project(&rows);
    let mut exported = None;
    let mut publication_warning = None;
    if matches!(cmd.action.as_str(), "export" | "live")
        || (cmd.action == "generate" && cmd.vault.is_some())
    {
        let vault = cmd
            .vault
            .ok_or_else(|| invalid("Choose an Obsidian vault in Campaign Settings."))?;
        let campaign = cmd
            .campaign
            .as_deref()
            .ok_or_else(|| invalid("Select a campaign."))?;
        if stale {
            notes.report = intelligence::generate(&rows, None)?;
        }
        match obsidian::publish(
            &vault,
            &obsidian::SessionNote {
                campaign,
                folder,
                session,
                rows: &rows,
                notes: &notes,
            },
            cmd.number
                .ok_or_else(|| invalid("Missing session number."))?,
            cmd.date
                .as_deref()
                .ok_or_else(|| invalid("Missing local session date."))?,
            cmd.start,
            cmd.action == "live",
        ) {
            Ok(path) => exported = Some(path),
            // The private summary has already been saved and should remain usable.
            Err(error) if cmd.action == "generate" => {
                publication_warning =
                    Some(format!("Session notes saved locally. Obsidian · {error}"));
            }
            Err(error) => return Err(error),
        }
    }
    Ok(
        json!({"markers":notes.markers,"model":notes.model,"provider":notes.provider,"report":notes.report,"stale":stale,"exported":exported,"publicationWarning":publication_warning}),
    )
}

/// A merged session owns its own markers. Map from the immediate source row,
/// as originLineID may refer to a much earlier session in the merge tree.
///
/// # Errors
/// Fails if source markers or staged entries cannot be read, or the merged notes cannot be
/// generated or saved.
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
    let rows = visible(staged, session)?;
    notes.fingerprint = fingerprint(&rows);
    notes.report = intelligence::generate(&rows, None)?;
    knowledge::extract(&mut notes, session, &rows);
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
    fn vault_links_and_safe_refresh_after_edits() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let folder = root.path().join("Game/.callnotes");
        let vault = root.path().join("Vault");
        archive::directory(&vault.join("People"))?;
        fs::write(
            vault.join("People/Kiera Vale.md"),
            "---\naliases: [Captain Kiera]\n---\nPrivate player notes",
        )?;
        let session = Uuid::new_v4();
        let package = archive::prepare_package(&folder, session)?;
        let cmd = |action: &str| json!({"action":action,"folder":folder,"session":session,"vault":vault,"campaign":"Game","number":1,"start":3.0,"date":"2026-12-03"});
        let file = PathBuf::from(
            request(cmd("live"))?["exported"]
                .as_str()
                .expect("JSON string"),
        );
        let page = vault.join("Player Notes/Sessions/Session 001 - 2026-12-03.md");
        let original = fs::read_to_string(&page)?;
        assert!(original.starts_with("---\npower_word_quill_session:"));
        assert!(original
            .contains("![[Power Word Quill/Sessions/Session 001 - 2026-12-03#Session summary]]"));
        assert!(fs::read_to_string(&file)?
            .contains("[[Player Notes/Sessions/Session 001 - 2026-12-03|Open player notes]]"));
        assert!(original.contains("\n---\n\n## Player notes"));
        assert!(fs::read_to_string(&file)?.contains("Waiting for transcript"));
        assert!(!package.join(FILE).exists());
        let edited =
            original.replace("campaign:", "custom: yes\ncampaign:") + "Private **player** text\n";
        fs::write(&page, &edited)?;
        let first = Uuid::new_v4();
        let second = Uuid::new_v4();
        for (id, text, offset) in [
            (first, "We met Captain Kiera.", 1),
            (second, "We must rescue the queen.", 73),
        ] {
            archive::append_line(
                &folder,
                session,
                &json!({"id":id,"session":session,"sessionStart":3.0,"speaker":"Sam","actor":"Marigold","time":offset+3,"recordingOffset":offset,"text":text}),
            )?;
        }
        request(cmd("live"))?;
        assert!(fs::read_to_string(&file)?.contains("Captain Kiera"));
        assert_eq!(fs::read_to_string(&page)?, edited);
        let mut input = cmd("save");
        input["lineID"] = json!(second);
        input["title"] = json!("Rescue");
        input["kind"] = json!("chapter");
        let saved = request(input.clone())?;
        input["id"] = saved["markers"][0]["id"].clone();
        input["title"] = json!("The rescue");
        request(input)?;
        let generated = request(cmd("generate"))?;
        assert_eq!(generated["report"]["quests"][0]["lineID"], json!(second));
        assert_eq!(generated["stale"], false);
        assert_eq!(generated["exported"], json!(file));
        assert_eq!(
            file,
            vault.join("Power Word Quill/Sessions/Session 001 - 2026-12-03.md")
        );
        let note = fs::read_to_string(&file)?;
        for text in [
            "[[Marigold]]",
            "[[People/Kiera Vale|Kiera Vale]]",
            "### The rescue",
            "## NPCs",
            "## Quests",
            &format!("[[#^line-{second}|00:01:13]]"),
        ] {
            assert!(note.contains(text), "{text}");
        }
        archive::write_json(&package.join("binned-entries.json"), &json!([second]))?;
        let changed = request(cmd("load"))?;
        assert_eq!(changed["markers"], json!([]));
        assert_eq!(changed["stale"], true);
        let mut moved = cmd("export");
        moved["number"] = json!(999);
        assert_eq!(request(moved)?["exported"], json!(file));
        assert_eq!(fs::read_to_string(&page)?, edited);
        let mut collision = cmd("live");
        let other = Uuid::new_v4();
        archive::prepare_package(&folder, other)?;
        collision["session"] = json!(other);
        assert!(request(collision).is_err());
        assert_eq!(fs::read_to_string(&page)?, edited);
        fs::write(&page, edited.replace("power-word-quill:begin", "missing"))?;
        request(cmd("live"))?;
        assert!(fs::read_to_string(&page)?.contains("missing"));
        fs::write(&page, &edited)?;
        let updated = fs::read_to_string(&file)?;
        assert!(!updated.contains("rescue"));
        fs::write(&file, format!("{updated}Player notes"))?;
        assert!(request(cmd("export")).is_err());
        let saved = request(cmd("generate"))?;
        assert!(saved["publicationWarning"].is_string());
        assert_eq!(saved["stale"], false);
        assert!(fs::read_to_string(&file)?.ends_with("Player notes"));
        let mut unsafe_cmd = cmd("export");
        unsafe_cmd["campaign"] = json!("../other");
        assert!(request(unsafe_cmd).is_err());
        archive::empty_bin(&folder)?;
        assert!(Notes::read(&package)?.markers.is_empty());
        Ok(())
    }
}
