use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use uuid::Uuid;
mod segments;
mod speakers;
use segments::Segments;
pub use segments::{pending, recover};
pub use speakers::{speaker_tracks, SpeakerTrack};

const RATE: u32 = 16_000;
const BLOCK: i64 = 1_600;

type Channel = [f32; BLOCK as usize];

// Keep the common microphone + screen-share path compact. An inactive
// participant occupies no sample buffer while waiting for late packets.
struct Block {
    primary: [Channel; 2],
    speakers: BTreeMap<usize, Box<Channel>>,
}

impl Block {
    fn new() -> Self {
        Self {
            primary: [[0.; BLOCK as usize]; 2],
            speakers: BTreeMap::new(),
        }
    }

    fn channel(&mut self, source: usize) -> &mut Channel {
        if source < 2 {
            &mut self.primary[source]
        } else {
            self.speakers
                .entry(source)
                .or_insert_with(|| Box::new([0.; BLOCK as usize]))
        }
    }

    fn interleave(&mut self, bytes: &mut [u8], stride: usize) {
        // A speaker contributes once to the compatibility mix. Sum in f32
        // before clipping, while retaining each unchanged isolated channel.
        for (source, samples) in &self.speakers {
            for ((frame, total), sample) in bytes
                .chunks_exact_mut(stride)
                .zip(&mut self.primary[1])
                .zip(samples.iter())
            {
                *total += sample;
                frame[source * 2..source * 2 + 2].copy_from_slice(&pcm(*sample));
            }
        }
        for (index, frame) in bytes.chunks_exact_mut(stride).enumerate() {
            for (output, samples) in frame.as_chunks_mut::<2>().0.iter_mut().zip(&self.primary) {
                *output = pcm(samples[index]);
            }
        }
    }
}

fn pcm(sample: f32) -> [u8; 2] {
    ((sample.clamp(-1., 1.) * f32::from(i16::MAX)).round() as i16).to_le_bytes()
}

/// A physical capture input or an already identified remote audio stream.
/// Only a provider with separate audio for each participant may supply a
/// speaker stream. A speaking indicator on mixed playback is insufficient.
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd)]
pub enum Input {
    /// Local raw microphone array after spatial processing.
    Array,
    /// Local microphone.
    Microphone,
    /// Shared remote playback, attributed from the captured window.
    Discord,
    /// A stable recording identity and the campaign label at capture time.
    Speaker(Uuid, std::sync::Arc<str>),
}

impl std::fmt::Debug for Input {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.name())
    }
}

impl Input {
    /// Whether this source feeds the local microphone channel.
    pub fn mic(&self) -> bool {
        matches!(self, Self::Microphone | Self::Array)
    }

    /// Existing transcript source category, independent of speaker identity.
    pub fn name(&self) -> &'static str {
        if self.mic() {
            "Microphone"
        } else {
            "Discord"
        }
    }
}

/// Checkpoints a microphone, optional combined remote audio and independent speakers.
pub struct Recorder {
    path: PathBuf,
    segments: Option<Segments>,
    host_start: f64,
    blocks: BTreeMap<i64, Block>,
    speaker_ids: BTreeMap<Uuid, usize>,
    source_ends: Vec<Option<i64>>,
    pcm: Vec<u8>,
    written: i64,
    end: i64,
}

debug_summary!(Recorder, "written" => written, "end" => end);

impl Recorder {
    /// Start two synchronized tracks. The supplied path names the recording stem.
    ///
    /// # Errors
    /// Returns an error if the checkpoint directory cannot be initialized.
    pub fn new(path: PathBuf, host_start: f64) -> io::Result<Self> {
        Self::start(path, host_start, false)
    }

    /// Start a new session, omitting the silent second channel for solo capture.
    ///
    /// # Errors
    /// Rejects an existing checkpoint directory or an unwritable session.
    pub fn start(path: PathBuf, host_start: f64, solo: bool) -> io::Result<Self> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing recording parent"))?;
        let segments = Some(Segments::new(parent, solo)?);
        Ok(Self {
            segments,
            path,
            host_start,
            blocks: BTreeMap::new(),
            speaker_ids: BTreeMap::new(),
            source_ends: vec![None; 2],
            pcm: Vec::new(),
            written: 0,
            end: 0,
        })
    }

    fn frame_at(&self, host_time: f64) -> i64 {
        ((host_time - self.host_start) * f64::from(RATE)).round() as i64
    }

    fn source_frame(&self, source: usize, host_time: f64) -> i64 {
        let start = self.frame_at(host_time);
        self.source_ends[source]
            .filter(|p| p.abs_diff(start) <= 160)
            .unwrap_or(start)
    }

    /// Recording clock of the next microphone block, including sample jitter correction.
    pub fn microphone_offset(&self, host_time: f64) -> u64 {
        self.source_frame(0, host_time).max(0) as u64
    }

    /// Number of private speaker tracks, including currently silent sources.
    pub fn speaker_count(&self) -> usize {
        self.speaker_ids.len()
    }

    /// Route a 16 kHz capture block using the pause-adjusted recording clock.
    ///
    /// # Errors
    /// Rejects invalid or conflicting speaker inputs, as in [Self::ingest_speaker].
    pub fn record(&mut self, source: &Input, samples: &[f32], host_time: f64) -> io::Result<()> {
        match source {
            Input::Speaker(id, label) => self.ingest_speaker(*id, label, samples, host_time),
            input => {
                self.ingest(samples, input.mic(), host_time);
                Ok(())
            }
        }
    }

    /// Queue mono 16 kHz microphone or already mixed remote samples.
    /// Times are in seconds on the common clock with pauses removed.
    pub fn ingest(&mut self, input: &[f32], microphone: bool, host_time: f64) {
        if !host_time.is_finite() {
            return;
        }
        self.ingest_channel(input, usize::from(!microphone), host_time);
    }

    /// Add a mono 16 kHz stream to both a private speaker track and the
    /// combined remote channel. Give each independent source a stable ID.
    /// Pass the same pause-adjusted host times used for [Self::ingest].
    /// Do not feed the same audio to the combined channel again.
    ///
    /// # Errors
    /// Rejects invalid IDs, empty names, changes of identity on a stream,
    /// invalid timestamps, solo sessions and completed recordings.
    pub fn ingest_speaker(
        &mut self,
        id: Uuid,
        speaker: &str,
        input: &[f32],
        host_time: f64,
    ) -> io::Result<()> {
        if !host_time.is_finite() {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let end = self.frame_at(host_time).saturating_add(input.len() as i64);
        let segments = self
            .segments
            .as_mut()
            .ok_or_else(|| io::Error::other("Recording has ended"))?;
        if input.is_empty() {
            return Ok(());
        }
        let speaker = speaker.trim();
        let source = if let Some(&source) = self.speaker_ids.get(&id) {
            if segments.speaker(source) != speaker {
                return Err(io::Error::other("Speaker stream already assigned"));
            }
            source
        } else {
            // Do not create an empty stem for a late packet whose entire
            // window was committed before this input became available.
            if end <= self.written {
                return Ok(());
            }
            let source = segments.register(id, speaker, self.written as u64)?;
            self.speaker_ids.insert(id, source);
            self.source_ends.push(None);
            source
        };
        self.ingest_channel(input, source, host_time);
        Ok(())
    }

    fn ingest_channel(&mut self, input: &[f32], source: usize, host_time: f64) {
        let start = self.source_frame(source, host_time);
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
                .or_insert_with(Block::new);
            let from = (position - start) as usize;
            block.channel(source)[offset as usize..(offset + count) as usize]
                .copy_from_slice(&input[from..from + count as usize]);
            position += count;
        }
    }

    fn write_block(&mut self, count: i64) -> io::Result<()> {
        let segments = self
            .segments
            .as_mut()
            .ok_or_else(|| io::Error::other("Recording has ended"))?;
        let stride = 2 * segments.channels();
        self.pcm.clear();
        self.pcm.resize(count as usize * stride, 0);
        if let Some(mut samples) = self.blocks.remove(&(self.written / BLOCK)) {
            samples.interleave(&mut self.pcm, stride);
        }
        segments.append(&self.pcm)?;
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

    /// Sync settled samples to disk without closing the current part.
    ///
    /// # Errors
    /// Fails if the operating system cannot persist audio.
    pub fn sync(&self) -> io::Result<()> {
        self.segments.as_ref().map_or(Ok(()), Segments::sync)
    }

    /// Finalize the tracks, returning whether a recording was published.
    ///
    /// # Errors
    /// Fails if the remaining samples or headers cannot be written or an output cannot be
    /// published without overwriting a file.
    pub fn finish(&mut self) -> io::Result<bool> {
        while self.written < self.end {
            self.write_block((self.end - self.written).min(BLOCK))?;
        }
        match self.segments.take() {
            Some(segments) => segments.finish(&self.path),
            None => Ok(false),
        }
    }
}

/// Recognize the primary audio path of sessions without a stored mix.
pub fn is_microphone(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name == "recording.microphone.wav")
}

pub(crate) fn mark_solo(path: &Path) -> io::Result<()> {
    let marker = path.with_file_name("recording.solo");
    if !marker.try_exists()? {
        File::create_new(marker)?.sync_all()?;
    }
    Ok(())
}

/// Return the two source paths given a legacy mix or a primary microphone track.
pub fn track_paths(mix: &Path) -> [PathBuf; 2] {
    if is_microphone(mix) {
        return [mix.to_owned(), mix.with_file_name("recording.discord.wav")];
    }
    [
        mix.with_extension("microphone.wav"),
        mix.with_extension("discord.wav"),
    ]
}

pub(crate) fn open_mono(path: &Path) -> io::Result<(File, u64)> {
    let mut file = File::open(path)?;
    let length = file.metadata()?.len();
    let mut tag = [0; 4];
    file.read_exact(&mut tag)?;
    let size = if tag == *b"RF64" { 80 } else { 44 };
    if length <= size || !length.is_multiple_of(2) {
        return Err(io::Error::other("Invalid isolated track length"));
    }
    let bytes = length - size;
    let header = wav_header(bytes);
    let mut rest = vec![0; size as usize - 4];
    file.read_exact(&mut rest)?;
    if tag != header[..4] || rest != header[4..] {
        return Err(io::Error::other("Invalid isolated track header"));
    }
    Ok((file, bytes))
}

/// Return the duration in PCM bytes of a solo microphone track, if present.
///
/// # Errors
/// Rejects malformed solo recordings or an unexpected second source.
pub fn solo_bytes(path: &Path) -> io::Result<Option<u64>> {
    if !path.with_file_name("recording.solo").try_exists()? {
        return Ok(None);
    }
    let [mic, discord] = track_paths(path);
    if discord.try_exists()? {
        return Err(io::Error::other("Unexpected Discord track"));
    }
    Ok(Some(open_mono(&mic)?.1))
}

/// Open both tracks at the PCM payload and return their common byte count if present.
///
/// # Errors
/// Fails on malformed or missing synchronized tracks.
pub fn open_tracks(mix: &Path) -> io::Result<Option<([File; 2], u64)>> {
    let [mic, discord] = track_paths(mix);
    if (!mic.try_exists()? && !discord.try_exists()?) || solo_bytes(mix)?.is_some() {
        return Ok(None);
    }
    let (mic, len) = open_mono(&mic)?;
    let (discord, other) = open_mono(&discord)?;
    if len != other {
        return Err(io::Error::other("Mismatched isolated tracks"));
    }
    Ok(Some(([mic, discord], len)))
}

/// Stream a bounded range of the two sources at the default gains.
/// Offsets and limits are in samples on the original (unscaled) clock.
///
/// # Errors
/// Fails if either track is missing or malformed or streaming fails.
pub fn mix_pcm(path: &Path, start: u64, frames: u64, mut sink: impl Write) -> io::Result<()> {
    use std::io::{Seek, SeekFrom};
    let (mut tracks, bytes) =
        open_tracks(path)?.ok_or_else(|| io::Error::other("Missing audio tracks"))?;
    let skip = start.min(bytes / 2) * 2;
    for track in &mut tracks {
        track.seek(SeekFrom::Current(skip as i64))?;
    }
    let mut remaining = (bytes - skip).min(frames.saturating_mul(2));
    let mut mic = vec![0; 65536];
    let mut remote = vec![0; 65536];
    while remaining > 0 {
        let n = remaining.min(mic.len() as u64) as usize;
        tracks[0].read_exact(&mut mic[..n])?;
        tracks[1].read_exact(&mut remote[..n])?;
        mix_block(&mut mic[..n], &remote[..n]);
        sink.write_all(&mic[..n])?;
        remaining -= n as u64;
    }
    Ok(())
}

/// Mix matching little-endian PCM16 samples at the same default gains as
/// playback. Only complete samples present in both buffers are combined.
pub fn mix_block(mic: &mut [u8], remote: &[u8]) {
    for (a, b) in mic
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .zip(remote.as_chunks::<2>().0)
    {
        let sum = i32::from(i16::from_le_bytes(*a)) + i32::from(i16::from_le_bytes(*b));
        *a = ((sum * 70 / 100).clamp(i16::MIN.into(), i16::MAX.into()) as i16).to_le_bytes();
    }
}

pub(crate) fn mix_wav(input: &Path, output: &Path) -> io::Result<()> {
    let (_, bytes) = open_tracks(input)?.ok_or_else(|| io::Error::other("Missing audio tracks"))?;
    let mut out = File::create_new(output)?;
    out.write_all(&wav_header(bytes))?;
    mix_pcm(input, 0, bytes / 2, out)
}

// The decoded mixed lengths determine the offsets in both apps. Account
// for any container padding here so every following seek stays aligned.
/// Join paired tracks in playback order, returning false if tracks are unavailable.
///
/// # Errors
/// Returns an error for invalid track sizes, unreadable inputs or failures creating or
/// writing the output tracks.
pub fn merge_tracks(mix: &Path, parts: &[(PathBuf, u64)]) -> io::Result<bool> {
    let mut total = 0u64;
    for (input, bytes) in parts {
        // An old mixed segment cannot be assigned to just one channel.
        // Fall back to a conventional merge of the complete session.
        if !track_paths(input).iter().any(|path| path.is_file()) {
            return Ok(false);
        }
        total = total
            .checked_add(*bytes)
            .filter(|n| n.is_multiple_of(2) && *n <= u64::MAX - 80)
            .ok_or_else(|| io::Error::other("Invalid merged recording size"))?;
    }
    if total == 0 {
        return Ok(false);
    }
    let [mic, discord] = track_paths(mix);
    let solo = parts
        .iter()
        .all(|(input, _)| input.with_file_name("recording.solo").is_file());
    let mut outputs = vec![File::create_new(mic)?];
    if !solo {
        outputs.push(File::create_new(discord)?);
    }
    for output in &mut outputs {
        output.write_all(&wav_header(total))?;
    }
    for (path, bytes) in parts {
        let (tracks, length) = if let Some(pair) = open_tracks(path)? {
            pair
        } else if solo_bytes(path)?.is_some() {
            let (input, length) = open_mono(&track_paths(path)[0])?;
            io::copy(&mut input.take(*bytes), &mut outputs[0])?;
            io::copy(
                &mut io::repeat(0).take(bytes.saturating_sub(length)),
                &mut outputs[0],
            )?;
            if !solo {
                io::copy(&mut io::repeat(0).take(*bytes), &mut outputs[1])?;
            }
            continue;
        } else {
            return Err(io::Error::other("Source tracks disappeared during merge"));
        };
        for (input, output) in tracks.into_iter().zip(&mut outputs) {
            io::copy(&mut input.take(*bytes), output)?;
            io::copy(
                &mut io::repeat(0).take(bytes.saturating_sub(length)),
                output,
            )?;
        }
    }
    if solo {
        mark_solo(mix)?;
    } else {
        speakers::merge(mix, parts, total)?;
    }
    Ok(true)
}

/// Build a RIFF or RF64 header for the given payload length in bytes
/// of 16 kHz mono signed 16-bit little-endian audio.
pub fn wav_header(bytes: u64) -> Vec<u8> {
    let size = u32::try_from(bytes)
        .ok()
        .filter(|n| *n <= u32::MAX - 36)
        .unwrap_or(u32::MAX);
    let mut header =
        *b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\0\0\0\0\0\0\0\0\x02\0\x10\0data\0\0\0\0";
    header[4..8].copy_from_slice(&size.saturating_add(36).to_le_bytes());
    header[24..28].copy_from_slice(&RATE.to_le_bytes());
    header[28..32].copy_from_slice(&(RATE * 2).to_le_bytes());
    header[40..44].copy_from_slice(&size.to_le_bytes());
    if size != u32::MAX {
        return header.to_vec();
    }
    // RF64 extends RIFF beyond 4 GiB with a 64-bit ds64 chunk.
    let mut large = b"RF64\xff\xff\xff\xffWAVEds64\x1c\0\0\0".to_vec();
    large.extend((bytes + 72).to_le_bytes());
    large.extend(bytes.to_le_bytes());
    large.extend((bytes / 2).to_le_bytes());
    large.extend([0; 4]);
    large.extend(&header[12..]);
    large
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
    fn writes_only_seekable_source_tracks() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let path = directory.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 10.0)?;
        recorder.ingest(&[0.5; 1600], true, 10.0);
        recorder.ingest(&[0.25; 1600], false, 10.05);
        recorder.flush(20.0)?;
        assert!(recorder.finish()?);
        assert!(!path.exists());
        let bytes = std::fs::read(&track_paths(&path)[0])?;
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
        Ok(())
    }
}
