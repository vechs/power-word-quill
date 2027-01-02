mod backlog;
pub(crate) mod deferred;
pub(crate) mod import;
#[cfg(pwq_frame_bench)]
pub(crate) mod review_bench;
pub(crate) mod sound_check;
mod space;
pub(crate) mod speakers;
pub(crate) mod table_check;
mod tools;
use crate::store::{self, Library, Line, Settings};
use quill_core::{
    StorageResult,
    health::{Incident, Monitor},
    recording::{Input as Source, Recorder},
    rewhisper::{Clip, Review},
    spatial::{Array, Frame, Layout},
    speech::{SpeechGate, SpeechPacket},
};
#[cfg(any(test, target_os = "linux"))]
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedSender;
#[cfg(not(target_os = "linux"))]
pub(crate) use tools::native_helper;
#[cfg(target_os = "linux")]
pub use tools::tool;
pub use tools::{command, packaged_file};
use uuid::Uuid;

const RATE: f64 = 16_000.;
const CHUNK: usize = 320;

pub const CODECS: &[&str] = &["mp3", "aiff", "m4a", "wav", "ogg", "flac", "aac"];
#[cfg(target_os = "macos")]
pub const ACCELERATORS: &[&str] = &["Auto", "CPU", "Metal"];
#[cfg(not(target_os = "macos"))]
pub const ACCELERATORS: &[&str] = &["Auto", "CPU", "Vulkan", "CUDA", "ROCm"];

#[derive(Clone, Default)]
pub struct Activity {
    pub names: BTreeSet<String>,
    pub ignored_active: bool,
    pub observed: Option<Instant>,
}

impl Activity {
    fn suppress_remote(&self, settings: &Settings) -> bool {
        self.names.is_empty()
            && (self.ignored_active || (settings.skip_unidentified && !settings.ignored.is_empty()))
    }

    pub(crate) fn recent(&self) -> bool {
        self.observed
            .is_some_and(|time| time.elapsed() < Duration::from_millis(1250))
    }
}

#[derive(Clone)]
pub struct Plan {
    pub campaign: Option<quill_core::campaigns::Campaign>,
    pub roles: deferred::Roles,
    pub id: Uuid,
    pub library: Library,
    pub settings: Settings,
    pub activity: Arc<Mutex<Activity>>,
    pub microphone_only: bool,
    pub room: Option<Layout>,
    #[cfg(target_os = "macos")]
    pub discord_share: Option<u64>,
    #[cfg_attr(not(feature = "live-whisper"), allow(dead_code))]
    pub vault: Option<PathBuf>,
}

pub enum Event {
    Started(f64, Instant),
    Deferred(usize, usize),
    Status(String),
    Warning(String),
    Incident(Incident),
    SpeakerActivity(Vec<String>),
    Microphone(bool),
    MicrophoneError(Option<String>),
    #[cfg_attr(not(feature = "live-whisper"), allow(dead_code))]
    Text {
        line: Box<Line>,
        dominant: Option<String>,
        voiced_at: Option<f64>,
    },
    Finished(Option<String>),
}

pub fn run_ffmpeg(
    args: impl IntoIterator<Item = impl AsRef<std::ffi::OsStr>>,
) -> StorageResult<()> {
    let result = command("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error"])
        .args(args)
        .output()
        .map_err(|error| {
            io::Error::other(crate::i18n::tr_format!(
                "FFmpeg could not start. {error}",
                [error]
            ))
        })?;
    if !result.status.success() {
        return Err(
            io::Error::other(String::from_utf8_lossy(&result.stderr).trim().to_owned()).into(),
        );
    }
    Ok(())
}

#[cfg(feature = "live-whisper")]
fn whisper_acceleration(acceleration: &str) -> quill_core::whisper::Acceleration {
    use quill_core::whisper::Acceleration;
    match acceleration {
        "CPU" => Acceleration::Cpu,
        "Metal" => Acceleration::Metal,
        "Vulkan" => Acceleration::Vulkan,
        "CUDA" => Acceleration::Cuda,
        "ROCm" => Acceleration::Rocm,
        _ => Acceleration::Auto,
    }
}

// Keep the native model and its deallocator on the same worker. A batch
// creates one reviewer for the entire job, never one per entry.
type Reviewer = Box<dyn FnMut(&Clip, bool) -> StorageResult<Review>>;

#[cfg(feature = "live-whisper")]
pub fn open_reviewer(
    model: &Path,
    acceleration: &str,
    processing: quill_core::processing::Channels,
    isolated: Option<Arc<speakers::Track>>,
) -> StorageResult<Reviewer> {
    let model = std::ffi::CString::new(model.as_os_str().as_encoded_bytes())?;
    let selection = whisper_acceleration(acceleration);
    let mut whisper = quill_core::whisper::Whisper::open_with(&model, selection)
        .ok_or_else(|| io::Error::other(crate::i18n::tr_format!("Whisper could not open this model with {}. Select Auto or CPU in Settings, or check the model.", [], selection.label())))?;
    Ok(Box::new(move |clip, gap| {
        if let Some(track) = &isolated {
            let (_, bytes) =
                quill_core::recording::open_tracks(&clip.recording)?.ok_or_else(|| {
                    io::Error::other(crate::i18n::tr(
                        "The speaker track changed. Select the recording again.",
                    ))
                })?;
            let file = track.pcm(&clip.recording, bytes)?;
            return quill_core::rewhisper::review_isolated(
                &mut whisper,
                clip,
                file,
                bytes,
                processing.discord,
            );
        }
        quill_core::rewhisper::review_with(
            || command("ffmpeg"),
            &mut whisper,
            clip,
            gap,
            processing,
        )
    }))
}

#[cfg(not(feature = "live-whisper"))]
pub fn open_reviewer(
    _: &Path,
    _: &str,
    _: quill_core::processing::Channels,
    _: Option<Arc<speakers::Track>>,
) -> StorageResult<Reviewer> {
    Err(io::Error::other(crate::i18n::tr(
        "This build does not include the Whisper decoder.",
    ))
    .into())
}

pub fn rewhisper(
    clip: &Clip,
    model: &Path,
    acceleration: &str,
    processing: quill_core::processing::Channels,
) -> StorageResult<Review> {
    open_reviewer(model, acceleration, processing, None)?(clip, true)
}

pub fn encode(input: &Path, output: &Path, codec: &str, raw: bool) -> StorageResult<()> {
    let encoder = match codec {
        "mp3" => "libmp3lame",
        "aiff" => "pcm_s16be",
        "m4a" | "aac" => "aac",
        "wav" => "pcm_s16le",
        "ogg" => "libvorbis",
        "flac" => "flac",
        _ => return Err(io::Error::other(crate::i18n::tr("Unknown recording codec")).into()),
    };
    let parent = output
        .parent()
        .ok_or_else(|| io::Error::other(crate::i18n::tr("Missing audio output directory")))?;
    let staging = tempfile::tempdir_in(parent)?;
    let temporary = staging.path().join(format!("recording.{codec}"));
    let mut args: Vec<&std::ffi::OsStr> = Vec::new();
    if raw {
        args.extend(["-f", "s16le", "-ar", "16000", "-ac", "1"].map(std::ffi::OsStr::new));
    }
    args.extend([std::ffi::OsStr::new("-i"), input.as_os_str()]);
    args.extend(["-map", "0:a:0", "-vn", "-c:a", encoder].map(std::ffi::OsStr::new));
    args.push(temporary.as_os_str());
    run_ffmpeg(args)?;
    std::fs::rename(temporary, output)?;
    Ok(())
}

#[derive(Clone, Copy)]
pub struct Levels {
    pub gain: [u8; 2],
    pub muted: [bool; 2],
}

impl Default for Levels {
    fn default() -> Self {
        Self {
            gain: [70; 2],
            muted: [false; 2],
        }
    }
}

pub type Mixer = Arc<Mutex<Levels>>;

// Keep playback speed independent of recording, export and transcription.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Speed(usize);

impl Default for Speed {
    fn default() -> Self {
        Self(3)
    }
}

impl Speed {
    const STEPS: [f64; 16] = [
        0.25, 0.5, 0.75, 1., 1.25, 1.5, 1.75, 2., 2.5, 3., 3.5, 4., 5., 6., 7., 8.,
    ];

    pub fn adjusted(self, delta: i32) -> Self {
        if delta == 0 {
            return Self::default();
        }
        Self(
            self.0
                .saturating_add_signed(delta as isize)
                .min(Self::STEPS.len() - 1),
        )
    }

    pub fn multiplier(self) -> f64 {
        Self::STEPS[self.0]
    }

    // Each atempo stage handles 0.5–2× without dropping samples for speed.
    fn filter(self) -> String {
        let mut remaining = self.multiplier();
        let mut filters = Vec::new();
        while remaining != 1. {
            let stage = remaining.clamp(0.5, 2.);
            filters.push(format!("atempo={stage}"));
            remaining /= stage;
        }
        filters.join(",")
    }
}

pub fn track_duration(file: &Path) -> Option<f64> {
    quill_core::recording::open_tracks(file)
        .ok()
        .flatten()
        .map(|(_, bytes)| bytes as f64 / 32_000.)
}

// Read the aligned mono WAVs in lockstep. Keep playback gain out of both
// recordings and Whisper. A single output stream keeps the tracks in sync.
fn render_tracks(
    tracks: &mut [std::fs::File; 2],
    mut bytes: u64,
    mixer: &Mixer,
    speed: Speed,
    isolated: bool,
    mut output: impl io::Write,
) -> io::Result<()> {
    let mut mic = [0u8; 640];
    let mut remote = [0u8; 640];
    let started = Instant::now();
    let total = bytes;
    // At slow rates the tempo filter needs roughly 200 ms of source PCM
    // before it can produce a packet. At 0.25× a fixed 120 ms of wall time
    // supplies only 30 ms of source and leaves the playhead ahead of audio.
    let lookahead = if speed.multiplier() < 1. {
        Duration::from_secs_f64(0.2 / speed.multiplier())
    } else {
        Duration::from_millis(120)
    };
    while bytes > 0 {
        // A pipe can hold seconds of already mixed samples. Limit lookahead
        // so mute and gain changes take effect while the user is listening.
        let elapsed =
            Duration::from_secs_f64((total - bytes) as f64 / (2. * RATE * speed.multiplier()));
        if let Some(delay) = elapsed.checked_sub(started.elapsed() + lookahead) {
            thread::sleep(delay);
        }
        let size = bytes.min(mic.len() as u64) as usize;
        if isolated {
            mic[..size].fill(0);
        } else {
            tracks[0].read_exact(&mut mic[..size])?;
        }
        tracks[1].read_exact(&mut remote[..size])?;
        let levels = *mixer.lock().unwrap_or_else(|e| e.into_inner());
        let [local, discord] = [0, 1].map(|i| {
            if levels.muted[i] {
                0
            } else {
                i32::from(levels.gain[i])
            }
        });
        for (a, b) in mic[..size]
            .as_chunks_mut::<2>()
            .0
            .iter_mut()
            .zip(remote[..size].as_chunks::<2>().0)
        {
            let sample = |&v: &[u8; 2]| i32::from(i16::from_le_bytes(v));
            let value = (sample(a) * local + sample(b) * discord) / 100;
            a.copy_from_slice(
                &(value.clamp(i16::MIN.into(), i16::MAX.into()) as i16).to_le_bytes(),
            );
        }
        output.write_all(&mic[..size])?;
        bytes -= size as u64;
    }
    Ok(())
}

pub struct Player {
    output: Child,
    decoder: Option<Child>,
    producer: Option<JoinHandle<io::Result<()>>>,
}

impl Player {
    // A decoder can fail while the device helper exits successfully after
    // reading an empty pipe. Check both results without blocking the UI.
    pub fn finished(&mut self) -> io::Result<bool> {
        let Some(status) = self.output.try_wait()? else {
            return Ok(false);
        };
        if !status.success() {
            return Err(io::Error::other(crate::i18n::tr(
                "Could not play audio. Reconnect the output or choose another in Settings.",
            )));
        }
        if let Some(decoder) = &mut self.decoder {
            let Some(status) = decoder.try_wait()? else {
                return Ok(false);
            };
            if !status.success() {
                return Err(io::Error::other(crate::i18n::tr(
                    "FFmpeg could not decode this recording.",
                )));
            }
        }
        if self
            .producer
            .as_ref()
            .is_some_and(|producer| !producer.is_finished())
        {
            return Ok(false);
        }
        if let Some(producer) = self.producer.take() {
            producer.join().map_err(|_| {
                io::Error::other(crate::i18n::tr("Audio playback stopped unexpectedly."))
            })??;
        }
        Ok(true)
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // Closing the reading end stops either producer on a pause or a seek.
        let _ = self.output.kill();
        if let Some(decoder) = &mut self.decoder {
            let _ = decoder.kill();
            let _ = decoder.wait();
        }
        let _ = self.output.wait();
    }
}

pub fn play(
    file: &Path,
    offset: f64,
    target: Option<&str>,
    mixer: Mixer,
    speed: Speed,
    speaker: Option<&speakers::Track>,
) -> StorageResult<Player> {
    play_into(
        file,
        offset,
        mixer,
        speed,
        speaker,
        &mut playback_command(target)?,
        Stdio::inherit(),
    )
}

fn playback_command(target: Option<&str>) -> io::Result<Command> {
    #[cfg(not(target_os = "linux"))]
    let player = {
        let mut player = native_helper()?;
        player.args(["play", target.unwrap_or_default()]);
        player
    };
    #[cfg(target_os = "linux")]
    let player = {
        let mut player = Command::new(tool("pw-play"));
        if let Some(target) = target {
            player.args([
                "--target",
                target,
                "--properties",
                r#"{"node.dont-reconnect":true}"#,
            ]);
        }
        player.args(["--rate", "16000", "--channels", "1", "--format", "s16", "-"]);
        player
    };
    Ok(player)
}

fn play_into(
    file: &Path,
    offset: f64,
    mixer: Mixer,
    speed: Speed,
    speaker: Option<&speakers::Track>,
    player: &mut Command,
    decoder_stderr: Stdio,
) -> StorageResult<Player> {
    let mut split = match quill_core::recording::open_tracks(file) {
        Err(error) if quill_core::recording::is_microphone(file) => return Err(error.into()),
        result => result.ok().flatten(),
    };
    // Never play the entire call if an explicitly chosen speaker disappears.
    let isolated = speaker.is_some();
    if let Some(track) = speaker {
        let (tracks, bytes) = split.as_mut().ok_or_else(|| {
            io::Error::other(crate::i18n::tr(
                "The speaker track changed. Select the recording again.",
            ))
        })?;
        tracks[1] = track.pcm(file, *bytes)?;
    }
    if let Some((tracks, bytes)) = &mut split {
        use std::io::{Seek, SeekFrom};
        let start = ((offset * RATE).round() as u64).min(*bytes / 2) * 2;
        for track in tracks {
            track.seek(SeekFrom::Current(start as i64))?;
        }
        *bytes -= start;
    }
    // At normal speed stream mixed WAV samples directly to the device. Otherwise
    // apply tempo after live gain changes, or inside the existing legacy decoder.
    let mut decoder = None;
    if split.is_none() || speed != Speed::default() {
        let mut decode = command("ffmpeg");
        decode
            .stderr(decoder_stderr)
            .args(["-nostdin", "-loglevel", "error"]);
        if split.is_some() {
            decode.stdin(Stdio::piped()).args([
                "-probesize",
                "32",
                "-analyzeduration",
                "1",
                "-f",
                "s16le",
                "-ar",
                "16000",
                "-ac",
                "1",
                "-i",
                "pipe:0",
            ]);
        } else {
            decode
                .args(["-ss", &format!("{:.3}", offset.max(0.)), "-i"])
                .arg(file);
        }
        if speed != Speed::default() {
            decode.arg("-af").arg(speed.filter());
        }
        let mut child = decode
            .args(["-f", "s16le", "-ar", "16000", "-ac", "1", "pipe:1"])
            .stdout(Stdio::piped())
            .spawn()?;
        player.stdin(Stdio::from(
            child.stdout.take().expect("FFmpeg stdout was piped"),
        ));
        decoder = Some(child);
    } else {
        player.stdin(Stdio::piped());
    }
    let mut output = player.spawn().inspect_err(|_| {
        if let Some(child) = &mut decoder {
            let _ = child.kill();
            let _ = child.wait();
        }
    })?;
    let producer = split.map(|(mut tracks, bytes)| {
        let sink = decoder
            .as_mut()
            .unwrap_or(&mut output)
            .stdin
            .take()
            .expect("mixer sink was piped");
        thread::spawn(move || render_tracks(&mut tracks, bytes, &mixer, speed, isolated, sink))
    });
    Ok(Player {
        output,
        decoder,
        producer,
    })
}

pub fn recording_duration(file: &Path) -> StorageResult<f64> {
    let probe = command("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-i"])
        .arg(file)
        .output()?;
    let details = String::from_utf8_lossy(&probe.stderr);
    let duration = details
        .lines()
        .find_map(|line| {
            let clock = line
                .trim_start()
                .strip_prefix("Duration: ")?
                .split(',')
                .next()?;
            let mut fields = clock.split(':').map(str::parse::<f64>);
            Some(fields.next()?.ok()? * 3600. + fields.next()?.ok()? * 60. + fields.next()?.ok()?)
        })
        .filter(|time| time.is_finite() && *time > 0.);
    duration.ok_or_else(|| {
        io::Error::other(crate::i18n::tr("Could not read the recording duration.")).into()
    })
}

enum Control {
    Pause(bool, Instant),
    Microphone(Option<String>),
}

pub struct Recording {
    pub(crate) meters: Arc<sound_check::Meters>,
    pub(crate) solo: bool,
    control: mpsc::Sender<Control>,
    pub paused: bool,
    stopping: Arc<AtomicBool>,
}

impl Recording {
    pub fn start(plan: Plan, events: UnboundedSender<Event>) -> io::Result<Self> {
        let stopping = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&stopping);
        let solo = plan.microphone_only;
        let meters = Arc::new(sound_check::Meters::default());
        let levels = Arc::clone(&meters);
        let (control, commands) = mpsc::channel();
        thread::Builder::new()
            .name("power-word-quill-audio".into())
            .spawn(move || {
                let error = record(&plan, &events, &stop, &commands, &levels)
                    .err()
                    .map(|error| error.to_string());
                let _ = events.send(Event::Finished(error));
            })?;
        Ok(Self {
            meters,
            solo,
            stopping,
            control,
            paused: false,
        })
    }

    pub fn toggle_pause(&mut self, at: Instant) {
        self.paused = !self.paused;
        let _ = self.control.send(Control::Pause(self.paused, at));
    }

    pub fn microphone(&self, target: Option<String>) {
        let _ = self.control.send(Control::Microphone(target));
    }

    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Release);
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
    }
}

// Each input has its own packet clock and speech detector. Sharing either
// across overlapping speakers would serialize their audio or merge sentences.
#[derive(Default)]
struct Channel {
    gate: SpeechGate,
    next_frame: Option<f64>,
    next_clipping: f64,
    names: BTreeSet<String>,
}

impl Channel {
    fn new(source: &Source) -> Self {
        let mut channel = Self::default();
        if let Source::Speaker(_, label) = source {
            channel.names.insert(label.trim().to_owned());
        }
        channel
    }

    // Native capture clocks include dispatch jitter. An isolated provider
    // may omit silence entirely, so preserve gaps and discard duplicate frames.
    fn advance(&mut self, expected: f64, source: &Source) -> Option<(f64, Option<SpeechPacket>)> {
        let mut completed = None;
        let position = match self.next_frame {
            Some(next) if matches!(source, Source::Speaker(..)) => {
                if expected < next - 0.01 {
                    return None;
                }
                if expected > next + 0.01 {
                    completed = std::mem::take(&mut self.gate).finish(false);
                    expected
                } else {
                    next
                }
            }
            Some(next) if (next - expected).abs() < 0.5 => next,
            Some(next) if expected > next => {
                // A short capture stall can recover before the four-second
                // watchdog fires. Never concatenate speech across that hole.
                completed =
                    std::mem::take(&mut self.gate).finish(matches!(source, Source::Microphone));
                expected
            }
            _ => expected,
        };
        self.next_frame = Some(position + CHUNK as f64 / RATE);
        Some((position, completed))
    }

    fn ingest(
        &mut self,
        source: &Source,
        samples: &[f32],
        position: f64,
        rms: f32,
        activity: &Activity,
        settings: &Settings,
    ) -> Option<SpeechPacket> {
        let (names, muted) = match source {
            Source::Speaker(_, speaker) => (
                &self.names,
                settings
                    .ignored
                    .iter()
                    .any(|s| s.trim().eq_ignore_ascii_case(speaker.trim())),
            ),
            Source::Discord => (&activity.names, activity.suppress_remote(settings)),
            Source::Array => (&activity.names, false),
            Source::Microphone => (&self.names, false),
        };
        self.gate.ingest(
            samples,
            position,
            matches!(source, Source::Microphone),
            names,
            if muted { 0. } else { rms },
            !activity.names.is_empty(),
        )
    }

    fn finish(mut self, source: &Source) -> Option<SpeechPacket> {
        self.gate.finish(matches!(source, Source::Microphone))
    }
}

struct Block {
    reader: Option<Arc<()>>,
    raw: Option<Box<Frame>>,
    source: Source,
    instant: Instant,
    samples: [f32; CHUNK],
}

impl Block {
    fn current_for(&self, microphone: Option<&AudioInput>) -> bool {
        !self.source.mic()
            || self
                .reader
                .as_ref()
                .zip(microphone)
                .is_some_and(|(id, input)| Arc::ptr_eq(id, &input.id))
    }
}

fn sample_from_pcm(bytes: &[u8; 4]) -> f32 {
    let value = f32::from_le_bytes(*bytes);
    if value.is_finite() {
        value.clamp(-1., 1.)
    } else {
        0.
    }
}

// ScreenCaptureKit delivers variable-sized mono Float32 buffers. Keep partial
// blocks local to this subscription so they never cross a pause or session.
#[cfg(target_os = "macos")]
fn discord_blocks(sender: mpsc::Sender<Block>) -> impl FnMut(&[u8]) + Send {
    let mut samples = [0.; CHUNK];
    let mut cursor = 0;
    move |bytes| {
        for sample in bytes.as_chunks::<4>().0 {
            samples[cursor] = sample_from_pcm(sample);
            cursor += 1;
            if cursor == CHUNK {
                cursor = 0;
                if sender
                    .send(Block {
                        reader: None,
                        raw: None,
                        source: Source::Discord,
                        instant: Instant::now(),
                        samples,
                    })
                    .is_err()
                {
                    return;
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn open_discord(
    stream: Option<u64>,
    pcm: mpsc::Sender<Block>,
    ready: Option<mpsc::Sender<Source>>,
) -> io::Result<crate::mac_capture::AudioTap> {
    let stream = stream
        .ok_or_else(|| io::Error::other(crate::i18n::tr("Choose Discord before recording.")))?;
    crate::mac_capture::AudioTap::open(
        stream,
        move || {
            if let Some(notify) = ready {
                // The stream can be ready long before the first remote sound.
                let _ = notify.send(Source::Discord);
            }
        },
        discord_blocks(pcm),
    )
}

struct AudioInput {
    id: Arc<()>,
    child: Child,
    reader: Option<JoinHandle<()>>,
}

impl AudioInput {
    fn open(
        source: Source,
        target: Option<&str>,
        sender: mpsc::Sender<Block>,
        ready: Option<mpsc::Sender<Source>>,
    ) -> io::Result<Self> {
        let array = matches!(source, Source::Array);
        #[cfg(target_os = "macos")]
        let command = {
            if !source.mic() {
                return Err(io::Error::other(crate::i18n::tr(
                    "Choose Discord in the macOS picker.",
                )));
            }
            let mut helper = native_helper()?;
            helper.args([
                if array { "array" } else { "mic" },
                target.unwrap_or_default(),
            ]);
            helper
        };
        #[cfg(target_os = "windows")]
        let command = {
            let mut helper = native_helper()?;
            helper.args([
                if array {
                    "array"
                } else if source.mic() {
                    "mic"
                } else {
                    "discord"
                },
                target.unwrap_or_default(),
            ]);
            helper
        };
        #[cfg(target_os = "linux")]
        let command = {
            if array {
                let nodes = pipewire_nodes().map_err(|e| io::Error::other(e.to_string()))?;
                let supported = nodes.iter().any(|node| {
                    let props = &node["info"]["props"];
                    let count = &props["audio.channels"];
                    props["node.name"].as_str() == target
                        && matches!(
                            props["media.class"].as_str(),
                            Some("Audio/Source" | "Audio/Source/Virtual")
                        )
                        && (count == 6 || count == "6" || count.is_null())
                });
                if !supported {
                    return Err(io::Error::other(crate::i18n::tr(
                        "Select the six-channel 16 kHz USB array.",
                    )));
                }
            }
            let mut command = Command::new(tool("pw-record"));
            command.args([
                "--rate",
                "16000",
                "--channels",
                if array { "6" } else { "1" },
                "--format",
                "f32",
                "--latency",
                "20ms",
            ]);
            if let Some(target) = target {
                command.args([
                    "--target",
                    target,
                    "--properties",
                    if array {
                        r#"{"node.dont-reconnect":true,"stream.dont-remix":true}"#
                    } else {
                        r#"{"node.dont-reconnect":true}"#
                    },
                ]);
            }
            command.arg("-");
            command
        };
        Self::spawn(command, source, sender, ready)
    }

    fn spawn(
        mut command: Command,
        source: Source,
        sender: mpsc::Sender<Block>,
        mut ready: Option<mpsc::Sender<Source>>,
    ) -> io::Result<Self> {
        let mut child = command.stdout(Stdio::piped()).spawn().map_err(|error| {
            io::Error::other(crate::i18n::tr_format!(
                "Could not start {} capture. {error}",
                [error],
                source.name()
            ))
        })?;
        let Some(mut output) = child.stdout.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("Capture output is unavailable."));
        };
        let id = Arc::new(());
        let reader_id = Arc::clone(&id);
        let reader = thread::spawn(move || {
            let array = matches!(source, Source::Array);
            let mut pcm = vec![0; CHUNK * 4 * if array { 6 } else { 1 }];
            while output.read_exact(&mut pcm).is_ok() {
                if let Some(notify) = ready.take() {
                    // A silent mic is healthy. Require an actual buffer, not speech.
                    let _ = notify.send(source.clone());
                }
                let mut samples = [0.; CHUNK];
                let raw = if array {
                    Some(array_frame(&pcm))
                } else {
                    for (sample, bytes) in samples.iter_mut().zip(pcm.as_chunks::<4>().0) {
                        *sample = sample_from_pcm(bytes);
                    }
                    None
                };
                if sender
                    .send(Block {
                        reader: Some(Arc::clone(&reader_id)),
                        raw,
                        source: source.clone(),
                        instant: Instant::now(),
                        samples,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });
        Ok(Self {
            id,
            child,
            reader: Some(reader),
        })
    }

    fn ended(&mut self) -> bool {
        self.reader.as_ref().is_none_or(JoinHandle::is_finished)
            || !matches!(self.child.try_wait(), Ok(None))
    }
}

// The XVF3800 USB firmware emits two processed channels followed by four raw microphones.
fn array_frame(bytes: &[u8]) -> Box<Frame> {
    let mut frame = Box::new([[0.; 4]; CHUNK]);
    for (out, row) in frame.iter_mut().zip(bytes.as_chunks::<24>().0) {
        for (sample, word) in out.iter_mut().zip(row[8..].as_chunks::<4>().0) {
            *sample = sample_from_pcm(word);
        }
    }
    frame
}

fn wait_for_inputs(
    ready: &mpsc::Receiver<Source>,
    mut need_discord: bool,
    stopping: &AtomicBool,
    deadline: Instant,
    mut ended: impl FnMut() -> Option<Source>,
) -> io::Result<bool> {
    let mut need_mic = true;
    while !stopping.load(Ordering::Acquire) {
        if let Some(source) = ended() {
            return Err(io::Error::other(if source.mic() {
                crate::i18n::tr(
                    "Microphone did not start. Check microphone access and the selected input.",
                )
            } else {
                crate::i18n::tr(
                    "Discord audio did not start. Stop sharing and choose the Discord window again.",
                )
            }));
        }
        if !need_mic && !need_discord {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            let source = if need_mic { "Microphone" } else { "Discord" };
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                crate::i18n::tr_format!(
                    "{source} audio did not start within 10 seconds. Check recording permissions and devices.",
                    [source]
                ),
            ));
        }
        match ready.recv_timeout(Duration::from_millis(50)) {
            Ok(Source::Microphone | Source::Array) => need_mic = false,
            Ok(Source::Discord | Source::Speaker(..)) => need_discord = false,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                return Err(io::Error::other(crate::i18n::tr(
                    "Audio capture ended during setup. Check recording permissions and devices.",
                )));
            }
        }
    }
    Ok(false)
}

impl Drop for AudioInput {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[derive(Default, Debug, PartialEq, serde::Deserialize)]
pub struct Devices {
    pub inputs: BTreeMap<String, String>,
    pub outputs: BTreeMap<String, String>,
    #[serde(default)]
    pub(crate) formats: BTreeMap<String, InputFormat>,
}

/// Passive metadata only. Zero means the host did not publish this field.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub(crate) struct InputFormat {
    pub channels: u32,
    pub rate: u32,
}

impl InputFormat {
    pub(crate) fn incompatible_array(self) -> bool {
        // PipeWire can resample a source to the requested 16 kHz graph stream.
        !matches!(self.channels, 0 | 6)
            || (!cfg!(target_os = "linux") && !matches!(self.rate, 0 | 16_000))
    }
}

impl Devices {
    #[cfg(any(test, target_os = "linux"))]
    fn from_nodes(nodes: &[Value]) -> Self {
        let mut devices = Self::default();
        for node in nodes {
            let props = &node["info"]["props"];
            let Some(name) = props["node.name"].as_str() else {
                continue;
            };
            let list = match props["media.class"].as_str() {
                Some("Audio/Source" | "Audio/Source/Virtual") => {
                    let number = |value: &Value| {
                        value
                            .as_u64()
                            .and_then(|n| u32::try_from(n).ok())
                            .or_else(|| value.as_str()?.parse().ok())
                            .unwrap_or_default()
                    };
                    let format = InputFormat {
                        channels: number(&props["audio.channels"]),
                        rate: number(&props["audio.rate"]),
                    };
                    if format != InputFormat::default() {
                        devices.formats.insert(name.into(), format);
                    }
                    &mut devices.inputs
                }
                Some("Audio/Sink" | "Audio/Sink/Virtual") => &mut devices.outputs,
                _ => continue,
            };
            let description = props["node.description"]
                .as_str()
                .or_else(|| props["node.nick"].as_str())
                .unwrap_or(name);
            list.insert(name.into(), description.into());
        }
        devices
    }

    #[cfg(not(target_os = "linux"))]
    pub fn scan() -> Result<Self, String> {
        let output = native_helper()
            .map_err(|e| e.to_string())?
            .arg("devices")
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
        }
        serde_json::from_slice(&output.stdout).map_err(|e| e.to_string())
    }

    #[cfg(target_os = "linux")]
    pub fn scan() -> Result<Self, String> {
        pipewire_nodes()
            .map(|nodes| Self::from_nodes(&nodes))
            .map_err(|error| error.to_string())
    }
}

#[cfg(target_os = "linux")]
fn pipewire_nodes() -> StorageResult<Vec<Value>> {
    let output = Command::new(tool("pw-dump")).output()?;
    if !output.status.success() {
        return Err(
            io::Error::other(crate::i18n::tr("PipeWire could not list audio streams")).into(),
        );
    }
    Ok(serde_json::from_slice(&output.stdout)?)
}

#[cfg(target_os = "windows")]
fn discord_node() -> StorageResult<Option<String>> {
    Ok(Some("Discord".into()))
}

#[cfg(target_os = "linux")]
fn discord_node() -> StorageResult<Option<String>> {
    let nodes = pipewire_nodes()?;
    Ok(nodes
        .iter()
        .filter_map(|node| {
            let props = &node["info"]["props"];
            if props["media.class"] != "Stream/Output/Audio" {
                return None;
            }
            let discord = [
                "application.name",
                "application.process.binary",
                "application.id",
                "node.name",
            ]
            .iter()
            .filter_map(|name| props[*name].as_str())
            .any(|value| {
                let app = value.to_ascii_lowercase();
                app.contains("discord") || app.contains("vesktop")
            });
            if !discord {
                return None;
            }
            let media = props["media.name"]
                .as_str()
                .unwrap_or_default()
                .to_ascii_lowercase();
            let voice = ["voice", "call", "webrtc"]
                .iter()
                .any(|part| media.contains(part));
            let serial = props["object.serial"]
                .as_u64()
                .map(|n| n.to_string())
                .or_else(|| props["object.serial"].as_str().map(str::to_owned))?;
            Some(((voice, node["info"]["state"] == "running"), serial))
        })
        .max_by_key(|(priority, _)| *priority)
        .map(|(_, serial)| serial))
}

type DecodeJob = (Source, SpeechPacket, f64, f64);
type Decoder = (mpsc::SyncSender<DecodeJob>, JoinHandle<()>);

/// Equal evidence from overlapping speakers cannot identify a single actor.
fn strongest_speaker(counts: &BTreeMap<String, usize>) -> Option<&str> {
    let best = counts.values().copied().max().filter(|&n| n > 0)?;
    let mut leaders = counts.iter().filter(|(_, n)| **n == best);
    let (name, _) = leaders.next()?;
    leaders.next().is_none().then_some(name.as_str())
}

fn phrase_line(
    session: Uuid,
    started: f64,
    paused: f64,
    source: &Source,
    packet: SpeechPacket,
    text: String,
    words: Vec<quill_core::timing::Word>,
) -> (Line, Option<String>) {
    let durations = packet.metadata.speaker_counts;
    let winner = strongest_speaker(&durations)
        .filter(|name| *name != packet.metadata.speaker)
        .map(str::to_owned);
    let line = Line {
        id: Uuid::new_v4(),
        session,
        session_start: started,
        time: started + packet.metadata.time.max(0.),
        source: source.name().into(),
        foundry: None,
        speaker: packet.metadata.speaker,
        text,
        duration_ms: Some((packet.samples.len() / 16) as u64),
        speaker_durations_ms: Some(
            durations
                .into_iter()
                .map(|(name, count)| (name, count / 16))
                .collect(),
        ),
        original_text: None,
        actor: None,
        audio_session_id: None,
        recording_offset: recording_offset(packet.metadata.time, paused),
        origin_line_id: None,
        words,
        tag: quill_core::classification::unclassified(),
        indexed_confidence: None,
        absorbed_ids: Vec::new(),
    };
    (line, winner)
}

#[cfg(feature = "live-whisper")]
fn decoder(
    plan: &Plan,
    events: &UnboundedSender<Event>,
    deferred: Option<Vec<deferred::Key>>,
) -> StorageResult<Decoder> {
    use quill_core::whisper::Whisper;
    let model = std::ffi::CString::new(plan.settings.model.as_os_str().as_encoded_bytes())?;
    let selection = whisper_acceleration(&plan.settings.acceleration);
    let (tx, rx) = mpsc::sync_channel::<DecodeJob>(16);
    let (ready_tx, ready_rx) = mpsc::sync_channel(0);
    let events = events.clone();
    let library = plan.library.clone();
    let session = plan.id;
    let processing = plan.settings.processing;
    let vault = plan.vault.clone();
    let worker = thread::spawn(move || {
        let mut whisper = match Whisper::open_with(&model, selection) {
            Some(whisper) => whisper,
            None => {
                let _ = ready_tx.send(false);
                return;
            }
        };
        let metadata = match vault {
            Some(path) => match whisper.set_vault(&path) {
                Ok(count) => crate::i18n::tr_format!(" · {count} vault names", [count]),
                Err(_) => crate::i18n::tr(" · Vault unavailable, continuing without hints").into(),
            },
            None => String::new(),
        };
        let _ = events.send(Event::Status(crate::i18n::tr_format!(
            "Whisper · {}{metadata}",
            [metadata],
            whisper.acceleration().label()
        )));
        let _ = ready_tx.send(true);
        for (index, (source, mut packet, started, paused)) in rx.into_iter().enumerate() {
            if let Some(keys) = &deferred {
                let _ = events.send(Event::Deferred(index + 1, keys.len()));
            }
            let skipped = |reason: &str| {
                let _ = events.send(Event::Incident(Incident::new(
                    packet.metadata.time - paused,
                    format!("{} · {reason}", source.name()),
                )));
            };
            processing.source(source.mic()).apply(&mut packet.samples);
            let Some((text, words)) = whisper.decode_packet(&packet, source.mic()) else {
                skipped("Whisper decode failed");
                let _ = events.send(Event::Status(
                    crate::i18n::tr("Whisper could not decode a segment").into(),
                ));
                continue;
            };
            if !text.chars().any(char::is_alphanumeric)
                || matches!(text.as_str(), "[BLANK_AUDIO]" | "(silence)")
            {
                skipped("Possible speech without text");
                if let Some(keys) = &deferred
                    && let Err(error) = deferred::acknowledge(&library, session, keys[index].id)
                {
                    let _ = events.send(Event::Warning(error.to_string()));
                }
                continue;
            }
            let voiced_at = packet.metadata.voiced_at;
            let (mut line, winner) =
                phrase_line(session, started, paused, &source, packet, text, words);
            if let Some(keys) = &deferred {
                line.id = keys[index].id;
                line.actor.clone_from(&keys[index].actor);
            }
            let _ = events.send(Event::Text {
                line: Box::new(line),
                dominant: winner,
                voiced_at: Some(voiced_at),
            });
        }
    });
    if !ready_rx.recv().unwrap_or(false) {
        let _ = worker.join();
        return Err(io::Error::other(crate::i18n::tr_format!("Whisper could not open this model with {}. Select Auto or CPU in Settings, or check the model.", [], selection.label())).into());
    }
    Ok((tx, worker))
}

#[cfg(not(feature = "live-whisper"))]
fn decoder(
    _: &Plan,
    _: &UnboundedSender<Event>,
    _: Option<Vec<deferred::Key>>,
) -> StorageResult<Decoder> {
    Err(io::Error::other(crate::i18n::tr(
        "Build the desktop with the live-whisper feature to transcribe.",
    ))
    .into())
}

fn recording_offset(time: f64, paused: f64) -> Option<f64> {
    (paused > 0.).then_some((time - paused).max(0.))
}

fn record(
    plan: &Plan,
    events: &UnboundedSender<Event>,
    stopping: &AtomicBool,
    commands: &mpsc::Receiver<Control>,
    meters: &sound_check::Meters,
) -> StorageResult<()> {
    if !plan.settings.model.is_file() {
        return Err(
            io::Error::other(crate::i18n::tr("Choose a Whisper model in Settings.")).into(),
        );
    }
    // Live and hybrid load before the clock starts. Deferred retains the same
    // voice packets and attribution clock but opens no model while recording.
    let deferred = plan.settings.transcription_mode == store::TranscriptionMode::Deferred;
    let worker = if deferred {
        None
    } else {
        Some(decoder(plan, events, None)?)
    };
    if stopping.load(Ordering::Acquire) {
        return Ok(());
    }
    let captured_at = store::now();
    let anchor = Instant::now();
    let (pcm, blocks) = mpsc::channel();
    let (notify, ready) = mpsc::channel();
    let mut mic_target = plan
        .room
        .as_ref()
        .map(|r| r.device.clone())
        .or_else(|| plan.settings.input_device.clone());
    let spatial = plan.room.is_some();
    let mic_source = if spatial {
        Source::Array
    } else {
        Source::Microphone
    };
    let mut microphone = AudioInput::open(
        mic_source.clone(),
        mic_target.as_deref(),
        pcm.clone(),
        Some(notify.clone()),
    )?;
    #[cfg(target_os = "macos")]
    let mut discord = if !plan.microphone_only {
        Some(open_discord(
            plan.discord_share,
            pcm.clone(),
            Some(notify.clone()),
        )?)
    } else {
        None
    };
    #[cfg(not(target_os = "macos"))]
    let mut discord: Option<AudioInput> = None;
    drop(notify);
    // Retain the first buffers in the same queue and on the same clock.
    // An aborted start must leave no archive, feed, cast or Obsidian note.
    let deadline = Instant::now() + Duration::from_secs(10);
    if !wait_for_inputs(&ready, discord.is_some(), stopping, deadline, || {
        if microphone.ended() {
            Some(Source::Microphone)
        } else if discord.as_mut().is_some_and(|input| input.ended()) {
            Some(Source::Discord)
        } else {
            None
        }
    })? {
        return Ok(());
    }
    let package = plan.library.package(plan.id)?;
    quill_core::archive::append(&plan.library.feed_path(plan.id), b"", false)?;
    let codec = plan.settings.codec.as_str();
    let audio = package.join("recording.wav");
    let mut mic = Some(microphone);
    let mut mic_seen = Instant::now();
    let mut mic_error = false;
    let mut pause_start = None;
    let mut paused = 0.;
    store::write(&package.join("recording-start.json"), &captured_at)?;
    store::write(&package.join("recording-format.json"), &codec)?;
    let mut array = plan
        .room
        .as_ref()
        .map(|l| Array::start(l, &package))
        .transpose()?;
    let mut room_activity = Activity::default();
    let mut next_overlap = 0.;
    let mut recorder = Recorder::start(audio, 0., plan.microphone_only)?;
    let _ = events.send(Event::Started(captured_at, anchor));
    let mut channels = BTreeMap::<Source, Channel>::new();
    let mut next_scan = Instant::now();
    let mut next_presence = Instant::now();
    let mut remote_error = None;
    let mut fatal = None;
    let mut last_presence = Vec::new();
    let mut last_mic_voice = None;
    let mut mic_voice_until = Instant::now();
    let mut health = Monitor::default();
    let mut echo = quill_core::processing::Echo::default();
    let mut remote_voice_until = Instant::now();
    let mut mic_buffers_until = Instant::now();
    let mut backlog = backlog::Backlog::default();
    let mut disk_check = Instant::now();
    let mut warning = 31;
    let mut queued = Vec::new();
    let mut send = |backlog: &mut backlog::Backlog,
                    source: Source,
                    packet: Option<SpeechPacket>,
                    paused: f64| {
        if let Some(mut packet) = packet {
            if spatial {
                // A short directional transient cannot name an otherwise unknown phrase.
                packet
                    .metadata
                    .speaker_counts
                    .retain(|_, count| *count >= 1600);
                packet.metadata.speaker = packet
                    .metadata
                    .speaker_counts
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(" / ");
            }
            if spatial && packet.metadata.speaker_counts.is_empty() {
                packet.metadata.speaker = "Microphone".into();
            }
            if deferred {
                let at = packet.metadata.time - paused;
                match deferred::save(plan, queued.len(), (source, packet, captured_at, paused)) {
                    Ok(key) => queued.push(key),
                    Err(error) => {
                        let _ = events.send(Event::Incident(Incident::new(
                            at,
                            "Deferred checkpoint failed",
                        )));
                        let _ = events.send(Event::Warning(error.to_string()));
                    }
                }
                return;
            }
            backlog.submit(
                worker.as_ref().map(|(tx, _)| tx),
                events,
                &package,
                (source, packet, captured_at, paused),
            );
        }
    };
    'capture: while !stopping.load(Ordering::Acquire) {
        if let Some((speech, _)) = &worker
            && let Err(error) = backlog.drain(speech, false)
        {
            fatal = Some(error);
            break;
        }
        // Releasing the readers on pause prevents audio from the break entering
        // either gate. Preserve wall time while compacting recording positions.
        for command in commands.try_iter() {
            match command {
                Control::Pause(true, at) if pause_start.is_none() => {
                    pause_start = Some(at.max(anchor));
                    echo = Default::default();
                    mic = None;
                    discord = None;
                    while blocks.try_recv().is_ok() {}
                    for (source, channel) in std::mem::take(&mut channels) {
                        let packet = channel.finish(&source);
                        send(&mut backlog, source, packet, paused);
                    }
                    if let Err(error) = recorder
                        .flush(anchor.elapsed().as_secs_f64() - paused + 2.5)
                        .and_then(|()| recorder.sync())
                    {
                        fatal = Some(error);
                        break 'capture;
                    }
                    health = Monitor::default();
                    remote_voice_until = Instant::now();
                    mic_buffers_until = Instant::now();
                    last_presence.clear();
                    let _ = events.send(Event::SpeakerActivity(Vec::new()));
                    last_mic_voice = None;
                }
                Control::Pause(false, at) => {
                    if let Some(start) = pause_start.take() {
                        paused += at.saturating_duration_since(start).as_secs_f64();
                        next_scan = Instant::now();
                    }
                }
                Control::Microphone(target) => {
                    if spatial && target != mic_target {
                        continue;
                    }
                    mic_target = target;
                    mic = None;
                    if let Some(channel) = channels.remove(&mic_source) {
                        send(
                            &mut backlog,
                            mic_source.clone(),
                            channel.finish(&mic_source),
                            paused,
                        );
                    }
                    next_scan = Instant::now();
                }
                _ => {}
            }
        }
        if pause_start.is_some() {
            thread::sleep(Duration::from_millis(50));
            continue;
        }
        if Instant::now() >= next_scan {
            next_scan = Instant::now() + Duration::from_secs(2);
            if mic
                .as_mut()
                .is_some_and(|input| input.ended() || mic_seen.elapsed() >= Duration::from_secs(4))
            {
                mic = None;
                if let Some(channel) = channels.remove(&mic_source) {
                    send(
                        &mut backlog,
                        mic_source.clone(),
                        channel.finish(&mic_source),
                        paused,
                    );
                }
                let _ = events.send(Event::MicrophoneError(Some(
                    crate::i18n::tr("No microphone samples. Retrying…").into(),
                )));
                mic_error = true;
            }
            if mic.is_none() {
                if let Some(a) = &mut array {
                    a.reset();
                    room_activity = Activity::default();
                }
                mic_seen = Instant::now();
                mic_buffers_until = mic_seen;
                mic_voice_until = mic_seen;
                last_mic_voice = None;
                match AudioInput::open(mic_source.clone(), mic_target.as_deref(), pcm.clone(), None)
                {
                    Ok(input) => mic = Some(input),
                    Err(error) => {
                        let _ = events.send(Event::MicrophoneError(Some(crate::i18n::tr_format!(
                            "{error} Retrying…",
                            [error]
                        ))));
                        mic_error = true;
                    }
                }
            }
            if discord.as_mut().is_some_and(|input| input.ended()) {
                discord = None;
                if let Some(channel) = channels.remove(&Source::Discord) {
                    send(
                        &mut backlog,
                        Source::Discord,
                        channel.finish(&Source::Discord),
                        paused,
                    );
                }
            }
            if discord.is_none() && !plan.microphone_only {
                #[cfg(target_os = "macos")]
                let target: StorageResult<_> = open_discord(plan.discord_share, pcm.clone(), None)
                    .map(Some)
                    .map_err(Into::into);
                #[cfg(not(target_os = "macos"))]
                let target = discord_node().and_then(|node| {
                    node.map(|target| {
                        AudioInput::open(Source::Discord, Some(&target), pcm.clone(), None)
                            .map_err(Into::into)
                    })
                    .transpose()
                });
                let status = match target {
                    Ok(Some(input)) => {
                        discord = Some(input);
                        crate::i18n::tr("Discord audio connected").into()
                    }
                    Ok(None) => crate::i18n::tr("Waiting for a Discord playback stream").into(),
                    Err(error) => {
                        crate::i18n::tr_format!("Discord audio unavailable. {error}", [error])
                    }
                };
                if remote_error.as_ref() != Some(&status) {
                    let _ = events.send(Event::Status(status.clone()));
                    remote_error = Some(status);
                }
            }
            let elapsed = anchor.elapsed().as_secs_f64() - paused;
            if Instant::now() >= disk_check {
                disk_check = Instant::now() + Duration::from_secs(30);
                if let Some(minutes) = space::remaining(
                    &package,
                    elapsed,
                    plan.microphone_only,
                    spatial,
                    deferred,
                    recorder.speaker_count(),
                ) {
                    let threshold = [1, 5, 30]
                        .into_iter()
                        .find(|limit| minutes <= *limit)
                        .unwrap_or(31);
                    if threshold < warning {
                        let message = crate::i18n::tr_format!(
                            "Low disk space. About {minutes} minutes of recording left including finalization.",
                            [minutes]
                        );
                        let _ = events.send(Event::Incident(Incident::new(elapsed, &message)));
                        let _ = events.send(Event::Warning(message));
                    }
                    warning = threshold;
                }
            }
            if let Err(error) = recorder.flush(elapsed).and_then(|()| recorder.sync()) {
                let _ = events.send(Event::Incident(Incident::new(
                    anchor.elapsed().as_secs_f64() - paused,
                    crate::i18n::tr("Recording could not be saved"),
                )));
                fatal = Some(error);
                break;
            }
        }
        let mut activity = if spatial {
            std::mem::take(&mut room_activity)
        } else {
            plan.activity
                .lock()
                .ok()
                .filter(|activity| activity.recent())
                .map(|activity| activity.clone())
                .unwrap_or_default()
        };
        if Instant::now() >= next_presence {
            next_presence = Instant::now() + Duration::from_millis(250);
            let now = Instant::now();
            if let Some(event) = health.observe(
                anchor.elapsed().as_secs_f64() - paused,
                now < mic_buffers_until,
                plan.microphone_only || activity.recent(),
                // Discord lights the local user's ring during microphone speech.
                !plan.microphone_only && now >= mic_voice_until && !activity.names.is_empty(),
                now < remote_voice_until,
            ) {
                let _ = events.send(Event::Incident(event));
            }
            let names: Vec<_> = activity.names.iter().cloned().collect();
            if names != last_presence {
                last_presence = names.clone();
                let _ = events.send(Event::SpeakerActivity(names));
            }
        }
        let Ok(mut block) = blocks.recv_timeout(Duration::from_millis(50)) else {
            continue;
        };
        // Pending PCM from a disconnected or replaced microphone cannot
        // count as the first buffer from the new input or clear its warning.
        // Keep independently captured Discord audio on its own timeline.
        if !block.current_for(mic.as_ref()) {
            continue;
        }
        let source = block.source;
        let echo_reference = channels.get(&Source::Discord).and_then(|c| c.next_frame);
        let channel = channels
            .entry(source.clone())
            .or_insert_with(|| Channel::new(&source));
        let elapsed = block
            .instant
            .saturating_duration_since(anchor)
            .as_secs_f64();
        let expected = (elapsed - CHUNK as f64 / RATE).max(0.);
        let Some((position, completed)) = channel.advance(expected, &source) else {
            continue;
        };
        if completed.is_some() {
            send(&mut backlog, source.clone(), completed, paused);
        }
        let offset = (position - paused).max(0.);
        if let (Some(array), Some(raw)) = (&mut array, block.raw.as_deref()) {
            meters.observe_array(raw);
            match array.process(raw, recorder.microphone_offset(offset), &mut block.samples) {
                Ok(names) => {
                    if names.len() > 1 && offset >= next_overlap {
                        let _ = events.send(Event::Incident(Incident::new(
                            offset,
                            "Overlapping table speech",
                        )));
                        next_overlap = offset + 3.;
                    }
                    activity.names = names;
                }
                Err(error) => {
                    fatal = Some(error);
                    break;
                }
            }
        }
        if let Err(error) = recorder.record(&source, &block.samples, offset) {
            fatal = Some(error);
            break;
        }
        meters.update(source.mic(), &block.samples);
        if offset >= channel.next_clipping
            && block
                .samples
                .windows(3)
                .any(|run| run.iter().all(|s| s.abs() >= 0.999))
        {
            let label = if source.mic() {
                crate::i18n::tr("Microphone clipping")
            } else {
                crate::i18n::tr("Discord audio clipping")
            };
            let _ = events.send(Event::Incident(Incident::new(offset, label)));
            channel.next_clipping = offset + 10.;
        }
        // Process only the gate's copy. Never filter the archival tracks.
        if plan.settings.processing.suppress_echo && !plan.microphone_only {
            if source.mic() {
                if echo_reference.is_some_and(|t| (position - t).abs() < 0.2) {
                    echo.suppress(&mut block.samples);
                }
            } else if matches!(source, Source::Discord) {
                echo.observe(&block.samples);
            }
        }
        let mut rms = (block
            .samples
            .iter()
            .map(|sample| sample * sample)
            .sum::<f32>()
            / CHUNK as f32)
            .sqrt();
        rms = plan
            .settings
            .processing
            .source(source.mic())
            .detection_level(rms);
        let packet = channel.ingest(
            &source,
            &block.samples,
            position,
            rms,
            &activity,
            &plan.settings,
        );
        meters.observe_gate(source.mic(), channel.gate.last_block_voiced());
        if source.mic() {
            mic_seen = block.instant;
            mic_buffers_until = block.instant + Duration::from_millis(650);
            if mic_error {
                let _ = events.send(Event::MicrophoneError(None));
                mic_error = false;
            }
            if channel.gate.last_block_voiced()
                || (spatial && rms >= quill_core::speech::threshold(true))
            {
                mic_voice_until = Instant::now() + Duration::from_millis(310);
            }
            let voice = Instant::now() < mic_voice_until;
            if last_mic_voice != Some(voice) {
                last_mic_voice = Some(voice);
                let _ = events.send(Event::Microphone(voice));
            }
        }
        if !source.mic()
            && (channel.gate.last_block_voiced() || rms >= quill_core::speech::threshold(false))
        {
            remote_voice_until = block.instant + Duration::from_millis(800);
        }
        if spatial {
            room_activity = activity;
        }
        send(&mut backlog, source, packet, paused);
    }
    drop(mic);
    drop(discord);
    for (source, channel) in channels {
        let packet = channel.finish(&source);
        send(&mut backlog, source, packet, paused);
    }
    let audio_saved = recorder.finish();
    if let Some((speech, decoder)) = worker {
        let drained = backlog.drain(&speech, true);
        drop(speech);
        let decoded = decoder.join();
        audio_saved?;
        drained?;
        decoded.map_err(|_| io::Error::other("Whisper worker stopped unexpectedly"))?;
    } else {
        audio_saved?;
        deferred::decode(plan, events, &queued, captured_at)?;
    }
    if let Some(error) = fatal {
        return Err(error.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn labelled_attribution_keeps_track_identity_and_abstains_on_ties() -> io::Result<()> {
        let settings = Settings::default();
        let session = Uuid::new_v4();
        let isolated = [
            Source::Speaker(Uuid::new_v4(), "Casey".into()),
            Source::Speaker(Uuid::new_v4(), "Rún".into()),
            Source::Speaker(Uuid::new_v4(), "Guest".into()),
        ];
        let mut hits = [0; 3];
        let mut worst_error = 0.0_f64;
        // Alternate solo, partial overlap and a complete tie. Every isolated
        // guest leaves and rejoins after a long gap on the shared clock.
        for burst in 0..90 {
            let start = 12. + f64::from(burst) * 20.;
            let pause = f64::from(burst / 10);
            let mut tracks = isolated.each_ref().map(Channel::new);
            let mut mixed = Channel::new(&Source::Discord);
            for frame in 0..20 {
                let time = start + f64::from(frame) * 0.02;
                let mut activity = Activity::default();
                activity.names.insert("Rún".into());
                if burst % 3 == 2 || (burst % 3 == 1 && frame < 8) {
                    activity.names.insert("Casey".into());
                }
                for (channel, source) in tracks
                    .iter_mut()
                    .zip(&isolated)
                    .chain(std::iter::once((&mut mixed, &Source::Discord)))
                {
                    let Some((at, prior)) = channel.advance(time, source) else {
                        return Err(io::Error::other("missing fresh block"));
                    };
                    assert!(prior.is_none());
                    assert!(
                        channel
                            .ingest(source, &[0.15; CHUNK], at, 0.15, &activity, &settings)
                            .is_none()
                    );
                    if matches!(source, Source::Speaker(..)) {
                        assert!(channel.advance(time, source).is_none());
                    }
                }
            }
            for (i, (channel, source)) in tracks.into_iter().zip(&isolated).enumerate() {
                let packet = channel
                    .finish(source)
                    .ok_or_else(|| io::Error::other("missing track"))?;
                let (line, winner) = phrase_line(
                    session,
                    100.,
                    pause,
                    source,
                    packet,
                    "Fixture".into(),
                    vec![],
                );
                let offset = line.recording_offset.unwrap_or(line.time - 100.);
                worst_error = worst_error.max((offset - (start - pause)).abs());
                hits[i] +=
                    i32::from(line.speaker == ["Casey", "Rún", "Guest"][i] && winner.is_none());
            }
            let packet = mixed
                .finish(&Source::Discord)
                .ok_or_else(|| io::Error::other("missing mix"))?;
            let (line, winner) = phrase_line(
                session,
                100.,
                pause,
                &Source::Discord,
                packet,
                "Fixture".into(),
                vec![],
            );
            assert_eq!(
                line.speaker,
                if burst % 3 == 0 {
                    "Rún"
                } else {
                    "Casey / Rún"
                }
            );
            assert_eq!(winner.as_deref(), (burst % 3 == 1).then_some("Rún"));
        }
        println!("Attributed per track out of 90: {hits:?}, maximum clock error {worst_error}s");
        assert_eq!(hits, [90; 3]);
        assert!(worst_error < 0.001);
        Ok(())
    }

    #[test]
    fn independent_inputs_preserve_overlaps_and_are_not_relabelled_from_screen() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 0.)?;
        let activity = Activity {
            names: BTreeSet::from(["Visible".to_owned()]),
            ..Default::default()
        };
        let settings = Settings {
            ignored: vec!["Ignored".into()],
            ..Default::default()
        };
        let sources = [
            Source::Speaker(Uuid::new_v4(), "First".into()),
            Source::Speaker(Uuid::new_v4(), "Second".into()),
            Source::Speaker(Uuid::new_v4(), "ignored".into()),
        ];
        let mut channels = sources.each_ref().map(Channel::new);
        let samples = [0.15; CHUNK];
        for frame in 0..20 {
            for (channel, source) in channels.iter_mut().zip(&sources) {
                let (at, prior) = channel
                    .advance(frame as f64 * 0.02, source)
                    .expect("fresh block");
                assert!(prior.is_none());
                recorder.record(source, &samples, at)?;
                assert!(
                    channel
                        .ingest(source, &samples, at, 0.15, &activity, &settings)
                        .is_none()
                );
            }
        }
        for (channel, source) in channels.iter_mut().zip(&sources) {
            assert!(channel.advance(0.38, source).is_none());
            let (at, prior) = channel.advance(2., source).expect("resumed after silence");
            assert_eq!(at, 2.);
            let Source::Speaker(_, name) = source else {
                unreachable!()
            };
            if name.as_ref() == "ignored" {
                assert!(prior.is_none());
            } else {
                let phrase = prior.expect("complete speaker phrase");
                assert_eq!(phrase.metadata.time, 0.);
                assert_eq!(phrase.metadata.speaker, name.as_ref());
                assert_eq!(phrase.metadata.speaker_counts.len(), 1);
            }
        }
        assert_eq!(recorder.speaker_count(), 3);
        recorder.finish()?;
        assert_eq!(quill_core::recording::speaker_tracks(&path)?.len(), 3);
        // Ordinary mixed capture continues to use visible Discord activity.
        let mut shared = Channel::new(&Source::Discord);
        for frame in 0..20 {
            shared.ingest(
                &Source::Discord,
                &samples,
                frame as f64 * 0.02,
                0.15,
                &activity,
                &settings,
            );
        }
        assert_eq!(
            shared
                .finish(&Source::Discord)
                .expect("shared speech")
                .metadata
                .speaker,
            "Visible"
        );
        Ok(())
    }

    #[test]
    fn only_four_raw_microphones_reach_the_beamformer() {
        let bytes = [0.9_f32, 0.8, 0.1, 0.2, 0.3, 0.4]
            .map(f32::to_le_bytes)
            .concat()
            .repeat(CHUNK);
        assert!(
            array_frame(&bytes)
                .iter()
                .all(|row| *row == [0.1, 0.2, 0.3, 0.4])
        );
    }

    #[test]
    fn ignored_only_audio_is_suppressed_but_an_overlapping_human_is_kept() {
        let mut settings = Settings {
            ignored: vec!["Sam's Music Player".into()],
            skip_unidentified: true,
            ..Default::default()
        };
        let mut activity = Activity::default();
        assert!(activity.suppress_remote(&settings));
        settings.skip_unidentified = false;
        assert!(!activity.suppress_remote(&settings));
        activity.ignored_active = true;
        assert!(activity.suppress_remote(&settings));
        activity.names.insert("Avery".into());
        assert!(!activity.suppress_remote(&settings));
        activity.observed = Some(Instant::now() - Duration::from_secs(2));
        assert!(!activity.recent());
    }

    #[cfg(all(target_os = "macos", feature = "live-whisper"))]
    #[test]
    #[ignore = "Requires the recorded fixture prepared by tests/microphone/check.sh"]
    fn recorded_microphone_pipeline() -> StorageResult<()> {
        use quill_core::spatial::Calibration;
        use quill_core::whisper::{Acceleration, Whisper};
        let input = std::fs::read(std::env::var("PWQ_FIXTURE_PCM")?)?;
        assert!(!input.is_empty() && input.len() % 4 == 0);
        let pcm: Vec<_> = input
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        // Simulate two opposing arrivals of the same voice. Attribution must
        // depend on delays alone, even with two differently timed utterances.
        let simulate = |reverse: bool| -> Vec<Frame> {
            pcm.as_chunks::<CHUNK>()
                .0
                .iter()
                .enumerate()
                .skip(1)
                .map(|(f, _)| {
                    std::array::from_fn(|n| {
                        let i = f * CHUNK + n;
                        let (a, b) = (pcm[i], pcm[i - 2]);
                        if reverse { [b, a, a, b] } else { [a, b, b, a] }
                    })
                })
                .collect()
        };
        let left = simulate(false);
        let right = simulate(true);
        let layout = Layout {
            room: Default::default(),
            device: "fixture".into(),
            outline: Vec::new(),
            blocked: vec![],
            mic: [50., 50.],
            seats: [("Robin", &left, [0., 50.]), ("Taylor", &right, [100., 50.])]
                .into_iter()
                .map(|(name, frames, point)| quill_core::spatial::Seat {
                    speaker: name.into(),
                    point,
                    calibration: Calibration::measure(&frames[..150]),
                })
                .collect(),
        };
        assert!(layout.ready("fixture", &["Robin".into(), "Taylor".into()]));
        let dir = tempfile::tempdir()?;
        let mut array = Array::start(&layout, dir.path())?;
        let mut output = [0.; CHUNK];
        let mut attributed = 0;
        let mut overlap = 0;
        for (i, raw) in left.iter().enumerate() {
            let names = array.process(raw, (i * CHUNK) as u64, &mut output)?;
            assert!(!names.contains("Taylor"));
            attributed += usize::from(names.contains("Robin"));
        }
        assert!(attributed > 50);
        array.reset();
        for (i, (a, b)) in left.iter().zip(right.iter().skip(100)).enumerate() {
            let mixed = std::array::from_fn(|n| std::array::from_fn(|m| 0.5 * (a[n][m] + b[n][m])));
            let names = array.process(&mixed, ((i + left.len()) * CHUNK) as u64, &mut output)?;
            overlap += usize::from(names.len() == 2);
        }
        assert!(
            overlap >= 5,
            "expected overlapping speech, got {overlap} frames"
        );
        let mut gate = SpeechGate::default();
        let mut phrases = Vec::new();
        for (index, block) in pcm.chunks(CHUNK).enumerate() {
            let rms = (block.iter().map(|x| x * x).sum::<f32>() / block.len() as f32).sqrt();
            let time = (index * CHUNK) as f64 / RATE;
            phrases.extend(gate.ingest(block, time, true, &Default::default(), rms, false));
        }
        phrases.extend(gate.finish(true));
        assert!(!phrases.is_empty());
        let backend = match std::env::var("PWQ_FIXTURE_BACKEND")?.as_str() {
            "metal" => Acceleration::Metal,
            "cpu" => Acceleration::Cpu,
            _ => return Err(io::Error::other("Expected cpu or metal").into()),
        };
        let model = std::ffi::CString::new(std::env::var("PWQ_FIXTURE_MODEL")?)?;
        let mut whisper = Whisper::open_with(&model, backend).expect("Load the fixture model");
        assert_eq!(whisper.acceleration(), backend);
        let mut transcript = String::new();
        for phrase in &phrases {
            assert_eq!(phrase.metadata.speaker, "You");
            let (decoded, words) = whisper
                .decode_timed(&phrase.samples)
                .expect("Decode recorded speech");
            assert!(
                decoded
                    .split_whitespace()
                    .eq(words.iter().map(|word| word.text.as_str()))
            );
            assert!(words.iter().all(|word| {
                (0.0..=1.0).contains(&word.confidence)
                    && word.start_ms < word.end_ms
                    && word.end_ms <= phrase.samples.len() as u64 / 16
            }));
            assert!(
                words
                    .windows(2)
                    .all(|pair| pair[0].end_ms <= pair[1].start_ms)
            );
            transcript.push_str(&decoded.to_lowercase());
            transcript.push(' ');
        }
        assert!(transcript.contains("my fellow americans"), "{transcript}");
        assert!(
            transcript.contains("what your country can do for you"),
            "{transcript}"
        );
        // Replay an actual captured phrase through all three review passes
        // using the same model. The fixture's source track must stay intact.
        let dir = tempfile::tempdir()?;
        let phrase = &phrases[0];
        let mut recorder = Recorder::new(dir.path().join("recording.wav"), 0.)?;
        recorder.ingest(&phrase.samples, true, 0.);
        recorder.finish()?;
        let clip = Clip {
            speaker: "You".to_owned(),
            microphone: Some(true),
            recording: dir.path().join("recording.microphone.wav"),
            offset: 0.,
            duration_ms: Some((phrase.samples.len() / 16) as u64),
            seconds_to_next: None,
            context: vec![],
        };
        let original = std::fs::read(&clip.recording)?;
        let mut processing = quill_core::processing::Channels::default();
        processing.microphone.high_pass = true;
        processing.microphone.normalize = true;
        let review = quill_core::rewhisper::review_with(
            || panic!("an isolated PCM track needs no FFmpeg process"),
            &mut whisper,
            &clip,
            false,
            processing,
        )?;
        let revised = review.text.expect("successful review");
        assert!(!review.words.is_empty());
        assert!(
            revised
                .split_whitespace()
                .eq(review.words.iter().map(|word| word.text.as_str()))
        );
        assert_eq!(std::fs::read(&clip.recording)?, original);

        // A second speaker after a quiet gap must still produce an independent
        // draft, with its waypoint near the voice rather than the anchor.
        let gaps = tempfile::tempdir()?;
        let mut recorder = Recorder::new(gaps.path().join("recording.wav"), 0.)?;
        let mut samples = vec![0.; 32_000];
        samples.extend_from_slice(&phrase.samples[..phrase.samples.len().min(80_000)]);
        recorder.ingest(&samples, true, 0.);
        recorder.finish()?;
        let recovery = Clip {
            recording: gaps.path().join("recording.microphone.wav"),
            duration_ms: Some(500),
            seconds_to_next: Some(samples.len() as f64 / RATE),
            ..clip
        };
        let recovered = quill_core::rewhisper::review_with(
            || panic!("a split PCM recording needs no FFmpeg process"),
            &mut whisper,
            &recovery,
            true,
            processing,
        )?;
        assert!(recovered.text.is_none());
        let draft = recovered.gap.expect("recorded speech inside the gap");
        assert!((1.5..2.5).contains(&draft.offset_after_entry));
        assert!(!draft.text.is_empty());
        drop(whisper);

        // Use the real worker on the same gated packets after capture. Only
        // the method of delivery changes, never the start of the session.
        let plan = Plan {
            roles: Default::default(),
            campaign: None,
            id: Uuid::new_v4(),
            settings: Settings {
                model: PathBuf::from(std::env::var("PWQ_FIXTURE_MODEL")?),
                transcription_mode: store::TranscriptionMode::Deferred,
                acceleration: backend.label().into(),
                ..Default::default()
            },
            library: Library {
                folder: dir.path().to_owned(),
            },
            activity: Default::default(),
            microphone_only: true,
            room: None,
            discord_share: None,
            vault: None,
        };
        let (events, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut pending = backlog::Backlog::default();
        let expected: Vec<_> = phrases.iter().map(|p| p.metadata.time).collect();
        for phrase in phrases {
            pending.submit(
                None,
                &events,
                dir.path(),
                (Source::Microphone, phrase, 100., 0.),
            );
        }
        assert!(rx.try_recv().is_err());
        let (tx, worker) = decoder(
            &plan,
            &events,
            Some(
                (0..pending.len())
                    .map(|_| deferred::Key {
                        id: Uuid::new_v4(),
                        actor: None,
                    })
                    .collect(),
            ),
        )?;
        pending.drain(&tx, true)?;
        drop(tx);
        worker.join().expect("deferred worker");
        let mut rows = 0;
        let mut progress = 0;
        while let Ok(event) = rx.try_recv() {
            match event {
                Event::Deferred(index, total) => {
                    assert_eq!(total, expected.len());
                    progress = index;
                }
                Event::Text { line, .. } => {
                    assert_eq!(line.time, 100. + expected[rows]);
                    assert_eq!(line.session, plan.id);
                    assert_eq!(line.speaker, "You");
                    assert!(!line.words.is_empty());
                    rows += 1;
                }
                _ => {}
            }
        }
        assert_eq!(rows, expected.len());
        assert_eq!(progress, rows);
        Ok(())
    }

    #[test]
    fn start_requires_each_requested_source_and_honours_cancel_and_timeout() {
        let stop = AtomicBool::new(false);
        let check = |messages: &[Source], discord, mut exited: Option<Source>| {
            let (send, receive) = mpsc::channel();
            for source in messages {
                send.send(source.clone()).expect("receiver still connected");
            }
            drop(send);
            wait_for_inputs(
                &receive,
                discord,
                &stop,
                Instant::now() + Duration::from_secs(1),
                || exited.take(),
            )
        };
        use Source::{Discord, Microphone};
        assert!(check(&[Microphone], false, None).expect("capture startup result"));
        assert!(check(&[Discord, Microphone], true, None).expect("capture startup result"));
        assert!(check(&[Microphone, Microphone], true, None).is_err());
        assert!(check(&[Discord], true, None).is_err());
        assert!(check(&[Microphone], false, Some(Microphone)).is_err());
        assert!(check(&[Discord, Microphone], true, Some(Discord)).is_err());
        let (_send, receive) = mpsc::channel();
        let timeout = wait_for_inputs(&receive, false, &stop, Instant::now(), || None);
        assert_eq!(
            timeout.expect_err("operation should fail").kind(),
            io::ErrorKind::TimedOut
        );
        stop.store(true, Ordering::Release);
        assert!(!check(&[Microphone, Discord], true, None).expect("capture startup result"));
    }

    #[cfg(unix)]
    #[test]
    fn missing_helper_and_short_pcm_are_never_ready() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let (pcm, blocks) = mpsc::channel();
        let (notify, ready) = mpsc::channel();
        let missing = Command::new(temp.path().join("missing"));
        assert!(AudioInput::spawn(missing, Source::Microphone, pcm.clone(), None).is_err());
        let mut truncated = Command::new("/bin/sh");
        truncated.args(["-c", "printf x"]);
        let _input = AudioInput::spawn(truncated, Source::Microphone, pcm, Some(notify))?;
        assert!(matches!(
            ready.recv_timeout(Duration::from_secs(3)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        ));
        assert!(blocks.try_recv().is_err());
        Ok(())
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn silent_mic_and_quiet_discord_are_ready_without_polluting_pcm() -> io::Result<()> {
        let (notify, ready) = mpsc::channel();
        let (pcm, blocks) = mpsc::channel();
        let mut mic = Command::new("/bin/sh");
        mic.args([
            "-c",
            "dd if=/dev/zero bs=1280 count=1 2>/dev/null; exec /bin/sleep 10",
        ]);
        let _mic = AudioInput::spawn(mic, Source::Microphone, pcm, Some(notify.clone()))?;
        notify
            .send(Source::Discord)
            .expect("receiver still connected");
        let deadline = Instant::now() + Duration::from_secs(3);
        assert!(wait_for_inputs(
            &ready,
            true,
            &AtomicBool::new(false),
            deadline,
            || None
        )?);
        let first = blocks
            .recv_timeout(Duration::from_secs(1))
            .expect("timely audio block");
        assert!(first.source.mic());
        assert_eq!(first.samples, [0.; CHUNK]);
        assert!(blocks.try_recv().is_err());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn queued_microphone_blocks_cannot_restore_a_replaced_reader() -> io::Result<()> {
        let (pcm, blocks) = mpsc::channel();
        let open = || {
            let mut mic = Command::new("/bin/sh");
            mic.args([
                "-c",
                "dd if=/dev/zero bs=1280 count=1 2>/dev/null; exec /bin/sleep 10",
            ]);
            AudioInput::spawn(mic, Source::Microphone, pcm.clone(), None)
        };
        let first = open()?;
        let mut stale = blocks
            .recv_timeout(Duration::from_secs(3))
            .expect("first helper");
        assert!(stale.current_for(Some(&first)));
        drop(first);
        assert!(!stale.current_for(None));
        let next = open()?;
        assert!(!stale.current_for(Some(&next)));
        let silent = blocks
            .recv_timeout(Duration::from_secs(3))
            .expect("replacement helper");
        assert!(silent.current_for(Some(&next)));
        assert_eq!(silent.samples, [0.; CHUNK]);
        stale.source = Source::Discord;
        assert!(stale.current_for(None));
        Ok(())
    }

    #[test]
    fn resumed_native_audio_does_not_merge_speech_across_stalls() {
        let settings = Settings::default();
        let activity = Activity::default();
        for source in [Source::Microphone, Source::Discord] {
            let mut channel = Channel::new(&source);
            for episode in 0..144 {
                let start = episode as f64 * 300.;
                for i in 0..20 {
                    let (at, previous) = channel
                        .advance(start + f64::from(i) * 0.02, &source)
                        .expect("fresh block");
                    if i == 0 && episode > 0 {
                        let utterance = previous.expect("flush before a new phrase");
                        assert_eq!(utterance.metadata.time, start - 300.);
                        assert_eq!(utterance.samples.len(), 20 * CHUNK);
                    } else {
                        assert!(previous.is_none());
                    }
                    assert!(
                        channel
                            .ingest(&source, &[0.15; CHUNK], at, 0.15, &activity, &settings)
                            .is_none()
                    );
                }
            }
            let final_packet = channel.finish(&source).expect("last phrase");
            assert_eq!(final_packet.metadata.time, 143. * 300.);
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn discord_audio_buffers_are_bound_to_one_subscription() {
        let (pcm, blocks) = mpsc::channel();
        assert!(open_discord(None, pcm.clone(), None).is_err());
        let mut audio = discord_blocks(pcm.clone());
        audio(&0.5_f32.to_le_bytes().repeat(100));
        assert!(blocks.try_recv().is_err());
        audio(&2_f32.to_le_bytes().repeat(CHUNK));
        let first = blocks.try_recv().expect("queued callback");
        assert!(!first.source.mic());
        assert_eq!(first.samples[..100], [0.5; 100]);
        assert!(first.samples[100..].iter().all(|&s| s == 1.));
        drop(audio);
        let mut resumed = discord_blocks(pcm);
        resumed(&f32::NAN.to_le_bytes().repeat(CHUNK));
        assert_eq!(
            blocks.try_recv().expect("queued callback").samples,
            [0.; CHUNK]
        );
        assert!(blocks.try_recv().is_err());
    }

    #[test]
    fn mixer_isolates_mutes_and_clamps_without_changing_originals() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 0.)?;
        recorder.ingest(&[0.75; 1601], true, 0.);
        recorder.ingest(&[0.5; 1601], false, 0.);
        assert!(recorder.finish()?);
        assert!(!path.exists());
        let mic = quill_core::recording::track_paths(&path)[0].clone();
        let before = std::fs::read(&mic)?;
        for (gain, muted, expected) in [
            ([100, 100], [false, true], 24575),
            ([100, 50], [true, false], 8192),
            ([100, 100], [false, false], i16::MAX),
            ([100, 100], [true, true], 0),
        ] {
            let mut output = Vec::new();
            let mixer = Arc::new(Mutex::new(Levels { gain, muted }));
            let (mut files, bytes) =
                quill_core::recording::open_tracks(&path)?.expect("both audio tracks");
            render_tracks(
                &mut files,
                bytes,
                &mixer,
                Speed::default(),
                false,
                &mut output,
            )?;
            assert_eq!(output.len(), 3202);
            assert!(
                output
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .all(|&s| s == expected.to_le_bytes())
            );
        }
        assert_eq!(std::fs::read(mic)?, before);
        Ok(())
    }

    // Exercise the real pipe and seek path without opening an audio device.
    #[cfg(unix)]
    fn playback_bytes(
        file: &Path,
        offset: f64,
        mixer: Mixer,
        speed: Speed,
    ) -> StorageResult<Vec<u8>> {
        let mut player = play_into(
            file,
            offset,
            mixer,
            speed,
            None,
            Command::new("cat").stdout(Stdio::piped()),
            Stdio::inherit(),
        )?;
        let mut bytes = Vec::new();
        player
            .output
            .stdout
            .take()
            .expect("playback output pipe")
            .read_to_end(&mut bytes)?;
        wait_for_playback(&mut player)?;
        Ok(bytes)
    }

    #[cfg(unix)]
    fn wait_for_playback(player: &mut Player) -> StorageResult<()> {
        let limit = Instant::now() + Duration::from_secs(5);
        while !player.finished()? {
            assert!(Instant::now() < limit, "Playback did not finish");
            thread::sleep(Duration::from_millis(1));
        }
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn playback_seeks_across_a_five_minute_boundary() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 0.)?;
        recorder.ingest(&[0.5; 1600], true, 299.9);
        recorder.ingest(&[0.25; 1600], false, 300.);
        assert!(recorder.finish()?);
        let mic = quill_core::recording::track_paths(&path)[0].clone();
        let mixer = Arc::new(Mutex::new(Levels {
            gain: [100, 100],
            muted: [false, false],
        }));
        assert_eq!(track_duration(&mic), Some(300.1));
        let bytes = playback_bytes(&mic, 299.95, Arc::clone(&mixer), Speed::default())?;
        assert_eq!(&bytes[..1600], 16384i16.to_le_bytes().repeat(800));
        assert_eq!(&bytes[1600..], 8192i16.to_le_bytes().repeat(1600));
        assert_eq!(
            playback_bytes(&mic, 300.05, mixer, Speed::default())?,
            8192i16.to_le_bytes().repeat(800)
        );
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn separated_playback_seeks_both_channels_and_keeps_gain() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("recording.aiff");
        let mut recorder = Recorder::new(path.clone(), 0.)?;
        recorder.ingest(&[0.75; 1600], true, 0.);
        recorder.ingest(&[0.50; 1600], false, 0.);
        assert!(recorder.finish()?);
        assert_eq!(track_duration(&path), Some(0.1));
        let levels = Arc::new(Mutex::new(Levels {
            gain: [100, 50],
            muted: [true, false],
        }));
        let output = playback_bytes(&path, 0.075, levels, Speed::default())?;
        assert_eq!(output, 8192i16.to_le_bytes().repeat(400));
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn legacy_mix_decodes_to_pipe_after_seek_and_surfaces_decoder_errors() -> StorageResult<()> {
        if command("ffmpeg").arg("-version").output().is_err() {
            return Ok(());
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("recording.aiff");
        let mut recorder = Recorder::new(path.clone(), 0.)?;
        recorder.ingest(&[0.50; 1600], true, 0.);
        assert!(recorder.finish()?);
        let [mic, remote] = quill_core::recording::track_paths(&path);
        encode(&mic, &path, "aiff", false)?;
        std::fs::remove_file(mic)?;
        std::fs::remove_file(remote)?;
        assert!(track_duration(&path).is_none());
        assert_eq!(recording_duration(&path)?, 0.1);
        let output = playback_bytes(&path, 0.05, Mixer::default(), Speed::default())?;
        assert_eq!(output.len(), 1600);
        assert!(output.iter().any(|&byte| byte != 0));
        std::fs::write(&path, b"corrupt")?;
        // Only the deliberately corrupt fixture should hide FFmpeg's expected
        // diagnostic. The player must still surface the nonzero decoder exit.
        let mut player = play_into(
            &path,
            0.,
            Mixer::default(),
            Speed::default(),
            None,
            Command::new("cat").stdout(Stdio::null()),
            Stdio::null(),
        )?;
        let error = wait_for_playback(&mut player).expect_err("operation should fail");
        assert!(error.to_string().contains("could not decode"));
        Ok(())
    }

    #[test]
    fn playback_speed_is_bounded_and_uses_pitch_preserving_stages() {
        let normal = Speed::default();
        assert_eq!(normal.multiplier(), 1.);
        assert_eq!(normal.adjusted(-1).multiplier(), 0.75);
        assert_eq!(normal.adjusted(1).multiplier(), 1.25);
        let min = normal.adjusted(i32::MIN);
        let max = normal.adjusted(i32::MAX);
        assert_eq!(min.adjusted(-1).multiplier(), 0.25);
        assert_eq!(max.adjusted(1).multiplier(), 8.);
        assert_eq!(max.adjusted(0), normal);
        for index in 0..Speed::STEPS.len() {
            let speed = Speed(index);
            let mut product = 1.;
            for stage in speed.filter().split_terminator(',') {
                let factor: f64 = stage
                    .strip_prefix("atempo=")
                    .expect("atempo stage")
                    .parse()
                    .expect("atempo stage");
                assert!((0.5..=2.).contains(&factor));
                product *= factor;
            }
            assert_eq!(product, speed.multiplier());
        }
    }

    #[cfg(unix)]
    #[test]
    fn playback_changes_duration_without_changing_pitch_on_tracks_and_legacy_mix()
    -> StorageResult<()> {
        if command("ffmpeg").arg("-version").output().is_err() {
            return Ok(());
        }
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 0.)?;
        let tone: Vec<_> = (0..40_000)
            .map(|i| 0.5 * (std::f32::consts::TAU * (i % 40) as f32 / 40.).sin())
            .collect();
        recorder.ingest(&tone, false, 0.);
        assert!(recorder.finish()?);
        for speed in [
            Speed::default().adjusted(100),
            Speed::default().adjusted(-100),
        ] {
            // A 0.5 s seek leaves exactly two seconds of 400 Hz audio.
            let bytes = playback_bytes(&path, 0.5, Mixer::default(), speed)?;
            let samples: Vec<_> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(i16::from_le_bytes)
                .collect();
            let seconds = samples.len() as f64 / RATE;
            let crossings = samples.windows(2).filter(|s| s[0] <= 0 && s[1] > 0).count();
            // WSOLA's final overlap window can shorten the stream slightly.
            assert!(
                (seconds * speed.multiplier() - 2.).abs() < 0.15,
                "{seconds}"
            );
            assert!((crossings as f64 / seconds - 400.).abs() < 10.);
            if speed.multiplier() > 1. {
                let [mic, remote] = quill_core::recording::track_paths(&path);
                std::fs::rename(remote, &path)?;
                std::fs::remove_file(mic)?;
            }
        }
        Ok(())
    }

    #[test]
    fn passive_formats_are_optional_and_only_describe_inputs() {
        let old: Devices =
            serde_json::from_value(json!({"inputs":{},"outputs":{}})).expect("old helper");
        assert!(old.formats.is_empty());
        let sources = Devices::from_nodes(&[
            json!({"info":{"props":{"media.class":"Audio/Source","node.name":"array","audio.channels":"6","audio.rate":16000}}}),
            json!({"info":{"props":{"media.class":"Audio/Sink","node.name":"other","audio.channels":2}}}),
        ]);
        assert_eq!(sources.formats.len(), 1);
        assert_eq!(sources.formats["array"].channels, 6);
        assert_eq!(sources.formats["array"].rate, 16000);
    }

    #[test]
    fn device_names_survive_reconnection_and_exclude_app_streams() {
        let dump = |serial: usize| {
            vec![
                json!({"info":{"props":{"media.class":"Audio/Source","object.serial":serial,"node.name":"bluez_input.A","node.description":"Headset"}}}),
                json!({"info":{"props":{"media.class":"Audio/Sink","node.name":"speakers"}}}),
                json!({"info":{"props":{"media.class":"Stream/Output/Audio","node.name":"discord"}}}),
            ]
        };
        let first = Devices::from_nodes(&dump(123));
        assert_eq!(first.inputs["bluez_input.A"], "Headset");
        assert_eq!(first.outputs.len(), 1);
        assert_eq!(first, Devices::from_nodes(&dump(456)));
    }
    #[test]
    fn paused_recordings_use_compacted_offsets() {
        assert_eq!(recording_offset(12., 0.), None);
        assert_eq!(recording_offset(42., 30.), Some(12.));
        assert_eq!(recording_offset(68., 50.), Some(18.));
    }
}
