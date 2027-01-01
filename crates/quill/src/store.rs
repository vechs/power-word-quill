mod cuts;
pub(crate) mod exports;
mod history;
mod presentation;
mod publication;
pub(crate) use publication::{Publication, PublicationStatus};
pub(crate) mod pages;
mod refresh;
mod view;
pub use history::{Revision, RevisionStack};
use jiff::{Timestamp, ZonedDateTime};
use quill_core::{
    StorageResult, archive, campaigns,
    transfer::{self, Export, Note},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub const DEFAULT_MCP_PORT: u16 = 8800;

const SWIFT_EPOCH: f64 = 978_307_200.0;

pub fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        - SWIFT_EPOCH
}

fn local(time: f64) -> ZonedDateTime {
    Timestamp::from_millisecond(((time + SWIFT_EPOCH) * 1000.0).round() as i64)
        .unwrap_or(Timestamp::UNIX_EPOCH)
        .to_zoned_datetime(jiff::tz::TimeZone::system())
}

pub fn clock(time: f64) -> String {
    local(time).strftime("%H:%M:%S").to_string()
}

pub fn day(time: f64) -> jiff::civil::Date {
    local(time).date()
}

pub fn day_label(time: f64) -> String {
    local(time)
        .strftime(match crate::i18n::language() {
            "de" => "%d.%m.%Y",
            "fr" | "es" => "%d/%m/%Y",
            "ja" | "zh-CN" => "%Y年%m月%d日",
            "ko" => "%Y년 %m월 %d일",
            _ => "%A, %e %B %Y",
        })
        .to_string()
}

pub fn read<T: DeserializeOwned>(path: &Path) -> StorageResult<Option<T>> {
    let data = archive::read_json(path)?;
    if data.is_null() {
        Ok(None)
    } else {
        Ok(Some(serde_json::from_value(data)?))
    }
}

pub fn write(path: &Path, data: &impl Serialize) -> StorageResult<()> {
    archive::write_json(path, &serde_json::to_value(data)?)
}

pub use quill_design::CustomTheme;

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TranscriptionMode {
    #[default]
    Live,
    Deferred,
    Hybrid,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    #[serde(skip)]
    pub demo: bool,
    // Account choices are a temporary overlay, never new device defaults.
    #[serde(skip)]
    pub(crate) device_appearance: Option<Box<presentation::DeviceAppearance>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub speaker_bindings: BTreeMap<Uuid, crate::identity::Bindings>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub speaker_ids: BTreeMap<Uuid, BTreeMap<String, Uuid>>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub session_templates: BTreeMap<Uuid, BTreeMap<String, SessionTemplate>>,
    pub light_mode: bool,
    pub language: String,
    pub imperial_units: bool,
    pub high_contrast: bool,
    pub show_confidence: bool,
    pub colour_vision: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub large_dialogue: bool,
    pub transcript_zoom: Option<u16>,
    pub interface_zoom: u16,
    pub large_classification_targets: bool,
    pub keep_notices: bool,
    pub reduce_motion: bool,
    pub release_notices: bool,
    pub colour_theme: String,
    pub custom_theme: CustomTheme,
    pub root: PathBuf,
    pub model: PathBuf,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model_preset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_model_preset: Option<String>,
    pub transcription_mode: TranscriptionMode,
    pub review_model: PathBuf,
    pub whisper_vaults: BTreeMap<Uuid, PathBuf>,
    pub acceleration: String,
    pub processing: quill_core::processing::Channels,
    pub codec: String,
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub assistant_provider: String,
    pub assistant_model: String,
    pub assistant_history: bool,
    pub assistant_references: bool,
    pub assistant_tool_limit: usize,
    pub local_ports: BTreeMap<String, u16>,
    pub mcp_port: u16,
    pub mcp_enabled: bool,
    pub shift_submits: bool,
    pub hotkeys: BTreeMap<String, String>,
    pub ignored: Vec<String>,
    pub last_campaign: Option<Uuid>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub last_sessions: BTreeMap<Uuid, Uuid>,
    pub graph_list: bool,
    pub connected_devices: bool,
    pub skip_unidentified: bool,
    pub playback_forward: u64,
    pub playback_backward: u64,
    pub waveform_debounce_ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionTemplate {
    pub transcription_mode: TranscriptionMode,
    pub model: PathBuf,
    pub model_preset: Option<String>,
    pub review_model: PathBuf,
    pub review_model_preset: Option<String>,
    pub codec: String,
    pub acceleration: String,
    pub input_device: Option<String>,
    pub output_device: Option<String>,
    pub processing: quill_core::processing::Channels,
}

impl From<&Settings> for SessionTemplate {
    fn from(s: &Settings) -> Self {
        Self {
            transcription_mode: s.transcription_mode,
            model: s.model.clone(),
            model_preset: s.model_preset.clone(),
            review_model: s.review_model.clone(),
            review_model_preset: s.review_model_preset.clone(),
            codec: s.codec.clone(),
            acceleration: s.acceleration.clone(),
            input_device: s.input_device.clone(),
            output_device: s.output_device.clone(),
            processing: s.processing,
        }
    }
}

// CALL_NOTES_MODEL preserves the Nix/development default. Optional models
// live alongside the packaged executable or in device-local app data.
pub fn installed_model(model: &quill_core::models::Model) -> Option<PathBuf> {
    if model == &quill_core::models::presets()[0]
        && let Some(path) = std::env::var_os("CALL_NOTES_MODEL")
            .map(PathBuf::from)
            .filter(|path| path.is_file())
    {
        return Some(path);
    }
    let directory = if cfg!(target_os = "macos") {
        "../Resources"
    } else {
        "models"
    };
    crate::media::packaged_file(&format!("{directory}/{}", model.file)).or_else(|| {
        model.local_path().filter(|path| {
            path.metadata()
                .is_ok_and(|m| m.is_file() && m.len() == model.bytes)
        })
    })
}

impl Settings {
    pub fn review_model(&self) -> &Path {
        if self.review_model.as_os_str().is_empty() {
            &self.model
        } else {
            &self.review_model
        }
    }

    pub fn interface_percent(&self) -> u16 {
        self.interface_zoom.clamp(100, 130)
    }

    pub fn dialogue_zoom(&self) -> u16 {
        self.transcript_zoom
            .unwrap_or(if self.large_dialogue { 135 } else { 100 })
            .clamp(75, 200)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            demo: false,
            device_appearance: None,
            speaker_bindings: Default::default(),
            speaker_ids: Default::default(),
            session_templates: Default::default(),
            light_mode: false,
            language: "en".into(),
            imperial_units: false,
            high_contrast: false,
            show_confidence: false,
            colour_vision: String::new(),
            large_dialogue: false,
            transcript_zoom: None,
            interface_zoom: 100,
            large_classification_targets: false,
            keep_notices: false,
            reduce_motion: false,
            release_notices: option_env!("PWQ_OFFICIAL_DESKTOP").is_some(),
            colour_theme: String::new(),
            custom_theme: CustomTheme::default(),
            root: std::env::var_os("CALL_NOTES_PREVIEW_HOME")
                .map(|d| PathBuf::from(d).join("Transcripts"))
                .unwrap_or_else(|| {
                    campaigns::default_root().unwrap_or_else(|_| PathBuf::from("Transcripts"))
                }),
            model: PathBuf::new(),
            model_preset: None,
            review_model_preset: None,
            transcription_mode: TranscriptionMode::Live,
            review_model: PathBuf::new(),
            whisper_vaults: BTreeMap::new(),
            acceleration: "Auto".into(),
            processing: Default::default(),
            codec: if cfg!(target_os = "macos") {
                "aiff"
            } else {
                "mp3"
            }
            .into(),
            input_device: None,
            output_device: None,
            assistant_provider: quill_core::assistant::PROVIDERS[0].0.into(),
            assistant_model: quill_core::assistant::PROVIDERS[0].2[0].into(),
            assistant_history: false,
            assistant_references: true,
            assistant_tool_limit: quill_core::assistant::DEFAULT_TOOL_LIMIT,
            local_ports: BTreeMap::new(),
            mcp_port: DEFAULT_MCP_PORT,
            mcp_enabled: false,
            shift_submits: false,
            hotkeys: BTreeMap::new(),
            ignored: Vec::new(),
            last_campaign: None,
            last_sessions: BTreeMap::new(),
            graph_list: false,
            connected_devices: false,
            skip_unidentified: true,
            playback_forward: 30,
            playback_backward: 10,
            waveform_debounce_ms: 500,
        }
    }
}

impl Settings {
    // Keep absolute paths local to this device. The campaign editor can target
    // a different campaign than the one currently open for transcription.
    pub fn validate_vault(
        &self,
        campaign: Option<Uuid>,
        value: &str,
    ) -> StorageResult<Option<PathBuf>> {
        if value.is_empty() {
            return Ok(None);
        }
        let path = PathBuf::from(value);
        if campaign.and_then(|id| self.whisper_vaults.get(&id)) != Some(&path) {
            if !path.is_absolute() || !path.is_dir() {
                return Err(io::Error::other(crate::i18n::tr(
                    "Choose an absolute vault folder or clear the field.",
                ))
                .into());
            }
            return Ok(Some(path.canonicalize()?));
        }
        Ok(Some(path))
    }

    pub fn set_vault(&mut self, campaign: Uuid, vault: Option<PathBuf>) {
        if let Some(path) = vault {
            self.whisper_vaults.insert(campaign, path);
        } else {
            self.whisper_vaults.remove(&campaign);
        }
    }

    fn decode(value: Value) -> StorageResult<Self> {
        if value.is_null() {
            return Ok(Self::default());
        }
        // Older versions used the port as the on/off switch. Only an explicitly
        // saved nonzero port should opt a legacy installation into listening.
        let legacy_enabled = value.get("mcpEnabled").is_none()
            && value["mcpPort"].as_u64().is_some_and(|port| port != 0);
        let mut settings: Self = serde_json::from_value(value)?;
        settings.mcp_enabled |= legacy_enabled;
        settings.set_mcp_port(settings.mcp_port);
        Ok(settings)
    }

    pub fn set_mcp_port(&mut self, port: u16) {
        self.mcp_port = if port == 0 {
            self.mcp_enabled = false;
            DEFAULT_MCP_PORT
        } else {
            port
        };
    }

    pub fn listener_port(&self) -> u16 {
        if self.mcp_enabled { self.mcp_port } else { 0 }
    }

    pub fn load() -> StorageResult<Self> {
        let mut settings = Self::decode(archive::read_json(&Self::path()?)?)?;
        settings.playback_forward = settings.playback_forward.max(1);
        settings.playback_backward = settings.playback_backward.max(1);
        settings.resolve_model();
        Ok(settings)
    }

    pub fn resolve_model(&mut self) {
        self.resolve_presets(installed_model);
    }

    // Re-resolve names after an upgrade moves the executable (notably Nix).
    // Never infer a preset from a user file's basename.
    fn resolve_presets(
        &mut self,
        installed: impl Fn(&quill_core::models::Model) -> Option<PathBuf>,
    ) {
        let presets = quill_core::models::presets();
        let locate = |name: &str| {
            presets
                .iter()
                .find(|model| model.name == name)
                .and_then(&installed)
        };
        if let Some(name) = &self.model_preset {
            if let Some(path) = locate(name) {
                self.model = path;
            }
        } else if !self.model.is_file()
            && let Some(path) = installed(&presets[0])
        {
            self.model = path;
        }
        if let Some(path) = self.review_model_preset.as_deref().and_then(locate) {
            self.review_model = path;
        }
    }

    pub fn remember_session(&mut self, campaign: Uuid, session: Option<Uuid>) -> bool {
        match session {
            Some(id) => self.last_sessions.insert(campaign, id) != Some(id),
            None => self.last_sessions.remove(&campaign).is_some(),
        }
    }

    pub fn save(&self) -> StorageResult<()> {
        if self.demo {
            return Ok(());
        }
        write(&Self::path()?, self.device_settings().as_ref())
    }

    pub(crate) fn path() -> StorageResult<PathBuf> {
        if let Some(root) = std::env::var_os("CALL_NOTES_PREVIEW_HOME") {
            return Ok(PathBuf::from(root).join("settings.json"));
        }
        Ok(dirs::config_dir()
            .ok_or_else(|| io::Error::other(crate::i18n::tr("No configuration folder")))?
            .join("call-notes/settings.json"))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub id: Uuid,
    pub session: Uuid,
    pub session_start: f64,
    pub time: f64,
    pub speaker: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub foundry: Option<quill_core::foundry::Event>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub words: Vec<quill_core::timing::Word>,
    // Only set on compact desktop rows whose word timings are indexed separately.
    #[serde(skip)]
    pub indexed_confidence: Option<f32>,
    pub duration_ms: Option<u64>,
    pub actor: Option<String>,
    #[serde(
        default = "quill_core::classification::unclassified",
        skip_serializing_if = "default_tag"
    )]
    pub tag: String,
    pub original_text: Option<String>,
    pub speaker_durations_ms: Option<BTreeMap<String, usize>>,
    #[serde(rename = "audioSessionID")]
    pub audio_session_id: Option<Uuid>,
    pub recording_offset: Option<f64>,
    #[serde(rename = "originLineID", skip_serializing_if = "Option::is_none")]
    pub origin_line_id: Option<Uuid>,
    #[serde(rename = "absorbedIDs", default, skip_serializing)]
    pub absorbed_ids: Vec<Uuid>,
}

fn default_tag(tag: &str) -> bool {
    tag == "unclassified"
}

impl Line {
    pub fn confidence(&self) -> Option<f32> {
        self.indexed_confidence
            .or_else(|| quill_core::timing::mean_confidence(&self.words))
    }

    pub fn review_entry(&self) -> quill_core::review::Entry {
        quill_core::review::Entry {
            confidence: self.confidence(),
            multiple_speakers: self.source != "Microphone"
                && self
                    .speaker_durations_ms
                    .as_ref()
                    .is_some_and(|m| m.len() > 1),
            table_overlap: self.source == "Microphone"
                && self
                    .speaker_durations_ms
                    .as_ref()
                    .is_some_and(|m| m.len() > 1),
            id: self.id,
            session: self.session,
            time: self.time,
            speaker: self.speaker.clone(),
            actor: self.actor.clone(),
            text: self.text.clone(),
            duration_ms: self.duration_ms,
        }
    }

    fn transcript_row(&self) -> quill_design::transcript::TranscriptRow<'_> {
        quill_design::transcript::TranscriptRow {
            speaker: &self.speaker,
            actor: self.actor.as_deref(),
            event: self.foundry.is_some(),
            tag: &self.tag,
        }
    }

    pub fn shares_panel(&self, other: &Self) -> bool {
        self.session == other.session && self.transcript_row().continues(other.transcript_row())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Highlight {
    pub id: Uuid,
    #[serde(rename = "lineID")]
    pub line: Uuid,
    pub location: usize,
    pub length: usize,
    pub quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(
        default,
        rename = "sharedNote",
        skip_serializing_if = "Option::is_none"
    )]
    pub shared_note: Option<String>,
    #[serde(
        default,
        rename = "localOnly",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub local_only: bool,
}

impl Highlight {
    // Stored offsets are UTF-16. GPUI's rendered layout uses UTF-8 byte offsets.
    // Following edits or a merge, only relocate a uniquely identifiable quote.
    pub fn bytes(&self, line: &Line) -> Option<std::ops::Range<usize>> {
        let quote = self.excerpt(line)?;
        if quote.trim().is_empty() {
            return None;
        }
        let mut units = 0;
        for (i, c) in line.text.char_indices() {
            if units >= self.location {
                if units == self.location && line.text[i..].starts_with(&quote) {
                    return Some(i..i + quote.len());
                }
                break;
            }
            units += c.len_utf16();
        }
        let start = line.text.find(&quote)?;
        (line.text.rfind(&quote) == Some(start)).then_some(start..start + quote.len())
    }

    pub fn excerpt(&self, line: &Line) -> Option<String> {
        if let Some(quote) = &self.quote {
            return Some(quote.clone());
        }
        let source = line.original_text.as_deref().unwrap_or(&line.text);
        let bytes: Vec<_> = source.encode_utf16().collect();
        let range = self.location..self.location.checked_add(self.length)?;
        Some(
            String::from_utf16(bytes.get(range)?)
                .ok()?
                .trim()
                .to_owned(),
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MergeMetadata {
    pub name: String,
    pub start: f64,
    pub last_transcribed: f64,
}

#[derive(Clone)]
pub struct Session {
    pub id: Uuid,
    pub start: f64,
    pub latest: f64,
    pub merged_name: Option<String>,
    pub custom_name: Option<String>,
    pub read_only: bool,
}

impl Session {
    fn sort_key(&self) -> std::cmp::Reverse<(jiff::civil::Date, bool, i64, Uuid)> {
        std::cmp::Reverse((
            day(self.latest),
            self.merged_name.is_some(),
            (self.latest * 1000.) as i64,
            self.id,
        ))
    }

    // Before the first spoken line a new session may not yet be in the picker.
    pub fn vault_position(items: &[Self], id: Uuid, starting: Option<f64>) -> Option<(usize, f64)> {
        if let Some((i, item)) = items
            .iter()
            .rev()
            .enumerate()
            .find(|(_, item)| item.id == id)
        {
            return Some((i + 1, item.start));
        }
        let start = starting?;
        let live = Self {
            id,
            start,
            latest: start,
            merged_name: None,
            custom_name: None,
            read_only: false,
        };
        let older = items
            .iter()
            .filter(|item| item.sort_key() > live.sort_key())
            .count();
        Some((older + 1, start))
    }

    pub fn label(&self) -> String {
        self.custom_name
            .clone()
            .or_else(|| self.merged_name.clone())
            .unwrap_or_else(|| {
                local(self.start)
                    .strftime(if crate::i18n::language() == "en" {
                        "%e %b %Y · %H:%M:%S"
                    } else {
                        "%Y-%m-%d · %H:%M:%S"
                    })
                    .to_string()
            })
    }
}

#[derive(Clone)]
pub struct Library {
    pub folder: PathBuf,
}

// One seek or jump can examine thousands of rows. Borrow the cached recording
// path during the scan, then keep only the selected path. A new lookup sees
// subsequent recordings, Bin moves and restorations.
pub struct AudioLookup<'a> {
    library: &'a Library,
    in_bin: bool,
    sources: BTreeMap<Uuid, Option<(PathBuf, f64)>>,
    merged: BTreeMap<Uuid, bool>,
}

impl AudioLookup<'_> {
    pub fn locate(&mut self, line: &Line) -> StorageResult<Option<(&Path, f64)>> {
        self.locate_header(&pages::header(line))
    }

    pub fn locate_header(
        &mut self,
        line: &quill_core::storage::EntryHeader,
    ) -> StorageResult<Option<(&Path, f64)>> {
        use std::collections::btree_map::Entry;
        let id = line.audio_session_id.unwrap_or(line.session);
        if line.recording_offset.is_none() && id == line.session {
            if let Entry::Vacant(slot) = self.merged.entry(id) {
                let folder = &self.library.folder;
                let package = if self.in_bin {
                    archive::package(&folder.join("Bin"), id)
                } else {
                    archive::package(folder, id)
                };
                slot.insert(package.join("merged-session.json").try_exists()?);
            }
            if self.merged[&id] {
                return Ok(None);
            }
        }
        let source = match self.sources.entry(id) {
            Entry::Occupied(slot) => slot.into_mut(),
            Entry::Vacant(slot) => slot.insert(match self.library.recording(id, self.in_bin)? {
                Some(recording) => Some(recording),
                None => self.library.recording(id, !self.in_bin)?,
            }),
        };
        Ok(source.as_ref().map(|(path, start)| {
            (
                path.as_path(),
                line.recording_offset
                    .unwrap_or_else(|| (line.time - start).max(0.)),
            )
        }))
    }
}

#[derive(Clone)]
pub struct Transcript {
    pub pages: Option<Box<pages::Pages>>,
    // If a session changed locally or the index was unavailable, never use
    // a stale indexed candidate set to exclude matches for that session.
    pub revisions: std::collections::HashMap<Uuid, String>,
    pub lines: Vec<Line>,
    pub sessions: Vec<Session>,
    pub binned: BTreeSet<Uuid>,
    pub highlights: Vec<(Uuid, Highlight)>,
}

impl Transcript {
    pub fn display_rows(&self, session: Option<Uuid>) -> Box<dyn Iterator<Item = &Line> + '_> {
        match session {
            Some(session) => Box::new(
                self.lines
                    .iter()
                    .filter(move |line| line.session == session),
            ),
            None => Box::new(self.all_session_rows()),
        }
    }

    // A live packet normally extends the current timeline. If microphone and
    // Discord inference finish out of order, let the archive redo anchor order.
    pub fn append_live(&mut self, line: Line) -> bool {
        if self
            .headers()
            .next_back()
            .is_some_and(|last| last.time >= line.time)
            || self.lines.len() == pages::PAGE_SIZE
        {
            return false;
        }
        if let Some(session) = self.sessions.iter_mut().find(|s| s.id == line.session) {
            session.latest = session.latest.max(line.time);
        } else {
            self.sessions.push(Session {
                id: line.session,
                start: line.session_start,
                latest: line.time,
                custom_name: None,
                read_only: false,
                merged_name: None,
            });
        }
        self.sessions.sort_by_key(Session::sort_key);
        if self.pages.is_none() {
            self.revisions.remove(&line.session);
        }
        self.lines.push(line);
        true
    }

    pub fn all_session_rows(&self) -> impl Iterator<Item = &Line> {
        let mut shown: BTreeSet<_> = self
            .lines
            .iter()
            .filter(|line| line.origin_line_id.is_none() && !self.binned.contains(&line.id))
            .flat_map(|line| std::iter::once(line.id).chain(line.absorbed_ids.iter().copied()))
            .collect();
        self.lines.iter().filter(move |line| {
            line.origin_line_id
                .is_none_or(|origin| !self.binned.contains(&line.id) && shown.insert(origin))
        })
    }
}

impl Library {
    pub fn package(&self, id: Uuid) -> StorageResult<PathBuf> {
        archive::prepare_package(&self.folder, id)
    }

    pub fn feed_path(&self, id: Uuid) -> PathBuf {
        self.folder
            .parent()
            .unwrap_or(&self.folder)
            .join(format!("{}.jsonl", id.to_string().to_uppercase()))
    }

    pub fn recording(&self, id: Uuid, in_bin: bool) -> StorageResult<Option<(PathBuf, f64)>> {
        let folder = if in_bin {
            self.folder.join("Bin")
        } else {
            self.folder.clone()
        };
        let mut package = archive::package(&folder, id);
        if in_bin && !package.try_exists()? {
            package = archive::package(&self.folder.join("SharedAudio"), id);
        }
        let Some(start) = read(&package.join("recording-start.json"))? else {
            return Ok(None);
        };
        if quill_core::recording::pending(&package) {
            return Ok(None);
        }
        let codec: String =
            read(&package.join("recording-format.json"))?.unwrap_or_else(|| "wav".into());
        let file = package.join(format!("recording.{codec}"));
        if file.is_file() {
            return Ok(Some((file, start)));
        }
        let wav = package.join("recording.wav");
        if wav.is_file() {
            return Ok(Some((wav, start)));
        }
        let [mic, discord] = quill_core::recording::track_paths(&wav);
        Ok(
            (mic.is_file() && (discord.is_file() || package.join("recording.solo").is_file()))
                .then_some((mic, start)),
        )
    }

    pub fn audio_location(
        &self,
        line: &Line,
        in_bin: bool,
    ) -> StorageResult<Option<(PathBuf, f64)>> {
        Ok(self
            .audio_lookup(in_bin)
            .locate(line)?
            .map(|(path, offset)| (path.to_owned(), offset)))
    }

    pub fn audio_lookup(&self, in_bin: bool) -> AudioLookup<'_> {
        AudioLookup {
            library: self,
            in_bin,
            sources: BTreeMap::new(),
            merged: BTreeMap::new(),
        }
    }

    // All Sessions opens the latest finished recording. A text-only merge
    // may have no mix of its own but still point at multiple source sessions.
    pub fn initial_recording(
        &self,
        transcript: &Transcript,
        selected: Option<Uuid>,
        live: Option<Uuid>,
    ) -> StorageResult<Option<(Uuid, PathBuf)>> {
        let mut lookup = self.audio_lookup(false);
        for session in &transcript.sessions {
            if selected.is_some_and(|id| id != session.id) || live == Some(session.id) {
                continue;
            }
            if let Some((path, _)) = self.recording(session.id, false)? {
                return Ok(Some((session.id, path)));
            }
            if session.merged_name.is_some() {
                for line in transcript.headers().filter(|l| l.session == session.id) {
                    if !transcript.binned.contains(&line.id)
                        && let Some((path, _)) = lookup.locate_header(&line)?
                    {
                        return Ok(Some((session.id, path.to_owned())));
                    }
                }
            }
        }
        Ok(None)
    }

    pub fn set_line_bin(&self, line: &Line, binned: bool) -> StorageResult<()> {
        self.set_bin(line.session, [line.id], binned)
    }

    pub fn set_bin(
        &self,
        session: Uuid,
        entries: impl IntoIterator<Item = Uuid>,
        binned: bool,
    ) -> StorageResult<()> {
        let _edit = archive::session_edit(&self.folder, session)?;
        let file = self.package(session)?.join("binned-entries.json");
        let mut ids: BTreeSet<Uuid> = read(&file)?.unwrap_or_default();
        for id in entries {
            if binned {
                ids.insert(id);
            } else {
                ids.remove(&id);
            }
        }
        write(&file, &ids)
    }

    pub fn add_highlight(&self, line: &Line, range: std::ops::Range<usize>) -> StorageResult<()> {
        self.add_coloured_highlight(line, range, None, None)
    }

    pub fn add_local_highlight(
        &self,
        line: &Line,
        range: std::ops::Range<usize>,
    ) -> StorageResult<()> {
        self.write_highlight(line, range, None, None, true)
    }

    /// Save a selected excerpt and its approved annotations in one write.
    ///
    /// # Errors
    /// Rejects invalid UTF-16 ranges and reports highlight storage failures.
    pub fn add_coloured_highlight(
        &self,
        line: &Line,
        range: std::ops::Range<usize>,
        colour: Option<u8>,
        note: Option<&str>,
    ) -> StorageResult<()> {
        self.write_highlight(line, range, colour, note, false)
    }

    fn write_highlight(
        &self,
        line: &Line,
        range: std::ops::Range<usize>,
        colour: Option<u8>,
        note: Option<&str>,
        local_only: bool,
    ) -> StorageResult<()> {
        let _edit = archive::session_edit(&self.folder, line.session)?;
        let utf16: Vec<_> = line.text.encode_utf16().collect();
        let selection = utf16.get(range.clone()).ok_or_else(|| {
            io::Error::other(crate::i18n::tr(
                "The transcript entry changed before highlighting",
            ))
        })?;
        let quote = String::from_utf16(selection)?;
        if quote.trim().is_empty() {
            return Ok(());
        }
        let file = self.package(line.session)?.join("highlights.json");
        let mut values: Vec<Highlight> = read(&file)?.unwrap_or_default();
        if let Some(existing) = values.iter().find(|h| {
            h.line == line.id
                && h.location == range.start
                && h.length == range.len()
                && h.quote.as_deref() == Some(&quote)
        }) {
            if existing.local_only != local_only {
                return Err(io::Error::other(crate::i18n::tr(
                    "Already highlighted. Double-click the highlight to change sharing.",
                ))
                .into());
            }
            return Ok(());
        }
        values.push(Highlight {
            id: Uuid::new_v4(),
            line: line.id,
            location: range.start,
            length: range.len(),
            quote: Some(quote),
            colour,
            note: note.map(str::to_owned),
            shared_note: None,
            local_only,
        });
        write(&file, &values)
    }

    pub fn colour_highlight(
        &self,
        session: Uuid,
        id: Uuid,
        colour: Option<u8>,
    ) -> StorageResult<()> {
        self.edit_highlight(session, id, |item| item.colour = colour)
    }

    pub fn note_highlight(
        &self,
        session: Uuid,
        original: &Highlight,
        private: &str,
        shared: &str,
        local_only: bool,
    ) -> StorageResult<()> {
        let _edit = archive::session_edit(&self.folder, session)?;
        let file = self.package(session)?.join("highlights.json");
        let mut values: Vec<Highlight> = read(&file)?.unwrap_or_default();
        let item = values
            .iter_mut()
            .find(|item| *item == original)
            .ok_or_else(|| {
                io::Error::other(crate::i18n::tr("This highlight changed. Reopen the note."))
            })?;
        let nonempty = |s: &str| (!s.trim().is_empty()).then(|| s.trim().to_owned());
        item.note = nonempty(private);
        item.shared_note = nonempty(shared);
        item.local_only = local_only;
        write(&file, &values)
    }

    fn edit_highlight(
        &self,
        session: Uuid,
        id: Uuid,
        edit: impl FnOnce(&mut Highlight),
    ) -> StorageResult<()> {
        let _edit = archive::session_edit(&self.folder, session)?;
        let file = self.package(session)?.join("highlights.json");
        let mut values: Vec<Highlight> = read(&file)?.unwrap_or_default();
        let item = values
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| io::Error::other(crate::i18n::tr("Highlight no longer exists.")))?;
        edit(item);
        write(&file, &values)
    }

    pub fn remove_highlight(&self, session: Uuid, id: Uuid) -> StorageResult<()> {
        let _edit = archive::session_edit(&self.folder, session)?;
        let file = self.package(session)?.join("highlights.json");
        let mut values: Vec<Highlight> = read(&file)?.unwrap_or_default();
        values.retain(|item| item.id != id);
        write(&file, &values)
    }

    pub fn merge_entries(&self, lines: &[&Line]) -> StorageResult<Revision> {
        if lines.iter().any(|line| line.foundry.is_some()) {
            return Err(io::Error::other(crate::i18n::tr(
                "Foundry events cannot be merged with speech.",
            ))
            .into());
        }
        let anchor = lines
            .first()
            .ok_or_else(|| io::Error::other(crate::i18n::tr("Select two or more entries.")))?;
        let session = anchor.session;
        let mut feed = Feed::open(self, session)?;
        for line in lines {
            if line.session != session {
                return Err(
                    io::Error::other(crate::i18n::tr("Select entries in one session.")).into(),
                );
            }
            if !feed.contains(line.id) {
                feed.speech(line, now())?;
            }
        }
        let ids: Vec<_> = lines.iter().map(|line| line.id).collect();
        let next = quill_core::revisions::merge(&self.folder, session, &ids)?;
        let revision = feed.revision(session, anchor.id)?;
        feed.correct(
            anchor.id,
            json!({"text":next.text,"merged_refs":next.merged_refs,
            "merged_duration_ms":next.merged_duration_ms,"edit_source":"Merge"}),
        )?;
        feed.publish_due(now())?;
        Ok(revision)
    }

    // Re-read before the first write. Hidden rows, duplicate merge origins,
    // Foundry events and stale previews cannot be written through Replace.
    pub fn replace_dialogue(
        &self,
        scope: Option<Uuid>,
        changes: &[quill_core::replace::Change],
    ) -> StorageResult<()> {
        if changes.is_empty() {
            return Ok(());
        }
        let data = match scope {
            Some(session) => self.load_session_view(session)?,
            None => self.load_view()?,
        };
        let visible: BTreeMap<_, _> = data
            .display_rows(scope)
            .filter(|line| line.foundry.is_none() && !data.binned.contains(&line.id))
            .map(|line| ((line.session, line.id), line))
            .collect();
        let mut batches = BTreeMap::<Uuid, Vec<_>>::new();
        for change in changes {
            let line = visible
                .get(&(change.session, change.id))
                .filter(|line| line.text == change.before)
                .ok_or_else(|| {
                    io::Error::other(crate::i18n::tr(
                        "The transcript changed. Reopen Find and Replace before continuing.",
                    ))
                })?;
            batches
                .entry(change.session)
                .or_default()
                .push((*line, &change.after));
        }
        // Check every feed before appending, and use the ordinary revision
        // group format for per-session undo of Replace All.
        let mut writes = Vec::new();
        for (session, batch) in batches {
            let feed = Feed::open(self, session)?;
            feed.read_cursor()?;
            writes.push((feed, batch));
        }
        for (mut feed, batch) in writes {
            let group = (batch.len() > 1).then(Uuid::new_v4);
            for (line, after) in batch {
                if !feed.contains(line.id) {
                    feed.speech(line, now())?;
                }
                feed.correct_group(
                    line.id,
                    json!({"text":after,"edit_source":"Find and Replace"}),
                    group,
                )?;
            }
            feed.publish_due(now())?;
        }
        Ok(())
    }

    pub fn resolve_local_review(
        &self,
        line: &Line,
        suggestion: &quill_core::review::Suggestion,
        accept: bool,
    ) -> StorageResult<()> {
        let _edit = archive::session_edit(&self.folder, line.session)?;
        let mut entry = line.review_entry();
        let replacement = suggestion.verify(&self.folder, &entry)?;
        if accept {
            self.correct(
                line,
                json!({"text":replacement, "edit_source":"Local review"}),
            )?;
            entry.text = replacement.to_owned();
        }
        quill_core::review::mark(&self.folder, &entry)?;
        suggestion.record_feedback(&self.folder, accept)
    }

    pub fn correct(&self, line: &Line, changes: Value) -> StorageResult<()> {
        self.correct_entry(line, changes).map(|_| ())
    }

    /// Apply a single-entry correction, returning the revision for editor shortcuts.
    ///
    /// # Errors
    /// Rejects Foundry events and reports journal or publication failures.
    pub fn correct_entry(&self, line: &Line, changes: Value) -> StorageResult<Option<Revision>> {
        if changes.as_object().is_none_or(|fields| fields.is_empty()) {
            return Ok(None);
        }
        if line.foundry.is_some() {
            return Err(
                io::Error::other(crate::i18n::tr("Foundry events cannot be edited.")).into(),
            );
        }
        let mut feed = Feed::open(self, line.session)?;
        if !feed.contains(line.id) {
            feed.speech(line, now())?;
        }
        let revision = feed.revision(line.session, line.id)?;
        feed.correct(line.id, changes)?;
        feed.publish_due(now())?;
        Ok(Some(revision))
    }

    /// Apply one field to a turn with a single journal read and publication.
    /// Return one undo step for all the affected entries.
    ///
    /// # Errors
    /// Rejects Foundry events and reports journal or publication failures.
    pub fn correct_many(
        &self,
        session: Uuid,
        lines: &[&Line],
        changes: Value,
    ) -> StorageResult<Option<Revision>> {
        let Some((last, rest)) = lines.split_last() else {
            return Ok(None);
        };
        if rest.is_empty() {
            return self.correct_entry(last, changes);
        }
        if lines.iter().any(|line| line.foundry.is_some()) {
            return Err(
                io::Error::other(crate::i18n::tr("Foundry events cannot be edited.")).into(),
            );
        }
        let mut feed = Feed::open(self, session)?;
        let start = feed.entries.len();
        let group = Some(Uuid::new_v4());
        // The journal owns each patch. Move the original into the final row
        // so a single edit needs no clone.
        let mut correct = |line: &Line, patch| -> StorageResult<()> {
            if !feed.contains(line.id) {
                feed.speech(line, now())?;
            }
            feed.correct_group(line.id, patch, group)
        };
        for line in rest {
            correct(line, changes.clone())?;
        }
        correct(last, changes)?;
        let edit = feed.turn_revision(session, lines[0].id, start)?;
        feed.publish_due(now())?;
        Ok(Some(edit))
    }

    /// Reverse a group as one new, keyboard-reversible correction.
    ///
    /// # Errors
    /// Rejects stale, missing or binned rows and reports journal and publication errors.
    pub fn undo_group(&self, session: Uuid, group: Uuid, redo: bool) -> StorageResult<Revision> {
        let mut feed = Feed::open(self, session)?;
        let actions = quill_core::revisions::undo_group(&self.folder, session, group)?;
        let anchor = actions[0].id;
        let start = feed.entries.len();
        let new_group = Uuid::new_v4();
        for action in actions {
            let source = if redo { "Redo group" } else { "Undo group" };
            let patch = json!({(action.field): action.value, "edit_source": source});
            feed.correct_group(action.id, patch, Some(new_group))?;
        }
        let revision = feed.turn_revision(session, anchor, start)?;
        feed.publish_due(now())?;
        Ok(revision)
    }

    pub fn recover_feeds(&self) -> StorageResult<Vec<Uuid>> {
        let mut pending = Vec::new();
        for package in archive::list_packages(&self.folder)? {
            if package.join("feed-journal.jsonl").is_file()
                && let Some(id) = package
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .and_then(|name| name.parse().ok())
            {
                // A writer may append between reading the journal and
                // comparing the published prefix. Recheck discrepancies and
                // report persistent conflicts on the serialized writer path.
                let complete =
                    publication::complete(&package.join("feed-journal.jsonl"), &self.feed_path(id))
                        .unwrap_or(false);
                if !complete {
                    pending.push(id);
                }
            }
        }
        Ok(pending)
    }

    pub fn export_zip(
        &self,
        destination: PathBuf,
        transcript: &Transcript,
        selected: Option<Uuid>,
        campaign: campaigns::Campaign,
        references: &quill_core::references::Library,
    ) -> StorageResult<()> {
        let mut notes = Vec::new();
        for session in transcript
            .sessions
            .iter()
            .filter(|s| selected.is_none_or(|id| id == s.id))
        {
            let lines: Vec<_> = transcript
                .lines
                .iter()
                .filter(|line| line.session == session.id && !transcript.binned.contains(&line.id))
                .collect();
            notes.push(Note {
                id: session.id,
                markdown: markdown(&campaign.name, &lines, &transcript.highlights, references),
            });
        }
        transfer::export_with_encoder(
            Export {
                destination,
                folder: self.folder.clone(),
                campaign,
                notes,
            },
            |input, output, codec| Ok(crate::media::encode(input, output, codec, false).is_ok()),
        )
    }
}

pub fn markdown(
    title: &str,
    lines: &[&Line],
    highlights: &[(Uuid, Highlight)],
    references: &quill_core::references::Library,
) -> String {
    let mut result = format!("# {}\n\n", markdown_text(title));
    let known: BTreeMap<_, _> = lines.iter().map(|line| (line.id, *line)).collect();
    let highlights: Vec<_> = highlights
        .iter()
        .filter(|(_, h)| !h.local_only)
        .filter_map(|(session, h)| {
            let line = known.get(&h.line)?;
            if line.session != *session {
                return None;
            }
            // A stale quote may contain text since corrected or redacted.
            let quote = h.bytes(line).map(|range| &line.text[range]);
            let note = h.shared_note.as_deref();
            (quote.is_some() || note.is_some()).then_some((quote, note))
        })
        .collect();
    if !highlights.is_empty() {
        result.push_str("## Highlights\n\n");
        for (quote, note) in highlights {
            if let Some(quote) = quote {
                for line in quote.lines() {
                    result.push_str(&format!("> {}\n", markdown_text(line)));
                }
                result.push('\n');
            }
            if let Some(note) = note {
                for line in note.lines() {
                    result.push_str(&format!("{}\n", markdown_text(line)));
                }
                result.push('\n');
            }
        }
    }
    let mut cited = BTreeMap::new();
    let mut session = None;
    for line in lines {
        if session != Some(line.session) {
            result.push_str(&format!(
                "## {}\n\n",
                local(line.session_start).strftime("%e %b %Y · %H:%M:%S")
            ));
            session = Some(line.session);
        }
        let speaker = line.actor.as_ref().map_or_else(
            || line.speaker.clone(),
            |actor| format!("{} as {actor}", line.speaker),
        );
        let links = references
            .matches(&line.text)
            .into_iter()
            .filter_map(|citation| {
                let (document, section) = references.get(&citation)?;
                let heading = markdown_text(&format!("{} · {}", document.title, section.heading));
                let link = format!("[[#{heading}|{}]]", markdown_text(section.label()));
                cited.insert(heading, section.preview());
                Some(link)
            })
            .collect::<Vec<_>>();
        result.push_str(&format!(
            "**{} · {}** ({})\n\n{}{}\n\n",
            clock(line.time),
            markdown_text(&speaker),
            markdown_text(&line.source),
            markdown_text(&line.text),
            if links.is_empty() {
                String::new()
            } else {
                format!(" · {}", links.join(" · "))
            }
        ));
    }
    if !cited.is_empty() {
        result.push_str("## References\n\n");
    }
    for (heading, excerpt) in cited {
        result.push_str(&format!(
            "### {heading}\n\n> {}\n\n",
            markdown_text(&excerpt)
        ));
    }
    result
}

fn markdown_text(text: &str) -> String {
    let mut escaped = String::new();
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            _ => {
                if "\\`*_{}[]~%|#$=".contains(character) {
                    escaped.push('\\');
                }
                escaped.push(character);
            }
        }
    }
    escaped
}

#[derive(Deserialize, Serialize)]
struct JournalEntry<Record = Value> {
    #[serde(rename = "lineID")]
    line_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<Line>,
    record: Record,
    #[serde(rename = "editGroup", skip_serializing_if = "Option::is_none")]
    edit_group: Option<Uuid>,
    #[serde(rename = "publishAt")]
    publish_at: f64,
}

type FeedStamp = [(u64, SystemTime); 2];

/// One active writer. Keep the cursor between speech packets and publication
/// ticks, but reopen if an edit, insert, or recovery touched either file.
#[derive(Default)]
pub struct LiveWriter(Option<(Feed, FeedStamp)>);

impl LiveWriter {
    pub fn update<T>(
        &mut self,
        library: &Library,
        session: Uuid,
        action: impl FnOnce(&mut Feed) -> StorageResult<T>,
    ) -> StorageResult<T> {
        let mut feed = match self.0.take() {
            Some((feed, stamp))
                if feed.output == library.feed_path(session) && feed.stamp() == Some(stamp) =>
            {
                feed
            }
            _ => Feed::open(library, session)?,
        };
        let result = action(&mut feed)?;
        if let Some(stamp) = feed.stamp() {
            self.0 = Some((feed, stamp));
        }
        Ok(result)
    }
}

pub struct Feed {
    _edit: Option<archive::SessionEdit>,
    library: Library,
    journal: PathBuf,
    output: PathBuf,
    entries: Vec<JournalEntry>,
    references: BTreeMap<Uuid, usize>,
    manual_ids: BTreeMap<Uuid, u64>,
    next_manual: u64,
    cursor: Option<(usize, usize)>,
}

fn speech_record(seq: usize, line: &Line) -> Value {
    let start = ((line.time - line.session_start) * 1000.).round().max(0.) as u64;
    let end = start.saturating_add(line.duration_ms.unwrap_or(0));
    let mut record = if let Some(event) = &line.foundry {
        json!({"seq":seq,"type":"foundry","start_ms":start,"foundry":event})
    } else {
        json!({"seq":seq,"type":"speech","start_ms":start,"end_ms":end,"speaker":line.speaker,"actor":line.actor,"text":line.text})
    };
    if line.foundry.is_none() && !default_tag(&line.tag) {
        record["tag"] = json!(line.tag);
    }
    if !line.words.is_empty() {
        record["words"] = json!(line.words);
    }
    if let Some(durations) = line
        .speaker_durations_ms
        .as_ref()
        .filter(|durations| durations.len() > 1)
    {
        record["speaker_durations_ms"] = json!(durations);
    }
    if let Some(session) = line.audio_session_id.filter(|id| *id != line.session) {
        record["audio_session_id"] = json!(session);
    }
    if let Some(offset) = line.recording_offset {
        record["recording_offset_ms"] = json!((offset * 1000.).round() as u64);
    }
    record
}

fn encoded(record: &impl Serialize) -> StorageResult<Vec<u8>> {
    let mut bytes = serde_json::to_vec(record)?;
    bytes.push(b'\n');
    Ok(bytes)
}

impl Feed {
    /// Build a fresh, unpublished staging directory in one pass. Recovered
    /// entries are snapshots and cannot reconstruct historical corrections.
    pub(crate) fn stage_recovered(
        library: &Library,
        session: Uuid,
        rows: impl Iterator<Item = StorageResult<Line>>,
    ) -> StorageResult<()> {
        use std::io::Write;
        let package = library.package(session)?;
        let mut feed = std::io::BufWriter::new(fs::File::create_new(library.feed_path(session))?);
        let mut journal =
            std::io::BufWriter::new(fs::File::create_new(package.join("feed-journal.jsonl"))?);
        for (index, row) in rows.enumerate() {
            let line = row?;
            if line.session != session {
                return Err(io::Error::other("Invalid session").into());
            }
            let record = speech_record(index + 1, &line);
            feed.write_all(&encoded(&record)?)?;
            journal.write_all(&encoded(&JournalEntry {
                line_id: line.id,
                record,
                line: Some(line),
                edit_group: None,
                publish_at: 0.,
            })?)?;
        }
        for mut output in [feed, journal] {
            output.flush()?;
            output.get_ref().sync_all()?;
        }
        Ok(())
    }

    fn stamp(&self) -> Option<FeedStamp> {
        let metadata = |path: &Path| {
            let meta = fs::metadata(path).ok()?;
            Some((meta.len(), meta.modified().ok()?))
        };
        Some([metadata(&self.journal)?, metadata(&self.output)?])
    }

    pub fn contains(&self, id: Uuid) -> bool {
        self.references.contains_key(&id)
    }

    pub fn open(library: &Library, id: Uuid) -> StorageResult<Self> {
        let edit = archive::session_edit(&library.folder, id)?;
        let journal = library.package(id)?.join("feed-journal.jsonl");
        let mut feed = Self::read(library, id, journal)?;
        feed._edit = Some(edit);
        Ok(feed)
    }

    fn decode(bytes: &[u8]) -> StorageResult<Vec<JournalEntry>> {
        let mut entries = Vec::new();
        for chunk in bytes.split_inclusive(|&b| b == b'\n') {
            if chunk.len() > 1 && chunk.ends_with(b"\n") {
                entries.push(serde_json::from_slice(chunk)?);
            }
        }
        Ok(entries)
    }

    fn read(library: &Library, id: Uuid, journal: PathBuf) -> StorageResult<Self> {
        let output = library.feed_path(id);
        let entries = match fs::read(&journal) {
            Ok(bytes) => Self::decode(&bytes)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        let mut references = BTreeMap::new();
        let mut manual_ids = BTreeMap::new();
        for (index, entry) in entries.iter().enumerate() {
            let manual = entry.record["manual"].as_u64();
            if matches!(entry.record["type"].as_str(), Some("speech" | "foundry"))
                || manual.is_some()
            {
                references.insert(entry.line_id, index + 1);
            }
            if let Some(manual) = manual {
                manual_ids.insert(entry.line_id, manual);
            }
        }
        let next_manual = manual_ids.values().copied().max().unwrap_or(0) + 1;
        // Carry over any earlier journal-backed records when present. A missing
        // public feed is recreated from the journal without touching other copies.
        Ok(Self {
            library: library.clone(),
            _edit: None,
            journal,
            output,
            entries,
            references,
            manual_ids,
            next_manual,
            cursor: None,
        })
    }

    pub fn insert(&mut self, line: &Line, anchor: Uuid, publish_at: f64) -> StorageResult<()> {
        let seq = self.entries.len() + 1;
        let manual = self.next_manual;
        self.add(self.insertion(line, anchor, publish_at, seq)?)?;
        self.references.insert(line.id, seq);
        self.manual_ids.insert(line.id, manual);
        self.next_manual += 1;
        Ok(())
    }

    fn insertion(
        &self,
        line: &Line,
        anchor: Uuid,
        publish_at: f64,
        seq: usize,
    ) -> StorageResult<JournalEntry> {
        let line = &*self.library.timed_line(line)?;
        let anchor_seq = self.references.get(&anchor).ok_or_else(|| {
            io::Error::other(crate::i18n::tr(
                "The preceding entry is missing from the feed",
            ))
        })?;
        let (after, after_type) = self
            .manual_ids
            .get(&anchor)
            .map_or((*anchor_seq as u64, "seq"), |&manual| (manual, "manual"));
        let manual = self.next_manual;
        let mut record = json!({"seq":seq,"type":"correction","after":after,"after_type":after_type,
            "manual":manual,"speaker":line.speaker,"actor":line.actor,"text":line.text});
        if let Some(id) = line.audio_session_id {
            record["audio_session_id"] = json!(id);
        }
        if let Some(offset) = line.recording_offset {
            record["recording_offset_ms"] = json!((offset * 1000.).round() as u64);
        }
        if !default_tag(&line.tag) {
            record["tag"] = json!(line.tag);
        }
        if !line.words.is_empty() {
            record["words"] = json!(line.words);
        }
        Ok(JournalEntry {
            line_id: line.id,
            line: Some(line.clone()),
            record,
            edit_group: None,
            publish_at,
        })
    }

    // After interruption the journal may contain the speech but not yet
    // its automatic attribution. Respect subsequent manual speaker edits.
    pub(crate) fn resume_speech(
        &mut self,
        line: &Line,
        dominant: Option<&str>,
    ) -> StorageResult<()> {
        self.speech(line, 0.)?;
        if let Some(speaker) = dominant
            && !self.entries.iter().rev().any(|entry| {
                entry.line_id == line.id
                    && entry.record["type"] == "correction"
                    && entry.record.get("speaker").is_some()
            })
        {
            let source = if line.source == "Discord" {
                "Discord activity"
            } else {
                "Table activity"
            };
            self.correct(line.id, json!({"speaker":speaker,"edit_source": source}))?;
        }
        Ok(())
    }

    pub fn speech(&mut self, line: &Line, publish_at: f64) -> StorageResult<()> {
        if self.references.contains_key(&line.id) {
            return Ok(());
        }
        let line = &*self.library.timed_line(line)?;
        let seq = self.entries.len() + 1;
        let entry = JournalEntry {
            line_id: line.id,
            line: Some(line.clone()),
            record: speech_record(seq, line),
            edit_group: None,
            publish_at,
        };
        self.add(entry)?;
        self.references.insert(line.id, seq);
        Ok(())
    }

    pub fn correct(&mut self, line_id: Uuid, changes: Value) -> StorageResult<()> {
        self.correct_group(line_id, changes, None)
    }

    fn correct_group(
        &mut self,
        line_id: Uuid,
        mut changes: Value,
        edit_group: Option<Uuid>,
    ) -> StorageResult<()> {
        let reference = self.references.get(&line_id).ok_or_else(|| {
            io::Error::other(crate::i18n::tr("Original speech record is missing"))
        })?;
        if self.entries[*reference - 1].record["type"] == "foundry" {
            return Err(
                io::Error::other(crate::i18n::tr("Foundry events cannot be corrected.")).into(),
            );
        }
        changes["seq"] = json!(self.entries.len() + 1);
        changes["ref"] = json!(reference);
        changes["type"] = json!("correction");
        self.add(JournalEntry {
            line_id,
            line: None,
            record: changes,
            edit_group,
            publish_at: now(),
        })
    }

    fn add(&mut self, entry: JournalEntry) -> StorageResult<()> {
        archive::append(&self.journal, &encoded(&entry)?, true)?;
        self.entries.push(entry);
        Ok(())
    }

    fn read_cursor(&self) -> StorageResult<(usize, usize)> {
        let bytes = match fs::read(&self.output) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((0, 0)),
            Err(error) => return Err(error.into()),
        };
        Self::cursor_for(&self.entries, &bytes)
    }

    fn cursor_for(entries: &[JournalEntry], bytes: &[u8]) -> StorageResult<(usize, usize)> {
        let mut chunks = bytes.split_inclusive(|byte| *byte == b'\n');
        let mut seen = 0;
        for chunk in chunks.by_ref() {
            let entry = entries.get(seen).ok_or_else(|| {
                io::Error::other(crate::i18n::tr("JSONL contains unexpected records"))
            })?;
            if chunk.ends_with(b"\n") {
                if serde_json::from_slice::<Value>(chunk)? != entry.record {
                    return Err(io::Error::other(crate::i18n::tr(
                        "JSONL differs from the session journal",
                    ))
                    .into());
                }
                seen += 1;
            } else if encoded(&entry.record)?.starts_with(chunk) {
                return Ok((seen, chunk.len()));
            } else {
                return Err(io::Error::other(crate::i18n::tr(
                    "JSONL contains an unexpected partial record",
                ))
                .into());
            }
        }
        Ok((seen, 0))
    }

    pub fn pending(&self) -> bool {
        self.cursor
            .is_some_and(|(published, _)| published < self.entries.len())
    }

    pub fn publish_due(&mut self, at: f64) -> StorageResult<()> {
        let (first, partial) = match self.cursor {
            Some(cursor) => cursor,
            None => self.read_cursor()?,
        };
        let (bytes, next) = Self::suffix(&self.entries, (first, partial), at)?;
        if !bytes.is_empty() {
            self.cursor = None;
            archive::append(&self.output, &bytes, false)?;
        }
        self.cursor = Some(next);
        Ok(())
    }

    fn suffix(
        entries: &[JournalEntry],
        (first, partial): (usize, usize),
        at: f64,
    ) -> StorageResult<(Vec<u8>, (usize, usize))> {
        let mut next = first;
        let mut bytes = Vec::new();
        while let Some(entry) = entries.get(next).filter(|entry| entry.publish_at <= at) {
            let line = encoded(&entry.record)?;
            bytes.extend_from_slice(&line[if next == first { partial } else { 0 }..]);
            next += 1;
        }
        Ok((bytes, (next, if next == first { partial } else { 0 })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_theme_preserves_both_modes_and_loads_legacy_preferences() -> StorageResult<()> {
        let mut settings = Settings::decode(json!({"colourTheme":"Solarized"}))?;
        assert_eq!(settings.colour_theme, "Solarized");
        assert_eq!(settings.custom_theme, CustomTheme::default());
        settings.colour_theme = "Custom".into();
        settings.custom_theme.dark[0] = 0x061524;
        settings.custom_theme.light[3] = 0x005124;
        let restored = Settings::decode(serde_json::to_value(&settings)?)?;
        assert_eq!(restored.colour_theme, "Custom");
        assert_eq!(restored.custom_theme, settings.custom_theme);
        Ok(())
    }

    #[test]
    fn mcp_default_and_migration_do_not_start_a_disabled_listener() -> StorageResult<()> {
        for old in [Value::Null, json!({}), json!({"mcpPort":0})] {
            let settings = Settings::decode(old)?;
            assert_eq!(settings.mcp_port, 8800);
            assert_eq!(settings.listener_port(), 0);
        }
        let saved = Settings::decode(
            json!({"mcpPort":8080,"mcpEnabled":false,"localPorts":{"ollama":11435,"llama.cpp":8081,"vllm":8001}}),
        )?;
        let restored = Settings::decode(serde_json::to_value(saved)?)?;
        assert_eq!(restored.mcp_port, 8080);
        assert_eq!(restored.listener_port(), 0);
        assert_eq!(restored.local_ports["ollama"], 11435);
        assert_eq!(restored.local_ports["llama.cpp"], 8081);
        assert_eq!(restored.local_ports["vllm"], 8001);
        let mut settings = Settings::decode(json!({"mcpPort":8765}))?;
        assert_eq!(settings.listener_port(), 8765);
        settings.mcp_enabled = false;
        let mut restored = Settings::decode(serde_json::to_value(settings)?)?;
        assert_eq!(restored.mcp_port, 8765);
        assert_eq!(restored.listener_port(), 0);
        restored.mcp_enabled = true;
        restored.set_mcp_port(0);
        assert_eq!(restored.listener_port(), 0);
        assert_eq!(restored.mcp_port, 8800);
        Ok(())
    }

    #[test]
    fn new_vault_session_uses_reverse_picker_order_before_first_line() {
        let start = now();
        let item = |time, merged_name| Session {
            id: Uuid::new_v4(),
            start: time,
            latest: time,
            merged_name,
            custom_name: None,
            read_only: false,
        };
        let items = [
            item(start, Some("Merged".into())),
            item(start - 86400., None),
        ];
        assert_eq!(
            Session::vault_position(&items, Uuid::new_v4(), Some(start)),
            Some((2, start))
        );
        assert_eq!(
            Session::vault_position(&items, items[1].id, None),
            Some((1, items[1].start))
        );
    }

    #[test]
    fn remembered_sessions_are_local_to_each_campaign_and_clearable() -> StorageResult<()> {
        let mut settings: Settings = serde_json::from_value(json!({}))?;
        let (a, b, session) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        assert!(settings.remember_session(a, Some(session)));
        assert!(!settings.remember_session(a, Some(session)));
        let mut loaded: Settings =
            serde_json::from_value(serde_json::to_value(settings.device_settings().as_ref())?)?;
        assert_eq!(loaded.last_sessions.get(&a), Some(&session));
        assert!(!loaded.last_sessions.contains_key(&b));
        assert!(loaded.remember_session(a, None));
        assert!(!loaded.remember_session(a, None));
        assert!(loaded.last_sessions.is_empty());
        Ok(())
    }

    #[test]
    fn vault_changes_target_the_edited_campaign() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());
        let mut settings = Settings {
            last_campaign: Some(a),
            ..Default::default()
        };
        for id in [a, b] {
            let folder = root.path().join(id.to_string());
            fs::create_dir(&folder)?;
            let choice =
                settings.validate_vault(Some(id), folder.to_str().expect("UTF-8 fixture path"))?;
            settings.set_vault(id, choice);
        }
        let mut loaded: Settings = serde_json::from_value(serde_json::to_value(settings)?)?;
        assert_ne!(loaded.whisper_vaults[&a], loaded.whisper_vaults[&b]);
        assert!(loaded.validate_vault(Some(b), "relative").is_err());
        loaded.set_vault(b, loaded.validate_vault(Some(b), "")?);
        assert!(!loaded.whisper_vaults.contains_key(&b));
        assert_eq!(
            loaded.whisper_vaults[&a],
            root.path().canonicalize()?.join(a.to_string())
        );
        assert_eq!(loaded.last_campaign, Some(a));
        Ok(())
    }

    #[test]
    fn whisper_presets_follow_the_package_but_custom_files_keep_their_paths() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let mut settings: Settings = serde_json::from_value(json!({
            "model": "old/medium.bin", "modelPreset":"Medium",
            "reviewModel":"old/turbo.bin", "reviewModelPreset":"Turbo"
        }))?;
        let installed = |model: &quill_core::models::Model| Some(dir.path().join(&model.file));
        settings.resolve_presets(installed);
        let presets = quill_core::models::presets();
        assert_eq!(settings.model, dir.path().join(&presets[1].file));
        assert_eq!(settings.review_model(), dir.path().join(&presets[2].file));
        let custom = dir.path().join(&presets[3].file);
        fs::write(&custom, b"custom")?;
        let mut legacy: Settings = serde_json::from_value(json!({"model":custom}))?;
        legacy.resolve_presets(|_| Some(dir.path().join("other.bin")));
        assert_eq!(legacy.model, custom);
        assert_eq!(legacy.review_model(), custom);
        Ok(())
    }

    #[test]
    fn notes_use_utf16_and_only_relocate_unambiguous_quotes() {
        let mut entry = line(Uuid::new_v4());
        entry.text = "🦜aaa".into();
        let note: Highlight = serde_json::from_value(json!({
            "lineID":entry.id, "id":Uuid::new_v4(), "location":3,"length":2,"quote":"aa"
        }))
        .expect("legacy highlight");
        assert_eq!(note.colour, None);
        assert_eq!(note.note, None);
        assert_eq!(note.bytes(&entry), Some(5..7));
        entry.text = "edited aaa".into();
        assert_eq!(note.bytes(&entry), None);
        entry.text = "edited aa".into();
        assert_eq!(note.bytes(&entry), Some(7..9));
    }

    #[test]
    fn old_dialogue_preference_and_zoom_limits() {
        let mut old: Settings =
            serde_json::from_value(json!({"largeDialogue":true})).expect("legacy settings");
        assert_eq!(old.interface_percent(), 100);
        old.interface_zoom = 500;
        assert_eq!(old.interface_percent(), 130);
        assert_eq!(old.dialogue_zoom(), 135);
        assert!(!old.large_classification_targets);
        old.transcript_zoom = Some(10);
        assert_eq!(old.dialogue_zoom(), 75);
        old.transcript_zoom = Some(500);
        assert_eq!(old.dialogue_zoom(), 200);
        assert_eq!(Settings::default().dialogue_zoom(), 100);
    }

    fn line(session: Uuid) -> Line {
        Line {
            id: Uuid::new_v4(),
            session,
            session_start: 100.,
            time: 103.25,
            speaker: "Cameron / You".into(),
            source: "Discord".into(),
            foundry: None,
            text: "Article 23.5".into(),
            duration_ms: Some(950),
            actor: None,
            original_text: None,
            speaker_durations_ms: Some(BTreeMap::from([
                ("Cameron".into(), 630),
                ("You".into(), 290),
            ])),
            audio_session_id: None,
            recording_offset: None,
            origin_line_id: None,
            words: Vec::new(),
            tag: quill_core::classification::unclassified(),
            indexed_confidence: None,
            absorbed_ids: Vec::new(),
        }
    }

    #[test]
    fn approval_can_save_a_coloured_note_without_changing_the_feed() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let session = Uuid::new_v4();
        let mut row = line(session);
        row.text = "🌙 High tide".into();
        let mut feed = Feed::open(&library, session)?;
        feed.speech(&row, 0.)?;
        feed.publish_due(now())?;
        let path = library.feed_path(session);
        let original = fs::read(&path)?;
        library.add_coloured_highlight(&row, 3..12, Some(6), Some("Check at dawn"))?;
        library.add_highlight(&row, 3..12)?;
        let data = library.load(false)?;
        assert_eq!(data.highlights.len(), 1);
        let mark = &data.highlights[0].1;
        assert_eq!(mark.quote.as_deref(), Some("High tide"));
        assert_eq!(mark.colour, Some(6));
        assert_eq!(mark.note.as_deref(), Some("Check at dawn"));
        assert_eq!(fs::read(path)?, original);
        Ok(())
    }

    #[test]
    fn timed_speech_reopens_partial_feeds_and_drops_stale_words() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let session = Uuid::new_v4();
        let mut row = line(session);
        row.text = "Hello!".into();
        row.words.push(quill_core::timing::Word {
            alternatives: Vec::new(),
            corrected: false,
            text: row.text.clone(),
            start_ms: 50,
            end_ms: 920,
            confidence: 0.741_239_5,
        });
        let mut feed = Feed::open(&library, session)?;
        feed.speech(&row, 0.)?;
        feed.publish_due(now())?;
        let path = library.feed_path(session);
        let original = fs::read(&path)?;
        let record: Value = serde_json::from_slice(&original)?;
        assert_eq!(record["words"][0]["start_ms"], 50);
        fs::write(&path, &original[..original.len() - 3])?;
        Feed::open(&library, session)?.publish_due(now())?;
        assert_eq!(fs::read(path)?, original);
        library.correct(&row, json!({"actor":"Captain"}))?;
        assert_eq!(library.load(false)?.lines[0].words, row.words);
        library.correct(&row, json!({"text":"Hello there!"}))?;
        assert!(library.load(false)?.lines[0].words.is_empty());
        Ok(())
    }

    #[test]
    fn replace_validates_scope_and_supports_batch_undo() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let session = Uuid::new_v4();
        let mut a = line(session);
        a.text = "A spell and a spell.".into();
        let mut b = line(session);
        b.text = "Spell.".into();
        b.time += 2.;
        let mut feed = Feed::open(&library, session)?;
        feed.speech(&a, 0.)?;
        feed.speech(&b, 0.)?;
        feed.publish_due(now())?;
        let path = library.feed_path(session);
        let before = fs::read(&path)?;
        let matches = quill_core::replace::Matches::scan(
            [&a, &b]
                .into_iter()
                .map(|row| (row.session, row.id, row.text.as_str())),
            "spell",
            false,
        )?;
        let changes = matches.changes(None, "rune")?;
        assert!(
            library
                .replace_dialogue(Some(Uuid::new_v4()), &changes)
                .is_err()
        );
        library.set_line_bin(&b, true)?;
        assert!(library.replace_dialogue(None, &changes).is_err());
        library.set_line_bin(&b, false)?;
        assert_eq!(fs::read(&path)?, before);
        library.replace_dialogue(Some(session), &changes)?;
        let edited = fs::read(&path)?;
        assert!(edited.starts_with(&before));
        assert_eq!(edited.iter().filter(|&&b| b == b'\n').count(), 4);
        assert!(library.replace_dialogue(Some(session), &changes).is_err());
        let lines = library.load(false)?.lines;
        assert_eq!(lines[0].text, "A rune and a rune.");
        assert_eq!(lines[1].text, "rune.");
        let batch = quill_core::revisions::history(&library.folder, session, a.id)?
            .last()
            .expect("nonempty history")
            .batch
            .expect("grouped edit");
        library.undo_group(session, batch, false)?;
        let restored = library.load(false)?.lines;
        assert_eq!(restored[0].text, a.text);
        assert_eq!(restored[1].text, b.text);
        Ok(())
    }

    #[test]
    fn local_review_accepts_one_text_correction_or_keeps_the_original_feed() -> StorageResult<()> {
        use quill_core::{references, review};
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        for accept in [true, false] {
            let session = Uuid::new_v4();
            let mut row = line(session);
            row.text = "Ask Cameros.".into();
            let mut feed = Feed::open(&library, session)?;
            feed.speech(&row, 0.)?;
            feed.publish_due(now())?;
            let scan = |row: &Line| {
                review::scan(
                    &library.folder,
                    &[row.review_entry()],
                    &["Cameron".into()],
                    &[],
                    &references::Library::new(vec![]),
                )
            };
            let findings = scan(&row)?;
            let suggestion = findings[0].suggestion.as_ref().expect("review suggestion");
            let path = library.feed_path(session);
            let before = fs::read(&path)?;
            library.set_line_bin(&row, true)?;
            assert!(
                library
                    .resolve_local_review(&row, suggestion, accept)
                    .is_err()
            );
            library.set_line_bin(&row, false)?;
            library.resolve_local_review(&row, suggestion, accept)?;
            let after = fs::read(&path)?;
            if accept {
                assert!(after.starts_with(&before));
                let correction: Value = serde_json::from_slice(&after[before.len()..])?;
                assert_eq!(
                    correction,
                    json!({"type":"correction","ref":1,"seq":2,
                    "text":"Ask Cameron.","edit_source":"Local review"})
                );
                assert!(
                    library
                        .resolve_local_review(&row, suggestion, true)
                        .is_err()
                );
                row.text = "Ask Cameron.".into();
            } else {
                assert_eq!(after, before);
            }
            assert!(scan(&row)?.is_empty());
        }
        Ok(())
    }

    #[test]
    fn local_review_learned_spelling_needs_consent_and_dismissal_weakens_it() -> StorageResult<()> {
        use quill_core::review::{self, learning};
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let folder = &library.folder;
        let mut memory = learning::Memory::default();
        memory.enabled = true;
        memory.save(folder)?;
        for _ in 0..2 {
            learning::record_edit(folder, Uuid::new_v4(), Uuid::new_v4(), "Lock", "Lark")?;
        }
        for accept in [true, false] {
            let session = Uuid::new_v4();
            let mut row = line(session);
            row.speaker = "You".into();
            row.text = "Ask Lock.".into();
            let mut feed = Feed::open(&library, session)?;
            feed.speech(&row, 0.)?;
            feed.publish_due(now())?;
            let path = library.feed_path(session);
            let before = fs::read(&path)?;
            let findings =
                review::scan(folder, &[row.review_entry()], &[], &[], &Default::default())?;
            let suggestion = findings[0].suggestion.as_ref().expect("learned spelling");
            assert_eq!(fs::read(&path)?, before);
            library.resolve_local_review(&row, suggestion, accept)?;
            let after = fs::read(&path)?;
            if accept {
                assert!(after.starts_with(&before));
                let correction: Value = serde_json::from_slice(&after[before.len()..])?;
                assert_eq!(
                    correction,
                    json!({"type":"correction","ref":1,"seq":2,
                    "text":"Ask Lark.","edit_source":"Local review"})
                );
            } else {
                assert_eq!(after, before);
            }
            let rules = learning::Memory::load(folder)?.rules();
            assert_eq!(rules[0].edits, 2);
            assert_eq!(rules[0].accepted, 1);
            assert_eq!(rules[0].rejections, usize::from(!accept));
            assert_eq!(rules[0].active, accept);
        }
        Ok(())
    }

    #[test]
    fn completed_lock_protects_edits_but_keeps_playback_search_and_export_reads()
    -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let lib = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let id = Uuid::new_v4();
        let row = line(id);
        {
            let mut feed = Feed::open(&lib, id)?;
            feed.speech(&row, 0.)?;
            feed.publish_due(now())?;
            assert!(archive::set_session_locked(&lib.folder, id, true).is_err());
        }
        lib.add_highlight(&row, 0..1)?;
        let before = fs::read(lib.feed_path(id))?;
        archive::set_session_locked(&lib.folder, id, true)?;
        assert!(lib.open_timeline(|_| {})?.sessions[0].read_only);
        assert_eq!(lib.load(false)?.lines[0].text, row.text);
        let view = lib.load_session_view(id)?;
        assert_eq!(view.display_rows(Some(id)).count(), 1);
        assert!(lib.correct(&row, json!({"text":"Change"})).is_err());
        assert!(
            lib.correct_many(id, &[&row, &row], json!({"tag":"table"}))
                .is_err()
        );
        assert!(lib.remove_highlight(id, view.highlights[0].1.id).is_err());
        assert!(lib.set_line_bin(&row, true).is_err());
        assert!(archive::rename_session(&lib.folder, id, "Edited").is_err());
        assert!(archive::move_session(&lib.folder, id, true).is_err());
        assert!(quill_core::review::mark(&lib.folder, &row.review_entry()).is_err());
        assert!(quill_core::actors::state(&lib.folder, Some(id), None, "add", "Mira", "").is_err());
        assert!(archive::session_edits(&lib.folder, [Uuid::new_v4(), id]).is_err());
        assert_eq!(before, fs::read(lib.feed_path(id))?);
        archive::set_session_locked(&lib.folder, id, false)?;
        lib.correct(&row, json!({"text":"Edited"}))?;
        assert_eq!(lib.load_session_view(id)?.lines[0].text, "Edited");
        lib.set_line_bin(&row, true)?;
        archive::set_session_locked(&lib.folder, id, true)?;
        assert!(archive::empty_bin(&lib.folder).is_err());
        assert!(lib.load_session_view(id)?.binned.contains(&row.id));
        Ok(())
    }

    #[test]
    fn staged_publication_rechecks_partial_prefix_and_journal_before_append() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let session = Uuid::new_v4();
        let first = line(session);
        let second = line(session);
        let output = library.feed_path(session);
        let journal = archive::package(&library.folder, session).join("feed-journal.jsonl");
        let prepare = |at| -> StorageResult<Publication> {
            Publication::prepare(&library, session, at)?
                .ok_or_else(|| io::Error::other("missing plan").into())
        };
        {
            let mut writer = Feed::open(&library, session)?;
            writer.speech(&first, 7.)?;
            writer.speech(&second, 3.)?;
        }
        let early = prepare(5.)?;
        assert_eq!(early.publish(&library, session)?, PublicationStatus::Retry);
        assert!(!output.exists());
        let planned = prepare(8.)?;
        let original = fs::read(&journal)?;
        let mut altered = original.clone();
        let i = altered
            .iter()
            .position(|b| *b == b'A')
            .expect("synthetic record");
        altered[i] = b'B';
        fs::write(&journal, altered)?;
        assert_eq!(
            planned.publish(&library, session)?,
            PublicationStatus::Retry
        );
        assert!(!output.exists());
        fs::write(&journal, original)?;
        let bytes = encoded(&speech_record(1, &first))?;
        let initial = prepare(8.)?;
        fs::write(&output, &bytes[..10])?;
        assert_eq!(
            initial.publish(&library, session)?,
            PublicationStatus::Retry
        );
        let partial = prepare(8.)?;
        fs::write(&output, b"xxxxxxxxxx")?;
        assert_eq!(
            partial.publish(&library, session)?,
            PublicationStatus::Retry
        );
        assert!(Publication::prepare(&library, session, 8.).is_err());
        assert_eq!(fs::read(&output)?, b"xxxxxxxxxx");
        fs::write(&output, &bytes[..10])?;
        let valid = prepare(8.)?;
        assert_eq!(
            valid.publish(&library, session)?,
            PublicationStatus::Complete
        );
        assert_eq!(
            fs::read(&output)?,
            [bytes, encoded(&speech_record(2, &second))?].concat()
        );
        assert!(library.recover_feeds()?.is_empty());
        Ok(())
    }

    #[test]
    fn clock_skew_defers_the_whole_suffix_without_blocking_shutdown() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let id = Uuid::new_v4();
        let first = line(id);
        let second = line(id);
        let third = line(id);
        {
            let mut writer = Feed::open(&library, id)?;
            writer.speech(&first, 0.)?;
            writer.speech(&second, 86400.)?;
            writer.speech(&third, 1.)?;
        }
        let publish = |at| {
            Publication::prepare(&library, id, at)?
                .expect("plan")
                .publish(&library, id)
        };
        assert_eq!(publish(10.)?, PublicationStatus::Deferred(86400.));
        let bytes = encoded(&speech_record(1, &first))?;
        assert_eq!(fs::read(library.feed_path(id))?, bytes);
        assert_eq!(library.recover_feeds()?, vec![id]);
        assert_eq!(publish(86399.)?, PublicationStatus::Retry);
        assert_eq!(fs::read(library.feed_path(id))?, bytes);
        assert_eq!(publish(86400.)?, PublicationStatus::Complete);
        assert_eq!(
            fs::read(library.feed_path(id))?,
            [
                bytes,
                encoded(&speech_record(2, &second))?,
                encoded(&speech_record(3, &third))?
            ]
            .concat()
        );
        Ok(())
    }

    #[test]
    fn staged_publication_respects_a_later_lock_or_bin_move() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let session = Uuid::new_v4();
        Feed::open(&library, session)?.speech(&line(session), 0.)?;
        let before_lock = Publication::prepare(&library, session, 1.)?.expect("plan");
        let before_bin = Publication::prepare(&library, session, 1.)?.expect("plan");
        archive::set_session_locked(&library.folder, session, true)?;
        assert!(before_lock.publish(&library, session).is_err());
        archive::set_session_locked(&library.folder, session, false)?;
        archive::move_session(&library.folder, session, true)?;
        assert_eq!(
            before_bin.publish(&library, session)?,
            PublicationStatus::Complete
        );
        assert!(!library.feed_path(session).exists());
        assert!(!archive::package(&library.folder, session).exists());
        Ok(())
    }

    #[test]
    fn feed_discovery_does_not_publish_or_modify_an_unexpected_tail() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let session = Uuid::new_v4();
        let mut writer = Feed::open(&library, session)?;
        writer.speech(&line(session), 0.)?;
        let path = library.feed_path(session);
        assert_eq!(library.recover_feeds()?, vec![session]);
        assert!(!path.exists());
        Feed::open(&library, session)?.publish_due(now())?;
        assert!(library.recover_feeds()?.is_empty());

        let bytes = fs::read(&path)?;
        fs::write(&path, &bytes[..10])?;
        assert_eq!(library.recover_feeds()?, vec![session]);
        assert_eq!(fs::read(&path)?, &bytes[..10]);
        Feed::open(&library, session)?.publish_due(now())?;
        assert_eq!(fs::read(&path)?, bytes);

        fs::write(&path, b"{}\n")?;
        assert_eq!(library.recover_feeds()?, vec![session]);
        assert!(Feed::open(&library, session)?.publish_due(now()).is_err());
        assert_eq!(fs::read(&path)?, b"{}\n");
        Ok(())
    }

    #[test]
    fn scoped_refresh_preserves_anchors_and_unrelated_session_metadata() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let session = Uuid::new_v4();
        let first = line(session);
        let mut second = line(session);
        second.time += 5.;
        let mut feed = Feed::open(&library, session)?;
        feed.speech(&first, 0.)?;
        feed.speech(&second, 0.)?;
        let mut other = line(Uuid::new_v4());
        other.session_start += 100.;
        other.time += 100.;
        Feed::open(&library, other.session)?.speech(&other, 0.)?;
        library.set_line_bin(&other, true)?;
        library.add_highlight(&other, 0..2)?;
        let mut view = library.load(false)?;
        let mut manual = line(session);
        manual.time += 10.;
        feed.insert(&manual, first.id, 0.)?;
        feed.correct(first.id, json!({"actor":"Lark"}))?;
        library.set_line_bin(&second, true)?;
        library.add_highlight(&first, 0..2)?;

        assert!(view.replace_session(session, library.load_session_view(session)?));
        assert_eq!(
            view.lines.iter().map(|line| line.id).collect::<Vec<_>>(),
            [first.id, manual.id, second.id, other.id]
        );
        assert_eq!(view.lines[0].actor.as_deref(), Some("Lark"));
        assert_eq!(view.highlights.len(), 2);
        assert_eq!(view.binned, BTreeSet::from([second.id, other.id]));
        library.set_line_bin(&second, false)?;
        assert!(view.replace_session(session, library.load_session_view(session)?));
        assert_eq!(view.binned, BTreeSet::from([other.id]));
        assert_eq!(view.highlights.len(), 2);
        Ok(())
    }

    #[test]
    fn scoped_refresh_falls_back_before_splicing_interleaved_sessions() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let session = Uuid::new_v4();
        let first = line(session);
        let mut second = line(session);
        second.time += 10.;
        let mut other = line(Uuid::new_v4());
        other.time += 5.;
        let mut feed = Feed::open(&library, session)?;
        feed.speech(&first, 0.)?;
        feed.speech(&second, 0.)?;
        Feed::open(&library, other.session)?.speech(&other, 0.)?;
        let mut view = library.load(false)?;
        feed.correct(first.id, json!({"actor":"Lark"}))?;
        assert!(view.replace_session(session, library.load_session_view(session)?));
        assert_eq!(view.lines[0].actor.as_deref(), Some("Lark"));
        feed.insert(&line(session), first.id, 0.)?;
        assert!(!view.replace_session(session, library.load_session_view(session)?));
        assert_eq!(
            view.lines.iter().map(|line| line.id).collect::<Vec<_>>(),
            [first.id, other.id, second.id]
        );
        Ok(())
    }

    #[test]
    fn whole_session_bin_withdraws_feed_and_resumes_pending_sequence_on_restore()
    -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let session = Uuid::new_v4();
        let first = line(session);
        let second = line(session);
        let mut writer = Feed::open(&library, session)?;
        writer.speech(&first, 0.)?;
        writer.speech(&second, now() + 3600.)?;
        writer.publish_due(now())?;
        let path = library.feed_path(session);
        let bytes = fs::read(&path)?;
        library.set_line_bin(&first, true)?;
        assert_eq!(fs::read(&path)?, bytes);
        archive::move_session(&library.folder, session, true)?;
        assert!(!path.exists());
        assert!(library.recover_feeds()?.is_empty());
        assert!(!path.exists());
        archive::move_session(&library.folder, session, false)?;
        assert_eq!(library.recover_feeds()?, vec![session]);
        assert_eq!(fs::read(&path)?, bytes);
        Feed::open(&library, session)?.publish_due(now() + 7200.)?;
        let restored = fs::read(&path)?;
        assert!(restored.starts_with(&bytes));
        assert_eq!(restored.iter().filter(|&&b| b == b'\n').count(), 2);
        Ok(())
    }

    #[test]
    fn tags_preserve_panels_and_undo_to_legacy_defaults() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Demo/.callnotes"),
        };
        let session = Uuid::new_v4();
        let a = line(session);
        let mut b = line(session);
        b.time += 5.;
        b.tag = "narration".into();
        assert!(a.shares_panel(&b));
        assert!(speech_record(1, &a).get("tag").is_none());
        library.correct_many(session, &[&a, &b], json!({"tag":"ic"}))?;
        let history = quill_core::revisions::history(&library.folder, session, a.id)?;
        assert_eq!(history[0].tag, "unclassified");
        assert_eq!(history[1].tag, "ic");
        assert_eq!(
            history[0].patch(&history[1], "Restore")["tag"],
            "unclassified"
        );
        let base = fs::read(library.feed_path(session))?;
        let rows = library.load(false)?.lines;
        assert!(rows.iter().all(|l| l.tag == "ic"));
        library.undo_group(session, history[1].batch.expect("group"), false)?;
        let rows = library.load(false)?.lines;
        assert_eq!(rows[0].tag, "unclassified");
        assert_eq!(rows[1].tag, "narration");
        assert!(fs::read(library.feed_path(session))?.starts_with(&base));
        Ok(())
    }

    #[test]
    fn undo_group_replays_different_actors_and_refuses_stale_edits() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Game/.callnotes"),
        };
        let id = Uuid::new_v4();
        let a = line(id);
        let mut b = line(id);
        b.time += 1.;
        b.actor = Some("Original".into());
        let group = || -> StorageResult<Uuid> {
            Ok(quill_core::revisions::history(&library.folder, id, a.id)?
                .last()
                .expect("nonempty history")
                .batch
                .expect("grouped edit"))
        };
        library.correct_many(id, &[&a, &b], json!({"actor":"Guard"}))?;
        library.undo_group(id, group()?, false)?;
        let rows = library.load(false)?.lines;
        assert_eq!(rows[0].actor, None);
        assert_eq!(rows[1].actor, b.actor);
        library.undo_group(id, group()?, true)?;
        assert!(
            library
                .load(false)?
                .lines
                .iter()
                .all(|r| r.actor.as_deref() == Some("Guard"))
        );
        library.correct(&b, json!({"text":"A later edit"}))?;
        assert!(library.undo_group(id, group()?, false).is_err());
        Ok(())
    }

    #[test]
    fn merge_fragments_undo_redo_and_zip_keep_times_anchors_and_feed() -> StorageResult<()> {
        use quill_core::revisions;
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let campaign = campaigns::create(root, "Trip", "Council")?;
        let library = Library {
            folder: root.join(&campaign.name).join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let mut first = line(id);
        first.text = "Tickets.".into();
        first.recording_offset = Some(1.5);
        let mut second = line(id);
        second.time += 60.;
        second.recording_offset = Some(4.5);
        second.text = "confirmations.".into();
        let mut middle = line(id);
        middle.time += 1.;
        middle.recording_offset = Some(2.5);
        middle.text = "and...".into();
        let mut feed = Feed::open(&library, id)?;
        feed.speech(&first, now())?;
        feed.speech(&second, now())?;
        feed.insert(&middle, first.id, now())?;
        feed.publish_due(now())?;
        library.add_highlight(&second, 0..13)?;
        let original = fs::read(library.feed_path(id))?;
        assert!(library.merge_entries(&[&first, &second]).is_err());
        library.merge_entries(&[&first, &middle, &second])?;
        let data = library.load(false)?;
        assert_eq!(data.lines.len(), 1);
        assert_eq!(data.lines[0].text, "Tickets and confirmations.");
        assert_eq!(data.lines[0].duration_ms, Some(3950));
        assert_eq!(data.lines[0].recording_offset, Some(1.5));
        assert_eq!(data.highlights[0].1.line, first.id);
        let path = root.join("test.zip");
        library.export_zip(path.clone(), &data, Some(id), campaign, &Default::default())?;
        let dest = root.join("dest");
        let result = transfer::import(&dest, &path)?;
        let library = Library {
            folder: dest.join(result.campaign.name).join(".callnotes"),
        };
        assert_eq!(library.load(false)?.lines.len(), 1);
        let versions = revisions::history(&library.folder, id, first.id)?;
        assert_eq!(versions[1].merged_refs, [3, 2]);
        let undo = revisions::restore(&library.folder, id, first.id, 1, 4)?;
        library.correct(&first, undo.patch(&versions[1], "Restore #1"))?;
        let restored = library.load(false)?;
        assert_eq!(
            restored.lines.iter().map(|r| r.id).collect::<Vec<_>>(),
            [first.id, middle.id, second.id]
        );
        assert_eq!(restored.lines[0].duration_ms, first.duration_ms);
        assert_eq!(restored.highlights[0].1.line, second.id);
        assert_eq!(restored.lines[2].recording_offset, Some(4.5));
        assert!(revisions::restore(&library.folder, id, first.id, 4, 4).is_err());
        let redo = revisions::restore(&library.folder, id, first.id, 4, 5)?;
        library.correct(&first, redo.patch(&undo, "Restore #4"))?;
        assert_eq!(
            library.load(false)?.lines[0].text,
            "Tickets and confirmations."
        );
        assert!(fs::read(library.feed_path(id))?.starts_with(&original));
        Ok(())
    }

    #[test]
    fn zip_round_trip_preserves_identity_and_continues_the_original_feed() -> StorageResult<()> {
        let directory = tempfile::tempdir()?;
        let root = directory.path();
        let campaign = campaigns::create(root, "Adventure", "The Table")?;
        let campaign = campaigns::update_speakers(
            root,
            campaign.id,
            &campaign.name,
            &campaign.server_name,
            vec!["A".into()],
            &Default::default(),
            Some("A"),
        )?;
        let source = Library {
            folder: root.join(&campaign.name).join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let mut first = line(id);
        first.recording_offset = Some(1.125);
        let mut child = line(id);
        child.time += 1.;
        let mut nested = line(id);
        nested.time += 1.;
        let mut hidden = line(id);
        hidden.time += 5.;
        let mut feed = Feed::open(&source, id)?;
        feed.speech(&first, now())?;
        feed.speech(&hidden, now())?;
        feed.insert(&child, first.id, now())?;
        feed.insert(&nested, child.id, now())?;
        feed.correct(
            first.id,
            json!({"text":"Edited","speaker":"A","actor":"Mira","tag":"ooc"}),
        )?;
        feed.publish_due(now())?;
        source.set_line_bin(&hidden, true)?;
        source.add_highlight(&first, 0..7)?;
        let original = source.load(false)?.highlights.remove(0).1;
        let note = original.id;
        source.note_highlight(
            id,
            &original,
            "  Check map\nNext session  ",
            "Meet on the pier",
            false,
        )?;
        source.colour_highlight(id, note, Some(8))?;
        source.add_local_highlight(&child, 0..7)?;
        let private = source.load(false)?.highlights.remove(1).1;
        source.note_highlight(id, &private, "Private reminder", "Unpublished note", true)?;
        archive::rename_session(&source.folder, id, "Opening night")?;
        let package = source.package(id)?;
        write(&package.join("recording-start.json"), &first.session_start)?;
        fs::write(package.join("recording.wav"), b"audio")?;
        let actors = quill_core::actors::state;
        actors(&source.folder, None, None, "group", "", "Party")?;
        actors(&source.folder, Some(id), None, "add", "Mira", "Party")?;
        let document = root.join("rules.md");
        fs::write(&document, "# The gate\nOpen only on a full moon.")?;
        let references = quill_core::references::Library::append(
            &source.folder,
            vec![quill_core::references::Document::import(&document, None)?],
        )?;
        let path = root.join("test.zip");
        let other = line(Uuid::new_v4());
        archive::append_line(
            &source.folder,
            other.session,
            &serde_json::to_value(&other)?,
        )?;
        let transcript = source.load(false)?;
        assert_eq!(transcript.sessions[0].label(), "Opening night");
        assert!(transcript.sessions[0].merged_name.is_none());
        source.export_zip(
            path.clone(),
            &transcript,
            Some(id),
            campaign.clone(),
            &references,
        )?;
        {
            use std::io::Read as _;
            let mut zip = zip::ZipArchive::new(fs::File::open(&path)?)?;
            let mut markdown = String::new();
            zip.by_name(&format!("{}/transcript.md", id.to_string().to_uppercase()))?
                .read_to_string(&mut markdown)?;
            assert!(markdown.contains("Meet on the pier"));
            for private in [
                "Private reminder",
                "Unpublished note",
                "Check map",
                "> Article",
            ] {
                assert!(!markdown.contains(private));
            }
        }
        let dest = root.join("fresh");
        let result = transfer::import(&dest, &path)?;
        assert_eq!(result.campaign.gm.as_deref(), Some("A"));
        let imported = Library {
            folder: dest.join(result.campaign.name).join(".callnotes"),
        };
        let data = imported.load(false)?;
        assert_eq!(data.sessions.len(), 1);
        assert_eq!(data.sessions[0].label(), "Opening night");
        assert_eq!(
            data.lines.iter().map(|line| line.id).collect::<Vec<_>>(),
            [first.id, child.id, nested.id, hidden.id]
        );
        assert_eq!(data.lines[0].original_text.as_ref(), Some(&first.text));
        assert_eq!(data.lines[0].text, "Edited");
        assert_eq!(data.lines[0].tag, "ooc");
        assert!(data.binned.contains(&hidden.id));
        assert_eq!(data.highlights[0].1.line, first.id);
        assert_eq!(data.highlights[0].1.colour, Some(8));
        let restored = &data.highlights[1].1;
        assert!(restored.local_only);
        assert_eq!(restored.id, private.id);
        assert_eq!(restored.note.as_deref(), Some("Private reminder"));
        assert_eq!(restored.shared_note.as_deref(), Some("Unpublished note"));
        assert_eq!(
            data.highlights[0].1.note.as_deref(),
            Some("Check map\nNext session")
        );
        let export = markdown("Notes", &[&data.lines[0]], &data.highlights, &references);
        assert!(!export.contains("Check map"));
        assert!(export.contains("Meet on the pier"));
        assert!(!export.contains(&first.text[..7]));
        imported.note_highlight(id, &data.highlights[0].1, "  ", "", false)?;
        assert!(imported.load(false)?.highlights[0].1.note.is_none());
        assert_eq!(
            imported
                .audio_location(&data.lines[0], false)?
                .expect("playback waypoint")
                .1,
            1.125
        );
        assert_eq!(
            actors(&imported.folder, Some(id), None, "", "", "")?.current,
            ["Mira"]
        );
        assert_eq!(
            quill_core::references::Library::load(&imported.folder)?.documents[0].id,
            references.documents[0].id
        );
        let original = fs::read(source.feed_path(id))?;
        assert_eq!(fs::read(imported.feed_path(id))?, original);
        imported.correct(&nested, json!({"text":"new"}))?;
        let continued = fs::read(imported.feed_path(id))?;
        assert!(continued.starts_with(&original));
        assert_eq!(
            serde_json::from_slice::<Value>(&continued[original.len()..])?,
            json!({"type":"correction","seq":6,"ref":4,"text":"new"})
        );
        archive::move_session(&imported.folder, id, true)?;
        assert_eq!(imported.load(true)?.sessions[0].label(), "Opening night");
        archive::move_session(&imported.folder, id, false)?;
        archive::rename_session(&imported.folder, id, "")?;
        assert!(imported.load(false)?.sessions[0].custom_name.is_none());
        source.export_zip(path.clone(), &transcript, None, campaign, &references)?;
        let all = transfer::import(&dest, &path)?;
        let all = Library {
            folder: dest.join(all.campaign.name).join(".callnotes"),
        };
        assert_eq!(all.load(false)?.sessions.len(), 2);
        all.correct(&other, json!({"actor":"Mira"}))?;
        assert_eq!(
            archive::read_complete_lines(&all.feed_path(other.session))?.len(),
            2
        );
        Ok(())
    }

    #[test]
    fn untimed_split_estimates_length_and_rejects_a_stale_drag() -> StorageResult<()> {
        use quill_core::revisions;
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let mut legacy = line(id);
        legacy.duration_ms = None;
        legacy.text = "Same word twice".into();
        let (child, _) = library.edit_clip(&legacy, 3.25, 3.25, 4.25, Some(6.25))?;
        let data = library.load(false)?;
        assert_eq!(data.lines[0].text, "Same");
        assert_eq!(data.lines[1].text, "word twice");
        assert_eq!(data.lines[1].id, child);
        assert_eq!(data.lines[1].duration_ms, Some(2000));
        let undo = revisions::restore(&library.folder, id, legacy.id, 1, 2)?;
        assert_eq!(undo.merged_duration_ms, Some(0));
        library.edit_clip(&data.lines[1], 4.25, 4.25, 5.75, None)?;
        assert!(
            library
                .edit_clip(&data.lines[1], 4.25, 4.25, 6.0, None)
                .is_err()
        );
        assert_eq!(library.load(false)?.lines[1].duration_ms, Some(1500));
        Ok(())
    }

    #[test]
    fn undo_split_rejoins_only_untouched_entries_and_redo_keeps_ids() -> StorageResult<()> {
        use quill_core::revisions;
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let original = line(id);
        let (child, _) = library.edit_clip(&original, 3.25, 3.25, 3.65, Some(4.2))?;
        let versions = revisions::history(&library.folder, id, original.id)?;
        let undo = revisions::restore(&library.folder, id, original.id, 1, 2)?;
        library.correct(&original, undo.patch(&versions[1], "Undo #1"))?;
        let joined = library.load(false)?;
        assert_eq!(joined.lines.len(), 1);
        assert_eq!(joined.lines[0].duration_ms, original.duration_ms);
        assert_eq!(joined.lines[0].text, original.text);
        let redo = revisions::restore(&library.folder, id, original.id, 2, 4)?;
        library.correct(&original, redo.patch(&undo, "Redo #2"))?;
        let split = library.load(false)?;
        assert_eq!(split.lines.len(), 2);
        assert_eq!(split.lines[0].duration_ms, Some(400));
        assert_eq!(split.lines[1].id, child);
        library.correct(&split.lines[1], json!({"text":"A new ending"}))?;
        assert!(revisions::restore(&library.folder, id, original.id, 1, 5).is_err());
        Ok(())
    }

    #[test]
    fn undo_turn_restores_each_tag_before_undoing_an_earlier_edit() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join(".callnotes"),
        };
        let campaign = Uuid::new_v4();
        let session = Uuid::new_v4();
        let mut stack = RevisionStack::default();
        let first = line(session);
        let mut second = line(session);
        second.time += 1.;
        stack.record(
            campaign,
            library
                .correct_entry(&first, json!({"tag":"ic"}))?
                .expect("edit"),
        );
        let mut first = first;
        first.tag = "ic".into();
        stack.record(
            campaign,
            library
                .correct_many(session, &[&first, &second], json!({"tag":"ooc"}))?
                .expect("cascade"),
        );
        let prefix = fs::read(library.feed_path(session))?;
        let step = |stack: &mut RevisionStack, redo, expected: [&str; 2]| -> StorageResult<()> {
            let data = library.window(Some(session), |_| {})?;
            assert_eq!(
                stack.step(campaign, None, &library, &data, redo)?,
                Some((session, first.id))
            );
            let rows = library.load(false)?.lines;
            assert_eq!([rows[0].tag.as_str(), rows[1].tag.as_str()], expected);
            Ok(())
        };
        step(&mut stack, false, ["ic", "unclassified"])?;
        step(&mut stack, false, ["unclassified", "unclassified"])?;
        step(&mut stack, true, ["ic", "unclassified"])?;
        step(&mut stack, true, ["ooc", "ooc"])?;
        assert!(fs::read(library.feed_path(session))?.starts_with(&prefix));
        Ok(())
    }

    #[test]
    fn overlapping_turn_edits_replay_in_order_and_refuse_a_stale_group() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join(".callnotes"),
        };
        let campaign = Uuid::new_v4();
        let session = Uuid::new_v4();
        let mut stack = RevisionStack::default();
        let a = line(session);
        let mut b = line(session);
        let mut c = line(session);
        b.time += 1.;
        c.time += 2.;
        for (rows, patch) in [
            (vec![&a, &b, &c], json!({"speaker":"Robin"})),
            (vec![&b, &c], json!({"actor":"Pilot"})),
            (vec![&c], json!({"tag":"ic"})),
        ] {
            stack.record(
                campaign,
                library.correct_many(session, &rows, patch)?.expect("turn"),
            );
        }
        let step = |stack: &mut RevisionStack, redo| {
            stack.step(
                campaign,
                Some(session),
                &library,
                &library.load(false)?,
                redo,
            )
        };
        for id in [c.id, b.id, a.id] {
            assert_eq!(step(&mut stack, false)?, Some((session, id)));
        }
        assert!(
            library
                .load(false)?
                .lines
                .iter()
                .all(|row| row.speaker == a.speaker
                    && row.actor.is_none()
                    && row.tag == "unclassified")
        );
        for id in [a.id, b.id, c.id] {
            assert_eq!(step(&mut stack, true)?, Some((session, id)));
        }
        let rows = library.load(false)?.lines;
        assert!(rows.iter().all(|row| row.speaker == "Robin"));
        assert!(rows[0].actor.is_none());
        assert_eq!(rows[1].actor.as_deref(), Some("Pilot"));
        assert_eq!(rows[2].tag, "ic");
        assert_eq!(step(&mut stack, false)?, Some((session, c.id)));
        // A newer change to the last member must also protect the first.
        library.correct(&c, json!({"text":"Later correction"}))?;
        let journal = library.package(session)?.join("feed-journal.jsonl");
        let prefix = fs::read(&journal)?;
        assert!(step(&mut stack, false).is_err());
        assert_eq!(fs::read(&journal)?, prefix);
        Ok(())
    }

    #[test]
    fn undoing_a_turn_on_both_halves_keeps_the_split_reversible() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join(".callnotes"),
        };
        let campaign = Uuid::new_v4();
        let session = Uuid::new_v4();
        let mut stack = RevisionStack::default();
        let first = line(session);
        let (_, split) = library.edit_clip(&first, 3.25, 3.25, 3.65, Some(4.2))?;
        stack.record(campaign, split);
        let data = library.load(false)?;
        let lines = data.lines.iter().collect::<Vec<_>>();
        stack.record(
            campaign,
            library
                .correct_many(session, &lines, json!({"tag":"ooc"}))?
                .expect("turn"),
        );
        for redo in [false, true] {
            for _ in 0..2 {
                assert_eq!(
                    stack.step(campaign, None, &library, &library.load(false)?, redo)?,
                    Some((session, first.id))
                );
            }
            let rows = library.load(false)?.lines;
            if redo {
                assert_eq!(rows.len(), 2);
                assert!(rows.iter().all(|row| row.tag == "ooc"));
            } else {
                assert_eq!(rows.len(), 1);
                assert_eq!(rows[0].text, first.text);
            }
        }
        Ok(())
    }

    #[test]
    fn timeline_undo_redo_replays_nested_cuts_and_invalidates_new_branches() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let campaign = Uuid::new_v4();
        let mut history = RevisionStack::default();
        let session = Uuid::new_v4();
        let step = |history: &mut RevisionStack, redo| {
            history
                .step(
                    campaign,
                    Some(session),
                    &library,
                    &library.load(false)?,
                    redo,
                )
                .map(|key| key.map(|(_, id)| id))
        };
        let mut first = line(session);
        first.recording_offset = Some(1.);
        first.duration_ms = Some(4000);
        first.text = "The harbour bell rang.".into();
        let (child, edit) = library.edit_clip(&first, 1., 1., 3., Some(5.))?;
        history.record(campaign, edit);
        let (tail, edit) =
            library.edit_clip(&library.load(false)?.lines[1], 3., 3., 4., Some(5.))?;
        history.record(campaign, edit);
        history.record(
            campaign,
            library
                .edit_clip(&library.load(false)?.lines[2], 4., 4.1, 4.9, None)?
                .1,
        );
        let prefix = fs::read(library.feed_path(session))?;
        assert_eq!(step(&mut history, false)?, Some(tail));
        assert_eq!(library.load(false)?.lines[2].duration_ms, Some(1000));
        assert_eq!(step(&mut history, false)?, Some(child));
        assert_eq!(step(&mut history, false)?, Some(first.id));
        assert_eq!(step(&mut history, false)?, None);
        let restored = library.load(false)?;
        assert_eq!(restored.lines.len(), 1);
        assert_eq!(restored.lines[0].duration_ms, Some(4000));
        assert_eq!(restored.lines[0].text, first.text);
        assert_eq!(step(&mut history, true)?, Some(first.id));
        assert_eq!(step(&mut history, true)?, Some(child));
        assert_eq!(step(&mut history, true)?, Some(tail));
        assert_eq!(step(&mut history, true)?, None);
        let current = library.load(false)?;
        assert_eq!(current.lines.len(), 3);
        assert_eq!(current.lines[2].recording_offset, Some(4.1));
        assert_eq!(current.lines[2].duration_ms, Some(800));
        assert_eq!(step(&mut history, false)?, Some(tail));
        history.record(
            campaign,
            library
                .correct_entry(&current.lines[2], json!({"text":"A new ending"}))?
                .expect("edit"),
        );
        assert_eq!(step(&mut history, true)?, None);
        assert_eq!(step(&mut history, false)?, Some(tail));
        assert_eq!(library.load(false)?.lines[2].text, "rang.");
        assert!(fs::read(library.feed_path(session))?.starts_with(&prefix));
        Ok(())
    }

    #[test]
    fn timeline_history_tracks_session_scope_and_execution_order_in_memory() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let campaign = Uuid::new_v4();
        let a = line(Uuid::new_v4());
        let b = line(Uuid::new_v4());
        let mut history = RevisionStack::default();
        let edit = |line: &Line, text| {
            library
                .correct_entry(line, json!({"text":text}))
                .map(|v| v.expect("edit"))
        };
        history.record(campaign, edit(&a, "First")?);
        history.record(campaign, edit(&b, "Second")?);
        let step = |history: &mut RevisionStack, scope, redo| {
            history.step(campaign, scope, &library, &library.load(false)?, redo)
        };
        assert_eq!(step(&mut RevisionStack::default(), None, false)?, None);
        assert_eq!(step(&mut history, None, false)?, Some((b.session, b.id)));
        assert_eq!(step(&mut history, None, false)?, Some((a.session, a.id)));
        assert_eq!(step(&mut history, None, true)?, Some((a.session, a.id)));
        assert_eq!(step(&mut history, None, true)?, Some((b.session, b.id)));
        assert_eq!(
            step(&mut history, Some(a.session), false)?,
            Some((a.session, a.id))
        );
        assert_eq!(step(&mut history, Some(a.session), false)?, None);
        assert_eq!(
            step(&mut history, Some(b.session), false)?,
            Some((b.session, b.id))
        );
        history.record(campaign, edit(&b, "Another change")?);
        assert_eq!(step(&mut history, None, true)?, Some((a.session, a.id)));
        assert_eq!(step(&mut history, None, true)?, None);
        assert_eq!(
            history.step(Uuid::new_v4(), None, &library, &library.load(false)?, false)?,
            None
        );
        Ok(())
    }

    #[test]
    fn timeline_history_preserves_merged_span_and_rejects_stale_edits() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let campaign = Uuid::new_v4();
        let mut history = RevisionStack::default();
        let session = Uuid::new_v4();
        let step = |history: &mut RevisionStack, redo| {
            history
                .step(
                    campaign,
                    Some(session),
                    &library,
                    &library.load(false)?,
                    redo,
                )
                .map(|key| key.map(|(_, id)| id))
        };
        let first = line(session);
        let mut second = line(session);
        second.time += 1.;
        history.record(campaign, library.merge_entries(&[&first, &second])?);
        let merged = library.load(false)?;
        let (child, split) = library.edit_clip(&merged.lines[0], 3.25, 3.25, 4.2, Some(5.2))?;
        history.record(campaign, split);
        for redo in [false, true] {
            assert_eq!(step(&mut history, redo)?, Some(first.id));
            assert_eq!(step(&mut history, redo)?, Some(first.id));
            let rows = library.load(false)?.lines;
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[1].id, if redo { child } else { second.id });
        }
        assert_eq!(step(&mut history, false)?, Some(first.id));
        history.record(
            campaign,
            library
                .edit_clip(&merged.lines[0], 3.25, 3.25, 4.5, None)?
                .1,
        );
        assert!(
            history
                .step(campaign, Some(session), &library, &merged, false)
                .is_err()
        );
        assert_eq!(step(&mut history, false)?, Some(first.id));
        assert_eq!(library.load(false)?.lines[0].duration_ms, Some(1950));
        assert_eq!(step(&mut history, false)?, Some(first.id));
        let original = library.load(false)?;
        assert_eq!(original.lines.len(), 2);
        assert_eq!(original.lines[0].duration_ms, Some(950));
        assert_eq!(step(&mut history, true)?, Some(first.id));
        assert_eq!(step(&mut history, true)?, Some(first.id));
        assert_eq!(library.load(false)?.lines[0].duration_ms, Some(1250));
        library.set_line_bin(&first, true)?;
        assert!(step(&mut history, false).is_err());
        Ok(())
    }

    #[test]
    fn waveform_splits_keep_word_ranges_nested_order_and_paused_waypoints() -> StorageResult<()> {
        use quill_core::{revisions, timing::Word};
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let campaign = campaigns::create(root, "Demo", "Server")?;
        let library = Library {
            folder: root.join(&campaign.name).join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let mut first = line(id);
        first.recording_offset = Some(1.25);
        first.duration_ms = Some(3000);
        first.tag = "ic".into();
        first.text = "Long 🏮 night".into();
        first.words = [("Long", 0, 2000), ("🏮", 2000, 2500), ("night", 2500, 3000)]
            .map(|(word, start_ms, end_ms)| Word {
                alternatives: Vec::new(),
                corrected: false,
                text: word.into(),
                start_ms,
                end_ms,
                confidence: 0.91,
            })
            .to_vec();
        let mut next = line(id);
        next.time += 10.;
        let mut feed = Feed::open(&library, id)?;
        feed.speech(&first, now())?;
        feed.speech(&next, now())?;
        feed.publish_due(now())?;
        let prefix = fs::read(library.feed_path(id))?;
        library.add_highlight(&first, 0..first.text.encode_utf16().count())?;
        assert!(
            library
                .edit_clip(&first, 1.25, 1.25, 4.25, Some(4.25))
                .is_err()
        );
        assert_eq!(fs::read(library.feed_path(id))?, prefix);
        let view = library.load_session_view(id)?;
        assert!(view.lines[0].words.is_empty());
        assert_eq!(view.lines[0].indexed_confidence, Some(0.91));
        assert_eq!(library.timed_line(&view.lines[0])?.words, first.words);
        assert_eq!(view.highlights.len(), 1);
        let (child, _) = library.edit_clip(&view.lines[0], 1.25, 1.25, 3.25, Some(4.25))?;
        let data = library.load(false)?;
        assert_eq!(data.lines[0].text, "Long");
        assert_eq!(data.lines[1].id, child);
        assert_eq!(data.lines[1].words[0].start_ms, 0);
        assert_eq!(data.lines[1].time, 105.25);
        assert_eq!(data.lines[1].duration_ms, Some(1000));
        assert_eq!(data.highlights.len(), 2);
        let (nested, _) = library.edit_clip(&data.lines[1], 3.25, 3.25, 3.75, Some(4.25))?;
        let data = library.load(false)?;
        assert_eq!(
            data.lines.iter().map(|l| l.id).collect::<Vec<_>>(),
            [first.id, child, nested, next.id]
        );
        assert_eq!(data.highlights.len(), 3);
        assert_eq!(data.lines[2].text, "night");
        assert_eq!(data.lines[2].recording_offset, Some(3.75));
        library.edit_clip(&data.lines[2], 3.75, 3.85, 4.25, None)?;
        let data = library.load(false)?;
        assert_eq!(data.lines[2].duration_ms, Some(400));
        assert_eq!(data.lines[2].words[0].end_ms, 400);
        let versions = revisions::history(&library.folder, id, nested)?;
        let undo = revisions::restore(&library.folder, id, nested, 6, 7)?;
        library.correct(&data.lines[2], undo.patch(&versions[1], "Restore #6"))?;
        assert!(fs::read(library.feed_path(id))?.starts_with(&prefix));
        let records: Vec<Value> = archive::read_complete_lines(&library.feed_path(id))?
            .iter()
            .map(|l| serde_json::from_str(l))
            .collect::<Result<_, _>>()?;
        assert_eq!(records[5]["after_type"], "manual");
        assert_eq!(records[5]["after"], 1);
        assert_eq!(records[5]["recording_offset_ms"], 3750);
        assert_eq!(records[6]["ref"], 6);
        let path = root.join("test.zip");
        library.export_zip(
            path.clone(),
            &library.load(false)?,
            Some(id),
            campaign,
            &Default::default(),
        )?;
        let dest = root.join("dest");
        let result = transfer::import(&dest, &path)?;
        let restored = Library {
            folder: dest.join(result.campaign.name).join(".callnotes"),
        }
        .load(false)?;
        assert_eq!(restored.lines.len(), 4);
        assert!(restored.lines[..3].iter().all(|r| r.tag == "ic"));
        assert_eq!(restored.lines[2].duration_ms, Some(500));
        assert_eq!(restored.lines[2].recording_offset, Some(3.75));
        assert_eq!(restored.lines[2].words[0].start_ms, 0);
        assert_eq!(restored.lines[3].time, next.time);
        Ok(())
    }

    #[test]
    fn manual_entries_keep_original_sequences_and_recording_waypoints() -> StorageResult<()> {
        let directory = tempfile::tempdir()?;
        let library = Library {
            folder: directory.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let mut first = line(session);
        first.recording_offset = Some(12.4);
        let mut second = line(session);
        second.time += 10.;
        second.recording_offset = Some(22.4);
        let mut manual = line(session);
        manual.time = first.time + 1.;
        manual.recording_offset = Some(13.4);
        manual.text.clear();
        let mut nested = line(session);
        nested.time = manual.time;
        let mut feed = Feed::open(&library, session)?;
        let at = now();
        feed.speech(&first, at)?;
        feed.speech(&second, at)?;
        feed.publish_due(at)?;
        let prefix = fs::read(library.feed_path(session))?;
        feed.insert(&manual, first.id, at)?;
        drop(feed);
        let mut feed = Feed::open(&library, session)?;
        feed.insert(&nested, manual.id, at)?;
        feed.correct(manual.id, json!({"text":"Recovered speech"}))?;
        feed.publish_due(now())?;
        assert!(fs::read(library.feed_path(session))?.starts_with(&prefix));
        let applied = library.load(false)?;
        assert_eq!(
            applied.lines.iter().map(|line| line.id).collect::<Vec<_>>(),
            [first.id, manual.id, nested.id, second.id]
        );
        assert_eq!(applied.lines[1].text, "Recovered speech");
        assert_eq!(applied.lines[0].recording_offset, Some(12.4));
        assert_eq!(applied.lines[3].recording_offset, Some(22.4));
        let records: Vec<Value> = archive::read_complete_lines(&library.feed_path(session))?
            .iter()
            .map(|line| serde_json::from_str(line))
            .collect::<Result<_, _>>()?;
        assert_eq!(
            records[2],
            json!({"seq":3,"type":"correction","after":1,"after_type":"seq",
            "manual":1,"speaker":manual.speaker,"actor":null,"text":"","recording_offset_ms":13400})
        );
        assert_eq!(records[3]["after"], 1);
        assert_eq!(records[3]["after_type"], "manual");
        assert_eq!(records[3]["manual"], 2);
        assert_eq!(records[4]["ref"], 3);
        Ok(())
    }

    #[test]
    fn live_feed_delays_first_record_and_replays_single_entry_edit() -> StorageResult<()> {
        let directory = tempfile::tempdir()?;
        let library = Library {
            folder: directory.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let line = line(session);
        let at = now() + 3.;
        let mut feed = Feed::open(&library, session)?;
        feed.speech(&line, at)?;
        feed.correct(line.id, json!({"speaker":"Cameron"}))?;
        feed.correct(
            line.id,
            json!({"speaker":"You","actor":"Marigold","text":"Corrected"}),
        )?;
        feed.publish_due(at - 1.)?;
        assert!(feed.pending());
        assert!(archive::read_complete_lines(&library.feed_path(session))?.is_empty());
        let mut feed = Feed::open(&library, session)?;
        feed.publish_due(at + 1.)?;
        assert!(!feed.pending());
        let records: Vec<Value> = archive::read_complete_lines(&library.feed_path(session))?
            .iter()
            .map(|line| serde_json::from_str(line))
            .collect::<Result<_, _>>()?;
        assert_eq!(records[0]["start_ms"], 3250);
        assert_eq!(records[0]["end_ms"], 4200);
        assert_eq!(records[0]["speaker_durations_ms"]["Cameron"], 630);
        assert_eq!(
            records[1],
            json!({"seq":2,"type":"correction","ref":1,"speaker":"Cameron"})
        );
        assert_eq!(
            records[2],
            json!({"seq":3,"type":"correction","ref":1,"speaker":"You","actor":"Marigold","text":"Corrected"})
        );
        let visible = library.load(false)?;
        assert_eq!(visible.lines[0].original_text, Some(line.text));
        assert_eq!(visible.lines[0].actor.as_deref(), Some("Marigold"));
        Ok(())
    }

    #[test]
    fn live_feed_resumes_partial_writes_for_two_readers_and_rejects_conflicts() -> StorageResult<()>
    {
        use std::io::{Read, Write};
        let root = tempfile::tempdir()?;
        let library = Library {
            folder: root.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let entry = line(session);
        let path = library.feed_path(session);
        let mut writer = Feed::open(&library, session)?;
        writer.speech(&entry, 0.)?;
        writer.publish_due(f64::INFINITY)?;
        let first = fs::read(&path)?;
        let mut readers = [fs::File::open(&path)?, fs::File::open(&path)?];
        for reader in &mut readers {
            let mut bytes = Vec::new();
            reader.read_to_end(&mut bytes)?;
            assert_eq!(bytes, first);
        }
        writer.correct(entry.id, json!({"text":"A partial correction"}))?;
        let correction = encoded(&writer.entries.last().expect("nonempty history").record)?;
        drop(writer);
        fs::OpenOptions::new()
            .append(true)
            .open(&path)?
            .write_all(&correction[..8])?;
        Feed::open(&library, session)?.publish_due(f64::INFINITY)?;
        for reader in &mut readers {
            let mut appended = Vec::new();
            reader.read_to_end(&mut appended)?;
            assert_eq!(appended, correction);
        }
        for conflict in [b"{\"seq\":7}\n".as_slice(), b"{\"unknown\":"] {
            let bytes = [first.as_slice(), conflict].concat();
            fs::write(&path, &bytes)?;
            assert!(
                Feed::open(&library, session)?
                    .publish_due(f64::INFINITY)
                    .is_err()
            );
            assert_eq!(fs::read(&path)?, bytes);
        }
        Ok(())
    }

    #[test]
    fn live_cache_refreshes_after_edits_and_preserves_pause_offsets() -> StorageResult<()> {
        let data = tempfile::tempdir()?;
        let library = Library {
            folder: data.path().join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let mut writer = LiveWriter::default();
        let mut transcript = library.load(false)?;
        let first = line(id);
        let mut second = line(id);
        second.time += 60.;
        second.recording_offset = Some(4.25);
        let at = now();
        archive::append(&library.feed_path(id), b"", false)?;
        writer.update(&library, id, |feed| feed.speech(&first, at + 3.))?;
        assert!(transcript.append_live(first.clone()));
        assert!(transcript.append_live(second.clone()));
        assert!(!transcript.append_live(first.clone()));
        assert_eq!(transcript.sessions.len(), 1);
        assert_eq!(transcript.sessions[0].latest, second.time);
        library.correct(&first, json!({"text":"First"}))?;
        writer.update(&library, id, |feed| feed.speech(&second, at + 6.))?;
        writer.update(&library, id, |feed| feed.publish_due(at + 4.))?;
        assert_eq!(
            archive::read_complete_lines(&library.feed_path(id))?.len(),
            2
        );
        library.correct_many(id, &[&first, &second], json!({"actor":"Mira"}))?;
        writer.update(&library, id, |feed| feed.publish_due(at + 9.))?;
        let records: Vec<Value> = archive::read_complete_lines(&library.feed_path(id))?
            .into_iter()
            .map(|s| serde_json::from_str(&s))
            .collect::<Result<_, _>>()?;
        assert_eq!(records.len(), 5);
        assert_eq!(records[2]["start_ms"], 63250);
        assert_eq!(records[2]["recording_offset_ms"], 4250);
        assert_eq!(
            records[3],
            json!({"seq":4,"type":"correction","ref":1,"actor":"Mira"})
        );
        assert_eq!(
            records[4],
            json!({"seq":5,"type":"correction","ref":3,"actor":"Mira"})
        );
        let replayed = library.load(false)?;
        assert_eq!(replayed.lines[0].text, "First");
        assert_eq!(replayed.lines[1].actor.as_deref(), Some("Mira"));
        Ok(())
    }

    #[test]
    fn audio_lookup_reuses_source_metadata_only_within_one_seek() -> StorageResult<()> {
        let data = tempfile::tempdir()?;
        let library = Library {
            folder: data.path().join(".callnotes"),
        };
        let source = Uuid::new_v4();
        let package = library.package(source)?;
        let path = package.join("recording.wav");
        write(&package.join("recording-start.json"), &100.)?;
        fs::write(&path, b"sample")?;
        let mut lookup = library.audio_lookup(false);
        assert_eq!(lookup.locate(&line(source))?, Some((path.as_path(), 3.25)));

        // A merged row can point to the same audio with its own pause offset.
        let mut merged = line(Uuid::new_v4());
        merged.audio_session_id = Some(source);
        merged.recording_offset = Some(0.75);
        fs::remove_file(&path)?;
        assert_eq!(lookup.locate(&merged)?, Some((path.as_path(), 0.75)));
        assert_eq!(library.audio_location(&merged, false)?, None);
        Ok(())
    }

    #[test]
    fn all_sessions_uses_latest_finished_audio_and_respects_selected_session() -> StorageResult<()>
    {
        let data = tempfile::tempdir()?;
        let library = Library {
            folder: data.path().join(".callnotes"),
        };
        let first = Uuid::new_v4();
        let latest = Uuid::new_v4();
        let text_only = Uuid::new_v4();
        for (session, start) in [(first, 0.), (latest, 86400.), (text_only, 172800.)] {
            let package = library.package(session)?;
            write(&package.join("recording-start.json"), &start)?;
            if session != text_only {
                fs::write(package.join("recording.wav"), b"sample")?;
            }
        }
        let transcript = library.load(false)?;
        let select = |session, live| -> StorageResult<_> {
            Ok(library
                .initial_recording(&transcript, session, live)?
                .map(|(id, _)| id))
        };
        assert_eq!(select(None, None)?, Some(latest));
        assert_eq!(select(None, Some(latest))?, Some(first));
        assert_eq!(select(Some(first), None)?, Some(first));
        assert_eq!(select(Some(latest), Some(latest))?, None);
        assert_eq!(select(Some(text_only), None)?, None);
        Ok(())
    }

    #[test]
    fn empty_bin_keeps_source_audio_for_remaining_text_merges() -> StorageResult<()> {
        let data = tempfile::tempdir()?;
        let library = Library {
            folder: data.path().join(".callnotes"),
        };
        let first = line(Uuid::new_v4());
        let mut second = line(Uuid::new_v4());
        second.time += 60.;
        for line in [&first, &second] {
            let mut feed = Feed::open(&library, line.session)?;
            feed.speech(line, now())?;
            feed.publish_due(now())?;
        }
        let package = library.package(first.session)?;
        write(&package.join("recording-start.json"), &first.session_start)?;
        fs::write(package.join("recording.wav"), b"sample")?;
        let merged = crate::merge::sessions(
            &library,
            "Merged",
            &BTreeSet::from([first.session, second.session]),
            false,
            "mp3",
        )?;
        archive::move_session(&library.folder, first.session, true)?;
        archive::empty_bin(&library.folder)?;
        let transcript = library.load(false)?;
        let copy = transcript
            .display_rows(Some(merged))
            .next()
            .expect("visible row");
        let (path, position) = library
            .audio_location(copy, false)?
            .expect("playback waypoint");
        assert_eq!(
            library.initial_recording(&transcript, Some(merged), None)?,
            Some((merged, path.clone()))
        );
        assert!(path.starts_with(library.folder.join("SharedAudio")));
        assert_eq!(position, 3.25);
        assert_eq!(fs::read(path)?, b"sample");
        assert!(!library.feed_path(first.session).exists());
        assert!(library.load(true)?.sessions.is_empty());
        Ok(())
    }

    #[test]
    fn legacy_mix_merge_includes_remote_samples_and_preserves_offsets() -> StorageResult<()> {
        if crate::media::command("ffmpeg")
            .arg("-version")
            .output()
            .is_err()
        {
            return Ok(());
        }
        let root = tempfile::tempdir()?;
        let library = Library {
            folder: root.path().join(".callnotes"),
        };
        let mut first = line(Uuid::new_v4());
        let mut second = line(Uuid::new_v4());
        first.time = 100.05;
        second.session_start = 200.;
        second.time = 200.05;
        for (item, legacy) in [(&first, true), (&second, false)] {
            let package = library.package(item.session)?;
            write(&package.join("recording-start.json"), &item.session_start)?;
            let path = package.join("recording.wav");
            let mut recorder = quill_core::recording::Recorder::new(path.clone(), 0.)?;
            recorder.ingest(&[0.25; 1600], false, 0.);
            assert!(recorder.finish()?);
            if legacy {
                let [mic, discord] = quill_core::recording::track_paths(&path);
                crate::media::encode(&discord, &package.join("recording.aiff"), "aiff", false)?;
                write(&package.join("recording-format.json"), &"aiff")?;
                fs::remove_file(mic)?;
                fs::remove_file(discord)?;
            }
            let mut feed = Feed::open(&library, item.session)?;
            feed.speech(item, now())?;
            feed.publish_due(now())?;
        }
        let id = crate::merge::sessions(
            &library,
            "Legacy merge",
            &BTreeSet::from([first.session, second.session]),
            true,
            "wav",
        )?;
        let data = library.load(false)?;
        let row = data
            .lines
            .iter()
            .find(|l| l.session == id && l.origin_line_id == Some(second.id))
            .expect("merged row");
        let (path, at) = library.audio_location(row, false)?.expect("legacy mix");
        assert!((at - 0.15).abs() < 0.000001);
        assert!(quill_core::recording::open_tracks(&path)?.is_none());
        let bytes = fs::read(path)?;
        assert_eq!(
            &bytes[bytes.len() - 3200..],
            5734i16.to_le_bytes().repeat(1600)
        );
        Ok(())
    }

    #[test]
    fn track_only_merge_and_zip_keep_paused_waypoints_and_sources() -> StorageResult<()> {
        use quill_core::recording::{Recorder, is_microphone, open_tracks};
        use std::io::{Read, Seek, SeekFrom};
        let root = tempfile::tempdir()?;
        let campaign = campaigns::create(root.path(), "Test", "Local")?;
        let library = Library {
            folder: root.path().join(&campaign.name).join(".callnotes"),
        };
        let mut first = line(Uuid::new_v4());
        let mut second = line(Uuid::new_v4());
        first.time = 110.;
        first.recording_offset = Some(0.05);
        second.session_start = 200.;
        second.time = 210.;
        second.recording_offset = Some(0.075);
        for (item, solo) in [(&first, true), (&second, false)] {
            let package = library.package(item.session)?;
            write(&package.join("recording-start.json"), &item.session_start)?;
            let mut recorder = Recorder::start(package.join("recording.wav"), 0., solo)?;
            recorder.ingest(&[0.5; 1600], true, 0.);
            if !solo {
                recorder.ingest(&[0.25; 1600], false, 0.);
            }
            assert!(recorder.finish()?);
            let mut feed = Feed::open(&library, item.session)?;
            feed.speech(item, now())?;
            feed.publish_due(now())?;
        }
        let codec = if crate::media::command("ffmpeg")
            .arg("-version")
            .output()
            .is_ok()
        {
            "aiff"
        } else {
            "wav"
        };
        let id = crate::merge::sessions(
            &library,
            "Test",
            &BTreeSet::from([first.session, second.session]),
            true,
            codec,
        )?;
        let verify = |library: &Library| -> StorageResult<()> {
            let data = library.load(false)?;
            let rows = data
                .lines
                .iter()
                .filter(|l| l.session == id)
                .collect::<Vec<_>>();
            assert_eq!(rows.len(), 2);
            for (row, offset, value) in [(rows[0], 0.05, 0i16), (rows[1], 0.175, 8192i16)] {
                let (path, at) = library.audio_location(row, false)?.expect("audio location");
                assert!(is_microphone(&path));
                assert!((at - offset).abs() < 0.000001);
                let (mut pair, len) = open_tracks(&path)?.expect("source pair");
                assert_eq!(len, 6400);
                pair[1].seek(SeekFrom::Current((at * 16000.).round() as i64 * 2))?;
                let mut sample = [0; 2];
                pair[1].read_exact(&mut sample)?;
                assert_eq!(sample, value.to_le_bytes());
            }
            Ok(())
        };
        verify(&library)?;
        let destination = root.path().join("merge.zip");
        library.export_zip(
            destination.clone(),
            &library.load(false)?,
            Some(id),
            campaign,
            &Default::default(),
        )?;
        let restored = transfer::import(root.path(), &destination)?;
        let imported = Library {
            folder: root.path().join(restored.campaign.name).join(".callnotes"),
        };
        verify(&imported)?;
        let package = imported.package(id)?;
        assert_eq!(
            read::<String>(&package.join("recording-format.json"))?.as_deref(),
            Some(codec)
        );
        assert!(!package.join(format!("recording.{codec}")).exists());
        Ok(())
    }

    #[test]
    fn text_merge_preserves_times_recording_references_and_highlights() -> StorageResult<()> {
        let directory = tempfile::tempdir()?;
        let library = Library {
            folder: directory.path().join(".callnotes"),
        };
        let first = line(Uuid::new_v4());
        let mut second = line(Uuid::new_v4());
        second.session_start = 200.;
        second.time = 220.;
        for line in [&first, &second] {
            let mut feed = Feed::open(&library, line.session)?;
            feed.speech(line, now())?;
            feed.publish_due(now())?;
        }
        library.add_highlight(&first, 0..7)?;
        let id = crate::merge::sessions(
            &library,
            "Named merge",
            &BTreeSet::from([first.session, second.session]),
            false,
            "mp3",
        )?;
        let transcript = library.load(false)?;
        assert_eq!(transcript.sessions[0].id, id);
        assert_eq!(transcript.sessions[0].latest, 220.);
        let merged: Vec<_> = transcript
            .lines
            .iter()
            .filter(|line| line.session == id)
            .collect();
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].origin_line_id, Some(first.id));
        assert_eq!(merged[1].origin_line_id, Some(second.id));
        assert_eq!(
            transcript
                .all_session_rows()
                .map(|line| line.id)
                .collect::<Vec<_>>(),
            vec![first.id, second.id]
        );
        assert_eq!(merged[0].audio_session_id, Some(first.session));
        assert_eq!(merged[1].time, 220.);
        assert_eq!(merged[1].audio_session_id, Some(second.session));
        assert!(
            transcript
                .highlights
                .iter()
                .any(|(session, highlight)| *session == id && highlight.line == merged[0].id)
        );
        Ok(())
    }
}
