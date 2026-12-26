//! Serve an immutable projection of one session. Keep the archive, the public
//! correction history, binned dialogue and user-controlled paths off the server.
mod confidence;
mod search;
pub(crate) use search::SearchContext;
mod server;
mod stream;
use super::*;
use quill_core::storage::{Index, reference_revision, session_revision};
pub(crate) use server::Share;
use std::sync::{Arc, Mutex};
use tokio::sync::OnceCell;

#[cfg(pwq_web)]
fn asset(name: &str) -> Option<&'static [u8]> {
    static EDITOR: &[u8] = include_bytes!("../../../../../dist/pwq-web.zip");
    include!(concat!(env!("OUT_DIR"), "/web_assets.rs"))
}

#[cfg(not(pwq_web))]
fn asset(_: &str) -> Option<&'static [u8]> {
    None
}

const MAX_BYTES: usize = 32 << 20;

// Retain only one compact transcript. Listener state, URL, recordings and
// lazy word details belong to a particular share and expire when it stops.
#[derive(Default)]
pub(crate) struct SnapshotCache(Mutex<Option<Arc<Snapshot>>>);

struct Snapshot {
    library: Library,
    session: Session,
    revision: String,
    reference_stamp: Option<String>,
    feed: Vec<u8>,
    count: usize,
    timed: Vec<confidence::Timed>,
    tracks: Vec<Option<usize>>,
    sources: Vec<PathBuf>,
    // Include missing sources. A newly restored recording changes the map.
    recordings: BTreeMap<Uuid, Option<(PathBuf, f64)>>,
}

pub(crate) struct Site {
    snapshot: Arc<Snapshot>,
    metadata: Vec<u8>,
    audio: Vec<stream::Recording>,
    context: Arc<SearchContext>,
    annotations: OnceCell<Result<Vec<u8>, &'static str>>,
    flags: OnceCell<Result<Vec<u8>, &'static str>>,
    confidence: OnceCell<Result<Vec<u8>, &'static str>>,
}

impl SnapshotCache {
    pub(crate) fn prepare(
        &self,
        library: &Library,
        session: Uuid,
        audio: bool,
        context: SearchContext,
    ) -> StorageResult<Site> {
        let revision = session_revision(&library.folder, session)?;
        let reference_stamp = (!context.reference_ids.is_empty())
            .then(|| reference_revision(&library.folder))
            .transpose()?;
        let previous = self
            .0
            .lock()
            .ok()
            .and_then(|slot| slot.as_ref().map(Arc::clone));
        let snapshot = match previous {
            Some(cached)
                if cached.library.folder == library.folder
                    && cached.session.id == session
                    && cached.revision == revision
                    && cached.reference_stamp == reference_stamp
                    && cached.recordings_match(audio)? =>
            {
                cached
            }
            _ => Arc::new(Snapshot::build(
                library,
                session,
                audio,
                revision,
                reference_stamp,
            )?),
        };
        let audio = snapshot
            .sources
            .iter()
            .map(|path| stream::Recording::open(path.clone()))
            .collect::<io::Result<Vec<_>>>()?;
        // Regenerate the title for the current language and local time zone.
        #[derive(Serialize)]
        struct Metadata<'a> {
            title: String,
            count: usize,
            references: bool,
            audio: &'a [Option<usize>],
        }
        let metadata = serde_json::to_vec(&Metadata {
            title: snapshot.session.label(),
            count: snapshot.count,
            references: snapshot
                .reference_stamp
                .as_ref()
                .is_some_and(|s| !s.is_empty()),
            audio: &snapshot.tracks,
        })?;
        if !snapshot.current() {
            return Err(io::Error::other(tr(
                "The campaign or session changed. Choose the session again.",
            ))
            .into());
        }
        if let Ok(mut slot) = self.0.lock() {
            *slot = Some(Arc::clone(&snapshot));
        }
        Ok(Site {
            snapshot,
            metadata,
            audio,
            context: Arc::new(context),
            annotations: OnceCell::new(),
            flags: OnceCell::new(),
            confidence: OnceCell::new(),
        })
    }
}

impl Snapshot {
    fn current(&self) -> bool {
        session_revision(&self.library.folder, self.session.id).is_ok_and(|s| s == self.revision)
            && self.reference_stamp.as_ref().is_none_or(|expected| {
                reference_revision(&self.library.folder).is_ok_and(|stamp| &stamp == expected)
            })
    }

    fn recordings_match(&self, audio: bool) -> StorageResult<bool> {
        if audio == self.sources.is_empty() {
            return Ok(false);
        }
        for (&id, previous) in &self.recordings {
            let current = match self.library.recording(id, false)? {
                Some(source) => Some(source),
                None => self.library.recording(id, true)?,
            };
            if &current != previous {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn build(
        library: &Library,
        session: Uuid,
        audio: bool,
        revision: String,
        reference_stamp: Option<String>,
    ) -> StorageResult<Self> {
        // On a cold open replay just the chosen session. Creating a searchable
        // SQLite projection would decode and persist every word before paint.
        let data = library.session_snapshot(session, &revision)?;
        let mut lookup = library.audio_lookup(false);
        let mut sources = Vec::new();
        let mut indexes = BTreeMap::new();
        let mut feed = Vec::new();
        let mut tracks = Vec::new();
        let mut timed = Vec::new();
        let mut count = 0;
        for line in data
            .display_rows(Some(session))
            .filter(|line| !data.binned.contains(&line.id))
        {
            let mut seconds = line
                .recording_offset
                .unwrap_or_else(|| (line.time - line.session_start).max(0.));
            if audio {
                let track = lookup.locate(line)?.map(|(path, position)| {
                    seconds = position;
                    *indexes
                        .entry(line.audio_session_id.unwrap_or(session))
                        .or_insert_with(|| {
                            sources.push(path.to_owned());
                            sources.len() - 1
                        })
                });
                tracks.push(track);
            }
            count += 1;
            let start = feed.len();
            write_row(&mut feed, line, (seconds * 1000.).round() as u64, count)?;
            if line.foundry.is_none()
                && (line.indexed_confidence.is_some() || !line.words.is_empty())
            {
                timed.push(confidence::Timed {
                    id: line.id,
                    seq: count,
                    span: start..feed.len(),
                });
            }
            feed.push(b'\n');
            if feed.len() > MAX_BYTES {
                return Err(io::Error::other(tr(
                    "A session exceeds the WebAssembly editor’s 32 MiB limit. Choose HTML instead.",
                ))
                .into());
            }
        }
        let Some(session) = data
            .sessions
            .into_iter()
            .find(|s| s.id == session && count != 0)
        else {
            return Err(
                io::Error::other(tr("Choose a session with a transcript or recording.")).into(),
            );
        };
        if audio && sources.is_empty() {
            return Err(
                io::Error::other(tr("No recording is available for this selection.")).into(),
            );
        }
        Ok(Self {
            library: library.clone(),
            session,
            revision,
            reference_stamp,
            feed,
            count,
            timed,
            tracks,
            sources,
            recordings: lookup.sources,
        })
    }
}

// Serialize only the browser contract, borrowing existing strings. In
// particular, never forward archive IDs, original wording or relay IDs.
fn write_row(feed: &mut Vec<u8>, line: &Line, offset: u64, seq: usize) -> StorageResult<()> {
    use serde::ser::SerializeMap;
    let mut serializer = serde_json::Serializer::new(feed);
    let mut row = serde::Serializer::serialize_map(&mut serializer, None)?;
    let start = ((line.time - line.session_start).max(0.) * 1000.).round() as u64;
    row.serialize_entry("seq", &seq)?;
    row.serialize_entry("day", &day(line.time).to_string())?;
    row.serialize_entry("start_ms", &start)?;
    row.serialize_entry("recording_offset_ms", &offset)?;
    if line.audio_session_id.is_some_and(|id| id != line.session) {
        // Detached copies must not seek into a different recording.
        row.serialize_entry("audio_session_id", "external")?;
    }
    if let Some(event) = &line.foundry {
        row.serialize_entry("type", "foundry")?;
        row.serialize_entry(
            "foundry",
            &json!({"kind":event.kind,"user":event.user,"token":event.token,"text":event.text}),
        )?;
    } else {
        row.serialize_entry("type", "speech")?;
        row.serialize_entry(
            "source",
            if line.source == "Microphone" {
                "microphone"
            } else {
                "speaker"
            },
        )?;
        if let Some(mean) = line.confidence() {
            row.serialize_entry("confidence", &mean)?;
        }
        row.serialize_entry("speaker", &line.speaker)?;
        row.serialize_entry("actor", &line.actor)?;
        row.serialize_entry("tag", &line.tag)?;
        row.serialize_entry("text", &line.text)?;
        if let Some(duration) = line.duration_ms {
            row.serialize_entry("end_ms", &start.saturating_add(duration))?;
        }
    }
    row.end()?;
    Ok(())
}

#[cfg(test)]
mod tests;
