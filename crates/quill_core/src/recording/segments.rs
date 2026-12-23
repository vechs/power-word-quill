//! Each file contains 5 minutes of interleaved s16le PCM (mono for solo).
//! A single write order makes a torn tail recoverable to the last whole frame.
use super::{track_paths, wav_header, RATE};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, TryLockError},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const FRAMES: u64 = RATE as u64 * 300;
const MANIFEST: &str = "recording-manifest.json";
const DIRECTORY: &str = "recording-segments";
const LOCK: &str = ".recording-lock";
const STAGING: &str = ".pwq-stage-";

#[derive(Serialize, Deserialize)]
struct Manifest {
    version: u8,
    solo: bool,
    sealed: u64,
    published_frames: Option<u64>,
}

pub(super) struct Segments {
    dir: PathBuf,
    _lock: File,
    state: Manifest,
    active: Option<File>,
    frames: u64,
    failed: bool,
}

fn part(dir: &Path, index: u64) -> PathBuf {
    dir.join(format!("{index:08}.pcm"))
}

fn regular(path: &Path) -> io::Result<File> {
    if !path.symlink_metadata()?.is_file() {
        return Err(io::Error::other("Expected an ordinary recording file"));
    }
    File::open(path)
}

fn sync_directory(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

impl Segments {
    pub(super) fn new(package: &Path, solo: bool) -> io::Result<Self> {
        let dir = package.join(DIRECTORY);
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(package.join(LOCK))?;
        lock.try_lock()?;
        fs::create_dir(&dir)?;
        let segments = Self {
            dir,
            _lock: lock,
            state: Manifest {
                version: 1,
                solo,
                sealed: 0,
                published_frames: None,
            },
            active: None,
            frames: 0,
            failed: false,
        };
        segments.checkpoint()?;
        sync_directory(package)?;
        Ok(segments)
    }

    fn checkpoint(&self) -> io::Result<()> {
        let mut temp = tempfile::Builder::new()
            .prefix(STAGING)
            .tempfile_in(&self.dir)?;
        serde_json::to_writer(&mut temp, &self.state)?;
        temp.as_file().sync_all()?;
        temp.persist(self.dir.join(MANIFEST))?;
        sync_directory(&self.dir)
    }

    pub(super) fn channels(&self) -> usize {
        if self.state.solo {
            1
        } else {
            2
        }
    }

    pub(super) fn append(&mut self, bytes: &[u8]) -> io::Result<()> {
        // A short write followed by an error may have committed some samples.
        // Never retry the same block. Recovery reads the actual on-disk tail.
        if self.failed {
            return Err(io::Error::other(
                "Recording interrupted. Reopen the campaign to recover audio.",
            ));
        }
        self.failed = true;
        let frames = (bytes.len() / (self.channels() * 2)) as u64;
        if self.active.is_none() {
            self.active = Some(File::create_new(part(&self.dir, self.state.sealed))?);
        }
        let file = self.active.as_mut().expect("active segment");
        file.write_all(bytes)?;
        self.frames += frames;
        if self.frames == FRAMES {
            file.sync_all()?;
            self.active = None;
            self.frames = 0;
            self.state.sealed += 1;
            self.checkpoint()?;
        }
        self.failed = false;
        Ok(())
    }

    pub(super) fn sync(&self) -> io::Result<()> {
        if let Some(file) = &self.active {
            file.sync_data()?;
        }
        Ok(())
    }

    pub(super) fn finish(mut self, mix: &Path) -> io::Result<bool> {
        if self.failed {
            return Err(io::Error::other(
                "Recording interrupted. Reopen the campaign to recover audio.",
            ));
        }
        self.sync()?;
        self.active = None;
        let channels = self.channels();
        let stride = channels as u64 * 2;
        let tail = part(&self.dir, self.state.sealed);
        let tail_frames = if tail.try_exists()? {
            regular(&tail)?.metadata()?.len() / stride
        } else {
            0
        };
        // A full final part can exist before its checkpoint is published.
        if tail_frames > FRAMES || self.state.sealed > 1_000_000 {
            return Err(io::Error::other("Invalid audio checkpoint"));
        }
        let frames = self.state.sealed * FRAMES + tail_frames;
        let paths = track_paths(mix);
        if self.state.published_frames.is_none() && frames > 0 {
            let mut outputs = Vec::new();
            for _ in 0..channels {
                let mut file = tempfile::Builder::new()
                    .prefix(STAGING)
                    .tempfile_in(&self.dir)?;
                file.write_all(&wav_header(frames * 2))?;
                outputs.push(file);
            }
            for index in 0..=self.state.sealed {
                let count = if index == self.state.sealed {
                    tail_frames
                } else {
                    FRAMES
                };
                if count == 0 {
                    continue;
                }
                let mut file = regular(&part(&self.dir, index))?;
                if index < self.state.sealed && file.metadata()?.len() != count * stride {
                    return Err(io::Error::other("A sealed audio segment changed length"));
                }
                split(&mut file, count as usize, &mut outputs)?;
            }
            for (output, path) in outputs.into_iter().zip(&paths) {
                publish(output, path)?;
            }
            if self.state.solo {
                super::mark_solo(mix)?;
            }
            sync_directory(mix.parent().expect("recording directory"))?;
        }
        if self.state.published_frames.is_none() {
            self.state.published_frames = Some(frames);
            self.checkpoint()?;
        }
        // Cleanup is restartable. Verify the published WAV headers and exact
        // sizes before deleting any PCM, even after a crash during cleanup.
        let frames = self.state.published_frames.expect("published tracks");
        if frames != 0 {
            let bytes = if self.state.solo {
                super::solo_bytes(mix)?
            } else {
                super::open_tracks(mix)?.map(|(_, bytes)| bytes)
            };
            if bytes.is_none() || bytes != frames.checked_mul(2) {
                return Err(io::Error::other("Missing or incomplete final audio"));
            }
        }
        for index in 0..=self.state.sealed {
            let path = part(&self.dir, index);
            if path.try_exists()? {
                fs::remove_file(path)?;
            }
        }
        sync_directory(&self.dir)?;
        fs::remove_file(self.dir.join(MANIFEST))?;
        fs::remove_dir(&self.dir)?;
        let lock = self.dir.with_file_name(LOCK);
        drop(self);
        fs::remove_file(lock)?;
        Ok(frames != 0)
    }
}

fn split(input: &mut File, mut frames: usize, outputs: &mut [NamedTempFile]) -> io::Result<()> {
    let mut bytes = vec![0; 64 * 1024];
    let mut mono = vec![0; 32 * 1024];
    let stride = 2 * outputs.len();
    while frames > 0 {
        let chunk = frames.min(mono.len() / 2);
        let data = &mut bytes[..chunk * stride];
        input.read_exact(data)?;
        for (i, output) in outputs.iter_mut().enumerate() {
            for (sample, frame) in mono
                .as_chunks_mut::<2>()
                .0
                .iter_mut()
                .zip(data.chunks_exact(stride))
            {
                sample.copy_from_slice(&frame[i * 2..i * 2 + 2]);
            }
            output.write_all(&mono[..chunk * 2])?;
        }
        frames -= chunk;
    }
    Ok(())
}

// Restart after a crash between the two publishes. Never replace an
// unrelated output or silently accept a file with merely the same size.
fn publish(mut output: NamedTempFile, path: &Path) -> io::Result<()> {
    use std::io::Seek;
    output.as_file().sync_all()?;
    if !path.try_exists()? {
        output.persist_noclobber(path)?;
        return Ok(());
    }
    let mut existing = regular(path)?;
    let mut a = vec![0; 65536];
    let mut b = vec![0; 65536];
    output.rewind()?;
    if existing.metadata()?.len() == output.as_file().metadata()?.len() {
        loop {
            let count = output.read(&mut a)?;
            if count == 0 {
                return Ok(());
            }
            existing.read_exact(&mut b[..count])?;
            if a[..count] != b[..count] {
                break;
            }
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "Conflicting audio track. Recording segments retained.",
    ))
}

/// Whether this session still owns unpublished audio.
pub fn pending(package: &Path) -> bool {
    package.join(DIRECTORY).exists()
}

/// Finalize interrupted capture without interpreting an active writer's files.
///
/// # Errors
/// Reports invalid checkpoints and I/O failures, leaving unfinished audio for retry.
pub fn recover(package: &Path) -> io::Result<bool> {
    let dir = package.join(DIRECTORY);
    if !dir.try_exists()? {
        return Ok(false);
    }
    if package.is_symlink() || dir.is_symlink() || !dir.is_dir() {
        return Err(io::Error::other("Invalid audio recovery directory"));
    }
    let lock = regular(&package.join(LOCK))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return Ok(false),
        Err(TryLockError::Error(error)) => return Err(error),
    }
    if !dir.try_exists()? {
        return Ok(false);
    }
    // A crash while joining may leave large unpublished temp files. Discard
    // only the writer's scratch files before trying to allocate space again.
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() && entry.file_name().to_string_lossy().starts_with(STAGING)
        {
            fs::remove_file(entry.path())?;
        }
    }
    if !dir.join(MANIFEST).try_exists()? {
        // Interrupted before the first checkpoint or after the final cleanup.
        // remove_dir will safely refuse to remove any directory with data.
        fs::remove_dir(&dir)?;
        drop(lock);
        fs::remove_file(package.join(LOCK))?;
        return Ok(false);
    }
    let state: Manifest = serde_json::from_reader(regular(&dir.join(MANIFEST))?)?;
    if state.version != 1 {
        return Err(io::Error::other("Unknown audio checkpoint version"));
    }
    for entry in fs::read_dir(&dir)? {
        let path = entry?.path();
        if path == dir.join(MANIFEST) {
            continue;
        }
        let index = path
            .file_stem()
            .and_then(|name| name.to_str())
            .and_then(|name| name.parse::<u64>().ok());
        if index.is_none_or(|i| i > state.sealed || part(&dir, i) != path) || path.is_symlink() {
            return Err(io::Error::other(
                "Unexpected files in audio recovery directory",
            ));
        }
    }
    Segments {
        dir,
        _lock: lock,
        state,
        active: None,
        frames: 0,
        failed: false,
    }
    .finish(&package.join("recording.wav"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::{mix_pcm, open_tracks, solo_bytes, Recorder};
    use std::io::{Seek, SeekFrom};

    #[test]
    fn recovery_ignores_live_writers_and_preserves_boundary_and_torn_tail() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("recording.wav");
        let dir = root.path().join(DIRECTORY);
        let mut recorder = Recorder::new(path.clone(), 10.)?;
        recorder.ingest(&[0.5; 3200], true, 309.9);
        recorder.ingest(&[-0.25; 1600], false, 310.);
        recorder.flush(314.)?;
        assert_eq!(part(&dir, 0).metadata()?.len(), FRAMES * 4);
        assert_eq!(part(&dir, 1).metadata()?.len(), 1600 * 4);
        assert!(!recover(root.path())?);
        drop(recorder);
        File::options()
            .append(true)
            .open(part(&dir, 1))?
            .write_all(&[1, 2, 3])?;
        assert!(recover(root.path())?);
        assert!(!recover(root.path())?);
        assert!(!dir.exists() && !path.exists());
        let (mut pair, len) = open_tracks(&path)?.expect("recovered pair");
        assert_eq!(len, (FRAMES + 1600) * 2);
        for (i, input) in pair.iter_mut().enumerate() {
            input.seek(SeekFrom::Current((FRAMES as i64 - 1) * 2))?;
            let mut sample = [0; 4];
            input.read_exact(&mut sample)?;
            assert_eq!(
                sample,
                if i == 0 {
                    [0, 64, 0, 64]
                } else {
                    [0, 0, 0, 224]
                }
            );
        }
        let mut bytes = Vec::new();
        mix_pcm(&track_paths(&path)[0], FRAMES - 1, 2, &mut bytes)?;
        assert_eq!(
            bytes,
            [11468i16.to_le_bytes(), 5734i16.to_le_bytes()].concat()
        );
        Ok(())
    }

    #[test]
    fn recovery_retries_after_partial_publication_without_clobbering() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("recording.wav");
        let [mic, discord] = track_paths(&path);
        let mut recorder = Recorder::new(path, 0.)?;
        recorder.ingest(&[0.5; 123], true, 0.);
        fs::write(&discord, b"other data")?;
        assert!(recorder.finish().is_err());
        assert!(pending(root.path()) && mic.exists());
        assert_eq!(fs::read(&discord)?, b"other data");
        assert!(recover(root.path()).is_err());
        fs::remove_file(discord)?;
        assert!(recover(root.path())?);
        assert_eq!(open_tracks(&mic)?.expect("pair").1, 246);
        assert!(!pending(root.path()));
        Ok(())
    }

    #[test]
    fn damaged_checkpoint_cannot_shift_later_samples() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("recording.wav");
        let mut recorder = Recorder::start(path.clone(), 0., true)?;
        recorder.ingest(&[0.75; 1600], true, 300.);
        recorder.flush(304.)?;
        drop(recorder);
        let dir = root.path().join(DIRECTORY);
        let sealed = part(&dir, 0);
        File::options().write(true).open(&sealed)?.set_len(100)?;
        assert!(recover(root.path()).is_err());
        assert!(dir.exists() && !track_paths(&path)[0].exists());
        File::options()
            .write(true)
            .open(&sealed)?
            .set_len(FRAMES * 2)?;
        assert!(recover(root.path())?);
        assert_eq!(solo_bytes(&path)?, Some((FRAMES + 1600) * 2));
        assert!(!track_paths(&path)[1].exists());
        Ok(())
    }

    #[test]
    fn rf64_extends_standard_wav_without_wrapping() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let bytes = 1u64 << 32;
        let header = wav_header(bytes);
        assert_eq!(header.len(), 80);
        assert_eq!(&header[..4], b"RF64");
        assert_eq!(&header[20..28], &(bytes + 72).to_le_bytes());
        assert_eq!(&header[28..36], &bytes.to_le_bytes());
        assert_eq!(&header[36..44], &(bytes / 2).to_le_bytes());
        assert_eq!(&header[72..76], b"data");
        let path = dir.path().join("track.wav");
        fs::write(&path, header)?;
        assert!(crate::recording::open_mono(&path).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "writes about 5.6 GB of synthetic audio"]
    fn twelve_hour_dual_capture() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 0.)?;
        const SECONDS: u64 = 12 * 3600;
        for i in 0..SECONDS * 50 {
            let t = i as f64 / 50.;
            let marker = if i % 15000 == 0 { 0.5 } else { 0.125 };
            recorder.ingest(&[marker; 320], true, t);
            recorder.ingest(&[-marker; 320], false, t);
            if i % 100 == 0 {
                recorder.flush(t)?;
            }
        }
        assert!(recorder.finish()?);
        assert!(!pending(root.path()) && !path.exists());
        let (mut pair, len) = open_tracks(&path)?.expect("source files");
        assert_eq!(len, SECONDS * 32_000);
        for (input, sign) in pair.iter_mut().zip([1i16, -1]) {
            for part in 0..144 {
                input.seek(SeekFrom::Start(44 + part * FRAMES * 2))?;
                let mut data = [0; 642];
                input.read_exact(&mut data)?;
                assert_eq!(data[..640], (sign * 16384).to_le_bytes().repeat(320));
                assert_eq!(data[640..], (sign * 4096).to_le_bytes());
            }
            input.seek(SeekFrom::End(-2))?;
            let mut end = [0; 2];
            input.read_exact(&mut end)?;
            assert_eq!(end, (sign * 4096).to_le_bytes());
        }
        Ok(())
    }
}
