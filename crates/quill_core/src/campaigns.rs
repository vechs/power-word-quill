use crate::{archive, exists, invalid, StorageResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

const CATALOG: &str = ".call-notes-campaigns.json";
const ARCHIVE: &str = ".callnotes";
const LEGACY_NAME: &str = "Imported sessions";

// Older migrations and desktop recovery used an em dash to disable automatic selection.
fn server_label(value: &str) -> &str {
    match value.trim() {
        "—" => "",
        name => name,
    }
}

fn read_server_name<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = Option::<String>::deserialize(deserializer)?;
    Ok(server_label(value.as_deref().unwrap_or_default()).to_owned())
}

/// Persistent campaign identity and Discord attribution settings.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Campaign {
    /// Stable identifier preserved across renames.
    pub id: Uuid,
    /// Display name used for the campaign folder.
    pub name: String,
    /// Discord server used for automatic campaign selection. Empty disables matching.
    #[serde(default, deserialize_with = "read_server_name")]
    pub server_name: String,
    /// Canonical Discord speaker names.
    #[serde(default)]
    pub channel_members: Vec<String>,
    /// The campaign's single designated game master, if selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gm: Option<String>,
    /// Initial actor assignments keyed by speaker.
    #[serde(default)]
    pub default_actors: BTreeMap<String, String>,
    /// Optional player character levels keyed by the canonical speaker, never an account.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub character_levels: BTreeMap<String, u8>,
}

impl Campaign {
    /// Resolve the winning speaker's live role. Ordinary microphone labels
    /// don't receive roster defaults, but a GM explicitly named "You" can
    /// still select a role for local speech.
    pub fn speech_actor<'a>(
        &'a self,
        speaker: &str,
        gm_actor: Option<&'a str>,
        use_defaults: bool,
    ) -> Option<&'a str> {
        if gm_actor.is_some()
            && self
                .gm
                .as_ref()
                .is_some_and(|gm| folded(gm) == folded(speaker))
        {
            return gm_actor;
        }
        if use_defaults {
            self.default_actor(speaker)
        } else {
            None
        }
    }

    /// Look up the initial actor assignment for a speaker.
    pub fn default_actor(&self, speaker: &str) -> Option<&str> {
        let name = folded(speaker);
        self.default_actors
            .iter()
            .find(|(speaker, _)| folded(speaker) == name)
            .map(|(_, actor)| actor.as_str())
    }
}

#[derive(Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
struct Catalog {
    campaigns: Vec<Campaign>,
    legacy_migrated: bool,
}

impl Catalog {
    fn read(root: &Path) -> StorageResult<Self> {
        let value = archive::read_json(&root.join(CATALOG))?;
        let result: Self = if value.is_null() {
            Self::default()
        } else {
            serde_json::from_value(value)?
        };
        for campaign in &result.campaigns {
            validate_name(&campaign.name)?;
            validate_levels(&campaign.channel_members, &campaign.character_levels)?;
        }
        Ok(result)
    }

    fn write(&self, root: &Path) -> StorageResult<()> {
        archive::write_json(&root.join(CATALOG), &serde_json::to_value(self)?)
    }
}

/// Resolve the default Transcripts directory under the platform Documents folder.
///
/// # Errors
/// Fails if neither the Documents directory nor a home directory can be resolved.
pub fn default_root() -> StorageResult<PathBuf> {
    let documents = dirs::document_dir()
        .or_else(|| dirs::home_dir().map(|home| home.join("Documents")))
        .ok_or_else(|| invalid("The current account does not have a Documents folder."))?;
    Ok(documents.join("Transcripts"))
}

/// Read the campaign registry for a transcript root.
///
/// # Errors
/// Returns an error if the campaign registry cannot be read or decoded.
pub fn load(root: &Path) -> StorageResult<Vec<Campaign>> {
    let mut campaigns = Catalog::read(root)?.campaigns;
    campaigns.sort_by_cached_key(|campaign| folded(&campaign.name));
    Ok(campaigns)
}

fn folded(value: &str) -> String {
    value.trim().to_lowercase()
}

/// Rename a catalogue actor across casts, groups and matching speaker defaults.
/// Existing transcript assignments retain the name recorded at the time.
///
/// # Errors
/// Rejects missing campaigns or actors, invalid or duplicate names, and storage failures.
pub fn rename_actor(
    root: &Path,
    id: Uuid,
    session: Option<Uuid>,
    original: &str,
    replacement: &str,
) -> StorageResult<(Campaign, crate::actors::State)> {
    let mut catalog = Catalog::read(root)?;
    let campaign = catalog
        .campaigns
        .iter_mut()
        .find(|c| c.id == id)
        .ok_or_else(|| invalid("This campaign could not be found."))?;
    let folder = root.join(&campaign.name).join(ARCHIVE);
    let replacement = replacement.trim();
    let old_key = folded(original);
    let mut changed = false;
    for actor in campaign.default_actors.values_mut() {
        if folded(actor) == old_key && original != replacement {
            replacement.clone_into(actor);
            changed = true;
        }
    }
    let campaign = campaign.clone();
    let state = crate::actors::rename(&folder, session, original, replacement, || {
        if changed {
            catalog.write(root)?;
        }
        Ok(())
    })?;
    Ok((campaign, state))
}

pub(crate) fn validate_name(name: &str) -> StorageResult<()> {
    if name.trim() != name
        || name.is_empty()
        || name.ends_with('.')
        || name.starts_with('.')
        || name.encode_utf16().count() > 160
        || name
            .chars()
            .any(|character| character.is_control() || "<>:\"/\\|?*".contains(character))
    {
        return Err(invalid(
            "Use a campaign name that can be a folder name on macOS, Windows and Linux.",
        ));
    }
    let device = name
        .split('.')
        .next()
        .unwrap_or("")
        .trim_end()
        .to_ascii_uppercase();
    let device_prefix = |prefix| {
        device.strip_prefix(prefix).is_some_and(|suffix| {
            matches!(
                suffix,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    };
    if matches!(
        device.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) || device_prefix("COM")
        || device_prefix("LPT")
    {
        return Err(invalid("That campaign name is reserved by Windows."));
    }
    Ok(())
}

/// Register a new campaign with an empty roster.
///
/// # Errors
/// Rejects invalid names and existing campaign or folder names. Writing the registry
/// may also fail.
pub fn create(root: &Path, name: &str, server_name: &str) -> StorageResult<Campaign> {
    archive::directory(root)?;
    let name = name.trim();
    validate_name(name)?;

    let mut catalog = Catalog::read(root)?;
    if catalog
        .campaigns
        .iter()
        .any(|campaign| folded(&campaign.name) == folded(name))
        || exists(&root.join(name))?
    {
        return Err(invalid(
            "A campaign or folder with that name already exists.",
        ));
    }
    let campaign = Campaign {
        id: Uuid::new_v4(),
        name: name.to_owned(),
        server_name: server_label(server_name).to_owned(),
        channel_members: Vec::new(),
        gm: None,
        default_actors: Default::default(),
        character_levels: Default::default(),
    };
    catalog.campaigns.push(campaign.clone());
    // The archive initializes the folder before use. Writing the registry first
    // avoids an unregistered campaign if the app closes between operations.
    catalog.write(root)?;
    Ok(campaign)
}

/// Edit campaign details and roster while retaining applicable actor assignments.
///
/// # Errors
/// Returns the validation, rename and storage errors described by [`update_roster`].
pub fn update(
    root: &Path,
    id: Uuid,
    name: &str,
    server_name: &str,
    members: Vec<String>,
) -> StorageResult<Campaign> {
    update_roster(root, id, name, server_name, members, None)
}

/// Edit a campaign and optionally replace default actor assignments.
///
/// # Errors
/// Rejects a missing campaign, invalid details or a name conflict. Reports failures to
/// rename the directory, save the registry or roll back a rename.
pub fn update_roster(
    root: &Path,
    id: Uuid,
    name: &str,
    server_name: &str,
    members: Vec<String>,
    default_actors: Option<&std::collections::BTreeMap<String, String>>,
) -> StorageResult<Campaign> {
    save_roster(
        root,
        id,
        name,
        server_name,
        members,
        RosterAssignments {
            default_actors,
            ..Default::default()
        },
    )
}

/// Save all roster assignments, replacing any previous game master.
///
/// # Errors
/// Reports the same validation and storage failures as [`update_roster`].
pub fn update_speakers(
    root: &Path,
    id: Uuid,
    name: &str,
    server_name: &str,
    members: Vec<String>,
    default_actors: &std::collections::BTreeMap<String, String>,
    gm: Option<&str>,
) -> StorageResult<Campaign> {
    save_roster(
        root,
        id,
        name,
        server_name,
        members,
        RosterAssignments {
            default_actors: Some(default_actors),
            gm: Some(gm),
            character_levels: None,
        },
    )
}

fn canonical_member(members: &[String], requested: Option<&str>) -> Option<String> {
    let key = folded(requested?);
    members.iter().find(|name| folded(name) == key).cloned()
}

fn validate_levels(members: &[String], levels: &BTreeMap<String, u8>) -> StorageResult<()> {
    if levels.is_empty() {
        return Ok(());
    }
    let names = members.iter().collect::<BTreeSet<_>>();
    if levels
        .iter()
        .all(|(speaker, level)| names.contains(speaker) && (1..=20).contains(level))
    {
        Ok(())
    } else {
        Err(invalid(
            "Enter a level from 1 to 20 for an existing speaker.",
        ))
    }
}

/// Changes to save atomically alongside the edited speaker list. Omitted fields are retained.
#[derive(Clone, Copy, Default)]
pub struct RosterAssignments<'a> {
    /// Replace default actors when supplied.
    pub default_actors: Option<&'a BTreeMap<String, String>>,
    /// Replace character levels when supplied. An empty map clears all levels.
    pub character_levels: Option<&'a BTreeMap<String, u8>>,
    /// Use Some(None) to explicitly remove the game master.
    pub gm: Option<Option<&'a str>>,
}

impl std::fmt::Debug for RosterAssignments<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RosterAssignments").finish_non_exhaustive()
    }
}

/// Save the roster, validating character levels against the final speaker names.
///
/// # Errors
/// Returns validation and storage failures as in [`update_roster`].
pub fn save_roster(
    root: &Path,
    id: Uuid,
    name: &str,
    server_name: &str,
    members: Vec<String>,
    assignments: RosterAssignments<'_>,
) -> StorageResult<Campaign> {
    let RosterAssignments {
        default_actors,
        character_levels,
        gm,
    } = assignments;
    let name = name.trim();
    validate_name(name)?;
    let mut catalog = Catalog::read(root)?;
    let index = catalog
        .campaigns
        .iter()
        .position(|campaign| campaign.id == id)
        .ok_or_else(|| invalid("This campaign could not be found."))?;
    if catalog
        .campaigns
        .iter()
        .any(|campaign| campaign.id != id && folded(&campaign.name) == folded(name))
    {
        return Err(invalid("A campaign with that name already exists."));
    }
    let mut seen = std::collections::HashSet::new();
    let channel_members: Vec<_> = members
        .into_iter()
        .map(|name| name.trim().to_owned())
        .filter(|name| !name.is_empty() && seen.insert(folded(name)))
        .collect();
    let character_levels = if let Some(levels) = character_levels {
        validate_levels(&channel_members, levels)?;
        levels.clone()
    } else {
        let prior = catalog.campaigns[index]
            .character_levels
            .iter()
            .map(|(name, level)| (folded(name), *level))
            .collect::<BTreeMap<_, _>>();
        channel_members
            .iter()
            .filter_map(|name| prior.get(&folded(name)).map(|val| (name.clone(), *val)))
            .collect()
    };
    let requested = default_actors.unwrap_or(&catalog.campaigns[index].default_actors);
    let default_actors = channel_members
        .iter()
        .filter_map(|member| {
            let name = folded(member);
            let actor = requested
                .iter()
                .find(|(speaker, _)| folded(speaker) == name)?
                .1
                .trim();
            (!actor.is_empty()).then(|| (member.clone(), actor.to_owned()))
        })
        .collect();
    let original = root.join(&catalog.campaigns[index].name);
    let destination = root.join(name);
    if original != destination
        && exists(&destination)?
        && (!exists(&original)? || fs::canonicalize(&original)? != fs::canonicalize(&destination)?)
    {
        return Err(invalid("A folder with that campaign name already exists."));
    }
    let renamed = original != destination && exists(&original)?;
    if renamed {
        rename_campaign_directory(root, &original, &destination)?;
    }
    let campaign = Campaign {
        id,
        name: name.to_owned(),
        server_name: server_label(server_name).to_owned(),
        gm: canonical_member(
            &channel_members,
            gm.unwrap_or(catalog.campaigns[index].gm.as_deref()),
        ),
        channel_members,
        default_actors,
        character_levels,
    };
    catalog.campaigns[index] = campaign.clone();
    if let Err(error) = catalog.write(root) {
        if renamed {
            if let Err(rollback) = rename_campaign_directory(root, &destination, &original) {
                return Err(io::Error::other(format!("Could not save the campaign: {error}. Could not restore the folder name: {rollback}")).into());
            }
        }
        return Err(error);
    }
    Ok(campaign)
}

fn rename_campaign_directory(root: &Path, source: &Path, destination: &Path) -> StorageResult<()> {
    let staging = root.join(format!(".renaming-{}", Uuid::new_v4()));
    fs::rename(source, &staging)?;
    if let Err(error) = fs::rename(&staging, destination) {
        fs::rename(&staging, source)?;
        return Err(error.into());
    }
    Ok(())
}

fn entries(path: &Path) -> StorageResult<Vec<PathBuf>> {
    let entries = match fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(error) => return Err(error.into()),
    };
    Ok(entries
        .map(|entry| entry.map(|item| item.path()))
        .collect::<io::Result<_>>()?)
}

fn same_file_contents(first: &Path, second: &Path) -> StorageResult<bool> {
    if fs::metadata(first)?.len() != fs::metadata(second)?.len() {
        return Ok(false);
    }
    let (mut first, mut second) = (
        BufReader::new(File::open(first)?),
        BufReader::new(File::open(second)?),
    );
    let (mut left, mut right) = ([0u8; 65_536], [0u8; 65_536]);
    loop {
        let count = first.read(&mut left)?;
        if count == 0 {
            return Ok(true);
        }
        second.read_exact(&mut right[..count])?;
        if left[..count] != right[..count] {
            return Ok(false);
        }
    }
}

fn copy_tree(source: &Path, target: &Path) -> StorageResult<()> {
    let kind = fs::symlink_metadata(source)?.file_type();
    if kind.is_dir() {
        if exists(target)? && !fs::symlink_metadata(target)?.file_type().is_dir() {
            return Err(invalid(format!(
                "A different item already exists at {}.",
                target.display()
            )));
        }
        archive::directory(target)?;
        for child in entries(source)? {
            copy_tree(
                &child,
                &target.join(child.file_name().expect("directory entry has a name")),
            )?;
        }
    } else if kind.is_file() {
        if exists(target)? {
            if fs::symlink_metadata(target)?.is_file() && same_file_contents(source, target)? {
                return Ok(());
            }
            return Err(invalid(format!(
                "A different file already exists at {}.",
                target.display()
            )));
        }
        let folder = target
            .parent()
            .ok_or_else(|| invalid("A storage file has no enclosing folder."))?;
        archive::directory(folder)?;
        let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
        io::copy(&mut File::open(source)?, temporary.as_file_mut())?;
        temporary.as_file_mut().sync_all()?;
        temporary.persist_noclobber(target)?;
    } else {
        return Err(invalid(format!(
            "Transcript migration cannot copy {}.",
            source.display()
        )));
    }
    Ok(())
}

fn is_session(path: &Path, ext: &str) -> bool {
    path.extension().is_some_and(|extension| extension == ext)
        && path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .is_some_and(|stem| Uuid::parse_str(stem).is_ok())
}

/// Import uncategorized archives and feeds without changing the originals.
///
/// # Errors
/// Returns an error if legacy data cannot be inspected, copied or registered safely.
pub fn migrate_legacy(root: &Path, old_archive: &Path, old_feeds: &Path) -> StorageResult<()> {
    let mut catalog = Catalog::read(root)?;
    if catalog.legacy_migrated {
        return Ok(());
    }
    let archives: Vec<_> = entries(old_archive)?
        .into_iter()
        .filter(|path| {
            is_session(path, "jsonl")
                || is_session(path, "session")
                || path
                    .file_name()
                    .is_some_and(|name| name == "Bin" || name == "actors.json")
        })
        .collect();
    let feeds: Vec<_> = entries(old_feeds)?
        .into_iter()
        .filter(|path| is_session(path, "jsonl"))
        .collect();

    if !archives.is_empty() || !feeds.is_empty() {
        // A missing Discord server is common for new campaigns. It cannot
        // establish that an existing folder belongs to this migration.
        if catalog
            .campaigns
            .iter()
            .any(|campaign| folded(&campaign.name) == folded(LEGACY_NAME))
        {
            return Err(invalid(
                "Rename the existing Imported sessions campaign before migrating.",
            ));
        }
        let campaign = Campaign {
            id: Uuid::new_v4(),
            name: LEGACY_NAME.into(),
            server_name: String::new(),
            channel_members: Vec::new(),
            gm: None,
            default_actors: Default::default(),
            character_levels: Default::default(),
        };
        let destination = root.join(&campaign.name);
        catalog.campaigns.push(campaign);
        let archive = destination.join(ARCHIVE);
        for source in archives {
            let basename = source.file_name().expect("legacy archive entry has a name");
            copy_tree(&source, &archive.join(basename))?;
        }
        for source in feeds {
            let basename = source.file_name().expect("feed entry has a name");
            let target = destination.join(basename);
            copy_tree(&source, &target)?;
            recover_feed(&archive, &target)?;
        }
    }
    catalog.legacy_migrated = true;
    catalog.write(root)
}

fn recover_feed(archive_folder: &Path, file: &Path) -> StorageResult<()> {
    let Some(id) = file
        .file_stem()
        .and_then(|item| item.to_str())
        .and_then(|id| Uuid::parse_str(id).ok())
    else {
        return Ok(());
    };
    let basename = id.to_string().to_uppercase();
    for folder in [archive_folder.to_owned(), archive_folder.join("Bin")] {
        let package = archive::package(&folder, id);
        if exists(&folder.join(format!("{basename}.jsonl")))?
            || exists(&package.join("feed-journal.jsonl"))?
            || exists(&package.join("transcript.jsonl"))?
            || exists(&package.join("recording.wav"))?
        {
            return Ok(());
        }
    }
    let lines = archive::read_complete_lines(file)?;
    if lines.is_empty() {
        return Ok(());
    }
    let metadata = fs::metadata(file)?;
    let time = metadata
        .created()
        .or_else(|_| metadata.modified())
        .unwrap_or_else(|_| SystemTime::now());
    let start = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        - 978_307_200.0;
    let contents = recover_records(id, start, lines)?;
    let package = archive::prepare_package(archive_folder, id)?;
    let mut temporary = tempfile::NamedTempFile::new_in(&package)?;
    temporary.write_all(&contents)?;
    temporary.persist_noclobber(package.join("feed-journal.jsonl"))?;
    Ok(())
}

pub(crate) fn recover_records(id: Uuid, start: f64, lines: Vec<String>) -> StorageResult<Vec<u8>> {
    let mut ids = std::collections::HashMap::new();
    let mut end_times = std::collections::HashMap::new();
    let mut manual_times = std::collections::HashMap::new();
    let mut contents = Vec::new();
    for line in lines {
        let record: Value = serde_json::from_str(&line)?;
        let manual = record["manual"].as_u64();
        if matches!(record["type"].as_str(), Some("speech" | "foundry"))
            || (record["type"] == "correction" && manual.is_some())
        {
            let sequence = record["seq"]
                .as_u64()
                .ok_or_else(|| invalid("Legacy transcript sequence is missing."))?;
            let line_id = Uuid::new_v4();
            ids.insert(sequence, line_id);
            let offset = if let Some(manual) = manual {
                let targets = if record["after_type"] == "manual" {
                    &manual_times
                } else {
                    &end_times
                };
                let time = record["after"]
                    .as_u64()
                    .and_then(|after| targets.get(&after))
                    .copied()
                    .ok_or_else(|| invalid("Manual transcript entry has no preceding record."))?;
                let time = record["timeline_ms"].as_i64().unwrap_or(time);
                manual_times.insert(manual, time);
                time
            } else {
                record["start_ms"].as_i64().unwrap_or(0)
            };
            let duration = if manual.is_some() {
                record["duration_ms"].as_i64().unwrap_or(0).max(0)
            } else {
                record["end_ms"]
                    .as_i64()
                    .unwrap_or(offset)
                    .saturating_sub(offset)
                    .max(0)
            };
            end_times.insert(sequence, offset.saturating_add(duration));
            let mut line = json!({
                "id": line_id, "session": id, "sessionStart": start,
                "time": start + offset as f64 / 1000.0, "speaker": record["speaker"],
                "source": if record["speaker"] == "You" { "Microphone" } else { "Discord" },
                "text": record["text"], "durationMs": duration, "actor": record["actor"],
                "speakerDurationsMs": record["speaker_durations_ms"],
                "audioSessionID": record["audio_session_id"],
                "recordingOffset": record["recording_offset_ms"].as_f64().map(|ms| ms / 1000.0)
            });
            if record.get("tag").is_some() && crate::classification::valid(&record) {
                line["tag"] = record["tag"].clone();
            }
            if let Some(words) = record.get("words") {
                line["words"] = words.clone();
            }
            if record["type"] == "foundry" {
                let event: crate::foundry::Event =
                    serde_json::from_value(record["foundry"].clone())?;
                if !event.valid() {
                    return Err(invalid("Invalid Foundry event."));
                }
                line["source"] = json!("Foundry");
                line["foundry"] = record["foundry"].clone();
                line["speaker"] = json!(event.user);
                line["actor"] = json!(event.token);
                line["text"] = json!(event.text);
            }
            serde_json::to_writer(
                &mut contents,
                &json!({ "lineID": line_id, "line": line, "record": record, "publishAt": start }),
            )?;
        } else if record["type"] == "correction" {
            let reference = record["ref"]
                .as_u64()
                .ok_or_else(|| invalid("Legacy correction reference is missing."))?;
            let id = ids
                .get(&reference)
                .ok_or_else(|| invalid("Legacy correction has no original speech record."))?;
            serde_json::to_writer(
                &mut contents,
                &json!({ "lineID": id, "record": record, "publishAt": start }),
            )?;
        } else {
            return Err(invalid("Legacy JSONL contains an unknown record type."));
        }
        contents.push(b'\n');
    }
    Ok(contents)
}

/// Publish a fully staged import without modifying an existing campaign.
pub(crate) fn install_import(
    root: &Path,
    staged: &Path,
    mut campaign: Campaign,
) -> StorageResult<Campaign> {
    campaign.id = Uuid::new_v4();
    install_recovery(root, staged, campaign)
}

/// Register a fully staged local snapshot with its stable campaign identity.
/// Never merge into an existing folder or silently reuse a registered ID.
///
/// # Errors
/// Fails for duplicate IDs, invalid names or errors moving the staged files
/// and committing the local catalogue.
pub fn install_recovery(
    root: &Path,
    staged: &Path,
    mut campaign: Campaign,
) -> StorageResult<Campaign> {
    validate_name(&campaign.name)?;
    validate_levels(&campaign.channel_members, &campaign.character_levels)?;
    campaign.server_name = server_label(&campaign.server_name).to_owned();
    let mut catalog = Catalog::read(root)?;
    campaign.gm = canonical_member(&campaign.channel_members, campaign.gm.as_deref());
    if campaign.id.is_nil() || catalog.campaigns.iter().any(|c| c.id == campaign.id) {
        return Err(invalid(
            "The campaign is already registered or has an invalid ID.",
        ));
    }
    let base = campaign.name.clone();
    let mut number = 1;
    loop {
        let destination = root.join(&campaign.name);
        if !catalog
            .campaigns
            .iter()
            .any(|c| folded(&c.name) == folded(&campaign.name))
            && !destination.is_symlink()
            && !exists(&destination)?
        {
            fs::rename(staged, &destination)?;
            catalog.campaigns.push(campaign.clone());
            if let Err(error) = catalog.write(root) {
                fs::rename(&destination, staged)?;
                return Err(error);
            }
            return Ok(campaign);
        }
        number += 1;
        let suffix = format!(" ({number})");
        let mut name = base.clone();
        while name.encode_utf16().count() + suffix.len() > 160 || name.len() + suffix.len() > 255 {
            name.pop();
        }
        campaign.name = name + &suffix;
    }
}

/// Move a transcript root after validating the destination.
///
/// # Errors
/// Fails on conflicting paths or if the transcript files cannot be transferred safely.
pub fn relocate(source: &Path, destination: &Path) -> StorageResult<()> {
    let source = source.canonicalize()?;
    archive::directory(destination)?;
    let destination = destination.canonicalize()?;
    if source == destination {
        return Ok(());
    }
    if source.starts_with(&destination) || destination.starts_with(&source) {
        return Err(invalid(
            "Choose a transcript folder separate from the current one.",
        ));
    }

    let source_catalog = Catalog::read(&source)?;
    let mut target_catalog = Catalog::read(&destination)?;
    for campaign in &source_catalog.campaigns {
        let target = destination.join(&campaign.name);
        if let Some(existing) = target_catalog
            .campaigns
            .iter()
            .find(|item| item.id == campaign.id || folded(&item.name) == folded(&campaign.name))
        {
            if existing != campaign {
                return Err(invalid(format!(
                    "{} conflicts with a campaign at the new location.",
                    campaign.name
                )));
            }
        } else {
            target_catalog.campaigns.push(campaign.clone());
        }
        let old_folder = source.join(&campaign.name);
        if exists(&old_folder)? {
            copy_tree(&old_folder, &target)?;
        }
    }
    target_catalog.legacy_migrated |= source_catalog.legacy_migrated;
    target_catalog.write(&destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fresh_root_and_portable_names() -> StorageResult<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        assert!(load(root)?.is_empty());
        for unsafe_name in [
            "..", "/tmp", "AUX", "LPT3.txt", "Name.", "A\\B", "A/B", "A:B",
        ] {
            assert!(create(root, unsafe_name, "Server").is_err());
        }
        let campaign = create(root, "Table One", "Server")?;
        assert!(create(root, "table one", "Server").is_err());
        assert_eq!(load(root)?, vec![campaign]);
        Ok(())
    }

    #[test]
    fn optional_server_can_be_added_and_cleared_without_losing_the_roster() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let campaign = create(root, "At the table", "   ")?;
        assert!(campaign.server_name.is_empty());
        assert_eq!(load(root)?, std::slice::from_ref(&campaign));
        let with_server = update(
            root,
            campaign.id,
            &campaign.name,
            "  Guild  ",
            vec!["Sam".into()],
        )?;
        assert_eq!(with_server.server_name, "Guild");
        let without = update(
            root,
            campaign.id,
            &campaign.name,
            "",
            with_server.channel_members,
        )?;
        assert!(without.server_name.is_empty());
        assert_eq!(without.channel_members, ["Sam"]);
        assert_eq!(serde_json::to_value(&without)?["serverName"], "");
        assert_eq!(load(root)?, [without]);
        Ok(())
    }

    #[test]
    fn registry_accepts_optional_server_and_rejects_invalid_types() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join(CATALOG);
        let mut item = json!({"name": "Home", "id": Uuid::new_v4()});
        archive::write_json(&path, &json!({"campaigns":[item]}))?;
        assert!(load(dir.path())?[0].server_name.is_empty());
        for value in [Value::Null, json!(" "), json!("—")] {
            item["serverName"] = value;
            archive::write_json(&path, &json!({"campaigns":[item]}))?;
            assert!(load(dir.path())?[0].server_name.is_empty());
        }
        item["serverName"] = json!(123);
        archive::write_json(&path, &json!({"campaigns":[item]}))?;
        assert!(load(dir.path()).is_err());
        Ok(())
    }

    #[test]
    fn live_gm_actor_overrides_only_the_designated_speaker() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let mut campaign = create(dir.path(), "Library", "Club")?;
        campaign
            .default_actors
            .insert("Robin".into(), "Narrator".into());
        campaign.default_actors.insert("Sam".into(), "Mara".into());
        assert_eq!(
            campaign.speech_actor("Robin", Some("GM"), true),
            Some("Narrator")
        );
        campaign.gm = Some("Robin".into());
        assert_eq!(
            campaign.speech_actor(" robin ", Some("Lark"), true),
            Some("Lark")
        );
        assert_eq!(
            campaign.speech_actor("Sam", Some("Lark"), true),
            Some("Mara")
        );
        assert_eq!(campaign.speech_actor("Robin", None, true), Some("Narrator"));
        assert_eq!(campaign.speech_actor("You", Some("Lark"), false), None);
        campaign.gm = Some("You".into());
        assert_eq!(campaign.speech_actor("You", Some("GM"), false), Some("GM"));
        Ok(())
    }

    #[test]
    fn levels_follow_the_edited_row_and_expire_with_removed_speakers() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let id = create(root, "Coast", "")?.id;
        let edit = |name: &str, level: u8| {
            save_roster(
                root,
                id,
                "Coast",
                "",
                vec![name.to_owned()],
                RosterAssignments {
                    character_levels: Some(&BTreeMap::from([(name.to_owned(), level)])),
                    ..Default::default()
                },
            )
        };
        edit("Sam", 1)?;
        assert_eq!(load(root)?[0].character_levels["Sam"], 1);
        let renamed = edit("Jo", 1)?;
        assert_eq!(renamed.character_levels, BTreeMap::from([("Jo".into(), 1)]));
        assert_eq!(
            update(root, id, "Coast", "", vec!["JO".into()])?.character_levels["JO"],
            1
        );
        assert!(update(root, id, "Coast", "", vec![])?
            .character_levels
            .is_empty());
        Ok(())
    }

    #[test]
    fn game_master_follows_the_roster_and_can_be_reassigned() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        let original = create(root, "Library", "Club")?;
        let save = |gm: Option<&str>| {
            update_speakers(
                root,
                original.id,
                "Library",
                "Club",
                vec!["Sam".into(), "Pat".into()],
                &Default::default(),
                gm,
            )
        };
        assert_eq!(save(Some(" pat "))?.gm.as_deref(), Some("Pat"));
        assert_eq!(save(Some("Sam"))?.gm.as_deref(), Some("Sam"));
        assert_eq!(load(root)?[0].gm.as_deref(), Some("Sam"));
        assert_eq!(save(None)?.gm, None);
        save(Some("Sam"))?;
        assert_eq!(
            update(root, original.id, "Library", "Club", vec!["Pat".into()])?.gm,
            None
        );
        Ok(())
    }

    #[test]
    fn campaign_edit_keeps_assets_and_stores_the_roster() -> StorageResult<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let campaign = create(root, "Table One", "Server")?;
        let old_folder = root.join(&campaign.name);
        archive::directory(&old_folder)?;
        fs::write(old_folder.join("session.jsonl"), b"original transcript")?;
        let renamed = update_roster(
            root,
            campaign.id,
            "Table ONE",
            "New Server",
            vec![
                " Taylor ".into(),
                "taylor".into(),
                "".into(),
                "Cameron".into(),
            ],
            Some(&std::collections::BTreeMap::from([
                (" taylor ".into(), " Marigold ".into()),
                ("Missing member".into(), "Ignored actor".into()),
            ])),
        )?;
        assert_eq!(renamed.id, campaign.id);
        assert_eq!(renamed.channel_members, ["Taylor", "Cameron"]);
        assert_eq!(renamed.default_actor(" TAYLOR "), Some("Marigold"));
        assert_eq!(renamed.default_actor("Cameron"), None);
        assert_eq!(renamed.default_actors.len(), 1);
        assert_eq!(renamed.server_name, "New Server");
        assert_eq!(load(root)?, std::slice::from_ref(&renamed));
        assert_eq!(
            fs::read(root.join(&renamed.name).join("session.jsonl"))?,
            b"original transcript"
        );
        Ok(())
    }

    #[test]
    fn feed_only_sessions_keep_public_records_and_restore_corrections() -> StorageResult<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("Transcripts");
        let feeds = directory.path().join("feeds");
        archive::directory(&feeds)?;
        let session = Uuid::new_v4().to_string().to_uppercase();
        let feed = feeds.join(format!("{session}.jsonl"));
        let records = concat!(
            "{\"seq\":1,\"type\":\"speech\",\"start_ms\":5,\"end_ms\":88,\"speaker\":\"Unknown\",",
            "\"actor\":\"A\",\"text\":\"old\"}\n",
            "{\"seq\":2,\"type\":\"correction\",\"ref\":1,\"speaker\":\"Name\"}\n",
            "{\"seq\":3,\"type\":\"correction\",\"ref\":1,\"actor\":null,\"speaker\":\"Edited\",\"text\":\"new\"}\n"
        );
        fs::write(&feed, records)?;
        migrate_legacy(&root, &directory.path().join("missing archive"), &feeds)?;
        let destination = root.join(LEGACY_NAME);
        let lines = archive::load(&destination.join(ARCHIVE))?;
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0]["speaker"], "Edited");
        assert_eq!(lines[0]["actor"], Value::Null);
        assert_eq!(lines[0]["originalText"], "old");
        assert_eq!(lines[0]["text"], "new");
        assert_eq!(lines[0]["durationMs"], 83);
        assert_eq!(
            fs::read(destination.join(format!("{session}.jsonl")))?,
            records.as_bytes()
        );
        Ok(())
    }

    #[test]
    fn no_legacy_files_leaves_an_empty_install_unconfigured() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path().join("Transcripts");
        let old = tmp.path().join("archive");
        let feeds = tmp.path().join("feeds");
        migrate_legacy(&root, &old, &feeds)?;
        assert!(load(&root)?.is_empty());
        let custom = create(&root, "Example", "Studio")?;
        migrate_legacy(&root, &old, &feeds)?;
        assert_eq!(load(&root)?, [custom]);
        Ok(())
    }

    #[test]
    fn migration_cannot_merge_into_an_unrelated_serverless_campaign() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().join("Transcripts");
        let existing = create(&root, LEGACY_NAME, "")?;
        let old = dir.path().join("old");
        archive::directory(&old)?;
        fs::write(old.join("actors.json"), b"[]")?;
        assert!(migrate_legacy(&root, &old, &dir.path().join("feeds")).is_err());
        assert_eq!(load(&root)?, [existing]);
        assert!(!root.join(LEGACY_NAME).exists());
        Ok(())
    }

    #[test]
    fn migration_and_relocation_preserve_campaign_assets() -> StorageResult<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path().join("Transcripts");
        let old = directory.path().join("old");
        let feeds = directory.path().join("feeds");
        archive::directory(&feeds)?;
        let session = Uuid::new_v4().to_string().to_uppercase();
        let package = old.join(format!("{session}.session"));
        archive::directory(&package)?;
        fs::write(package.join("recording.wav"), b"fake data")?;
        fs::write(old.join("actors.json"), b"[\"An Actor\"]")?;
        fs::write(
            feeds.join(format!("{session}.jsonl")),
            b"already-published\n",
        )?;
        migrate_legacy(&root, &old, &feeds)?;
        migrate_legacy(&root, &old, &feeds)?;
        let imported = load(&root)?;
        assert_eq!(imported.len(), 1);
        assert_eq!(imported[0].name, LEGACY_NAME);
        assert!(imported[0].server_name.is_empty());
        let migrated = root.join(LEGACY_NAME);
        let public = migrated.join(format!("{session}.jsonl"));
        assert_eq!(fs::read(public)?, b"already-published\n");
        assert_eq!(
            fs::read(
                migrated
                    .join(".callnotes")
                    .join(format!("{session}.session"))
                    .join("recording.wav")
            )?,
            b"fake data"
        );
        let target = directory.path().join("Different Documents");
        relocate(&root, &target)?;
        relocate(&root, &target)?;
        assert_eq!(load(&target)?, load(&root)?);
        assert!(target
            .join(LEGACY_NAME)
            .join(".callnotes/actors.json")
            .exists());
        assert!(old.join("actors.json").exists());
        Ok(())
    }
}
