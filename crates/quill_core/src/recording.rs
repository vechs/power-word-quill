use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;

const RATE: u32 = 16_000;
const BLOCK: i64 = 1_600;

/// Mixes synchronized microphone and Discord samples while preserving both tracks.
pub struct Recorder {
    path: PathBuf,
    aiff: bool,
    file: Option<NamedTempFile>,
    tracks: Option<[NamedTempFile; 2]>,
    host_start: f64,
    blocks: BTreeMap<i64, [[f32; BLOCK as usize]; 2]>,
    source_ends: [Option<i64>; 2],
    written: i64,
    end: i64,
}

debug_summary!(Recorder, "written" => written, "end" => end, "aiff" => aiff);

impl Recorder {
    /// Start a recording at a host clock timestamp in seconds.
    ///
    /// # Errors
    /// Returns an I/O error if the destination has no parent or temporary audio files
    /// cannot be initialized.
    pub fn new(path: PathBuf, host_start: f64) -> io::Result<Self> {
        let parent = path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Missing recording parent")
        })?;
        let mut file = NamedTempFile::new_in(parent)?;
        let aiff = path
            .extension()
            .is_some_and(|ext| ext == "aiff" || ext == "aif");
        if aiff {
            file.write_all(&aiff_header(0))?;
        } else {
            file.write_all(&wav_header(0))?;
        }
        let mut tracks = [
            NamedTempFile::new_in(parent)?,
            NamedTempFile::new_in(parent)?,
        ];
        for track in &mut tracks {
            track.write_all(&wav_header(0))?;
        }
        Ok(Self {
            tracks: Some(tracks),
            path,
            aiff,
            file: Some(file),
            host_start,
            blocks: BTreeMap::new(),
            source_ends: [None; 2],
            written: 0,
            end: 0,
        })
    }

    fn frame_at(&self, host_time: f64) -> i64 {
        ((host_time - self.host_start) * f64::from(RATE)).round() as i64
    }

    /// Queue mono 16 kHz samples for one source at the given host time in seconds.
    pub fn ingest(&mut self, input: &[f32], microphone: bool, host_time: f64) {
        if !host_time.is_finite() {
            return;
        }
        let mut start = self.frame_at(host_time);
        let source = if microphone { 0 } else { 1 };
        if let Some(previous) = self.source_ends[source] {
            if previous.abs_diff(start) <= 160 {
                start = previous;
            }
        }
        let end = start.saturating_add(input.len() as i64);
        let mut position = start
            .max(self.written)
            .max(self.source_ends[source].unwrap_or(0));
        if end <= position {
            return;
        }
        self.source_ends[source] = Some(end);
        self.end = self.end.max(end);
        while position < end {
            let offset = position % BLOCK;
            let count = (end - position).min(BLOCK - offset);
            let block = self
                .blocks
                .entry(position / BLOCK)
                .or_insert([[0.0; BLOCK as usize]; 2]);
            let from = (position - start) as usize;
            for (output, sample) in block[source][offset as usize..(offset + count) as usize]
                .iter_mut()
                .zip(&input[from..from + count as usize])
            {
                *output = *sample;
            }
            position += count;
        }
    }

    fn write_block(&mut self, count: i64) -> io::Result<()> {
        if (self.written + count) * 2 > i64::from(u32::MAX - 46) {
            return Err(io::Error::other(
                "Recording exceeds the PCM container size limit",
            ));
        }
        let samples = self.blocks.get(&(self.written / BLOCK));
        let mut bytes = [0; 2 * BLOCK as usize];
        let mut separate = [[0; 2 * BLOCK as usize]; 2];
        let pcm = |value: f32| (value.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
        for index in 0..count as usize {
            let mut mixed = 0.;
            for (source, track) in separate.iter_mut().enumerate() {
                let sample = samples.map_or(0.0, |samples| samples[source][index]);
                mixed += sample * 0.7;
                track[index * 2..index * 2 + 2].copy_from_slice(&pcm(sample).to_le_bytes());
            }
            let pcm = pcm(mixed);
            let encoded = if self.aiff {
                pcm.to_be_bytes()
            } else {
                pcm.to_le_bytes()
            };
            bytes[index * 2..index * 2 + 2].copy_from_slice(&encoded);
        }
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("Recording has ended"))?
            .write_all(&bytes[..2 * count as usize])?;
        for (track, data) in self
            .tracks
            .as_mut()
            .expect("active tracks")
            .iter_mut()
            .zip(separate)
        {
            track.write_all(&data[..2 * count as usize])?;
        }
        self.blocks.remove(&(self.written / BLOCK));
        self.written += count;
        Ok(())
    }

    /// Write settled blocks while allowing late buffers to arrive.
    ///
    /// # Errors
    /// Returns an I/O error if a settled block cannot be written.
    pub fn flush(&mut self, host_time: f64) -> io::Result<()> {
        let through = self.end.min(self.frame_at(host_time - 2.5));
        while self.written + BLOCK <= through {
            self.write_block(BLOCK)?;
        }
        Ok(())
    }

    /// Finalize the mix and tracks, returning whether a recording was published.
    ///
    /// # Errors
    /// Fails if the remaining samples or headers cannot be written or an output cannot be
    /// published without overwriting a file.
    pub fn finish(&mut self) -> io::Result<bool> {
        while self.written < self.end {
            self.write_block((self.end - self.written).min(BLOCK))?;
        }
        let Some(mut file) = self.file.take() else {
            return Ok(false);
        };
        if self.written == 0 {
            return Ok(false);
        }
        file.rewind()?;
        let bytes = (self.written * 2) as u32;
        if self.aiff {
            file.write_all(&aiff_header(bytes))?;
        } else {
            file.write_all(&wav_header(bytes))?;
        }
        file.as_file().sync_all()?;
        file.persist_noclobber(&self.path)?;
        for (mut track, path) in self
            .tracks
            .take()
            .expect("active tracks")
            .into_iter()
            .zip(track_paths(&self.path))
        {
            track.rewind()?;
            track.write_all(&wav_header(bytes))?;
            track.as_file().sync_all()?;
            track.persist_noclobber(path)?;
        }
        Ok(true)
    }
}

// Isolated sources always use lossless PCM. The selected codec applies to
// the portable mix only, so converting it never adds delay to either track.
/// Return the microphone and Discord WAV paths for a mix, in that order.
pub fn track_paths(mix: &Path) -> [PathBuf; 2] {
    [
        mix.with_extension("microphone.wav"),
        mix.with_extension("discord.wav"),
    ]
}

/// Open both tracks at the PCM payload and return their common byte count if present.
///
/// # Errors
/// Fails if only one track exists, either file is unreadable or their WAV headers or
/// lengths do not match.
pub fn open_tracks(mix: &Path) -> io::Result<Option<([File; 2], u64)>> {
    let [mic, discord] = track_paths(mix);
    if !mic.try_exists()? && !discord.try_exists()? {
        return Ok(None);
    }
    let mut files = [File::open(mic)?, File::open(discord)?];
    let length = files[0].metadata()?.len();
    if length <= 44 || !length.is_multiple_of(2) || length > u32::MAX as u64 {
        return Err(io::Error::other("Invalid isolated track length"));
    }
    let expected = wav_header((length - 44) as u32);
    for file in &mut files {
        let mut header = [0; 44];
        file.read_exact(&mut header)?;
        if header != expected || file.metadata()?.len() != length {
            return Err(io::Error::other("Invalid or mismatched isolated tracks"));
        }
    }
    Ok(Some((files, length - 44)))
}

// The decoded mixed lengths determine the offsets in both apps. Account
// for any container padding here so every following seek stays aligned.
/// Join paired tracks in playback order, returning false if tracks are unavailable.
///
/// # Errors
/// Returns an error for invalid track sizes, unreadable inputs or failures creating or
/// writing the output tracks.
pub fn merge_tracks(mix: &Path, parts: &[(PathBuf, u64)]) -> io::Result<bool> {
    let mut total = 0u32;
    for (input, bytes) in parts {
        // An old mixed segment cannot be assigned to just one channel.
        // Fall back to a conventional merge of the complete session.
        if !track_paths(input).iter().any(|path| path.is_file()) {
            return Ok(false);
        }
        total = u32::try_from(*bytes)
            .ok()
            .and_then(|b| total.checked_add(b))
            .filter(|n| n.is_multiple_of(2) && *n <= u32::MAX - 44)
            .ok_or_else(|| io::Error::other("Merged recording exceeds WAV size limit"))?;
    }
    if total == 0 {
        return Ok(false);
    }
    let [mic, discord] = track_paths(mix);
    let mut outputs = [File::create_new(mic)?, File::create_new(discord)?];
    for output in &mut outputs {
        output.write_all(&wav_header(total))?;
    }
    for (path, bytes) in parts {
        let (tracks, length) = open_tracks(path)?
            .ok_or_else(|| io::Error::other("Source tracks disappeared during merge"))?;
        for (input, output) in tracks.into_iter().zip(&mut outputs) {
            io::copy(&mut input.take(*bytes), output)?;
            io::copy(
                &mut io::repeat(0).take(bytes.saturating_sub(length)),
                output,
            )?;
        }
    }
    Ok(true)
}

fn wav_header(bytes: u32) -> [u8; 44] {
    let mut header =
        *b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\0\0\0\0\0\0\0\0\x02\0\x10\0data\0\0\0\0";
    header[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    header[24..28].copy_from_slice(&RATE.to_le_bytes());
    header[28..32].copy_from_slice(&(RATE * 2).to_le_bytes());
    header[40..44].copy_from_slice(&bytes.to_le_bytes());
    header
}

fn aiff_header(bytes: u32) -> [u8; 54] {
    let mut header = [0; 54];
    header[..4].copy_from_slice(b"FORM");
    header[4..8].copy_from_slice(&(bytes + 46).to_be_bytes());
    header[8..16].copy_from_slice(b"AIFFCOMM");
    header[16..20].copy_from_slice(&18_u32.to_be_bytes());
    header[20..22].copy_from_slice(&1_u16.to_be_bytes());
    header[22..26].copy_from_slice(&(bytes / 2).to_be_bytes());
    header[26..28].copy_from_slice(&16_u16.to_be_bytes());
    // 16 kHz as the 80-bit extended precision sample rate required by AIFF.
    header[28..38].copy_from_slice(&[0x40, 0x0c, 0xfa, 0, 0, 0, 0, 0, 0, 0]);
    header[38..42].copy_from_slice(b"SSND");
    header[42..46].copy_from_slice(&(bytes + 8).to_be_bytes());
    header
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_aligns_both_sources_to_decoded_lengths() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let mix = dir.path().join("first.aiff");
        let merged = dir.path().join("joined.mp3");
        let mut recorder = Recorder::new(mix.clone(), 0.)?;
        recorder.ingest(&[0.5; 10], true, 0.);
        recorder.ingest(&[-0.25; 10], false, 0.);
        assert!(recorder.finish()?);
        assert!(!merge_tracks(
            &merged,
            &[(mix.clone(), 20), (dir.path().join("legacy.wav"), 16)]
        )?);
        assert!(open_tracks(&merged)?.is_none());
        assert!(merge_tracks(&merged, &[(mix.clone(), 24), (mix, 16)])?);
        let (tracks, len) = open_tracks(&merged)?.expect("both audio tracks");
        assert_eq!(len, 40);
        for (mut track, expected) in tracks.into_iter().zip([16384i16, -8192]) {
            let mut bytes = Vec::new();
            track.read_to_end(&mut bytes)?;
            assert_eq!(&bytes[0..20], expected.to_le_bytes().repeat(10));
            assert_eq!(&bytes[20..24], &[0; 4]);
            assert_eq!(&bytes[24..], expected.to_le_bytes().repeat(8));
        }
        std::fs::write(track_paths(&merged)[0].clone(), b"invalid")?;
        assert!(open_tracks(&merged).is_err());
        Ok(())
    }

    #[test]
    fn mixes_tracks_and_writes_seekable_pcm() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 10.0)?;
        recorder.ingest(&[0.5; 1600], true, 10.0);
        recorder.ingest(&[0.25; 1600], false, 10.05);
        recorder.flush(20.0)?;
        assert!(recorder.finish()?);
        let bytes = std::fs::read(&path)?;
        let (mut tracks, len) = open_tracks(&path)?.expect("Both tracks were published");
        assert_eq!(len, 4800);
        let mut read_track = |n: usize| -> io::Result<Vec<i16>> {
            let mut audio = vec![];
            assert_eq!(tracks[n].read_to_end(&mut audio)? as u64, len);
            Ok(audio
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&sample| i16::from_le_bytes(sample))
                .collect())
        };
        let mic = read_track(0)?;
        let discord = read_track(1)?;
        assert_eq!(mic.len(), discord.len());
        assert_eq!(mic[0], 16384);
        assert_eq!(mic[1599], 16384);
        assert_eq!(mic[1600], 0);
        assert_eq!(discord[799], 0);
        assert_eq!(discord[800], 8192);
        assert_eq!(discord[2399], 8192);
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(
            u32::from_le_bytes(bytes[40..44].try_into().expect("Fixed-width WAV field")),
            4800
        );
        let sample = |i: usize| {
            i16::from_le_bytes(
                bytes[44 + i * 2..46 + i * 2]
                    .try_into()
                    .expect("Fixed-width WAV field"),
            )
        };
        assert!(sample(100) < sample(900));
        assert!(sample(1700) < sample(100));
        Ok(())
    }
}
