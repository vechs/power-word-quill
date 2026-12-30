//! Each file contains 5 minutes of interleaved s16le PCM (mono for solo).
//! A single write order makes a torn tail recoverable to the last whole frame.
use super::{
    speakers::{self, Speaker},
    track_paths, wav_header, RATE,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, TryLockError},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    streams: Vec<Stream>,
}

// A v2 checkpoint records exactly where each channel joins the interleaved
// stream. Previous five-minute parts never have to be rewritten or padded.
#[derive(Serialize, Deserialize)]
struct Stream {
    first_frame: u64,
    #[serde(flatten)]
    source: Speaker,
}

impl Manifest {
    fn validate(&self) -> io::Result<()> {
        let expected_version = if self.streams.is_empty() { 1 } else { 2 };
        if self.sealed > 1_000_000 || self.version != expected_version {
            return Err(io::Error::other("Invalid audio checkpoint"));
        }
        let max = (self.sealed + 1) * FRAMES;
        let mut previous = 0;
        let mut seen = std::collections::BTreeSet::new();
        for stream in &self.streams {
            stream.source.validate()?;
            if self.solo
                || !seen.insert(stream.source.id)
                || stream.first_frame < previous
                || stream.first_frame > max
                || !stream.first_frame.is_multiple_of(super::BLOCK as u64)
            {
                return Err(io::Error::other("Invalid speaker checkpoint"));
            }
            previous = stream.first_frame;
        }
        if self
            .published_frames
            .is_some_and(|end| end < previous.max(self.sealed * FRAMES) || end > max)
        {
            return Err(io::Error::other("Invalid published recording length"));
        }
        Ok(())
    }

    fn primary(&self) -> usize {
        if self.solo {
            1
        } else {
            2
        }
    }

    fn bytes(&self, start: u64, end: u64) -> u64 {
        let primary = (end - start) * self.primary() as u64;
        let extra: u64 = self
            .streams
            .iter()
            .map(|stream| end.saturating_sub(stream.first_frame.max(start)))
            .sum();
        (primary + extra) * 2
    }

    fn tail_frames(&self, length: u64) -> io::Result<u64> {
        let start = self.sealed * FRAMES;
        let last = self
            .streams
            .last()
            .map_or(start, |stream| start.max(stream.first_frame));
        let prefix = self.bytes(start, last);
        if length < prefix || length > self.bytes(start, start + FRAMES) {
            return Err(io::Error::other("Invalid audio tail"));
        }
        // Only the last layout may have a torn final frame.
        let stride = 2 * (self.primary() + self.streams.len()) as u64;
        Ok(last - start + (length - prefix) / stride)
    }

    fn split_part(
        &self,
        input: &mut File,
        mut start: u64,
        end: u64,
        outputs: &mut [NamedTempFile],
    ) -> io::Result<()> {
        while start < end {
            let active = self
                .streams
                .partition_point(|stream| stream.first_frame <= start);
            let next = self
                .streams
                .get(active)
                .map_or(end, |stream| stream.first_frame.min(end));
            split(
                input,
                (next - start) as usize,
                &mut outputs[..self.primary() + active],
            )?;
            start = next;
        }
        Ok(())
    }
}

pub(super) struct Segments {
    dir: PathBuf,
    _lock: File,
    state: Manifest,
    active: Option<File>,
    frames: u64,
    failed: bool,
    layout_changed: bool,
}

pub(super) fn staging(dir: &Path) -> io::Result<NamedTempFile> {
    tempfile::Builder::new().prefix(STAGING).tempfile_in(dir)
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
                streams: Vec::new(),
            },
            active: None,
            frames: 0,
            failed: false,
            layout_changed: false,
        };
        segments.checkpoint()?;
        sync_directory(package)?;
        Ok(segments)
    }

    fn checkpoint(&self) -> io::Result<()> {
        let mut temp = staging(&self.dir)?;
        serde_json::to_writer(&mut temp, &self.state)?;
        temp.as_file().sync_all()?;
        temp.persist(self.dir.join(MANIFEST))?;
        sync_directory(&self.dir)
    }

    pub(super) fn channels(&self) -> usize {
        self.state.primary() + self.state.streams.len()
    }

    pub(super) fn speaker(&self, channel: usize) -> &str {
        &self.state.streams[channel - 2].source.speaker
    }

    pub(super) fn register(
        &mut self,
        id: Uuid,
        speaker: &str,
        first_frame: u64,
    ) -> io::Result<usize> {
        if self.state.solo {
            return Err(io::Error::other("Cannot add a speaker to a solo recording"));
        }
        let source = Speaker {
            id,
            speaker: speaker.to_owned(),
        };
        source.validate()?;
        let channel = self.channels();
        self.state.streams.push(Stream {
            first_frame,
            source,
        });
        self.state.version = 2;
        self.layout_changed = true;
        Ok(channel)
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
        if self.layout_changed {
            // Persist the old stride's complete data first, then the new
            // layout, before writing even one sample in the new stride.
            self.sync()?;
            self.checkpoint()?;
            self.layout_changed = false;
        }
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
        self.state.validate()?;
        let tail = part(&self.dir, self.state.sealed);
        let tail_frames = if self.state.published_frames.is_some() {
            0
        } else {
            let length = if tail.try_exists()? {
                regular(&tail)?.metadata()?.len()
            } else {
                0
            };
            self.state.tail_frames(length)?
        };
        let frames = self.state.sealed * FRAMES + tail_frames;
        if self.state.published_frames.is_none() && frames > 0 {
            let mut outputs = Vec::new();
            let header = wav_header(frames * 2);
            let mut paths = track_paths(mix)
                .into_iter()
                .take(self.state.primary())
                .collect::<Vec<_>>();
            paths.extend(
                self.state
                    .streams
                    .iter()
                    .map(|stream| stream.source.path(mix)),
            );
            for channel in 0..self.channels() {
                let mut file = staging(&self.dir)?;
                file.write_all(&header)?;
                if channel >= self.state.primary() {
                    let first = self.state.streams[channel - self.state.primary()].first_frame;
                    // Late joiners share the same clock, with sparse leading silence.
                    file.seek(SeekFrom::Current((first * 2) as i64))?;
                    if first == frames {
                        file.as_file().set_len(header.len() as u64 + frames * 2)?;
                    }
                }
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
                let start = index * FRAMES;
                if index < self.state.sealed
                    && file.metadata()?.len() != self.state.bytes(start, start + count)
                {
                    return Err(io::Error::other("A sealed audio segment changed length"));
                }
                self.state
                    .split_part(&mut file, start, start + count, &mut outputs)?;
            }
            for (output, path) in outputs.into_iter().zip(&paths) {
                publish(output, path)?;
            }
            speakers::publish_index(
                mix,
                &self.dir,
                self.state
                    .streams
                    .iter()
                    .map(|stream| stream.source.clone())
                    .collect(),
            )?;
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
            let published = super::speaker_tracks(mix)?;
            if published.len() != self.state.streams.len()
                || published
                    .iter()
                    .zip(&self.state.streams)
                    .any(|(track, stream)| {
                        track.id != stream.source.id || track.speaker != stream.source.speaker
                    })
            {
                return Err(io::Error::other("Missing or incomplete speaker tracks"));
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
    let stride = 2 * outputs.len();
    let mut bytes = vec![0; (64 * 1024).max(stride)];
    let mut mono = vec![0; 32 * 1024];
    while frames > 0 {
        let chunk = frames.min(mono.len() / 2).min(bytes.len() / stride);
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
pub(super) fn publish(mut output: NamedTempFile, path: &Path) -> io::Result<()> {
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
    state.validate()?;
    for entry in fs::read_dir(&dir)? {
        let path = entry?.path();
        if path == dir.join(MANIFEST) {
            continue;
        }
        let index = path
            .file_stem()
            .and_then(|name| name.to_str())
            .and_then(|name| name.parse::<u64>().ok());
        let index = index
            .filter(|&i| i <= state.sealed && part(&dir, i) == path)
            .ok_or_else(|| io::Error::other("Unexpected files in audio recovery directory"))?;
        let meta = path.symlink_metadata()?;
        if !meta.is_file() {
            return Err(io::Error::other("Expected an ordinary recording segment"));
        }
        // A crash may leave only a subset of already published parts.
        // Verify every surviving one before restarting cleanup. In particular
        // a stale zero-frame checkpoint must never discard a non-empty take.
        if let Some(published) = state.published_frames {
            let start = index * FRAMES;
            let valid = if index == state.sealed {
                start + state.tail_frames(meta.len())? == published
            } else {
                meta.len() == state.bytes(start, start + FRAMES)
            };
            if !valid {
                return Err(io::Error::other(
                    "Published length conflicts with retained audio",
                ));
            }
        }
    }
    Segments {
        dir,
        _lock: lock,
        state,
        active: None,
        frames: 0,
        failed: false,
        layout_changed: false,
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
    fn recovery_preserves_pcm_when_cleanup_checkpoint_is_stale() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("recording.wav");
        let mut recorder = Recorder::start(path.clone(), 0., true)?;
        recorder.ingest(&[0.5; 1600], true, 0.);
        recorder.flush(3.)?;
        drop(recorder);
        let dir = root.path().join(DIRECTORY);
        let checkpoint = dir.join(MANIFEST);
        let pcm = part(&dir, 0);
        let before = fs::read(&pcm)?;
        assert_eq!(before.len(), 3200);
        let mut state: Manifest = serde_json::from_reader(File::open(&checkpoint)?)?;
        state.published_frames = Some(0);
        fs::write(&checkpoint, serde_json::to_vec(&state)?)?;
        assert!(recover(root.path()).is_err());
        assert_eq!(fs::read(&pcm)?, before);
        // A repaired checkpoint can still publish the original samples.
        state.published_frames = None;
        fs::write(&checkpoint, serde_json::to_vec(&state)?)?;
        assert!(recover(root.path())?);
        assert_eq!(solo_bytes(&path)?, Some(3200));
        assert_eq!(&fs::read(&track_paths(&path)[0])?[44..], before);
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
    fn interrupted_mix_can_retry_without_changing_either_source() -> io::Result<()> {
        struct FullDisk(usize);
        impl Write for FullDisk {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.0 == 0 {
                    return Err(io::ErrorKind::StorageFull.into());
                }
                let n = self.0.min(bytes.len());
                self.0 -= n;
                Ok(n)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let root = tempfile::tempdir()?;
        let path = root.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 0.)?;
        recorder.ingest(&[0.5; 1600], true, 0.);
        recorder.ingest(&[-0.25; 1600], false, 0.);
        assert!(recorder.finish()?);
        let [mic, remote] = track_paths(&path);
        let before = (fs::read(&mic)?, fs::read(&remote)?);
        let err = mix_pcm(&path, 0, 1600, FullDisk(501)).expect_err("partial output");
        assert_eq!(err.kind(), io::ErrorKind::StorageFull);
        let mut bytes = Vec::new();
        mix_pcm(&path, 0, 1600, &mut bytes)?;
        assert_eq!(bytes, 5734i16.to_le_bytes().repeat(1600));
        assert_eq!(before, (fs::read(mic)?, fs::read(remote)?));
        assert!(!path.exists());
        Ok(())
    }

    #[test]
    #[ignore = "needs about 5.6 GB of temporary space for synthetic audio"]
    fn twelve_hour_dual_capture() -> io::Result<()> {
        let root = tempfile::tempdir()?;
        let path = root.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 0.)?;
        const SECONDS: u64 = 12 * 3600 + 1;
        let directory = root.path().join(DIRECTORY);
        let started = std::time::Instant::now();
        for i in 0..SECONDS * 50 {
            let t = i as f64 / 50.;
            if i > 0 && i % 15000 == 0 {
                // The worker drains pending blocks at a pause and resumes
                // on this same compacted clock. Verify each actual manifest.
                recorder.flush(t + 2.5)?;
                recorder.sync()?;
                let manifest: Manifest =
                    serde_json::from_reader(File::open(directory.join(MANIFEST))?)?;
                manifest.validate()?;
                assert_eq!(manifest.sealed, i / 15000);
                assert_eq!(
                    part(&directory, manifest.sealed - 1).metadata()?.len(),
                    FRAMES * 4
                );
                assert!(pending(root.path()) && !recover(root.path())?);
            }
            // Both streams lose two seconds. Delayed buffers from that
            // window must not alter samples that were already flushed.
            match i % 15000 {
                5000..5100 => continue,
                5500 => {
                    for mic in [true, false] {
                        recorder.ingest(&[1.; 320], mic, t - 10.);
                    }
                }
                _ => {}
            }
            let marker = if i % 15000 == 0 { 0.5 } else { 0.125 };
            recorder.ingest(&[marker; 320], true, t);
            // Drop the remote stream for a second before each checkpoint.
            // The first block on return must keep its original sample clock.
            if i % 15000 < 14950 {
                recorder.ingest(&[-marker / 2.; 320], false, t);
            }
            if i % 100 == 0 {
                recorder.flush(t)?;
            }
        }
        let capture = started.elapsed();
        assert!(recorder.finish()?);
        let joined = started.elapsed();
        assert!(!pending(root.path()) && !path.exists());
        let (mut pair, len) = open_tracks(&path)?.expect("source files");
        assert_eq!(len, SECONDS * 32_000);
        for (input, level) in pair.iter_mut().zip([4096i16, -2048]) {
            for part in 0..=144 {
                input.seek(SeekFrom::Start(44 + part * FRAMES * 2))?;
                let mut data = [0; 642];
                input.read_exact(&mut data)?;
                assert_eq!(data[..640], (level * 4).to_le_bytes().repeat(320));
                assert_eq!(data[640..], level.to_le_bytes());
                if part < 144 {
                    let gap = part * FRAMES + 100 * u64::from(RATE);
                    input.seek(SeekFrom::Start(44 + (gap - 1) * 2))?;
                    let mut gap_data = vec![0; 64_004];
                    input.read_exact(&mut gap_data)?;
                    assert_eq!(gap_data[..2], level.to_le_bytes());
                    assert!(gap_data[2..64_002].iter().all(|&byte| byte == 0));
                    assert_eq!(gap_data[64_002..], level.to_le_bytes());
                }
            }
            input.seek(SeekFrom::End(-2))?;
            let mut end = [0; 2];
            input.read_exact(&mut end)?;
            assert_eq!(end, level.to_le_bytes());
        }
        // Render the same mix used by ZIP export into a separate folder.
        // Seek it as a legacy standalone mono recording and compare every
        // checkpoint against the on-demand mix.
        let exported = tempfile::tempdir()?;
        let mixed = exported.path().join("recording.wav");
        crate::recording::mix_wav(&path, &mixed)?;
        let (mut legacy, bytes) = crate::recording::open_mono(&mixed)?;
        assert_eq!(bytes, len);
        assert!(open_tracks(&mixed)?.is_none());
        assert!(crate::recording::mix_wav(&path, &mixed).is_err());
        for part in 1..=144 {
            let mut mix = Vec::new();
            mix_pcm(&path, part * FRAMES - 1, 322, &mut mix)?;
            assert_eq!(mix[..2], 2867i16.to_le_bytes());
            assert_eq!(mix[2..642], 5734i16.to_le_bytes().repeat(320));
            assert_eq!(mix[642..], 1433i16.to_le_bytes());
            legacy.seek(SeekFrom::Start(44 + (part * FRAMES - 1) * 2))?;
            let mut encoded = [0; 644];
            legacy.read_exact(&mut encoded)?;
            assert_eq!(encoded.as_slice(), mix);
        }
        assert!(!path.exists() && !root.path().join(DIRECTORY).exists());
        assert_eq!(fs::read_dir(root.path())?.count(), 2);
        println!("Synthetic 12 h + 1 s | 144 checkpoints | capture {:.2?} | join {:.2?} | export and seek checks {:.2?}",capture,joined-capture,started.elapsed()-joined);
        Ok(())
    }
}
