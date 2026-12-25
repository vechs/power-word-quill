//! Private mono speaker tracks. Only UUIDs participate in file names.
//! A logical stream can survive a reconnect or a change in transport IDs.
use super::{open_mono, open_tracks, segments, wav_header};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

/// An isolated input synchronized with the primary recording's sample clock.
pub struct SpeakerTrack {
    /// Stable input identity. Display names are allowed to collide.
    pub id: Uuid,
    /// Speaker label at recording time.
    pub speaker: String,
    /// Validated mono 16 kHz WAV or RF64 file.
    pub path: PathBuf,
}

debug_summary!(SpeakerTrack, "id" => id);

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Speaker {
    pub id: Uuid,
    pub speaker: String,
}

impl Speaker {
    pub fn validate(&self) -> io::Result<()> {
        if self.id.is_nil() || self.speaker.trim().is_empty() {
            return Err(io::Error::other("Invalid speaker identity"));
        }
        Ok(())
    }

    pub fn path(&self, mix: &Path) -> PathBuf {
        sidecar(mix, &format!("speaker-{}.wav", self.id))
    }
}

fn sidecar(mix: &Path, extension: &str) -> PathBuf {
    if super::is_microphone(mix) {
        mix.with_extension("").with_extension(extension)
    } else {
        mix.with_extension(extension)
    }
}

#[derive(Serialize, Deserialize)]
struct Index {
    version: u8,
    speakers: Vec<Speaker>,
}

pub(super) fn publish_index(mix: &Path, dir: &Path, speakers: Vec<Speaker>) -> io::Result<()> {
    if speakers.is_empty() {
        return Ok(());
    }
    let mut output = segments::staging(dir)?;
    serde_json::to_writer(
        &mut output,
        &Index {
            version: 1,
            speakers,
        },
    )?;
    segments::publish(output, &sidecar(mix, "speakers.json"))
}

/// Enumerate private speaker tracks in a recording. Accepts either a recording
/// stem or the primary microphone WAV. Ordinary and legacy recordings return
/// an empty list. The mixed remote track already includes these voices.
///
/// # Errors
/// Rejects unsafe or malformed metadata, missing files, symlinks and tracks
/// with a length different from that of the primary recording.
pub fn speaker_tracks(mix: &Path) -> io::Result<Vec<SpeakerTrack>> {
    let index = sidecar(mix, "speakers.json");
    match fs::symlink_metadata(&index) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_file() => return Err(io::Error::other("Invalid speaker index file")),
        Ok(_) => {}
    }
    let index: Index = serde_json::from_reader(io::BufReader::new(File::open(index)?))?;
    if index.version != 1 || index.speakers.is_empty() {
        return Err(io::Error::other("Invalid speaker index"));
    }
    let (_, bytes) = open_tracks(mix)?.ok_or_else(|| io::Error::other("Missing primary tracks"))?;
    let mut ids = BTreeSet::new();
    index
        .speakers
        .into_iter()
        .map(|source| {
            source.validate()?;
            let path = source.path(mix);
            if !ids.insert(source.id)
                || !fs::symlink_metadata(&path)?.is_file()
                || open_mono(&path)?.1 != bytes
            {
                return Err(io::Error::other("Invalid isolated speaker track"));
            }
            Ok(SpeakerTrack {
                id: source.id,
                speaker: source.speaker,
                path,
            })
        })
        .collect()
}

// Use a sparse output per source to keep gaps silent without copying zeros
// for every session where that speaker was absent. Open one file at a time.
pub(super) fn merge(mix: &Path, parts: &[(PathBuf, u64)], total: u64) -> io::Result<()> {
    let mut sources = BTreeMap::new();
    let mut offset = 0;
    for (input, length) in parts {
        for track in speaker_tracks(input)? {
            let (label, spans) = sources
                .entry(track.id)
                .or_insert_with(|| (String::new(), Vec::new()));
            *label = track.speaker;
            spans.push((offset, track.path, *length));
        }
        offset += length;
    }
    let mut speakers = Vec::new();
    let header = wav_header(total);
    for (id, (speaker, spans)) in sources {
        let source = Speaker { id, speaker };
        let mut output = File::create_new(source.path(mix))?;
        output.write_all(&header)?;
        output.set_len(header.len() as u64 + total)?;
        for (offset, path, length) in spans {
            output.seek(SeekFrom::Start(header.len() as u64 + offset))?;
            let (input, available) = open_mono(&path)?;
            if io::copy(&mut input.take(length), &mut output)? != available.min(length) {
                return Err(io::Error::other("Speaker track changed during merge"));
            }
        }
        output.sync_all()?;
        speakers.push(source);
    }
    publish_index(mix, mix.parent().expect("recording directory"), speakers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::{pending, recover, track_paths, Recorder};

    fn sample(path: &Path, frame: u64) -> io::Result<i16> {
        let (mut file, _) = open_mono(path)?;
        file.seek(SeekFrom::Current((frame * 2) as i64))?;
        let mut bytes = [0; 2];
        file.read_exact(&mut bytes)?;
        Ok(i16::from_le_bytes(bytes))
    }

    #[test]
    fn arbitrary_streams_keep_independent_clocks_and_mix_once() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let mix = root.path().join("recording.wav");
        let mut writer = Recorder::new(mix.clone(), 10.)?;
        let ids: Vec<_> = (0..12).map(|_| Uuid::new_v4()).collect();
        writer.ingest(&[0.25; 1600], true, 10.);
        for (i, id) in ids.iter().enumerate() {
            // Names can collide and can never be interpreted as paths.
            writer.ingest_speaker(*id, "../same", &[0.125; 800], 10. + i as f64 / 1000.)?;
        }
        // Per-stream jitter correction and duplicate packet suppression.
        writer.ingest_speaker(ids[0], "../same", &[0.125; 800], 10.)?;
        writer.ingest_speaker(ids[0], "../same", &[-0.25; 800], 10.051)?;
        writer.ingest_speaker(ids[1], "../same", &[0.5; 800], 10.051)?;
        writer.ingest_speaker(ids[0], "../same", &[-0.25; 800], 10.2)?;
        assert!(writer.finish()?);
        let [mic, remote] = track_paths(&mix);
        let tracks = speaker_tracks(&mic)?;
        assert_eq!(tracks.len(), 12);
        for (i, track) in tracks.iter().enumerate() {
            assert_eq!(track.id, ids[i]);
            assert_eq!(track.speaker, "../same");
            assert_eq!(track.path.parent(), Some(root.path()));
            assert_eq!(open_mono(&track.path)?.1, 8000);
            assert_eq!(sample(&track.path, 16 * i as u64)?, 4096);
            assert_eq!(sample(&track.path, 2300)?, 0);
        }
        assert_eq!(sample(&tracks[0].path, 800)?, -8192);
        assert_eq!(sample(&tracks[1].path, 815)?, 4096);
        assert_eq!(sample(&tracks[1].path, 816)?, 16384);
        assert_eq!(sample(&tracks[0].path, 3200)?, -8192);
        assert_eq!(sample(&mic, 0)?, 8192);
        assert_eq!(sample(&remote, 0)?, 4096);
        assert_eq!(sample(&remote, 400)?, i16::MAX);
        assert_eq!(sample(&remote, 1000)?, 8192);
        assert_eq!(sample(&remote, 3200)?, -8192);
        Ok(())
    }

    #[test]
    fn pause_compaction_and_reconnect_reuse_the_same_stream() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let mix = root.path().join("recording.wav");
        let mut writer = Recorder::new(mix.clone(), 5.)?;
        let id = Uuid::new_v4();
        writer.ingest_speaker(id, "A", &[0.25; 1600], 5.)?;
        writer.flush(7.6)?;
        writer.sync()?;
        writer.ingest_speaker(Uuid::new_v4(), "Stale", &[1.; 100], 5.)?;
        // The desktop subtracts pause intervals from all sources.
        let paused = 7.;
        writer.ingest_speaker(id, "A", &[-0.25; 1600], 12.1 - paused)?;
        writer.ingest(&[0.5; 1600], true, 12.1 - paused);
        writer.finish()?;
        let tracks = speaker_tracks(&mix)?;
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, id);
        assert_eq!(open_mono(&tracks[0].path)?.1, 6400);
        assert_eq!(sample(&tracks[0].path, 1599)?, 8192);
        assert_eq!(sample(&tracks[0].path, 1600)?, -8192);
        assert_eq!(sample(&track_paths(&mix)[0], 1600)?, 16384);
        Ok(())
    }

    #[test]
    fn late_joins_and_torn_frames_recover_across_five_minute_parts() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let mix = root.path().join("recording.wav");
        let mut writer = Recorder::new(mix.clone(), 0.)?;
        let ids = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
        writer.ingest(&[0.125; 1600], true, 299.8);
        writer.flush(304.)?;
        writer.ingest_speaker(ids[0], "A", &[0.25; 3200], 299.9)?;
        writer.flush(304.)?;
        writer.ingest_speaker(ids[1], "B", &[-0.5; 1600], 300.1)?;
        writer.flush(304.)?;
        writer.ingest_speaker(ids[2], "C", &[0.75; 1600], 300.2)?;
        writer.flush(304.)?;
        assert!(!recover(root.path())?);
        drop(writer);

        // A torn final frame must be discarded for every track together.
        let tail = root.path().join("recording-segments/00000001.pcm");
        let length = fs::metadata(&tail)?.len();
        File::options()
            .write(true)
            .open(&tail)?
            .set_len(length - 1)?;
        assert!(recover(root.path())?);
        assert!(!pending(root.path()));
        let tracks = speaker_tracks(&mix)?;
        let boundary = 300 * 16_000;
        assert_eq!(tracks.len(), 3);
        for (i, track) in tracks.iter().enumerate() {
            assert_eq!(track.id, ids[i]);
            assert_eq!(sample(&track.path, boundary - 1601)?, 0);
            assert_eq!(open_mono(&track.path)?.1, (boundary + 4799) * 2);
        }
        assert_eq!(sample(&tracks[0].path, boundary - 1)?, 8192);
        assert_eq!(sample(&tracks[0].path, boundary)?, 8192);
        assert_eq!(sample(&tracks[1].path, boundary + 1599)?, 0);
        assert_eq!(sample(&tracks[1].path, boundary + 1600)?, -16384);
        assert_eq!(sample(&tracks[2].path, boundary + 4798)?, 24575);
        Ok(())
    }

    #[test]
    fn merge_keeps_missing_speakers_silent_and_labels_current() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let id = Uuid::new_v4();
        let mut parts = Vec::new();
        for (i, name) in ["A", "", "B"].iter().enumerate() {
            let mix = root.path().join(format!("{i}.wav"));
            let mut writer = Recorder::new(mix.clone(), 0.)?;
            writer.ingest(&[0.125; 12], true, 0.);
            if !name.is_empty() {
                writer.ingest_speaker(id, name, &[0.5; 12], 0.)?;
            }
            writer.finish()?;
            parts.push((mix, 32));
        }
        let merged = root.path().join("recording.wav");
        assert!(crate::recording::merge_tracks(&merged, &parts)?);
        let tracks = speaker_tracks(&merged)?;
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].id, id);
        assert_eq!(tracks[0].speaker, "B");
        let path = &tracks[0].path;
        assert_eq!(open_mono(path)?.1, 96);
        assert_eq!(sample(path, 11)?, 16384);
        assert_eq!(sample(path, 12)?, 0);
        assert_eq!(sample(path, 16)?, 0);
        assert_eq!(sample(path, 32)?, 16384);
        assert_eq!(sample(path, 47)?, 0);
        Ok(())
    }

    #[test]
    fn reject_solo_conflicting_identity_and_unsafe_stems() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let mix = root.path().join("recording.wav");
        let id = Uuid::new_v4();
        let mut solo = Recorder::start(mix.clone(), 0., true)?;
        assert!(solo.ingest_speaker(id, "A", &[1.], 0.).is_err());
        assert!(!solo.finish()?);
        let mut writer = Recorder::new(mix.clone(), 0.)?;
        assert!(writer.ingest_speaker(Uuid::nil(), "A", &[1.], 0.).is_err());
        assert!(writer.ingest_speaker(id, " ", &[1.], 0.).is_err());
        writer.ingest_speaker(id, "A", &[1.], 0.)?;
        assert!(writer.ingest_speaker(id, "B", &[1.], 1.).is_err());
        let target = root.path().join(format!("recording.speaker-{id}.wav"));
        fs::write(&target, b"preserve")?;
        assert!(writer.finish().is_err());
        assert_eq!(fs::read(&target)?, b"preserve");
        fs::remove_file(&target)?;
        assert!(recover(root.path())?);
        assert_eq!(speaker_tracks(&mix)?.len(), 1);
        fs::remove_file(&target)?;
        assert!(speaker_tracks(&mix).is_err());
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(track_paths(&mix)[0].clone(), &target)?;
            assert!(speaker_tracks(&mix).is_err());
        }
        Ok(())
    }
}
