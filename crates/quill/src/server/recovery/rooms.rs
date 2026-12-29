//! Each room has a separate origin. Browser WAVs already include alignment
//! silence, so adding a second shift here would move every late joiner.
use super::*;
use crate::i18n::tr;
use quill_core::recording::{Recorder, wav_header};

impl Track {
    fn label(&self) -> Option<&str> {
        let (label, suffix) = self.track.strip_prefix("pwq-mic-")?.rsplit_once('-')?;
        let take = Uuid::parse_str(suffix).ok()?;
        (!take.is_nil()
            && take.simple().to_string() == suffix
            && (1..=24).contains(&label.len())
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && self.room.is_some_and(|id| !id.is_nil())
            && matches!(self.opened_ms, Some(1..=253_402_300_799_000))
            && !self.upload_id.is_nil()
            && self.content_type == "audio/wav"
            && (46..=44 + 86_400 * 32_000).contains(&self.size)
            && self.size.is_multiple_of(2))
        .then_some(label)
    }

    pub(super) fn room_label(&self) -> StorageResult<&str> {
        self.label().ok_or_else(|| invalid().into())
    }
}

impl Plan {
    pub(crate) fn has_rooms(&self) -> bool {
        self.reviewed
            .values()
            .flatten()
            .any(|t| t.label().is_some())
    }

    pub(crate) fn room_labels(&self, session: &Session) -> Vec<String> {
        self.reviewed
            .get(&session.id)
            .into_iter()
            .flatten()
            .filter_map(|t| {
                let seconds = (t.size.checked_sub(44)?).div_ceil(32_000);
                Some(format!(
                    "{} {:08x} · {} · {:08x} · {}:{:02}:{:02}",
                    tr("Microphone room"),
                    t.room?.as_fields().0,
                    t.label()?,
                    t.upload_id.as_fields().0,
                    seconds / 3600,
                    (seconds / 60) % 60,
                    seconds % 60
                ))
            })
            .collect()
    }
}

pub(super) fn restore(
    library: &store::Library,
    source: Uuid,
    room: Uuid,
    tracks: &[&Track],
    fetch: impl Fn(&Track, &Path) -> StorageResult<()>,
) -> StorageResult<()> {
    let opened = tracks
        .first()
        .and_then(|t| t.opened_ms)
        .ok_or_else(invalid)?;
    if source == room
        || tracks.len() > 16
        || archive::package(&library.folder, room).try_exists()?
    {
        return Err(invalid().into());
    }
    let staging = tempfile::tempdir_in(&library.folder)?;
    let mut streams = Vec::new();
    let mut ids = BTreeSet::new();
    for &t in tracks {
        let label = t.room_label()?;
        if t.room != Some(room) || t.opened_ms != Some(opened) || !ids.insert(t.upload_id) {
            return Err(invalid().into());
        }
        let path = staging.path().join(t.upload_id.to_string());
        fetch(t, &path)?;
        let mut input = File::open(path)?;
        let mut header = [0; 44];
        input.read_exact(&mut header)?;
        if input.metadata()?.len() != t.size || header.as_slice() != wav_header(t.size - 44) {
            return Err(invalid().into());
        }
        streams.push((t.upload_id, label, input, t.size - 44));
    }
    let package = library.package(room)?;
    let mut recorder = Recorder::new(package.join("recording.wav"), 0.)?;
    let mut buffer = [0; 16_000];
    let mut at = 0.;
    while streams.iter().any(|(_, _, _, left)| *left != 0) {
        for (id, label, input, left) in &mut streams {
            let n = (*left).min(buffer.len() as u64) as usize;
            if n == 0 {
                continue;
            }
            input.read_exact(&mut buffer[..n])?;
            let pcm: Vec<_> = buffer[..n]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|b| f32::from(i16::from_le_bytes(*b)) / f32::from(i16::MAX))
                .collect();
            recorder.ingest_speaker(*id, label, &pcm, at)?;
            *left -= n as u64;
        }
        at += 0.5;
        recorder.flush(at)?;
    }
    if !recorder.finish()? {
        return Err(invalid().into());
    }
    store::write(
        &package.join("recording-start.json"),
        &(opened as f64 / 1000. - 978_307_200.),
    )?;
    store::write(&package.join("recording-format.json"), &"wav")?;
    store::write(
        &package.join("room-source.json"),
        &json!({
            "version":1,"room":room,"session":source,"opened_ms":opened,"uploads":ids
        }),
    )?;
    archive::rename_session(
        &library.folder,
        room,
        &format!("{} · {:08x}", tr("Microphone room"), room.as_fields().0),
    )?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Roll {
    id: Uuid,
    room: Uuid,
    opened_ms: i64,
    offset_ms: u64,
    event_details: Details,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Details {
    kind: String,
    total: i32,
    d20: Option<u8>,
}

// The room gets its own read-only Foundry rows. Never move a room offset into
// the original desktop transcript, which has a different recording clock.
pub(super) fn restore_rolls(
    library: &store::Library,
    room: Uuid,
    tracks: &[&Track],
    rolls: &[Roll],
) -> StorageResult<()> {
    let first = tracks.first().ok_or_else(invalid)?;
    let opened = first.opened_ms.ok_or_else(invalid)?;
    let events = rolls.iter().filter(|r| r.room == room).collect::<Vec<_>>();
    if rolls.len() > 10_000
        || tracks.iter().any(|t| {
            t.room != Some(room) || t.opened_ms != Some(opened) || t.room_rolls != events.len()
        })
    {
        return Err(invalid().into());
    }
    if events.is_empty() {
        return Ok(());
    }
    let start = opened as f64 / 1000. - 978_307_200.;
    let mut seen = BTreeSet::new();
    let mut last = 0;
    let lines = events
        .into_iter()
        .map(|r| {
            if r.opened_ms != opened
                || r.offset_ms >= 86_400_000
                || r.offset_ms < last
                || !seen.insert(r.id)
            {
                return Err(invalid().into());
            }
            last = r.offset_ms;
            let d = &r.event_details;
            let row = json!({"id":r.id,"speaker":"Foundry","tag":"unclassified","source":"Foundry",
            "text":format!("{} · {}",d.kind.replace('_'," "),d.total),"foundry":true,
            "start_ms":r.offset_ms,"recording_offset_ms":r.offset_ms,
            "event_details":{"kind":d.kind,"total":d.total,"d20":d.d20}});
            recover_line(room, start, &row)
        })
        .collect::<StorageResult<Vec<_>>>()?;
    Feed::stage_recovered(library, room, lines.into_iter().map(Ok))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(room: Uuid, frames: u64) -> Track {
        Track {
            track: format!("pwq-mic-Robin-{}", Uuid::new_v4().simple()),
            upload_id: Uuid::new_v4(),
            room: Some(room),
            opened_ms: Some(1_800_000_000_125),
            room_rolls: 0,
            content_type: "audio/wav".into(),
            size: 44 + frames * 2,
        }
    }

    fn fixture(t: &Track, path: &Path) -> StorageResult<()> {
        let mut file = File::create_new(path)?;
        file.write_all(&wav_header(t.size - 44))?;
        file.write_all(&vec![0; t.size as usize - 46])?;
        file.write_all(&1024i16.to_le_bytes())?;
        Ok(())
    }

    #[test]
    fn duplicate_labels_preserve_separate_aligned_voices_and_clock() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let library = store::Library {
            folder: temp.path().to_owned(),
        };
        let room = Uuid::new_v4();
        let source = Uuid::new_v4();
        let a = track(room, 32_001);
        let b = track(room, 58_000);
        restore(&library, source, room, &[&a, &b], fixture)?;
        let package = library.package(room)?;
        let speakers = quill_core::recording::speaker_tracks(&package.join("recording.wav"))?;
        assert_eq!(speakers.len(), 2);
        for speaker in speakers {
            let samples = std::fs::read(speaker.path)?;
            let end = if speaker.id == a.upload_id {
                a.size
            } else {
                assert_eq!(speaker.id, b.upload_id);
                b.size
            } as usize;
            assert_eq!(samples.len() as u64, b.size);
            assert_eq!(&samples[end - 2..end], &1024i16.to_le_bytes());
            assert!(samples[end..].iter().all(|&v| v == 0));
        }
        let start: f64 =
            serde_json::from_reader(File::open(package.join("recording-start.json"))?)?;
        assert_eq!(start, 821_692_800.125);
        let snapshot = library.load(false)?;
        assert!(snapshot.lines.is_empty());
        assert!(snapshot.sessions.iter().any(|s| s.id == room));
        assert!(restore(&library, source, room, &[&a], fixture).is_err());
        Ok(())
    }

    #[test]
    fn room_rolls_restore_as_read_only_events_on_the_reviewed_clock() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = store::Library {
            folder: dir.path().to_owned(),
        };
        let room = Uuid::new_v4();
        let mut a = track(room, 32_000);
        a.room_rolls = 1;
        restore(&library, Uuid::new_v4(), room, &[&a], fixture)?;
        let mut rolls: Vec<Roll> = serde_json::from_value(
            json!([{"room":room,"opened_ms":a.opened_ms,
            "id":Uuid::new_v4(),"offset_ms":750,"event_details":{"kind":"check","total":43,"d20":13}}]),
        )?;
        rolls[0].opened_ms += 1;
        assert!(restore_rolls(&library, room, &[&a], &rolls).is_err());
        rolls[0].opened_ms -= 1;
        assert!(restore_rolls(&library, room, &[&a], &[]).is_err());
        restore_rolls(&library, room, &[&a], &rolls)?;
        let snapshot = library.load(false)?;
        assert_eq!(snapshot.lines.len(), 1);
        let line = &snapshot.lines[0];
        assert_eq!(line.session, room);
        assert_eq!(line.recording_offset, Some(0.75));
        assert_eq!(line.foundry.as_ref().and_then(|e| e.d20), Some(13));
        Ok(())
    }

    #[test]
    fn rejects_ambiguous_clocks_unsafe_names_and_invalid_wav() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let library = store::Library {
            folder: temp.path().to_owned(),
        };
        let room = Uuid::new_v4();
        let source = Uuid::new_v4();
        let a = track(room, 2);
        let mut b = track(room, 2);
        b.opened_ms = Some(100);
        assert!(restore(&library, source, room, &[&a, &b], fixture).is_err());
        assert!(restore(&library, source, room, &[&a, &a], fixture).is_err());
        assert!(
            restore(&library, source, room, &[&a], |_, path| {
                std::fs::write(path, [0; 48])?;
                Ok(())
            })
            .is_err()
        );
        b.track = b.track.replace("Robin", "../../Robin");
        assert!(b.room_label().is_err());
        b = a;
        b.opened_ms = None;
        assert!(b.room_label().is_err());
        assert!(!archive::package(&library.folder, room).try_exists()?);
        Ok(())
    }
}
