//! Restore a reviewed, completed server snapshot into a fresh local campaign.
//! Server data never supplies paths, prior revisions, credentials or access rights.
use super::*;
use quill_core::foundry::{Dice, DieStyle, Event};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicU64, AtomicUsize};

mod documents;
mod incoming;
mod rooms;
pub(crate) use documents::Document;
use documents::{Manifest, Revision};
pub(crate) use incoming::Incoming;

#[derive(Clone)]
pub(crate) struct Plan {
    workspace: Uuid,
    pub id: Uuid,
    pub name: String,
    pub sessions: Vec<Session>,
    pub rooms: bool,
    pub documents: bool,
    pub attachments: bool,
    revision: Option<Revision>,
    reviewed: BTreeMap<String, Vec<Track>>,
}

#[derive(Default)]
pub(crate) struct Progress {
    sessions: AtomicUsize,
    documents: AtomicUsize,
    bytes: AtomicU64,
    cancelled: AtomicBool,
}

impl Progress {
    pub(crate) fn completed(&self) -> (usize, u64) {
        (
            self.sessions.load(Ordering::Relaxed),
            self.bytes.load(Ordering::Relaxed),
        )
    }

    pub(crate) fn documents_done(&self) -> usize {
        self.documents.load(Ordering::Relaxed)
    }

    pub(crate) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    fn check(&self) -> StorageResult<()> {
        if self.cancelled() {
            return Err(io::Error::from(io::ErrorKind::Interrupted).into());
        }
        Ok(())
    }
}

pub(crate) struct Staged {
    staging: tempfile::TempDir,
    campaign: campaigns::Campaign,
    pub missing_clock: bool,
}

impl Staged {
    pub fn install(self, root: &Path) -> StorageResult<campaigns::Campaign> {
        campaigns::install_recovery(root, &self.staging.path().join("campaign"), self.campaign)
    }
}

#[derive(Deserialize)]
struct Published {
    id: Uuid,
    campaign_id: Uuid,
    version: u64,
    live: bool,
    name: String,
    session_start: Option<f64>,
    lines: Vec<Value>,
}

#[derive(Clone, Deserialize, PartialEq)]
struct Track {
    track: String,
    content_type: String,
    size: u64,
    upload_id: Uuid,
    room: Option<Uuid>,
    opened_ms: Option<i64>,
    #[serde(default)]
    room_rolls: usize,
}

// Buffer just the current range. Never append a partial response or replay
// a local write. The caller pins and validates every GET independently.
fn read_range(
    progress: &Progress,
    chunk: &mut Vec<u8>,
    expected: u64,
    mut fetch: impl FnMut(&mut Vec<u8>) -> StorageResult<()>,
) -> StorageResult<()> {
    let mut retried = false;
    loop {
        progress.check()?;
        chunk.clear();
        let result = fetch(chunk);
        progress.check()?;
        if let Err(error) = result {
            let transient = match error.downcast_ref::<ureq::Error>() {
                Some(ureq::Error::ConnectionFailed | ureq::Error::Timeout(_)) => true,
                Some(ureq::Error::Io(e)) => interrupted_read(e),
                _ => error
                    .downcast_ref::<io::Error>()
                    .is_some_and(interrupted_read),
            };
            if retried || !transient {
                return Err(error);
            }
        } else {
            let len = chunk.len() as u64;
            if len == expected {
                return Ok(());
            }
            if retried || len > expected {
                return Err(invalid().into());
            }
        }
        retried = true;
    }
}

fn interrupted_read(error: &io::Error) -> bool {
    use io::ErrorKind::{BrokenPipe, ConnectionAborted, ConnectionReset, TimedOut, UnexpectedEof};
    matches!(
        error.kind(),
        BrokenPipe | ConnectionAborted | ConnectionReset | TimedOut | UnexpectedEof
    )
}

impl Track {
    fn filename(&self) -> StorageResult<&'static str> {
        match (self.track.as_str(), self.content_type.as_str()) {
            ("microphone", "audio/wav") => Ok("recording.microphone.wav"),
            ("speaker", "audio/wav") => Ok("recording.discord.wav"),
            ("mixed", "audio/wav") => Ok("recording.wav"),
            ("mixed", "audio/mp4") => Ok("recording.m4a"),
            ("mixed", "audio/ogg") => Ok("recording.ogg"),
            ("mixed", "audio/mpeg") => Ok("recording.mp3"),
            ("mixed", "audio/flac") => Ok("recording.flac"),
            ("mixed", "audio/aiff") => Ok("recording.aiff"),
            _ => Err(invalid().into()),
        }
    }

    fn fetch(&self, api: &Api, route: &str, path: &Path, progress: &Progress) -> StorageResult<()> {
        let etag = format!("\"{}\"", self.upload_id);
        let mut output = File::create_new(path)?;
        let mut start = 0;
        if self.size == 0 || self.size > 1024 * 1024 * 1024 * 1024 {
            return Err(invalid().into());
        }
        let mut chunk = Vec::with_capacity((self.size.min(4 * 1024 * 1024) + 1) as usize);
        while start < self.size {
            progress.check()?;
            let end = (start + 4 * 1024 * 1024).min(self.size);
            read_range(progress, &mut chunk, end - start, |buf| {
                let mut response = api
                    .agent
                    .get(api.request(&format!("{route}/{}", self.track))?)
                    .header("Authorization", api.bearer()?)
                    .header("If-Match", &etag)
                    .header("Range", format!("bytes={start}-{}", end - 1))
                    .call()
                    .inspect_err(|e| api.observe_error(e))?;
                if response.status() != 206
                    || response
                        .headers()
                        .get("etag")
                        .is_none_or(|s| s != etag.as_str())
                    || response.headers().get("content-range").is_none_or(|s| {
                        s != format!("bytes {start}-{}/{}", end - 1, self.size).as_str()
                    })
                {
                    return Err(invalid().into());
                }
                let mut bounded = response.body_mut().as_reader().take(end - start + 1);
                bounded.read_to_end(buf)?;
                Ok(())
            })?;
            output.write_all(&chunk)?;
            progress.bytes.fetch_add(end - start, Ordering::Relaxed);
            start = end;
        }
        output.flush()?;
        output.sync_all()?;
        Ok(())
    }
}

#[derive(Deserialize)]
struct Inventory {
    #[serde(flatten)]
    catalog: Catalog,
    recordings: Option<BTreeMap<String, Vec<Track>>>,
    recovery: Option<Manifest>,
}

impl Inventory {
    // Older servers ignore the query parameter. A server advertising a batch
    // must include a list (possibly empty) for every eligible session.
    fn tracks(
        &mut self,
        key: &str,
        legacy: impl FnOnce() -> StorageResult<Vec<Track>>,
    ) -> StorageResult<Vec<Track>> {
        match &mut self.recordings {
            None => legacy(),
            Some(batch) => batch.remove(key).ok_or_else(|| invalid().into()),
        }
    }
}

impl Api {
    pub(crate) fn recovery_options(&self, workspace: Uuid) -> StorageResult<Vec<Plan>> {
        let mut inventory: Inventory = self.get(&format!(
            "workspaces/{workspace}/catalog?recordings=true&recovery=true"
        ))?;
        if inventory.catalog.id != workspace.to_string() {
            return Err(invalid().into());
        }
        let mut plans = inventory.plans(workspace)?;
        for session in std::mem::take(&mut inventory.catalog.sessions)
            .into_iter()
            .filter(|s| !s.live)
        {
            let id = Uuid::parse_str(&session.campaign_id)?;
            if inventory.recovery.is_some() && !plans.contains_key(&id) {
                return Err(invalid().into());
            }
            let plan = plans.entry(id).or_insert_with(|| Plan {
                workspace,
                id,
                name: session.campaign.clone(),
                sessions: Vec::new(),
                rooms: false,
                documents: false,
                attachments: false,
                revision: None,
                reviewed: BTreeMap::new(),
            });
            let (cid, sid) = session.id.split_once('/').ok_or_else(invalid)?;
            let source = Uuid::parse_str(sid)?;
            if Uuid::parse_str(cid)? != id
                || source.is_nil()
                || plan.reviewed.contains_key(&session.id)
            {
                return Err(invalid().into());
            }
            let route = format!("workspaces/{workspace}/sessions/{id}/{source}/audio");
            let tracks = inventory.tracks(&session.id, || self.get(&route))?;
            plan.reviewed.insert(session.id.clone(), tracks);
            plan.sessions.push(session);
        }
        Ok(plans.into_values().collect())
    }
}

impl Plan {
    pub(crate) fn can_recover(&self) -> bool {
        !self.sessions.is_empty() || (self.documents && self.document_count() > 0)
    }

    pub(crate) fn track_count(&self, rooms: bool) -> usize {
        self.reviewed
            .values()
            .flatten()
            .filter(|t| t.room.is_some() == rooms)
            .count()
    }

    pub(crate) fn recording_bytes(&self, audio: bool) -> u64 {
        self.reviewed
            .values()
            .flatten()
            .filter(|t| if t.room.is_some() { self.rooms } else { audio })
            .fold(0u64, |sum, t| sum.saturating_add(t.size))
    }

    #[cfg(test)]
    pub fn stage(&self, api: &Api, root: &Path, audio: bool) -> StorageResult<Staged> {
        self.stage_with_progress(api, root, audio, &Progress::default())
    }

    pub(crate) fn stage_with_progress(
        &self,
        api: &Api,
        root: &Path,
        audio: bool,
        progress: &Progress,
    ) -> StorageResult<Staged> {
        progress.check()?;
        if !self.can_recover() || campaigns::load(root)?.iter().any(|c| c.id == self.id) {
            return Err(invalid().into());
        }
        archive::directory(root)?;
        let staging = tempfile::Builder::new()
            .prefix(".pwq-recovery-")
            .tempdir_in(root)?;
        let library = store::Library {
            folder: staging.path().join("campaign/.callnotes"),
        };
        archive::directory(&library.folder)?;
        let workspace = self.workspace;
        if self.documents {
            let documents = self.download_documents(api, progress)?;
            // Decode before the final grant and revision check. Neither the
            // notebook nor any pictures are visible until campaign install.
            crate::ui::recover_documents(&library.folder, documents, || progress.check())?;
        }
        let mut seen = BTreeSet::new();
        let mut missing_clock = false;
        let fallback = store::now();

        for session in &self.sessions {
            progress.check()?;
            let (cid, sid) = session.id.split_once('/').ok_or_else(invalid)?;
            let id = Uuid::parse_str(sid)?;
            if Uuid::parse_str(cid)? != self.id || session.live || id.is_nil() || !seen.insert(id) {
                return Err(invalid().into());
            }
            let route = format!("workspaces/{workspace}/sessions/{}/{id}", self.id);
            let published: Published = api.get(&route)?;
            if published.id != id
                || published.campaign_id != self.id
                || published.live
                || published.version.to_string() != session.revision
                || published.name != session.name
            {
                return Err(invalid().into());
            }
            missing_clock |= published.session_start.is_none();
            published.write(&library, fallback)?;
            if audio || self.rooms {
                let route = format!("{route}/audio");
                // Each download is pinned to its reviewed upload ID with If-Match.
                let tracks = self.reviewed.get(&session.id).ok_or_else(invalid)?;
                let mut groups: BTreeMap<Uuid, Vec<&Track>> = BTreeMap::new();
                for track in tracks {
                    if let Some(room) = track.room {
                        track.room_label()?;
                        groups.entry(room).or_default().push(track);
                    } else {
                        let filename = track.filename()?;
                        if track.opened_ms.is_some() || track.room_rolls != 0 {
                            return Err(invalid().into());
                        }
                        if audio {
                            track.fetch(
                                api,
                                &route,
                                &library.package(id)?.join(filename),
                                progress,
                            )?;
                        }
                    }
                }
                if self.rooms {
                    let rolls: Vec<rooms::Roll> = if tracks.iter().any(|t| t.room_rolls != 0) {
                        api.get(&format!(
                            "workspaces/{workspace}/sessions/{}/foundry-rolls",
                            session.id
                        ))?
                    } else {
                        Vec::new()
                    };
                    for (room, sources) in groups {
                        if !seen.insert(room) {
                            return Err(invalid().into());
                        }
                        rooms::restore(&library, id, room, &sources, |track, path| {
                            track.fetch(api, &route, path, progress)
                        })?;
                        rooms::restore_rolls(&library, room, &sources, &rolls)?;
                    }
                }
            }
            progress.sessions.fetch_add(1, Ordering::Relaxed);
        }
        progress.check()?;
        // Compare again after the longest step, especially when a recording
        // was replaced or a campaign was revoked during a large download.
        let recordings = audio || self.rooms;
        let query = match (recordings, self.revision.is_some()) {
            (true, true) => "?recordings=true&recovery=true",
            (true, false) => "?recordings=true",
            (false, true) => "?recovery=true",
            (false, false) => "",
        };
        let mut current: Inventory = api.get(&format!("workspaces/{workspace}/catalog{query}"))?;
        if current.catalog.id != workspace.to_string() {
            return Err(invalid().into());
        }
        self.check_revision(&current)?;
        let available = std::mem::take(&mut current.catalog.sessions)
            .into_iter()
            .map(|session| (session.id.clone(), session))
            .collect::<BTreeMap<_, _>>();
        for session in &self.sessions {
            progress.check()?;
            if available.get(&session.id) != Some(session) {
                return Err(invalid().into());
            }
            if recordings {
                let route = format!("workspaces/{workspace}/sessions/{}/audio", session.id);
                let actual = current.tracks(&session.id, || api.get(&route))?;
                if self.reviewed.get(&session.id) != Some(&actual) {
                    return Err(invalid().into());
                }
            }
        }
        self.record_snapshot(&library.folder, api, audio)?;
        progress.check()?;
        Ok(Staged {
            staging,
            missing_clock,
            campaign: campaigns::Campaign {
                id: self.id,
                name: self.name.clone(),
                server_name: String::new(),
                channel_members: Vec::new(),
                gm: None,
                default_actors: BTreeMap::new(),
                character_levels: Default::default(),
            },
        })
    }
}

impl Published {
    fn write(&self, library: &store::Library, fallback: f64) -> StorageResult<()> {
        let start = self.session_start.unwrap_or(fallback);
        if !start.is_finite() || start.abs() > 253_000_000_000. {
            return Err(invalid().into());
        }
        let package = library.package(self.id)?;
        let mut seen = BTreeSet::new();
        let mut highlights = Vec::new();
        let mut marks = BTreeSet::new();
        let mut quotes = review::QuoteBudget::default();
        let lines = self.lines.iter().map(|row| -> StorageResult<store::Line> {
            let line = recover_line(self.id, start, row)?;
            if !seen.insert(line.id) {
                return Err(invalid().into());
            }
            let mut local = Vec::new();
            review::merge_notes(&mut local, line.id, &row["notes"], &line.text, &mut quotes)?;
            for mark in local {
                if !marks.insert(mark.id) {
                    return Err(invalid().into());
                }
                highlights.push(mark);
            }
            Ok(line)
        });
        Feed::stage_recovered(library, self.id, lines)?;
        store::write(&package.join("recording-start.json"), &start)?;
        store::write(&package.join("highlights.json"), &highlights)?;
        archive::rename_session(&library.folder, self.id, &self.name)?;
        Ok(())
    }
}

// Keep the legacy boolean usable by existing clients. Do not copy relay IDs,
// duplicate speaker labels or accept an arbitrary nested event document.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct EventDetails {
    kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    total: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    d20: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dice: Option<Box<Dice>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    die_style: Option<DieStyle>,
}

pub(super) fn publish_event(event: &Event) -> StorageResult<Value> {
    let details = EventDetails {
        kind: event.kind.clone(),
        total: event.total,
        d20: event.d20,
        dice: event.dice.clone(),
        die_style: event.die_style,
    };
    Ok(serde_json::to_value(details)?)
}

fn restore_event(
    row: &Value,
    id: Uuid,
    speaker: &str,
    actor: Option<&str>,
    text: &str,
) -> StorageResult<Option<Event>> {
    let marker = serde_json::from_value::<Option<bool>>(row["foundry"].clone())?;
    let from_foundry = row["source"] == "Foundry";
    if !marker.unwrap_or(from_foundry) {
        if from_foundry || !row["event_details"].is_null() {
            return Err(invalid().into());
        }
        return Ok(None);
    }
    if !from_foundry || text.trim().is_empty() {
        return Err(invalid().into());
    }
    let mut event = Event {
        id: id.to_string(),
        kind: "chat".into(),
        user: speaker.to_owned(),
        token: actor.map(str::to_owned),
        text: text.to_owned(),
        total: None,
        d20: None,
        die_style: None,
        dice: None,
    };
    if !row["event_details"].is_null() {
        let details: EventDetails = serde_json::from_value(row["event_details"].clone())?;
        event.kind = details.kind;
        event.total = details.total;
        event.d20 = details.d20;
        event.dice = details.dice;
        event.die_style = details.die_style;
        if !event.valid() {
            return Err(invalid().into());
        }
    }
    Ok(Some(event))
}

fn recover_line(session: Uuid, start: f64, row: &Value) -> StorageResult<store::Line> {
    let id = Uuid::parse_str(row["id"].as_str().ok_or_else(invalid)?)?;
    let required = |k: &str| {
        row[k]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .ok_or_else(invalid)
    };
    let tag = required("tag")?;
    if id.is_nil() || !quill_core::classification::TAGS.contains(&tag.as_str()) {
        return Err(invalid().into());
    }
    let ms = |k: &str| -> StorageResult<Option<u64>> {
        let n = serde_json::from_value::<Option<u64>>(row[k].clone())?;
        if n.is_some_and(|n| n > 366 * 86_400_000) {
            return Err(invalid().into());
        }
        Ok(n)
    };
    let actor: Option<String> = serde_json::from_value(row["actor"].clone())?;
    // An inserted transcript row is a valid playback anchor before its first edit.
    let text = row["text"]
        .as_str()
        .filter(|s| !s.contains('\0'))
        .ok_or_else(invalid)?
        .to_owned();
    let speaker = required("speaker")?;
    let foundry = restore_event(row, id, &speaker, actor.as_deref(), &text)?;
    Ok(store::Line {
        id,
        session,
        session_start: start,
        time: start + ms("start_ms")?.unwrap_or_default() as f64 / 1000.,
        speaker,
        actor,
        text,
        tag,
        foundry,
        source: required("source")?,
        duration_ms: ms("duration_ms")?,
        recording_offset: ms("recording_offset_ms")?.map(|ms| ms as f64 / 1000.),
        audio_session_id: None,
        origin_line_id: None,
        words: vec![],
        indexed_confidence: None,
        original_text: None,
        speaker_durations_ms: None,
        absorbed_ids: vec![],
    })
}

/// Reuse the normal snapshot reader in a fresh disposable library. The web
/// fixture has display clocks, synthetic roll IDs and quoted highlight text.
pub(crate) fn demo_session(
    library: &store::Library,
    campaign_id: Uuid,
    sample: &mut Value,
) -> StorageResult<()> {
    let mut lines: Vec<Value> = serde_json::from_value(sample["lines"].take())?;
    if lines.is_empty() || lines.len() > 2048 {
        return Err(invalid().into());
    }
    // The tour uses local wall times. Keep the recorded day and clock
    // consistent with the browser even when opened in another time zone.
    let start = sample["recording_date"].as_str().and_then(|day| {
        let clock = lines.first()?["time"].as_str()?;
        let local =
            jiff::civil::DateTime::strptime("%Y-%m-%d %H:%M:%S", format!("{day} {clock}")).ok()?;
        let timestamp = jiff::tz::TimeZone::system()
            .to_ambiguous_timestamp(local)
            .unambiguous()
            .ok()?;
        Some((timestamp.as_millisecond() - 978_307_200_000) as f64 / 1000.)
    });
    let mut first = None;
    for row in &mut lines {
        if row["source"] == "Foundry" {
            row["id"] = json!(Uuid::new_v4());
        }
        if row["actor"] == "" {
            row["actor"] = Value::Null;
        }
        let time = row["time"]
            .as_str()
            .ok_or_else(invalid)?
            .parse::<jiff::civil::Time>()?;
        let secs = u64::try_from(
            i32::from(time.hour()) * 3600
                + i32::from(time.minute()) * 60
                + i32::from(time.second()),
        )?;
        row["start_ms"] = json!(
            secs.checked_sub(*first.get_or_insert(secs))
                .ok_or_else(invalid)?
                * 1000
        );
        let text = row["text"].as_str().ok_or_else(invalid)?.to_owned();
        for note in row["notes"].as_array_mut().ok_or_else(invalid)? {
            let quote = note["text"]
                .as_str()
                .filter(|q| !q.is_empty())
                .ok_or_else(invalid)?;
            let at = text.find(quote).ok_or_else(invalid)?;
            let start = text[..at].encode_utf16().count();
            let end = start + quote.encode_utf16().count();
            note["id"] = json!(Uuid::new_v4());
            note["start"] = json!(start);
            note["end"] = json!(end);
            if note["note"].as_str().is_some_and(|s| !s.is_empty()) {
                note["text"] = note["note"].take();
            }
        }
    }
    let session = Published {
        id: serde_json::from_value(sample["id"].take())?,
        campaign_id,
        version: 1,
        live: false,
        name: serde_json::from_value(sample["name"].take())?,
        session_start: start,
        lines,
    };
    session.write(library, store::now())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn recovery_retries_only_one_interrupted_range_and_discards_partial_bytes() -> StorageResult<()>
    {
        let progress = Progress::default();
        let mut chunk = Vec::new();
        for truncated in [false, true] {
            let mut attempts = 0;
            read_range(&progress, &mut chunk, 3, |buf| {
                attempts += 1;
                if attempts == 1 {
                    buf.extend_from_slice(b"x");
                    if !truncated {
                        return Err(io::Error::from(io::ErrorKind::ConnectionReset).into());
                    }
                } else {
                    buf.extend_from_slice(b"ABC");
                }
                Ok(())
            })?;
            assert_eq!(attempts, 2);
            assert_eq!(chunk, b"ABC");
        }
        for code in [401, 403, 412, 429, 503] {
            let mut attempts = 0;
            assert!(
                read_range(&progress, &mut chunk, 3, |_| {
                    attempts += 1;
                    Err(ureq::Error::StatusCode(code).into())
                })
                .is_err()
            );
            assert_eq!(attempts, 1);
        }
        for len in [2, 4] {
            let mut attempts = 0;
            assert!(
                read_range(&progress, &mut chunk, 3, |buf| {
                    attempts += 1;
                    buf.resize(len, 0);
                    Ok(())
                })
                .is_err()
            );
            assert_eq!(attempts, if len < 3 { 2 } else { 1 });
        }
        let mut attempts = 0;
        assert!(
            read_range(&progress, &mut chunk, 3, |_| {
                attempts += 1;
                progress.cancel();
                Err(ureq::Error::ConnectionFailed.into())
            })
            .is_err()
        );
        assert_eq!(attempts, 1);
        assert_eq!(progress.completed(), (0, 0));
        Ok(())
    }

    #[test]
    fn one_catalog_recovers_many_recording_manifests_with_a_legacy_fallback() -> StorageResult<()> {
        let mut data = json!({"id":"test","name":"Test","sessions":[],"references":[]});
        let mut legacy: Inventory = serde_json::from_value(data.clone())?;
        let mut fallback = 0;
        legacy.tracks("one", || {
            fallback += 1;
            Ok(Vec::new())
        })?;
        assert_eq!(fallback, 1);
        for index in 0..200 {
            data["recordings"][format!("session-{index}")] = json!([]);
        }
        let mut batched: Inventory = serde_json::from_value(data)?;
        for index in 0..200 {
            let tracks =
                batched.tracks(&format!("session-{index}"), || panic!("unexpected request"))?;
            assert!(tracks.is_empty());
        }
        assert!(
            batched
                .tracks("missing", || panic!("unreviewed session"))
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn recordings_are_limited_to_known_tracks_and_formats() {
        let mut track = Track {
            track: "speaker".into(),
            content_type: "audio/wav".into(),
            size: 42,
            upload_id: Uuid::new_v4(),
            room: None,
            opened_ms: None,
            room_rolls: 0,
        };
        assert_eq!(track.filename().ok(), Some("recording.discord.wav"));
        track.track = "../speaker".into();
        assert!(track.filename().is_err());
        track.track = "mixed".into();
        track.content_type = "text/html".into();
        assert!(track.filename().is_err());
    }

    #[test]
    fn blank_insertions_survive_recovery_as_editable_waypoints() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = store::Library {
            folder: dir.path().join(".callnotes"),
        };
        let id = Uuid::new_v4();
        let anchor = Uuid::new_v4();
        let mut row = json!({
            "id":anchor, "speaker":"Taylor", "tag":"unclassified", "text":"",
            "source":"Discord", "start_ms":5500, "recording_offset_ms":3200, "notes":[]
        });
        let published = Published {
            id,
            campaign_id: Uuid::new_v4(),
            name: "Crossing".into(),
            version: 1,
            live: false,
            session_start: Some(100.),
            lines: vec![row.clone()],
        };
        published.write(&library, 300.)?;
        let data = library.load(false)?;
        assert_eq!(data.lines.len(), 1);
        let line = &data.lines[0];
        assert_eq!(
            (line.id, line.time, line.recording_offset),
            (anchor, 105.5, Some(3.2))
        );
        assert!(line.text.is_empty());
        for text in [Value::Null, json!(0), json!("a\0b")] {
            row["text"] = text;
            assert!(recover_line(id, 100., &row).is_err());
        }
        row["source"] = json!("Foundry");
        row["text"] = json!("");
        assert!(recover_line(id, 100., &row).is_err());
        Ok(())
    }

    #[test]
    fn invalid_events_cannot_supply_formulas_or_reclassify_speech() {
        let session = Uuid::new_v4();
        let mut row = json!({
            "id":Uuid::new_v4(), "speaker":"Taylor", "tag":"unclassified", "text":"Check",
            "source":"Foundry","foundry":true,
        });
        for bad in [
            json!({"kind":"check","d20":21,"total":25}),
            json!({"kind":"roll","formula":"2d6"}),
            json!({"kind":"chat","total":8}),
            json!({"kind":"attack","dice":{"faces":[]}}),
            json!({"kind":"turn"}),
            json!({"kind":"roll","d20":10,"total":12,"die_style":{"body":16777216}}),
        ] {
            row["event_details"] = bad;
            assert!(recover_line(session, 1., &row).is_err());
        }
        row["source"] = json!("Discord");
        row["foundry"] = json!(false);
        row["event_details"] = json!({"kind":"roll","d20":10,"total":12});
        assert!(recover_line(session, 1., &row).is_err());
    }

    #[test]
    fn old_snapshots_preserve_public_event_text_and_reject_invalid_lines() -> StorageResult<()> {
        let session = Uuid::new_v4();
        let row = json!({
            "id": Uuid::new_v4(), "tag": "unclassified", "source": "Foundry",
            "foundry": true, "speaker": "Robin", "text": "Check", "start_ms": 1250,
        });
        let line = recover_line(session, 100., &row)?;
        assert_eq!(line.time, 101.25);
        let event = line.foundry.ok_or_else(invalid)?;
        assert_eq!(event.text, "Check");
        assert!(event.total.is_none() && event.d20.is_none());
        for (key, value) in [
            ("id", json!(Uuid::nil())),
            ("start_ms", json!(-1)),
            ("text", Value::Null),
            ("recording_offset_ms", json!(u64::MAX)),
            ("tag", json!("unknown")),
        ] {
            let mut bad = row.clone();
            bad[key] = value;
            assert!(recover_line(session, 100., &bad).is_err(), "{key}");
        }
        Ok(())
    }
}
