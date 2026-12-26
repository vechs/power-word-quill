//! Import from local files. The picker supplies paths, never a URL, playlist,
//! output name, executable argument or speaker identity from file metadata.
pub(crate) mod craig;
use super::*;
use crate::{i18n::tr, store::Feed};
use quill_core::{
    archive,
    campaigns::{self, Campaign},
};
use std::{
    fs,
    io::{BufReader, Seek},
    process::ChildStdout,
    sync::atomic::AtomicU64,
    time::SystemTime,
};

const MAX_TRACKS: usize = 16;
const INVALID: &str =
    "Choose up to 16 audio tracks in WAV, FLAC, MP3, AIFF, M4A, MP4, MKV or WebM files.";
const CHANGED: &str = "The recording or campaign changed. Choose the files again.";
const DECODE: &str = "Could not read the audio. Check the files, FFmpeg and FFprobe.";
const ASSIGN: &str =
    "Choose one shared mix or assign each included track to a different campaign speaker.";

#[derive(Clone)]
pub(crate) struct Track {
    pub(crate) craig: Option<craig::Hint>,
    stored: Option<Arc<Stored>>,
    path: PathBuf,
    stamp: (u64, SystemTime),
    demuxer: &'static str,
    index: u32,
    pub(crate) description: String,
    pub(crate) offset_ms: i64,
}

fn stamp(path: &Path) -> io::Result<(u64, SystemTime)> {
    let meta = path.metadata()?;
    if !meta.is_file() || meta.len() == 0 {
        return Err(io::Error::other(tr(INVALID)));
    }
    Ok((meta.len(), meta.modified()?))
}

fn input(path: &Path, demuxer: &str, cmd: &mut Command) {
    // Force a supported demuxer even when a playlist has a misleading suffix.
    cmd.stdin(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-f",
            demuxer,
            "-i",
        ])
        .arg(path);
}

fn probe(path: &Path) -> StorageResult<Vec<Track>> {
    let path = fs::canonicalize(path)?;
    let stamp = stamp(&path)?;
    let demuxer = match path
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "wav" => "wav",
        "aiff" | "aif" => "aiff",
        "flac" => "flac",
        "mp3" => "mp3",
        "m4a" | "mp4" => "mov",
        "mkv" | "webm" => "matroska",
        _ => return Err(io::Error::other(tr(INVALID)).into()),
    };
    let mut cmd = command("ffprobe");
    cmd.args([
        "-select_streams",
        "a",
        "-show_entries",
        "stream=index,codec_name,channels,start_time:stream_tags=title,artist,handler_name",
        "-of",
        "json",
    ]);
    input(&path, demuxer, &mut cmd);
    let mut probe = cmd
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| io::Error::other(tr(DECODE)))?;
    let mut bytes = Vec::new();
    let result = probe
        .stdout
        .take()
        .expect("piped probe")
        .take(1_048_577)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() > 1_048_576 {
        let _ = probe.kill();
    }
    if !probe.wait()?.success() || result.is_err() || bytes.len() > 1_048_576 {
        return Err(io::Error::other(tr(DECODE)).into());
    }
    #[derive(serde::Deserialize)]
    struct Probe {
        streams: Vec<Stream>,
    }
    #[derive(serde::Deserialize)]
    struct Stream {
        index: u32,
        codec_name: String,
        channels: u32,
        start_time: Option<String>,
        #[serde(default)]
        tags: BTreeMap<String, String>,
    }
    let Probe { streams } =
        serde_json::from_slice(&bytes).map_err(|_| io::Error::other(tr(DECODE)))?;
    if streams.is_empty() || streams.len() > MAX_TRACKS {
        return Err(io::Error::other(tr(INVALID)).into());
    }
    let start = |s: &Stream| {
        s.start_time
            .as_ref()
            .and_then(|v| v.parse::<f64>().ok())
            .filter(|t| t.is_finite())
            .unwrap_or_default()
    };
    let first = streams
        .iter()
        .map(start)
        .min_by(f64::total_cmp)
        .unwrap_or_default();
    let clean = |s: &str| {
        s.chars()
            .filter(|c| !c.is_control())
            .take(120)
            .collect::<String>()
    };
    let name = clean(&path.file_name().unwrap_or_default().to_string_lossy());
    Ok(streams
        .into_iter()
        .map(|s| {
            let title = s
                .tags
                .values()
                .map(|value| clean(value))
                .filter(|t| !t.is_empty() && t != "SoundHandler")
                .collect::<Vec<_>>()
                .join(" · ");
            let description = format!(
                "{name}   #{}   {} × {}   {title}",
                s.index, s.codec_name, s.channels
            );
            Track {
                craig: None,
                stored: None,
                path: path.clone(),
                stamp,
                demuxer,
                index: s.index,
                description,
                offset_ms: ((start(&s) - first) * 1000.).round() as i64,
            }
        })
        .collect())
}

pub(crate) fn inspect(paths: &[PathBuf]) -> StorageResult<Vec<Track>> {
    if paths.is_empty() || paths.len() > MAX_TRACKS {
        return Err(io::Error::other(tr(INVALID)).into());
    }
    let mut tracks = Vec::new();
    let mut seen = BTreeSet::new();
    for file in paths {
        for track in probe(file)? {
            if tracks.len() == MAX_TRACKS || !seen.insert((track.path.clone(), track.index)) {
                return Err(io::Error::other(tr(INVALID)).into());
            }
            tracks.push(track);
        }
    }
    Ok(tracks)
}

struct Stored {
    library: Library,
    session: Uuid,
    start: f64,
    input: Arc<speakers::Track>,
}

impl Stored {
    fn check(&self) -> io::Result<()> {
        let changed = || io::Error::other(tr(CHANGED));
        if !self
            .library
            .recording(self.session, false)
            .map_err(|_| changed())?
            .is_some_and(|(path, start)| self.input.matches(&path) && start == self.start)
        {
            return Err(changed());
        }
        self.input
            .validate(&self.library, self.session)
            .map_err(|_| changed())
    }
}

/// Private inputs already include late-join padding and are on a common clock.
/// Never add either of the primary tracks or infer a roster assignment.
pub(crate) fn stored_tracks(
    library: &Library,
    session: Uuid,
    expected: &[Arc<speakers::Track>],
) -> StorageResult<Vec<Track>> {
    let changed = || io::Error::other(tr(CHANGED));
    let (mix, start) = library.recording(session, false)?.ok_or_else(changed)?;
    if expected.is_empty()
        || expected.len() > MAX_TRACKS
        || !start.is_finite()
        || mix.parent() != Some(archive::package(&library.folder, session).as_path())
        || speakers::list(&mix)?
            .iter()
            .ne(expected.iter().map(AsRef::as_ref))
    {
        return Err(changed().into());
    }
    expected
        .iter()
        .enumerate()
        .map(|(index, input)| {
            let path = input.import_path().to_owned();
            let track = Track {
                craig: None,
                stored: Some(Arc::new(Stored {
                    library: library.clone(),
                    session,
                    start,
                    input: Arc::clone(input),
                })),
                stamp: stamp(&path)?,
                path,
                demuxer: "wav",
                index: 0,
                description: format!("#{} · {} · WAV", index + 1, input.speaker),
                offset_ms: 0,
            };
            Ok(track)
        })
        .collect()
}

const OFFSET: &str = "Enter an offset in milliseconds between −3600000 and 3600000.";

pub(crate) fn offset_ms(value: &str) -> io::Result<i64> {
    value
        .trim()
        .parse()
        .ok()
        .filter(|n| (-3_600_000..=3_600_000).contains(n))
        .ok_or_else(|| io::Error::other(tr(OFFSET)))
}

impl Track {
    pub(crate) fn stored_start(&self) -> Option<f64> {
        self.stored.as_ref().map(|s| s.start)
    }

    pub(crate) fn guest_hint(&self) -> Option<&str> {
        self.stored
            .as_ref()
            .map(|s| s.input.speaker.as_str())
            .or_else(|| self.craig.as_ref().map(|hint| hint.display.as_str()))
    }

    fn check(&self) -> io::Result<()> {
        if let Some(source) = &self.stored {
            source.check()?;
        }
        if let Some(hint) = &self.craig {
            hint.check()?;
        }
        if stamp(&self.path)? != self.stamp {
            return Err(io::Error::other(tr(CHANGED)));
        }
        Ok(())
    }

    fn decode(&self) -> io::Result<Command> {
        self.check()?;
        let mut cmd = command("ffmpeg");
        cmd.args(["-nostdin", "-xerror"]);
        input(&self.path, self.demuxer, &mut cmd);
        cmd.args([
            "-map",
            &format!("0:{}", self.index),
            "-map_metadata",
            "-1",
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "pcm_s16le",
        ]);
        Ok(cmd)
    }
}

/// Snapshot the selected lanes and audition a ten-second window on the *import* clock.
/// Keep solo identification previews independent of the edited offsets.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Alignment {
    pub(crate) start: u32,
    pub(crate) lanes: Vec<(usize, i64)>,
}

/// Absolute peaks from the same PCM window as the preview. A missing value
/// means the stream did not cover the window. A zero means recorded silence.
#[derive(Default)]
pub(crate) struct Peaks {
    pub(crate) tracks: BTreeMap<usize, Option<i32>>,
    pub(crate) mix: i32,
    pub(crate) clips: bool,
}

pub(crate) struct Preview {
    pub(crate) dir: tempfile::TempDir,
    pub(crate) path: PathBuf,
    pub(crate) peaks: Peaks,
}

impl Alignment {
    pub(crate) fn preview(&self, tracks: &[Track], stop: &AtomicBool) -> StorageResult<Preview> {
        const SAMPLES: usize = 160_000;
        let mut mix = vec![0i32; SAMPLES];
        let mut end = 0;
        let mut peaks = Peaks::default();
        for &(index, offset) in &self.lanes {
            peaks.tracks.insert(index, None);
            if stop.load(Ordering::Relaxed) {
                return Err(io::Error::from(io::ErrorKind::Interrupted).into());
            }
            let track = tracks
                .get(index)
                .ok_or_else(|| io::Error::other(tr(CHANGED)))?;
            let delta = (i64::from(self.start) * 1000 - offset) * 16;
            let delay = (-delta).clamp(0, SAMPLES as i64) as usize;
            if delay == SAMPLES {
                continue;
            }
            let skip = delta.max(0);
            // Count samples after resampling exactly as Lane::next does. Seeking by
            // container timestamps instead would apply OBS stream delays twice.
            let filter = format!(
                "aresample=16000,atrim=start_sample={skip}:end_sample={},asetpts=N/SR/TB",
                skip + (SAMPLES - delay) as i64
            );
            // A late preview may need to decode a long prefix. Keep the output
            // bounded and stop the running FFmpeg process on cancellation.
            let mut pcm = tempfile::tempfile()?;
            let mut decoder = track
                .decode()?
                .args(["-af", &filter, "-f", "s16le", "pipe:1"])
                .stdout(Stdio::from(pcm.try_clone()?))
                .spawn()
                .map_err(|_| io::Error::other(tr(DECODE)))?;
            let status = loop {
                if stop.load(Ordering::Relaxed) {
                    let _ = decoder.kill();
                    let _ = decoder.wait();
                    return Err(io::Error::from(io::ErrorKind::Interrupted).into());
                }
                if let Some(result) = decoder.try_wait()? {
                    break result;
                }
                thread::sleep(Duration::from_millis(15));
            };
            pcm.rewind()?;
            let mut bytes = Vec::new();
            pcm.take((SAMPLES * 2 + 1) as u64).read_to_end(&mut bytes)?;
            if !status.success()
                || !bytes.len().is_multiple_of(2)
                || bytes.len() > (SAMPLES - delay) * 2
            {
                return Err(io::Error::other(tr(DECODE)).into());
            }
            let mut peak = 0;
            for (out, sample) in mix[delay..].iter_mut().zip(bytes.as_chunks::<2>().0) {
                let pcm = i32::from(i16::from_le_bytes(*sample));
                peak = peak.max(pcm.abs());
                *out += pcm;
            }
            if !bytes.is_empty() {
                peaks.tracks.insert(index, Some(peak));
                end = end.max(delay + bytes.len() / 2);
            }
            track.check()?;
        }
        if end == 0 {
            return Err(io::Error::other(tr("No selected track has audio at this time.")).into());
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("alignment.wav");
        let mut wav = quill_core::recording::wav_header((end * 2) as u64);
        for sample in &mix[..end] {
            peaks.mix = peaks.mix.max(sample.abs());
            peaks.clips |= i16::try_from(*sample).is_err();
            let peak = i32::from(i16::MAX);
            wav.extend(((*sample).clamp(-peak, peak) as i16).to_le_bytes());
        }
        fs::write(&path, wav)?;
        Ok(Preview { dir, path, peaks })
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum Assignment {
    Skip,
    Mix,
    Speaker(String),
    Guest(String),
}

impl Assignment {
    pub(crate) fn label(&self) -> &str {
        match self {
            Self::Skip => tr("Skip track"),
            Self::Mix => tr("Shared mix"),
            Self::Speaker(name) => name,
            Self::Guest(_) => tr("Session guest"),
        }
    }
}

pub(crate) struct Plan {
    pub(crate) tracks: Vec<(Track, Assignment)>,
    pub(crate) campaign: Campaign,
    pub(crate) name: String,
    pub(crate) start: f64,
}

impl Plan {
    pub(crate) fn validate(&self, settings: &Settings) -> io::Result<()> {
        let mut names = BTreeSet::new();
        let invalid = || io::Error::other(tr(ASSIGN));
        if self.tracks.is_empty() || self.tracks.len() > MAX_TRACKS {
            return Err(invalid());
        }
        for (track, assign) in &self.tracks {
            if let Some(source) = &track.stored
                && (source.start != self.start
                    || track.offset_ms != 0
                    || source.library.folder
                        != settings.root.join(&self.campaign.name).join(".callnotes")
                    || matches!(assign, Assignment::Mix))
            {
                return Err(invalid());
            }
            if !(-3_600_000..=3_600_000).contains(&track.offset_ms) {
                return Err(io::Error::other(tr(OFFSET)));
            }
            match assign {
                Assignment::Mix if self.tracks.len() == 1 => (),
                Assignment::Speaker(name) | Assignment::Guest(name)
                    if match assign {
                        Assignment::Speaker(_) => self.campaign.channel_members.contains(name),
                        _ => crate::identity::guest(
                            name,
                            &self.campaign.channel_members,
                            settings.speaker_bindings.get(&self.campaign.id),
                            &settings.ignored,
                        ),
                    } && !settings
                        .ignored
                        .iter()
                        .any(|n| crate::identity::key(n) == crate::identity::key(name))
                        && names.insert(name.to_lowercase()) => {}
                _ => return Err(invalid()),
            }
        }
        Ok(())
    }

    fn check(&self, settings: &Settings) -> StorageResult<()> {
        if !campaigns::load(&settings.root)?.contains(&self.campaign) {
            return Err(io::Error::other(tr(CHANGED)).into());
        }
        for (track, _) in &self.tracks {
            track.check()?;
        }
        Ok(())
    }
}

#[derive(Default)]
pub(crate) struct Progress {
    pub(crate) cancelled: AtomicBool,
    pub(crate) seconds: AtomicU64,
}

impl Progress {
    fn check(&self) -> io::Result<()> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        Ok(())
    }
}

// One pipe per selected stream bounds memory independently of recording length.
// Consume in lockstep so the recorder can flush checkpoints during import.
struct Lane {
    decoder: Child,
    pcm: BufReader<ChildStdout>,
    source: Source,
    channel: Channel,
    frame: i64,
    read_audio: bool,
    finished: bool,
}

impl Drop for Lane {
    fn drop(&mut self) {
        let _ = self.decoder.kill();
        let _ = self.decoder.wait();
    }
}

impl Lane {
    fn open((track, assign): &(Track, Assignment)) -> StorageResult<Self> {
        let source = match assign {
            Assignment::Mix => Source::Discord,
            Assignment::Speaker(name) | Assignment::Guest(name) => {
                Source::Speaker(Uuid::new_v4(), name.as_str().into())
            }
            Assignment::Skip => return Err(io::Error::from(io::ErrorKind::InvalidInput).into()),
        };
        let mut decoder = track
            .decode()?
            .args(["-f", "s16le", "pipe:1"])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| io::Error::other(tr(DECODE)))?;
        let pcm = BufReader::new(decoder.stdout.take().expect("piped decoder"));
        Ok(Self {
            decoder,
            pcm,
            channel: Channel::new(&source),
            source,
            frame: track.offset_ms * 16,
            read_audio: false,
            finished: false,
        })
    }

    fn next(
        &mut self,
        recorder: &mut Recorder,
        settings: &Settings,
    ) -> StorageResult<Option<SpeechPacket>> {
        let mut bytes = [0u8; CHUNK * 2];
        let mut n = 0;
        while n < bytes.len() {
            match self.pcm.read(&mut bytes[n..])? {
                0 => break,
                count => n += count,
            }
        }
        if n == 0 {
            self.finished = true;
            if !self.decoder.wait()?.success() || !self.read_audio {
                return Err(io::Error::other(tr(DECODE)).into());
            }
            return Ok(std::mem::take(&mut self.channel).finish(&self.source));
        }
        if !n.is_multiple_of(2) {
            return Err(io::Error::other(tr(DECODE)).into());
        }
        let skip = (-self.frame).clamp(0, (n / 2) as i64) as usize;
        let position = self.frame.max(0) as f64 / RATE;
        self.frame += (n / 2) as i64;
        if skip == n / 2 {
            return Ok(None);
        }
        self.read_audio = true;
        let mut buffer = [0f32; CHUNK];
        let samples = &mut buffer[..n / 2 - skip];
        for (value, bytes) in samples
            .iter_mut()
            .zip(bytes[skip * 2..n].as_chunks::<2>().0)
        {
            *value = f32::from(i16::from_le_bytes(*bytes)) / f32::from(i16::MAX);
        }
        recorder.record(&self.source, samples, position)?;
        let rms = (samples.iter().map(|x| x * x).sum::<f32>() / samples.len() as f32).sqrt();
        let level = settings.processing.discord.detection_level(rms);
        Ok(self.channel.ingest(
            &self.source,
            samples,
            position,
            level,
            &Activity::default(),
            settings,
        ))
    }
}

type Decoded = (String, Vec<quill_core::timing::Word>);
type Decoder = Box<dyn FnMut(&SpeechPacket) -> Option<Decoded>>;

#[cfg(feature = "live-whisper")]
fn open_decoder(settings: &Settings) -> StorageResult<Decoder> {
    let model = std::ffi::CString::new(settings.model.as_os_str().as_encoded_bytes())?;
    let selection = whisper_acceleration(&settings.acceleration);
    let mut whisper = quill_core::whisper::Whisper::open_with(&model, selection)
        .ok_or_else(|| io::Error::other(crate::i18n::tr_format!("Whisper could not open this model with {}. Select Auto or CPU in Settings, or check the model.", [], selection.label())))?;
    Ok(Box::new(move |packet| whisper.decode_packet(packet, false)))
}

#[cfg(not(feature = "live-whisper"))]
fn open_decoder(_: &Settings) -> StorageResult<Decoder> {
    Err(io::Error::other(tr("This build does not include the Whisper decoder.")).into())
}

pub(crate) fn run(plan: &Plan, settings: &Settings, progress: &Progress) -> StorageResult<Uuid> {
    plan.validate(settings)?;
    if !settings.model.is_file() {
        return Err(io::Error::other(tr("Choose a Whisper model in Settings.")).into());
    }
    progress.check()?;
    let mut decoder = open_decoder(settings)?;
    transcribe(plan, settings, progress, &mut decoder)
}

fn transcribe(
    plan: &Plan,
    settings: &Settings,
    progress: &Progress,
    decode: &mut dyn FnMut(&SpeechPacket) -> Option<Decoded>,
) -> StorageResult<Uuid> {
    progress.check()?;
    plan.check(settings)?;
    let library = Library {
        folder: settings.root.join(&plan.campaign.name).join(".callnotes"),
    };
    fs::create_dir_all(&library.folder)?;
    let staging = tempfile::tempdir_in(&library.folder)?;
    let output = Library {
        folder: staging.path().join("archive"),
    };
    let id = Uuid::new_v4();
    let package = output.package(id)?;
    archive::rename_session(&output.folder, id, &plan.name)?;
    store::write(&package.join("recording-start.json"), &plan.start)?;
    store::write(&package.join("recording-format.json"), &settings.codec)?;
    let guests: Vec<_> = plan
        .tracks
        .iter()
        .filter_map(|(_, assignment)| match assignment {
            Assignment::Guest(name) => Some(name),
            _ => None,
        })
        .collect();
    if !guests.is_empty() {
        store::write(&package.join("session-guests.json"), &guests)?;
    }
    let mut feed = Feed::open(&output, id)?;
    let mut recorder = Recorder::new(package.join("recording.wav"), 0.)?;
    let mut lanes = plan
        .tracks
        .iter()
        .map(Lane::open)
        .collect::<StorageResult<Vec<_>>>()?;
    let speakers = lanes
        .iter()
        .filter(|l| matches!(l.source, Source::Speaker(..)))
        .count();
    let mut check_space = 0.;
    while let Some(frame) = lanes.iter().filter(|l| !l.finished).map(|l| l.frame).min() {
        progress.check()?;
        let position = frame.max(0) as f64 / RATE;
        if position >= check_space {
            if space::remaining(&package, position, false, false, false, speakers) == Some(0) {
                return Err(io::Error::other(tr(
                    "Not enough free space to finish importing this recording.",
                ))
                .into());
            }
            check_space = position + 15.;
        }
        for lane in lanes
            .iter_mut()
            .filter(|l| !l.finished && l.frame < frame + CHUNK as i64)
        {
            let Some(mut packet) = lane.next(&mut recorder, settings)? else {
                continue;
            };
            settings.processing.discord.apply(&mut packet.samples);
            let (text, words) = decode(&packet)
                .ok_or_else(|| io::Error::other(tr("Whisper could not decode a segment")))?;
            if !text.chars().any(char::is_alphanumeric)
                || matches!(text.as_str(), "[BLANK_AUDIO]" | "(silence)")
            {
                continue;
            }
            let offset = packet.metadata.time.max(0.);
            let (mut line, _) = phrase_line(id, plan.start, 0., &lane.source, packet, text, words);
            line.recording_offset = Some(offset);
            if matches!(lane.source, Source::Speaker(..))
                && plan.campaign.channel_members.contains(&line.speaker)
            {
                line.actor = plan
                    .campaign
                    .default_actor(&line.speaker)
                    .map(str::to_owned);
            }
            feed.speech(&line, store::now())?;
        }
        recorder.flush(position)?;
        progress.seconds.store(position as u64, Ordering::Relaxed);
    }
    progress.check()?;
    if !recorder.finish()? {
        return Err(io::Error::other(tr(DECODE)).into());
    }
    feed.publish_due(store::now())?;
    drop(feed);
    plan.check(settings)?;
    progress.check()?;
    publish(&library, &output, id)?;
    Ok(id)
}

fn publish(library: &Library, staged: &Library, id: Uuid) -> StorageResult<()> {
    let destination = archive::package(&library.folder, id);
    let output = library.feed_path(id);
    if destination.try_exists()?
        || output.try_exists()?
        || archive::package(&library.folder.join("Bin"), id).try_exists()?
        || archive::package(&library.folder.join("SharedAudio"), id).try_exists()?
        || library
            .folder
            .join(output.file_name().expect("feed name"))
            .try_exists()?
    {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
    }
    let package = archive::package(&staged.folder, id);
    let feed = staged.feed_path(id);
    let staged_feed = feed
        .try_exists()?
        .then(|| tempfile::TempPath::try_from_path(feed))
        .transpose()?;
    fs::rename(&package, &destination)?;
    // Publish the public snapshot only when the private journal and tracks are
    // complete. Never replace a feed another publisher created concurrently.
    if let Some(feed) = staged_feed
        && let Err(error) = feed.persist_noclobber(output)
    {
        fs::rename(destination, package)?;
        return Err(error.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use quill_core::recording;

    fn fixture() -> StorageResult<(tempfile::TempDir, Settings, Plan, Library)> {
        let dir = tempfile::tempdir()?;
        let settings = Settings {
            root: dir.path().to_owned(),
            ..Settings::default()
        };
        let created = campaigns::create(dir.path(), "Lantern", "Table")?;
        let campaign = campaigns::update_roster(
            dir.path(),
            created.id,
            "Lantern",
            "Table",
            vec!["Tide".into(), "Reed".into()],
            Some(&[("Tide".into(), "Birch".into())].into()),
        )?;
        let library = Library {
            folder: dir.path().join(&campaign.name).join(".callnotes"),
        };
        fs::create_dir_all(&library.folder)?;
        let mut tracks = Vec::new();
        for (name, sample, offset_ms) in [("Tide", 4000i16, 125), ("Reed", 2000i16, -100)] {
            let path = dir.path().join(format!("{name}.WAV"));
            let mut wav = recording::wav_header(32000);
            wav.extend(sample.to_le_bytes().repeat(16000));
            fs::write(&path, wav)?;
            tracks.push((
                Track {
                    craig: None,
                    stored: None,
                    stamp: stamp(&path)?,
                    path,
                    demuxer: "wav",
                    index: 0,
                    description: String::new(),
                    offset_ms,
                },
                Assignment::Speaker(name.into()),
            ));
        }
        Ok((
            dir,
            settings,
            Plan {
                tracks,
                campaign,
                name: "The lighthouse".into(),
                start: 100.,
            },
            library,
        ))
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn recovered_speaker_tracks_keep_their_clock_and_copy_only_reviewed_inputs() -> StorageResult<()>
    {
        let (_dir, settings, mut plan, library) = fixture()?;
        let source = Uuid::new_v4();
        let package = library.package(source)?;
        let start = 800_000_009.375;
        let clock = package.join("recording-start.json");
        store::write(&clock, &start)?;
        let mut recorder = Recorder::new(package.join("recording.wav"), 0.)?;
        recorder.ingest_speaker(Uuid::from_u128(1), "Finch", &[0.25; 32_000], 0.)?;
        recorder.ingest_speaker(Uuid::from_u128(2), "Finch", &[0.125; 16_000], 1.125)?;
        assert!(recorder.finish()?);
        let (mic, _) = library.recording(source, false)?.expect("room recording");
        let expected = speakers::list(&mic)?
            .into_iter()
            .map(Arc::new)
            .collect::<Vec<_>>();
        assert!(stored_tracks(&library, source, &expected[..1]).is_err());
        assert!(stored_tracks(&library, Uuid::new_v4(), &expected).is_err());
        let inputs = stored_tracks(&library, source, &expected)?;
        assert_eq!(inputs.len(), 2);
        assert_ne!(inputs[0].description, inputs[1].description);
        let second = expected
            .iter()
            .position(|s| s.id == Uuid::from_u128(2))
            .expect("second");
        let input = &inputs[second];
        assert_eq!(input.guest_hint(), Some("Finch"));
        assert_eq!(input.stored_start(), Some(start));
        let original = fs::read(&input.path)?;
        let preview = Alignment {
            start: 1,
            lanes: vec![(second, 0)],
        }
        .preview(&inputs, &AtomicBool::default())?;
        let excerpt = fs::read(&preview.path)?;
        assert_eq!(&excerpt[44..], &original[44 + 32000..]);

        plan.start = start;
        plan.tracks = vec![(input.clone(), Assignment::Mix)];
        assert!(plan.validate(&settings).is_err());
        plan.tracks[0].1 = Assignment::Guest("Visitor".into());
        plan.tracks[0].0.offset_ms = 125;
        assert!(plan.validate(&settings).is_err());
        plan.tracks[0].0.offset_ms = 0;
        plan.validate(&settings)?;
        let mut decode = |_: &SpeechPacket| Some(("A light.".into(), Vec::new()));
        let copy = transcribe(&plan, &settings, &Progress::default(), &mut decode)?;
        assert_ne!(copy, source);
        let (path, time) = library.recording(copy, false)?.expect("new recording");
        assert_eq!(time, start);
        let tracks = recording::speaker_tracks(&path)?;
        assert_eq!(tracks.len(), 1);
        assert_eq!(tracks[0].speaker, "Visitor");
        assert_eq!(fs::read(&tracks[0].path)?, original);
        assert_eq!(fs::read(&input.path)?, original);
        assert!(!library.feed_path(source).exists());
        let feed = fs::read_to_string(library.feed_path(copy))?;
        assert!(feed.contains("Visitor"));
        assert!(!feed.contains("Finch"));
        assert!(!feed.contains(&source.to_string()));
        store::write(&clock, &(start + 1.))?;
        assert!(input.check().is_err());
        store::write(&clock, &start)?;
        input.check()?;
        fs::write(&input.path, b"changed")?;
        assert!(input.check().is_err());
        Ok(())
    }

    #[test]
    fn guests_are_local_and_cannot_shadow_members_or_ignored_people() -> StorageResult<()> {
        let (_dir, mut settings, mut plan, _) = fixture()?;
        plan.tracks[0].1 = Assignment::Guest("Guest Robin".into());
        plan.validate(&settings)?;
        settings.ignored.push("Guest Robin".into());
        assert!(plan.validate(&settings).is_err());
        plan.tracks[0].1 = Assignment::Guest("TIDE".into());
        assert!(plan.validate(&settings).is_err());
        assert_eq!(plan.campaign.channel_members, ["Tide", "Reed"]);
        Ok(())
    }

    #[test]
    fn rejects_duplicate_mixed_unknown_and_ignored_assignments() -> StorageResult<()> {
        let (_dir, mut settings, mut plan, _) = fixture()?;
        plan.validate(&settings)?;
        for assignment in [
            Assignment::Speaker("Tide".into()),
            Assignment::Speaker("Other".into()),
            Assignment::Mix,
            Assignment::Skip,
        ] {
            plan.tracks[1].1 = assignment;
            assert!(plan.validate(&settings).is_err());
        }
        plan.tracks.pop();
        settings.ignored.push("tide".into());
        assert!(plan.validate(&settings).is_err());
        plan.tracks[0].1 = Assignment::Mix;
        plan.tracks[0].0.offset_ms = i64::MAX;
        assert!(plan.validate(&settings).is_err());
        Ok(())
    }

    #[test]
    fn rejects_replaced_sources_cancelled_import_and_publication_collisions() -> StorageResult<()> {
        let (dir, settings, plan, library) = fixture()?;
        let progress = Progress::default();
        progress.cancelled.store(true, Ordering::Relaxed);
        assert!(transcribe(&plan, &settings, &progress, &mut |_| panic!()).is_err());
        fs::write(&plan.tracks[0].0.path, b"changed")?;
        assert!(plan.check(&settings).is_err());
        let fake = dir.path().join("list.m3u8");
        fs::write(&fake, b"#EXTM3U")?;
        assert!(inspect(&[fake]).is_err());
        let staged = Library {
            folder: dir.path().join("staged"),
        };
        let id = Uuid::new_v4();
        let package = staged.package(id)?;
        fs::write(library.feed_path(id), b"keep")?;
        assert!(publish(&library, &staged, id).is_err());
        assert!(package.is_dir());
        assert_eq!(fs::read(library.feed_path(id))?, b"keep");
        let id = Uuid::new_v4();
        let original = library.package(id)?;
        staged.package(id)?;
        assert!(publish(&library, &staged, id).is_err());
        assert!(original.exists());
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg and FFprobe"]
    fn aligned_tracks_persist_with_historical_lines_and_no_source_edits() -> StorageResult<()> {
        let (_dir, settings, mut plan, library) = fixture()?;
        let paths = plan
            .tracks
            .iter()
            .map(|(t, _)| t.path.clone())
            .collect::<Vec<_>>();
        let original = fs::read(&paths[0])?;
        let tracks = inspect(&paths)?;
        assert_eq!(tracks.len(), 2);
        assert!(
            Alignment {
                start: 0,
                lanes: vec![(0, 0)]
            }
            .preview(&tracks, &AtomicBool::default())?
            .path
            .is_file()
        );
        let mut decode = |_: &SpeechPacket| Some(("A light.".into(), Vec::new()));
        let progress = Progress::default();
        let id = transcribe(&plan, &settings, &progress, &mut decode)?;
        let (mic, start) = library.recording(id, false)?.expect("new recording");
        assert_eq!(start, 100.);
        let track = recording::speaker_tracks(&mic)?;
        assert_eq!(track.len(), 2);
        let read = |p: &Path, i: usize| -> i16 {
            let data = fs::read(p).expect("fixture wav");
            i16::from_le_bytes(
                data[44 + 2 * i..46 + 2 * i]
                    .try_into()
                    .expect("16 bit sample"),
            )
        };
        let tide = &track
            .iter()
            .find(|t| t.speaker == "Tide")
            .expect("named track")
            .path;
        assert_eq!(read(tide, 1999), 0);
        assert_eq!(read(tide, 2000), 4000);
        let [_, mix] = recording::track_paths(&mic);
        assert_eq!(read(&mix, 0), 2000);
        assert_eq!(read(&mix, 2000), 6000);
        assert_eq!(read(&mix, 14400), 4000);
        let history = library.load(false)?;
        assert_eq!(history.lines.len(), 2);
        let line = history
            .lines
            .iter()
            .find(|l| l.speaker == "Tide")
            .expect("named line");
        assert_eq!(line.actor.as_deref(), Some("Birch"));
        assert_eq!(line.time, 100.125);
        assert_eq!(line.recording_offset, Some(0.125));
        assert_eq!(
            history
                .lines
                .iter()
                .find(|l| l.speaker == "Reed")
                .expect("second line")
                .duration_ms,
            Some(900)
        );
        let feed = fs::read_to_string(library.feed_path(id))?;
        assert!(feed.contains("\"recording_offset_ms\":125"));
        assert!(!feed.contains(".WAV"));
        let result = transcribe(&plan, &settings, &progress, &mut |_| None);
        assert!(result.is_err());
        assert_eq!(archive::list_packages(&library.folder)?.len(), 1);
        let cancelled = Progress::default();
        let result = transcribe(&plan, &settings, &cancelled, &mut |packet| {
            cancelled.cancelled.store(true, Ordering::Relaxed);
            decode(packet)
        });
        assert!(result.is_err());
        assert_eq!(archive::list_packages(&library.folder)?.len(), 1);
        plan.tracks.truncate(1);
        plan.tracks[0].1 = Assignment::Mix;
        let second = transcribe(&plan, &settings, &progress, &mut decode)?;
        assert_ne!(id, second);
        assert_eq!(library.load(false)?.sessions.len(), 2);
        assert_eq!(fs::read_to_string(library.feed_path(id))?, feed);
        assert_eq!(fs::read(&paths[0])?, original);
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn preview_distinguishes_missing_audio_silence_and_overload_before_clamping()
    -> StorageResult<()> {
        let (_dir, _, plan, _) = fixture()?;
        let mut tracks = plan
            .tracks
            .into_iter()
            .map(|(track, _)| track)
            .collect::<Vec<_>>();
        let write = |track: &mut Track, sample: i16| -> io::Result<()> {
            let mut wave = recording::wav_header(32000);
            wave.extend(sample.to_le_bytes().repeat(16000));
            fs::write(&track.path, wave)?;
            track.stamp = stamp(&track.path)?;
            Ok(())
        };
        let stop = AtomicBool::default();
        let mut alignment = Alignment {
            start: 0,
            lanes: vec![(0, 0), (1, 0)],
        };
        write(&mut tracks[0], -24000)?;
        write(&mut tracks[1], -16000)?;
        let preview = alignment.preview(&tracks, &stop)?;
        assert_eq!(preview.peaks.tracks[&0], Some(24000));
        assert_eq!(preview.peaks.tracks[&1], Some(16000));
        assert_eq!(preview.peaks.mix, 40000);
        assert!(preview.peaks.clips);
        assert_eq!(fs::read(preview.path)?[44..46], (-32767i16).to_le_bytes());
        write(&mut tracks[0], 0)?;
        alignment.lanes[1].1 = 12_000;
        let silent = alignment.preview(&tracks, &stop)?;
        assert_eq!(silent.peaks.tracks[&0], Some(0));
        assert_eq!(silent.peaks.tracks[&1], None);
        assert_eq!(silent.peaks.mix, 0);
        write(&mut tracks[0], i16::MIN)?;
        alignment.lanes.pop();
        let extreme = alignment.preview(&tracks, &stop)?;
        assert_eq!(extreme.peaks.tracks[&0], Some(32768));
        assert!(!extreme.peaks.clips);
        assert!(!extreme.peaks.tracks.contains_key(&1));
        Ok(())
    }

    #[test]
    #[ignore = "requires FFmpeg"]
    fn preview_uses_only_selected_streams_on_the_import_clock() -> StorageResult<()> {
        let (_dir, _, plan, _) = fixture()?;
        let tracks = plan
            .tracks
            .into_iter()
            .map(|(track, _)| track)
            .collect::<Vec<_>>();
        let stop = AtomicBool::default();
        let mut preview = Alignment {
            start: 0,
            lanes: vec![(0, 125), (1, -100)],
        };
        let read = |preview: &Alignment| -> StorageResult<Vec<i16>> {
            let excerpt = preview.preview(&tracks, &stop)?;
            Ok(fs::read(excerpt.path)?[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(i16::from_le_bytes)
                .collect())
        };
        let mix = read(&preview)?;
        assert_eq!(mix.len(), 18000);
        assert_eq!(mix[1999], 2000);
        assert_eq!(mix[2000], 6000);
        assert_eq!(mix[14400], 4000);
        preview.lanes.pop();
        assert_eq!(read(&preview)?[1999], 0);
        preview.start = 1;
        assert_eq!(read(&preview)?, vec![4000; 2000]);
        preview.start = 2;
        assert!(read(&preview).is_err());
        preview.start = 0;
        stop.store(true, Ordering::Relaxed);
        assert!(read(&preview).is_err());
        assert!(offset_ms("-3600001").is_err());
        Ok(())
    }

    #[test]
    #[ignore = "requires host FFmpeg with Matroska and FFprobe"]
    fn multistream_preview_uses_the_selected_stream() -> StorageResult<()> {
        let (dir, _, plan, _) = fixture()?;
        let path = dir.path().join("capture.mkv");
        let status = command("ffmpeg")
            .args(["-nostdin", "-v", "error", "-i"])
            .arg(&plan.tracks[0].0.path)
            .args(["-itsoffset", "0.125", "-i"])
            .arg(&plan.tracks[1].0.path)
            .args([
                "-map",
                "0:a",
                "-map",
                "1:a",
                "-c:a",
                "copy",
                "-metadata:s:a:1",
                "title=Second",
            ])
            .arg(&path)
            .status()?;
        assert!(status.success());
        let tracks = inspect(&[path])?;
        assert_eq!(tracks.len(), 2);
        assert!(tracks[1].description.contains("Second"));
        assert_eq!(tracks[1].offset_ms, 125);
        let mix = Alignment {
            start: 0,
            lanes: vec![(0, 0), (1, tracks[1].offset_ms)],
        };
        let mixed = mix.preview(&tracks, &AtomicBool::default())?;
        let wav = fs::read(mixed.path)?;
        assert_eq!(&wav[44 + 3998..44 + 4000], &4000i16.to_le_bytes());
        assert_eq!(&wav[44 + 4000..44 + 4002], &6000i16.to_le_bytes());
        let solo = Alignment {
            start: 0,
            lanes: vec![(1, 0)],
        }
        .preview(&tracks, &AtomicBool::default())?;
        assert!(fs::read(solo.path)?.ends_with(&2000i16.to_le_bytes().repeat(1024)));
        Ok(())
    }

    #[test]
    #[ignore = "requires host FFmpeg with AAC, MP3 and Opus encoders and FFprobe"]
    fn supported_containers_preview_and_reject_a_disguised_playlist() -> StorageResult<()> {
        let (dir, _, plan, _) = fixture()?;
        for (ext, codec) in [
            ("aiff", "pcm_s24be"),
            ("wav", "pcm_f32le"),
            ("mp3", "libmp3lame"),
            ("flac", "flac"),
            ("m4a", "aac"),
            ("mp4", "aac"),
            ("webm", "libopus"),
            ("mkv", "aac"),
        ] {
            let path = dir.path().join(format!("test.{ext}"));
            let status = command("ffmpeg")
                .args(["-nostdin", "-v", "error", "-i"])
                .arg(&plan.tracks[0].0.path)
                .args(["-c:a", codec])
                .arg(&path)
                .status()?;
            assert!(status.success(), "encode {ext}");
            let tracks = inspect(&[path])?;
            let preview = Alignment {
                start: 0,
                lanes: vec![(0, 0)],
            }
            .preview(&tracks, &AtomicBool::default())?;
            assert!(preview.path.metadata()?.len() > 16000, "decode {ext}");
        }
        let playlist = dir.path().join("invalid.mp4");
        fs::write(&playlist, b"#EXTM3U\nTide.WAV\n")?;
        assert!(inspect(&[playlist]).is_err());
        Ok(())
    }

    #[cfg(feature = "live-whisper")]
    #[test]
    #[ignore = "requires PWQ_IMPORT_FIXTURE synthetic English speech and PWQ_FIXTURE_MODEL"]
    fn synthetic_speech_through_whisper() -> StorageResult<()> {
        let (_dir, mut settings, mut plan, library) = fixture()?;
        settings.model = std::env::var("PWQ_FIXTURE_MODEL")?.into();
        settings.acceleration = "CPU".into();
        let path = PathBuf::from(std::env::var("PWQ_IMPORT_FIXTURE")?);
        plan.tracks = vec![(probe(&path)?.remove(0), Assignment::Speaker("Tide".into()))];
        let id = run(&plan, &settings, &Progress::default())?;
        let data = library.load(false)?;
        assert!(data.lines.iter().any(|line| line.session == id
            && line.speaker == "Tide"
            && !line.words.is_empty()
            && !line.text.trim().is_empty()));
        let row = &data.lines[0];
        let (recording, offset) = library.audio_location(row, false)?.expect("imported WAV");
        let track = speakers::list(&recording)?
            .pop()
            .expect("one private track");
        let clip = Clip {
            recording,
            offset,
            speaker: row.speaker.clone(),
            microphone: Some(false),
            duration_ms: row.duration_ms,
            seconds_to_next: Some(10.),
            context: Vec::new(),
        };
        let stem = recording::speaker_tracks(&clip.recording)?
            .pop()
            .expect("one stem")
            .path;
        let before = fs::read(&stem)?;
        let mut reviewer = open_reviewer(
            &settings.model,
            "CPU",
            settings.processing,
            Some(Arc::new(track)),
        )?;
        let result = reviewer(&clip, true)?;
        assert!(result.text.is_some());
        assert!(result.gap.is_none());
        assert!(!result.words.is_empty());
        assert_eq!(before, fs::read(&stem)?);
        Ok(())
    }
}
