//! Portable session archives. JSONL remains the event stream. The index supplies
//! private event identities, exact times and the other data absent from that stream.
use crate::{
    actors::Cast,
    archive,
    campaigns::{self, Campaign},
    invalid, references, review,
    zip_export::{self, Entry, Manifest},
    StorageResult,
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::{
    json,
    value::{to_raw_value, RawValue},
    Value,
};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;
use zip::ZipArchive;

mod bulk;
pub use bulk::{migrate_zips, Migration, MigrationMode};

const INDEX: &str = "call-notes.json";
const VERSION: u32 = 1;
const MAX_FILES: usize = 32768;
const MAX_TEXT: u64 = 128 << 20;
const MAX_TOTAL: u64 = 128 << 30;
const IMPORT_RESERVE: u64 = 64 << 20;
const CODECS: [&str; 7] = ["wav", "aiff", "mp3", "m4a", "aac", "ogg", "flac"];

/// Portable archive request for selected sessions in one campaign.
#[derive(Deserialize)]
pub struct Export {
    /// Output ZIP path.
    pub destination: PathBuf,
    /// Source campaign directory.
    pub folder: PathBuf,
    /// Campaign settings to include.
    pub campaign: Campaign,
    /// Session selection and corresponding Markdown.
    pub notes: Vec<Note>,
}

debug_summary!(Export, "notes" => notes.len());

/// Rendered transcript for a session.
#[derive(Deserialize)]
pub struct Note {
    /// Session identifier.
    pub id: Uuid,
    /// Markdown included alongside the machine-readable history.
    pub markdown: String,
}

debug_summary!(Note, "id" => id);

#[derive(Serialize, Deserialize)]
struct Index {
    version: u32,
    campaign: Campaign,
    actors: Vec<String>,
    cast: Cast,
    references: Vec<references::Document>,
    reviewed: BTreeMap<Uuid, review::Reviewed>,
    // Preserve the v1 object layout while keeping timed words and revisions
    // compact. Only the session being processed needs a full JSON tree.
    #[serde(deserialize_with = "unique_records")]
    sessions: BTreeMap<Uuid, Box<RawValue>>,
    #[serde(deserialize_with = "unique_records")]
    recordings: BTreeMap<Uuid, Recording>,
}

// Serde's default map visitor silently replaces repeated keys. A transfer
// cannot drop a session or recording, even if two UUID spellings differ.
fn unique_records<'de, D, T>(deserializer: D) -> Result<BTreeMap<Uuid, T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Records<T>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>> serde::de::Visitor<'de> for Records<T> {
        type Value = BTreeMap<Uuid, T>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("transfer records with unique IDs")
        }
        fn visit_map<A: serde::de::MapAccess<'de>>(
            self,
            mut map: A,
        ) -> Result<Self::Value, A::Error> {
            let mut seen = BTreeMap::new();
            while let Some((id, record)) = map.next_entry()? {
                if seen.insert(id, record).is_some() {
                    return Err(serde::de::Error::custom("Duplicate transfer identity"));
                }
            }
            Ok(seen)
        }
    }
    deserializer.deserialize_map(Records(std::marker::PhantomData))
}

// Count the exact serialized bytes, including JSON escapes, before spending
// time compressing any audio. Each packed session takes a single write here.
#[derive(Default)]
struct IndexSize(u64);

impl Write for IndexSize {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 = self.0.saturating_add(buf.len() as u64);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[derive(Serialize, Deserialize, Default)]
struct Session {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    chapters: Option<crate::chapters::Notes>,
    feed: String,
    events: Vec<Event>,
    highlights: Vec<Highlight>,
    binned: BTreeSet<Uuid>,
    removed: BTreeSet<Uuid>,
    name: Option<String>,
    merged: Option<Merge>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Event {
    #[serde(rename = "lineID")]
    line_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    line: Option<Value>,
    publish_at: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    edit_group: Option<Uuid>,
}

#[derive(Serialize, Deserialize)]
struct Highlight {
    id: Uuid,
    #[serde(rename = "lineID")]
    line: Uuid,
    location: u32,
    length: u32,
    quote: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    colour: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    #[serde(
        default,
        rename = "sharedNote",
        skip_serializing_if = "Option::is_none"
    )]
    shared_note: Option<String>,
    #[serde(
        default,
        rename = "localOnly",
        skip_serializing_if = "std::ops::Not::not"
    )]
    local_only: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Merge {
    name: String,
    start: f64,
    last_transcribed: f64,
}

#[derive(Serialize, Deserialize)]
struct Recording {
    #[serde(default)]
    separated: bool,
    #[serde(default)]
    generated_mix: bool,
    #[serde(default)]
    solo: bool,
    name: String,
    start: f64,
}

/// Outcome of a successful ZIP import.
#[derive(Serialize)]
pub struct Imported {
    /// Campaign containing the imported sessions.
    pub campaign: Campaign,
    /// Whether the source used the older archive format.
    pub legacy: bool,
    /// Number of imported sessions.
    pub sessions: usize,
}

debug_summary!(Imported, "legacy" => legacy, "sessions" => sessions);

fn read<T: DeserializeOwned + Default>(path: &Path) -> StorageResult<T> {
    Ok(serde_json::from_value::<Option<T>>(archive::read_json(path)?)?.unwrap_or_default())
}

fn speech(seq: usize, line: &Value) -> Value {
    let start = ((line["time"].as_f64().unwrap_or_default()
        - line["sessionStart"].as_f64().unwrap_or_default())
        * 1000.)
        .round() as u64;
    let mut record = if line["source"] == "Foundry" {
        json!({"type":"foundry","seq":seq,"start_ms":start,"foundry":line["foundry"]})
    } else {
        json!({"type":"speech","seq":seq,"start_ms":start,
        "end_ms":start.saturating_add(line["durationMs"].as_u64().unwrap_or_default()),
        "speaker":line["speaker"],"actor":line["actor"],"text":line["text"]})
    };
    if let Some(tag) = line.get("tag").filter(|_| line["source"] != "Foundry") {
        record["tag"] = tag.clone();
    }
    if let Some(words) = line
        .get("words")
        .filter(|words| line["source"] != "Foundry" && words.is_array())
    {
        record["words"] = words.clone();
    }
    if let Some(offset) = line["recordingOffset"].as_f64() {
        record["recording_offset_ms"] = json!((offset * 1000.).round() as u64);
    }
    if !line["audioSessionID"].is_null() {
        record["audio_session_id"] = line["audioSessionID"].clone();
    }
    if line["speakerDurationsMs"]
        .as_object()
        .is_some_and(|m| m.len() > 1)
    {
        record["speaker_durations_ms"] = line["speakerDurationsMs"].clone();
    }
    record
}

fn snapshot(
    folder: &Path,
    id: Uuid,
    feed: String,
    entries: &mut Vec<Entry>,
    audio: &mut BTreeSet<Uuid>,
) -> StorageResult<Session> {
    let package = archive::package(folder, id);
    let mut session = Session {
        chapters: read(&package.join("chapters.json"))?,
        feed,
        events: vec![],
        highlights: read(&package.join("highlights.json"))?,
        binned: read(&package.join("binned-entries.json"))?,
        removed: read(&package.join("removed-entries.json"))?,
        name: read(&package.join("session-name.json"))?,
        merged: read(&package.join("merged-session.json"))?,
    };
    let output = folder
        .parent()
        .ok_or_else(|| invalid("Missing campaign directory."))?
        .join(format!("{}.jsonl", id.to_string().to_uppercase()));
    let mut records = archive::read_complete_lines(&output)?;
    let mut known = BTreeSet::new();
    for raw in archive::read_complete_lines(&package.join("feed-journal.jsonl"))? {
        let mut entry: Value = serde_json::from_str(&raw)?;
        let record = entry
            .get_mut("record")
            .ok_or_else(|| invalid("Missing journal record."))?
            .take();
        let event: Event = serde_json::from_value(entry)?;
        if let Some(published) = records.get(session.events.len()) {
            if serde_json::from_str::<Value>(published)? != record {
                return Err(invalid("The JSONL feed differs from the session journal."));
            }
        } else {
            records.push(record.to_string());
        }
        known.insert(event.line_id);
        session.events.push(event);
    }
    if records.len() != session.events.len() {
        return Err(invalid(
            "The session has published records without a matching journal.",
        ));
    }
    audio.insert(id);
    for line in archive::load_scope(folder, Some(id))? {
        let line_id = archive::line_id(&line, "id").ok_or_else(|| invalid("Missing line ID."))?;
        if session.binned.contains(&line_id) {
            continue;
        }
        if let Some(source) = archive::line_id(&line, "audioSessionID") {
            audio.insert(source);
        }
        // Pre-feed rows have no sequence yet. Add them only to the portable copy.
        if known.insert(line_id) {
            records.push(speech(records.len() + 1, &line).to_string());
            session.events.push(Event {
                line_id,
                edit_group: None,
                publish_at: line["time"].as_f64().unwrap_or_default(),
                line: Some(line),
            });
        }
    }
    if let Some(notes) = &mut session.chapters {
        notes.retain(|id| known.contains(&id) && !session.removed.contains(&id));
        notes.validate()?;
    }
    let mut text = records.join("\n");
    if !records.is_empty() {
        text.push('\n');
    }
    entries.push(Entry::Text {
        name: session.feed.clone(),
        text,
    });
    Ok(session)
}

/// Write a portable ZIP with session history, audio and Markdown.
///
/// # Errors
/// Rejects unavailable or inconsistent session data. Reading assets and writing the
/// destination ZIP can also fail.
pub fn export(request: Export) -> StorageResult<()> {
    export_with_encoder(request, |_, _, _| Ok(false))
}

/// Export, optionally converting the portable mix with the desktop's bundled encoder.
/// Returning false retains the WAV mix.
///
/// # Errors
/// Returns any storage, encoding or ZIP validation errors.
pub fn export_with_encoder(
    request: Export,
    mut encode: impl FnMut(&Path, &Path, &str) -> StorageResult<bool>,
) -> StorageResult<()> {
    let Export {
        destination,
        folder,
        campaign,
        notes,
    } = request;
    if notes.is_empty() {
        return Err(invalid("Choose a session with a transcript or recording."));
    }
    let mut entries = Vec::new();
    let mut audio = BTreeSet::new();
    let mut index = Index {
        version: VERSION,
        campaign,
        actors: read(&folder.join("actors.json"))?,
        cast: read(&folder.join("Cast.json"))?,
        references: references::Library::load(&folder)?.documents,
        reviewed: review::reviewed(&folder)?,
        sessions: BTreeMap::new(),
        recordings: BTreeMap::new(),
    };
    for doc in &mut index.references {
        doc.vault = None;
    }
    let mut lines = BTreeSet::new();
    let mut session_bytes = 0u64;
    for Note { id, markdown } in notes {
        if index.sessions.contains_key(&id) {
            return Err(invalid("The same session was selected twice."));
        }
        let prefix = id.to_string().to_uppercase();
        entries.push(Entry::Text {
            name: format!("{prefix}/transcript.md"),
            text: markdown,
        });
        let session = snapshot(
            &folder,
            id,
            format!("{prefix}/{prefix}.jsonl"),
            &mut entries,
            &mut audio,
        )?;
        lines.extend(session.events.iter().map(|event| event.line_id));
        let encoded = to_raw_value(&session)?;
        session_bytes = session_bytes.saturating_add(encoded.get().len() as u64);
        if session_bytes > MAX_TEXT {
            return Err(invalid(
                "This campaign is too large for one ZIP. Export sessions separately.",
            ));
        }
        index.sessions.insert(id, encoded);
    }
    index
        .cast
        .stages
        .retain(|id, _| index.sessions.contains_key(id));
    index.reviewed.retain(|id, _| lines.contains(id));
    for doc in &mut index.references {
        doc.retain_citations(|id| lines.contains(id));
    }
    let scratch = tempfile::tempdir_in(
        destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new(".")),
    )?;
    for id in audio {
        for base in [
            folder.clone(),
            folder.join("SharedAudio"),
            folder.join("Bin"),
        ] {
            let package = archive::package(&base, id);
            let Some(start) = read::<Option<f64>>(&package.join("recording-start.json"))? else {
                continue;
            };
            let mut codec = read::<Option<String>>(&package.join("recording-format.json"))?
                .unwrap_or_else(|| "wav".into());
            if !CODECS.contains(&codec.as_str()) {
                return Err(invalid("Unknown recording format."));
            }
            if crate::recording::pending(&package) {
                return Err(invalid(
                    "Recording recovery is pending. Reopen the campaign before exporting.",
                ));
            }
            let source = package.join(format!("recording.{codec}"));
            let tracks = crate::recording::track_paths(&source);
            let separated = crate::recording::open_tracks(&source)?.is_some();
            let solo = crate::recording::solo_bytes(&source)?.is_some();
            let mut path = source;
            if !path.is_file() && package.join("recording.wav").is_file() {
                codec = "wav".into();
                path = package.join("recording.wav");
            }
            let generated_mix = !path.is_file();
            if generated_mix {
                if !separated && !solo {
                    continue;
                }
                let wav = if solo {
                    tracks[0].clone()
                } else {
                    let out = scratch.path().join(format!("{id}.wav"));
                    crate::recording::mix_wav(&tracks[0], &out)?;
                    out
                };
                let encoded = scratch.path().join(format!("{id}.{codec}"));
                // AIFF uses a 32-bit container size. Keep RF64 for oversized
                // sources even when a converter silently wraps the AIFF header.
                let oversized_aiff =
                    codec == "aiff" && wav.metadata()?.len() > u64::from(u32::MAX - 10);
                if codec != "wav" && !oversized_aiff && encode(&wav, &encoded, &codec)? {
                    path = encoded;
                    if !solo {
                        fs::remove_file(wav)?;
                    }
                } else {
                    path = wav;
                    codec = "wav".into();
                }
            }
            let name = format!("{}/recording.{codec}", id.to_string().to_uppercase());
            entries.push(Entry::File {
                name: name.clone(),
                path,
            });
            if separated || solo {
                for path in tracks.into_iter().take(if solo { 1 } else { 2 }) {
                    entries.push(Entry::File {
                        name: format!(
                            "{}/{}",
                            id.to_string().to_uppercase(),
                            path.file_name()
                                .ok_or_else(|| invalid("Missing recording filename."))?
                                .to_string_lossy()
                        ),
                        path,
                    });
                }
            }
            index.recordings.insert(
                id,
                Recording {
                    name,
                    start,
                    separated,
                    generated_mix,
                    solo,
                },
            );
            break;
        }
    }
    // Keep export and import limits symmetric so we never produce an unreadable bundle.
    let mut size = IndexSize::default();
    serde_json::to_writer(&mut size, &index)?;
    let mut total = size.0;
    let mut feeds = 0u64;
    for entry in &entries {
        total = total.saturating_add(match entry {
            Entry::File { path, .. } => path.metadata()?.len(),
            Entry::Text { name, text } => {
                if name.ends_with(".jsonl") {
                    feeds = feeds.saturating_add(text.len() as u64);
                }
                text.len() as u64
            }
        });
    }
    if entries.len() >= MAX_FILES || total > MAX_TOTAL || feeds > MAX_TEXT || size.0 > MAX_TEXT {
        return Err(invalid(
            "This campaign is too large for one ZIP. Export sessions separately.",
        ));
    }
    zip_export::write_indexed_archive(
        Manifest {
            destination,
            entries,
        },
        INDEX,
        &index,
    )
}

fn inspect(zip: &mut ZipArchive<File>) -> StorageResult<Vec<String>> {
    let mut seen = BTreeSet::new();
    let mut names = vec![];
    let mut remaining = MAX_TOTAL;
    let mut metadata = MAX_TEXT * 2;
    if zip.len() > MAX_FILES {
        return Err(invalid("Too many files in this ZIP."));
    }
    for i in 0..zip.len() {
        let file = zip.by_index_raw(i)?;
        let name = file.name()?;
        if file.enclosed_name().is_none()
            || name.contains(['\\', ':', '\0'])
            || file.is_symlink()
            || name
                .trim_end_matches('/')
                .split('/')
                .any(|s| matches!(s, "" | "." | ".."))
            || !seen.insert(name.to_lowercase())
        {
            return Err(invalid("Unsafe or duplicate ZIP entry."));
        }
        if file.is_dir() {
            continue;
        }
        remaining = remaining
            .checked_sub(file.size())
            .ok_or_else(|| invalid("The ZIP exceeds 128 GiB."))?;
        if name == INDEX || name.ends_with(".jsonl") {
            metadata = metadata
                .checked_sub(file.size())
                .ok_or_else(|| invalid("Too much transcript data in this ZIP."))?;
        }
        names.push(name.into_owned());
    }
    Ok(names)
}

// Never extract to an archive-supplied path. Limit the actual decompressed
// bytes too, and read to EOF so that the ZIP reader verifies the CRC.
fn copy(
    zip: &mut ZipArchive<File>,
    name: &str,
    max: u64,
    mut out: impl Write,
) -> StorageResult<()> {
    let file = zip.by_name(name)?;
    let size = file.size();
    if size > max || io::copy(&mut file.take(size + 1), &mut out)? != size {
        return Err(invalid("Invalid or oversized file in ZIP."));
    }
    Ok(())
}

fn text(zip: &mut ZipArchive<File>, name: &str) -> StorageResult<String> {
    let mut bytes = vec![];
    copy(zip, name, MAX_TEXT, &mut bytes)?;
    Ok(String::from_utf8(bytes)?)
}

#[cfg(unix)]
fn available_space(path: &Path) -> io::Result<u64> {
    let stat = rustix::fs::statvfs(path)?;
    let block_size = if stat.f_frsize == 0 {
        stat.f_bsize
    } else {
        stat.f_frsize
    };
    Ok(stat.f_bavail.saturating_mul(block_size))
}

#[cfg(windows)]
fn available_space(path: &Path) -> io::Result<u64> {
    use std::{os::windows::ffi::OsStrExt, ptr::null_mut};
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    // The staging path ends in a directory name. Windows requires a trailing
    // separator for UNC paths.
    let directory: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain([u16::from(b'\\'), 0])
        .collect();
    let mut available = 0;
    // SAFETY: directory is NUL terminated and available is writable for this call.
    #[expect(unsafe_code)]
    let ok =
        unsafe { GetDiskFreeSpaceExW(directory.as_ptr(), &mut available, null_mut(), null_mut()) };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(available)
}

#[cfg(not(any(unix, windows)))]
fn available_space(_path: &Path) -> io::Result<u64> {
    Err(io::ErrorKind::Unsupported.into())
}

fn require_space(available: io::Result<u64>, bytes: u64) -> StorageResult<()> {
    let available = available.map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("Could not check free space for ZIP import: {error}"),
        )
    })?;
    if available < IMPORT_RESERVE || bytes > available - IMPORT_RESERVE {
        return Err(io::Error::other("Not enough free space to import the ZIP recordings.").into());
    }
    Ok(())
}

fn copy_recording(
    input: impl Read,
    size: u64,
    mut output: impl Write,
    buffer: &mut [u8],
    available: impl Fn() -> io::Result<u64>,
) -> StorageResult<()> {
    let mut input = input.take(size + 1);
    let mut remaining = size;
    loop {
        // Read through EOF to verify the ZIP CRC, without writing any excess bytes.
        let bytes = input.read(buffer)?;
        if bytes == 0 && remaining == 0 {
            return Ok(());
        }
        if bytes == 0 || bytes as u64 > remaining {
            return Err(invalid("Invalid recording size in ZIP."));
        }
        require_space(available(), bytes as u64)?;
        output.write_all(&buffer[..bytes])?;
        remaining -= bytes as u64;
    }
}

/// Stream-check all ZIP checksums and expected member names before publishing
/// a freshly staged, single-session recovery copy. Nothing is extracted.
///
/// # Errors
/// Rejects invalid ZIP data, missing expected files and mismatched session IDs.
pub fn verify_session_copy(path: &Path, session: Uuid) -> StorageResult<()> {
    let mut zip = ZipArchive::new(File::open(path)?)?;
    let names = inspect(&mut zip)?;
    let index: Index = serde_json::from_str(&text(&mut zip, INDEX)?)?;
    let expected = index
        .sessions
        .get(&session)
        .filter(|_| index.version == VERSION && index.sessions.len() == 1)
        .ok_or_else(|| invalid("Invalid session backup."))?;
    let expected: Session = serde_json::from_str(expected.get())?;
    if !names.contains(&expected.feed) {
        return Err(invalid("Missing transcript in ZIP."));
    }
    for (id, audio) in index.recordings {
        let prefix = id.to_string().to_uppercase();
        if !names.contains(&audio.name)
            || (audio.separated || audio.solo)
                && !names.contains(&format!("{prefix}/recording.microphone.wav"))
            || audio.separated && !names.contains(&format!("{prefix}/recording.discord.wav"))
        {
            return Err(invalid("Missing recording in ZIP."));
        }
    }
    for name in names {
        if name != INDEX {
            copy(&mut zip, &name, MAX_TOTAL, io::sink())?;
        }
    }
    Ok(())
}

fn legacy_index(names: &[String], start: f64) -> StorageResult<Index> {
    let mut sessions = BTreeMap::new();
    let mut recordings = BTreeMap::new();
    for name in names {
        let Some((folder, file)) = name.split_once('/') else {
            continue;
        };
        let Ok(id) = folder.parse::<Uuid>() else {
            continue;
        };
        let Some((stem, ext)) = file.rsplit_once('.') else {
            continue;
        };
        let own = stem.parse::<Uuid>().ok() == Some(id);
        if ext == "jsonl" && (own || stem.eq_ignore_ascii_case("transcript")) {
            if sessions
                .insert(
                    id,
                    to_raw_value(&Session {
                        feed: name.clone(),
                        ..Default::default()
                    })?,
                )
                .is_some()
            {
                return Err(invalid("The ZIP has conflicting session feeds."));
            }
        } else if CODECS.contains(&ext) {
            let source = if stem.eq_ignore_ascii_case("recording") {
                id
            } else if let Ok(source) = stem.parse() {
                source
            } else {
                continue;
            };
            recordings.insert(
                source,
                Recording {
                    separated: false,
                    generated_mix: false,
                    solo: false,
                    name: name.clone(),
                    start,
                },
            );
        }
    }
    Ok(Index {
        version: 0,
        campaign: Campaign {
            id: Uuid::new_v4(),
            name: "Imported transcripts".into(),
            server_name: String::new(),
            channel_members: vec![],
            gm: None,
            default_actors: BTreeMap::new(),
            character_levels: Default::default(),
        },
        actors: vec![],
        cast: Cast::default(),
        references: vec![],
        reviewed: BTreeMap::new(),
        sessions,
        recordings,
    })
}

fn valid_time(time: f64) -> bool {
    time.abs() < 250_000_000_000.
}

fn valid_line(line: &Value, id: Uuid, session: Uuid) -> bool {
    archive::line_id(line, "id") == Some(id)
        && archive::line_id(line, "session") == Some(session)
        && line["sessionStart"].as_f64().is_some_and(valid_time)
        && line["time"].as_f64().is_some_and(valid_time)
        && match line["source"].as_str() {
            Some("Foundry") => serde_json::from_value::<crate::foundry::Event>(
                line["foundry"].clone(),
            )
            .is_ok_and(|event| {
                event.valid()
                    && line["speaker"] == event.user
                    && line["actor"] == json!(event.token)
                    && line["text"] == event.text
            }),
            Some("Microphone" | "Discord") => line["foundry"].is_null(),
            _ => false,
        }
        && line["speaker"].is_string()
        && line["text"].is_string()
        && ["actor", "originalText"]
            .iter()
            .all(|k| line[k].is_null() || line[k].is_string())
        && ["audioSessionID", "originLineID"]
            .iter()
            .all(|k| line[k].is_null() || archive::line_id(line, k).is_some())
        && (line["recordingOffset"].is_null()
            || line["recordingOffset"].as_f64().is_some_and(valid_time))
        && (line["durationMs"].is_null()
            || line["durationMs"]
                .as_u64()
                .is_some_and(|n| n < i64::MAX as u64))
        && durations(&line["speakerDurationsMs"])
        && crate::classification::valid(line)
        && crate::timing::valid_words(line)
}

fn durations(value: &Value) -> bool {
    value.is_null()
        || value.as_object().is_some_and(|map| {
            map.values()
                .all(|v| v.as_u64().is_some_and(|n| n < i64::MAX as u64))
        })
}

fn journal(
    id: Uuid,
    events: &[Event],
    records: &[String],
    seen: &mut BTreeSet<Uuid>,
) -> StorageResult<Vec<u8>> {
    if events.len() != records.len() {
        return Err(invalid("The ZIP is missing transcript events."));
    }
    let mut targets = BTreeMap::new();
    let mut immutable = BTreeSet::new();
    let mut manuals = BTreeSet::new();
    let mut folds = HashMap::new();
    let mut bytes = vec![];
    for (index, (event, raw)) in events.iter().zip(records).enumerate() {
        let record: Value = serde_json::from_str(raw)?;
        let seq = index as u64 + 1;
        let mut merged_children = Vec::new();
        let valid = record["seq"].as_u64() == Some(seq)
            && valid_time(event.publish_at)
            && ["speaker", "text", "actor", "after_type"]
                .iter()
                .all(|k| record[k].is_null() || record[k].is_string())
            && [
                "ref",
                "after",
                "manual",
                "start_ms",
                "end_ms",
                "recording_offset_ms",
                "duration_ms",
                "timeline_ms",
            ]
            .iter()
            .all(|k| {
                record[k].is_null() || record[k].as_u64().is_some_and(|v| v < i64::MAX as u64 - 1)
            })
            && (record["audio_session_id"].is_null()
                || archive::line_id(&record, "audio_session_id").is_some())
            && record.get("timeline_ms").is_none_or(|t| {
                t.as_u64().is_some_and(|ms| ms < 250_000_000_000_000)
                    && record["type"] == "correction"
                    && record.get("duration_ms").is_some()
            })
            && durations(&record["speaker_durations_ms"])
            && crate::classification::valid(&record)
            && crate::timing::valid_words(&record)
            && (record["edit_source"].is_null() || record["edit_source"].is_string())
            && record.get("merged_refs").is_none_or(|refs| {
                event.line.is_none()
                    && refs.as_array().is_some_and(|children| {
                        let mut distinct = BTreeSet::new();
                        children.iter().all(|child| {
                            child
                                .as_u64()
                                .filter(|seq| distinct.insert(*seq) && !immutable.contains(seq))
                                .and_then(|seq| targets.get(&seq))
                                .filter(|&&id| id != event.line_id)
                                .is_some_and(|&id| {
                                    merged_children.push(id);
                                    true
                                })
                        }) && (if children.is_empty() {
                            record["merged_duration_ms"].is_null()
                        } else {
                            record["merged_duration_ms"]
                                .as_i64()
                                .is_some_and(|v| v >= 0)
                        })
                    })
            });
        let link = match (
            record["type"].as_str(),
            record["manual"].as_u64(),
            &event.line,
        ) {
            (Some("foundry"), None, Some(line)) => {
                immutable.insert(seq);
                record["start_ms"].is_u64()
                    && line["source"] == "Foundry"
                    && record["foundry"] == line["foundry"]
                    && record.as_object().is_some_and(|item| {
                        item.keys().all(|key| {
                            matches!(
                                key.as_str(),
                                "seq"
                                    | "type"
                                    | "start_ms"
                                    | "recording_offset_ms"
                                    | "audio_session_id"
                                    | "foundry"
                            )
                        })
                    })
            }
            (Some("speech"), None, Some(_)) => record["start_ms"]
                .as_u64()
                .zip(record["end_ms"].as_u64())
                .is_some_and(|(a, b)| a <= b),
            (Some("correction"), Some(manual), Some(_)) => {
                let after = record["after"].as_u64().unwrap_or_default();
                let anchor = match record["after_type"].as_str() {
                    Some("seq") => targets.contains_key(&after),
                    Some("manual") => manuals.contains(&after),
                    _ => false,
                };
                anchor && manual > 0 && manuals.insert(manual)
            }
            (Some("correction"), None, None) => {
                record["ref"]
                    .as_u64()
                    .filter(|r| !immutable.contains(r))
                    .and_then(|r| targets.get(&r))
                    == Some(&event.line_id)
            }
            _ => false,
        };
        if !valid || !link || (record["type"] != "foundry" && !record["foundry"].is_null()) {
            return Err(invalid(format!(
                "Invalid transcript event {seq} in the ZIP."
            )));
        }
        if let Some(line) = &event.line {
            if !seen.insert(event.line_id)
                || !valid_line(line, event.line_id, id)
                || (line["source"] == "Foundry") != immutable.contains(&seq)
                || crate::classification::tag(line) != crate::classification::tag(&record)
                || (!immutable.contains(&seq)
                    && ["speaker", "text", "actor"]
                        .iter()
                        .any(|key| record[key] != line[key]))
            {
                return Err(invalid(format!(
                    "Invalid transcript row at sequence {seq}."
                )));
            }
            targets.insert(seq, event.line_id);
        }
        if record.get("merged_refs").is_some() {
            if merged_children.is_empty() {
                folds.remove(&event.line_id);
            } else {
                folds.insert(event.line_id, merged_children);
            }
        }
        let mut entry = serde_json::to_value(event)?;
        entry["record"] = record;
        serde_json::to_writer(&mut bytes, &entry)?;
        bytes.push(b'\n');
    }
    archive::merge_parents(&folds)?;
    Ok(bytes)
}

fn store(package: &Path, name: &str, value: &impl Serialize) -> StorageResult<()> {
    archive::write_json(&package.join(name), &serde_json::to_value(value)?)
}

/// Validate an archive and import its sessions under the transcript root.
///
/// # Errors
/// Rejects malformed, unsafe or conflicting archive contents. Extracting files or
/// registering the imported campaign can also fail. Recording extraction requires
/// enough free space on the transcript volume to preserve an import reserve.
pub fn import(root: &Path, path: &Path) -> StorageResult<Imported> {
    import_with_space(root, path, available_space)
}

fn import_with_space(
    root: &Path,
    path: &Path,
    available: impl Fn(&Path) -> io::Result<u64>,
) -> StorageResult<Imported> {
    import_file(root, File::open(path)?, available, None)
}

fn import_file(
    root: &Path,
    file: File,
    available: impl Fn(&Path) -> io::Result<u64>,
    mut migration: Option<&mut bulk::Batch>,
) -> StorageResult<Imported> {
    let fallback_start = file
        .metadata()?
        .modified()?
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        - 978307200.;
    let mut zip = ZipArchive::new(file)?;
    let names = inspect(&mut zip)?;
    if let Some(batch) = migration.as_deref_mut() {
        batch.reserve(&mut zip)?;
    }
    let legacy = !names.iter().any(|name| name == INDEX);
    let mut index = if legacy {
        legacy_index(&names, fallback_start)?
    } else {
        let index: Index = serde_json::from_str(&text(&mut zip, INDEX)?)?;
        if index.version != VERSION {
            return Err(invalid(
                "Unsupported Power Word Quill ZIP version. Update Power Word Quill and try again.",
            ));
        }
        index
    };
    if index.sessions.is_empty() {
        return Err(invalid("No Power Word Quill sessions found in this ZIP."));
    }
    if let Some(batch) = migration.as_deref_mut() {
        batch.register(&index)?;
    }
    archive::directory(root)?;
    let stage = tempfile::tempdir_in(root)?;
    let folder = stage.path().join(".callnotes");
    let mut seen = BTreeSet::new();
    let mut sources = BTreeSet::new();
    let mut used = BTreeSet::new();
    for (&id, raw) in &index.sessions {
        let mut session: Session = serde_json::from_str(raw.get())?;
        if !session.feed.ends_with(".jsonl") || !used.insert(session.feed.clone()) {
            return Err(invalid("Invalid session feed in ZIP."));
        }
        let feed = text(&mut zip, &session.feed)?;
        if !feed.is_empty() && !feed.ends_with('\n') {
            return Err(invalid("The ZIP contains an incomplete transcript."));
        }
        let records: Vec<String> = feed.lines().map(str::to_owned).collect();
        if legacy {
            let raw = campaigns::recover_records(id, fallback_start, records.clone())?;
            session.events = serde_json::Deserializer::from_slice(&raw)
                .into_iter::<Event>()
                .collect::<Result<_, _>>()?;
        }
        if legacy && records.is_empty() && !index.recordings.contains_key(&id) {
            return Err(invalid(
                "This ZIP contains an empty session without a recording.",
            ));
        }
        let bytes = journal(id, &session.events, &records, &mut seen)?;
        let ids: BTreeSet<_> = session.events.iter().map(|event| event.line_id).collect();
        session.binned.retain(|line| ids.contains(line));
        session.removed.retain(|line| ids.contains(line));
        session
            .highlights
            .retain(|h| ids.contains(&h.line) && !session.removed.contains(&h.line));
        sources.insert(id);
        sources.extend(
            session
                .events
                .iter()
                .filter_map(|e| archive::line_id(e.line.as_ref()?, "audioSessionID")),
        );
        let package = archive::prepare_package(&folder, id)?;
        if let Some(notes) = &mut session.chapters {
            notes.validate()?;
            notes.retain(|line| ids.contains(&line) && !session.removed.contains(&line));
            notes.write(&package)?;
        }
        fs::write(package.join("feed-journal.jsonl"), bytes)?;
        fs::write(
            stage
                .path()
                .join(format!("{}.jsonl", id.to_string().to_uppercase())),
            feed,
        )?;
        store(&package, "highlights.json", &session.highlights)?;
        store(&package, "binned-entries.json", &session.binned)?;
        store(&package, "removed-entries.json", &session.removed)?;
        if let Some(name) = &session.name {
            archive::rename_session(&folder, id, name)?;
        }
        if let Some(merged) = &session.merged {
            if !valid_time(merged.start) || !valid_time(merged.last_transcribed) {
                return Err(invalid("Invalid merged session time."));
            }
            store(&package, "merged-session.json", merged)?;
        }
    }
    let mut recordings = Vec::new();
    let mut isolated = Vec::new();
    for (id, recording) in index.recordings {
        if !sources.contains(&id)
            || !used.insert(recording.name.clone())
            || !valid_time(recording.start)
        {
            return Err(invalid("Unexpected recording in ZIP."));
        }
        let codec = recording
            .name
            .rsplit_once('.')
            .map(|(_, ext)| ext)
            .filter(|ext| CODECS.contains(ext))
            .ok_or_else(|| invalid("Unsupported recording format in ZIP."))?;
        let base = if index.sessions.contains_key(&id) {
            folder.clone()
        } else {
            folder.join("SharedAudio")
        };
        let package = archive::prepare_package(&base, id)?;
        let mix = package.join(format!("recording.{codec}"));
        if recording.generated_mix {
            if recording.separated == recording.solo {
                return Err(invalid("Invalid exported source layout."));
            }
            copy(&mut zip, &recording.name, MAX_TOTAL, io::sink())?;
        } else {
            if recording.solo {
                return Err(invalid("Invalid solo recording."));
            }
            recordings.push((recording.name.clone(), mix.clone()));
        }
        if recording.separated || recording.solo {
            if recording.solo {
                crate::recording::mark_solo(&mix)?;
            }
            for path in crate::recording::track_paths(&mix)
                .into_iter()
                .take(if recording.solo { 1 } else { 2 })
            {
                let name = format!(
                    "{}/{}",
                    id.to_string().to_uppercase(),
                    path.file_name()
                        .ok_or_else(|| invalid("Missing recording filename."))?
                        .to_string_lossy()
                );
                if !used.insert(name.clone()) {
                    return Err(invalid("Duplicate isolated recording."));
                }
                recordings.push((name, path));
            }
            isolated.push(mix);
        }
        store(&package, "recording-start.json", &recording.start)?;
        store(&package, "recording-format.json", &codec)?;
    }
    if legacy {
        let lines = archive::load(&folder)?;
        index.campaign.channel_members = lines
            .iter()
            .filter_map(|line| line["speaker"].as_str())
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        index.actors = lines
            .iter()
            .filter_map(|line| line["actor"].as_str())
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
    }
    index
        .cast
        .stages
        .retain(|id, _| index.sessions.contains_key(id));
    index.reviewed.retain(|id, _| seen.contains(id));
    store(&folder, "actors.json", &index.actors)?;
    store(&folder, "Cast.json", &index.cast)?;
    store(&folder, "ReviewedEntries.json", &index.reviewed)?;
    for doc in &mut index.references {
        doc.vault = None;
    }
    for doc in &mut index.references {
        doc.retain_citations(|id| seen.contains(id));
    }
    references::Library::save(&folder, &index.references)?;
    if !recordings.is_empty() {
        // Budget only recordings we will actually write, after staging metadata.
        let mut total = 0u64;
        for (name, _) in &recordings {
            total = total.saturating_add(zip.by_name(name)?.size());
        }
        if total > MAX_TOTAL {
            return Err(invalid("The ZIP exceeds 128 GiB."));
        }
        require_space(available(stage.path()), total)?;
        let mut buffer = vec![0; 256 << 10];
        for (name, path) in recordings {
            let input = zip.by_name(&name)?;
            let size = input.size();
            copy_recording(input, size, File::create_new(path)?, &mut buffer, || {
                available(stage.path())
            })?;
        }
    }
    for mix in isolated {
        crate::recording::open_tracks(&mix)?;
    }
    let campaign = if migration.is_some() {
        // Validate the CRC of unconsumed members too, including Markdown.
        for name in names {
            if name != INDEX && !used.contains(&name) {
                copy(&mut zip, &name, MAX_TOTAL, io::sink())?;
            }
        }
        campaigns::install_recovery(root, stage.path(), index.campaign)?
    } else {
        campaigns::install_import(root, stage.path(), index.campaign)?
    };
    Ok(Imported {
        campaign,
        legacy,
        sessions: index.sessions.len(),
    })
}

#[cfg(test)]
mod tests;
