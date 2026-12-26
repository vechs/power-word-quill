//! The selected isolated input is a local listening choice. Neither playback
//! gains nor this selector change the primary recording or ordinary exports.
use super::*;
use crate::i18n::tr;
use quill_core::recording;
use std::{
    fs::{self, File},
    time::SystemTime,
};

#[derive(Clone, Eq, PartialEq)]
pub(crate) struct Track {
    pub(crate) id: Uuid,
    pub(crate) speaker: String,
    mix: PathBuf,
    path: PathBuf,
    length: u64,
    modified: SystemTime,
    index_modified: SystemTime,
}

fn changed() -> io::Error {
    io::Error::other(tr("The speaker track changed. Select the recording again."))
}

fn index_modified(mix: &Path) -> io::Result<SystemTime> {
    let index = fs::symlink_metadata(mix.with_file_name("recording.speakers.json"))?;
    if !index.is_file() {
        return Err(changed());
    }
    index.modified()
}

pub(crate) fn list(mix: &Path) -> io::Result<Vec<Track>> {
    let tracks = recording::speaker_tracks(mix)?;
    if tracks.is_empty() {
        return Ok(Vec::new());
    }
    let index_modified = index_modified(mix)?;
    tracks
        .into_iter()
        .map(|t| {
            let meta = fs::symlink_metadata(&t.path)?;
            if !meta.is_file() {
                return Err(changed());
            }
            Ok(Track {
                id: t.id,
                speaker: t.speaker,
                mix: mix.to_owned(),
                path: t.path,
                length: meta.len(),
                modified: meta.modified()?,
                index_modified,
            })
        })
        .collect()
}

impl Track {
    fn open(&self, mix: &Path) -> io::Result<File> {
        if self.mix != mix
            || index_modified(mix)? != self.index_modified
            || !fs::symlink_metadata(&self.path)?.is_file()
        {
            return Err(changed());
        }
        let file = File::open(&self.path)?;
        let meta = file.metadata()?;
        if !meta.is_file() || meta.len() != self.length || meta.modified()? != self.modified {
            return Err(changed());
        }
        Ok(file)
    }

    pub(super) fn pcm(&self, mix: &Path, bytes: u64) -> io::Result<File> {
        let mut track = self.open(mix)?;
        let header = recording::wav_header(bytes);
        if self.length != bytes + header.len() as u64 {
            return Err(changed());
        }
        let mut actual = vec![0; header.len()];
        track.read_exact(&mut actual)?;
        if actual != header {
            return Err(changed());
        }
        Ok(track)
    }

    pub(super) fn import_path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn matches(&self, mix: &Path) -> bool {
        self.mix == mix
    }

    pub(crate) fn validate(&self, library: &Library, session: Uuid) -> StorageResult<()> {
        if !library
            .recording(session, false)?
            .is_some_and(|(path, _)| path == self.mix)
            || !list(&self.mix)?.contains(self)
        {
            return Err(changed().into());
        }
        Ok(())
    }

    // A complete, explicit speaker copy is independent of the playback mix,
    // transcript visibility, range edits and all ZIP or server publication.
    pub(crate) fn save(&self, library: &Library, session: Uuid, path: &Path) -> StorageResult<()> {
        self.validate(library, session)?;
        if path.try_exists()? {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        let mut input = self.open(&self.mix)?;
        let mut temp =
            tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
        if io::copy(&mut input, temp.as_file_mut())? != self.length {
            return Err(changed().into());
        }
        temp.as_file().sync_all()?;
        self.validate(library, session)?;
        temp.persist_noclobber(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> StorageResult<(tempfile::TempDir, Library, Uuid, PathBuf)> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let package = library.package(session)?;
        store::write(&package.join("recording-start.json"), &100.)?;
        let path = package.join("recording.wav");
        let mut recorder = Recorder::new(path, 0.)?;
        recorder.ingest(&[0.25; 1600], true, 0.);
        recorder.ingest_speaker(Uuid::from_u128(1), "Tide", &[0.5; 800], 0.05)?;
        recorder.ingest_speaker(Uuid::from_u128(2), "Tide", &[0.125; 1600], 0.)?;
        assert!(recorder.finish()?);
        let (mic, _) = library
            .recording(session, false)?
            .expect("imported recording");
        Ok((dir, library, session, mic))
    }

    #[test]
    fn speaker_copy_requires_correct_recording_and_unchanged_isolated_audio() -> StorageResult<()> {
        let (dir, library, session, mic) = fixture()?;
        let tracks = list(&mic)?;
        assert_eq!(tracks.len(), 2);
        let first = tracks
            .iter()
            .find(|t| t.id == Uuid::from_u128(1))
            .expect("first input");
        let before = fs::read(&first.path)?;
        let dest = dir.path().join("copy.wav");
        assert!(first.save(&library, Uuid::new_v4(), &dest).is_err());
        assert!(!dest.exists());
        first.save(&library, session, &dest)?;
        assert_eq!(fs::read(&dest)?, before);
        assert!(first.save(&library, session, &dest).is_err());
        assert!(first.save(&library, session, &mic).is_err());
        assert!(first.save(&library, session, &first.path).is_err());
        assert_eq!(fs::read(&first.path)?, before);
        let fresh = dir.path().join("second.wav");
        fs::write(&first.path, b"changed")?;
        assert!(first.save(&library, session, &fresh).is_err());
        assert!(!fresh.exists());
        assert!(first.pcm(&mic, 3200).is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn listening_by_id_omits_mic_and_other_same_named_inputs_and_keeps_gain() -> StorageResult<()> {
        let (_dir, _library, _session, mic) = fixture()?;
        let tracks = list(&mic)?;
        let first = tracks
            .iter()
            .find(|t| t.id == Uuid::from_u128(1))
            .expect("first input");
        for (start, muted, expected) in [
            (0., false, 8192i16),
            (0.075, false, 8192i16),
            (0.075, true, 0i16),
        ] {
            let levels = Arc::new(Mutex::new(Levels {
                gain: [100, 50],
                muted: [false, muted],
            }));
            let mut player = play_into(
                &mic,
                start,
                levels,
                Speed::default(),
                Some(first),
                Command::new("cat").stdout(Stdio::piped()),
                Stdio::null(),
            )?;
            let mut bytes = Vec::new();
            player
                .output
                .stdout
                .take()
                .expect("piped samples")
                .read_to_end(&mut bytes)?;
            assert!(player.output.wait()?.success());
            if start == 0. {
                assert_eq!(&bytes[..1600], &[0u8; 1600]);
                assert_eq!(&bytes[1600..], expected.to_le_bytes().repeat(800));
            } else {
                assert_eq!(bytes, expected.to_le_bytes().repeat(400));
            }
        }
        let index = mic.with_file_name("recording.speakers.json");
        fs::remove_file(index)?;
        assert!(first.pcm(&mic, 3200).is_err());
        fs::remove_file(&first.path)?;
        assert!(
            play_into(
                &mic,
                0.,
                Default::default(),
                Speed::default(),
                Some(first),
                Command::new("cat").stdout(Stdio::null()),
                Stdio::null()
            )
            .is_err()
        );
        Ok(())
    }
}
