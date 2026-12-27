use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[cfg(feature = "whisper")]
use crate::whisper::{Acceleration, Whisper};
#[cfg(any(feature = "whisper", test))]
use crate::{invalid, StorageResult};
#[cfg(feature = "whisper")]
use std::ffi::CString;
#[cfg(any(feature = "whisper", test))]
use std::{path::Path, process::Command};

/// Maximum written context on either side of a clip in seconds.
pub const CONTEXT_SECONDS: f64 = 60.;
#[cfg(any(feature = "whisper", test))]
const CONTEXT_CHARACTERS: usize = 4_096;

// Captured phrases normally top out around seven seconds. Allow longer
// imported entries without buffering an arbitrary recording span for review.
#[cfg(any(feature = "whisper", test))]
const MAX_WINDOW_MS: u64 = 30_000;
#[cfg(any(feature = "whisper", test))]
const MAX_PCM_BYTES: u64 = MAX_WINDOW_MS / 1_000 * 16_000 * 2;

/// Recording segment and context for a second transcription.
#[derive(Deserialize)]
pub struct Clip {
    /// Current speaker for an isolated remote track or local table overlap separation.
    #[serde(default)]
    pub speaker: String,
    /// Path to the session mix.
    pub recording: PathBuf,
    /// Select the microphone or Discord track, or leave unspecified for mixed audio.
    pub microphone: Option<bool>,
    /// Playback offset in seconds.
    pub offset: f64,
    /// Original entry duration in milliseconds when known.
    pub duration_ms: Option<u64>,
    /// Time from the entry start to the following entry.
    pub seconds_to_next: Option<f64>,
    /// Nearby dialogue used to evaluate alternative readings.
    pub context: Vec<ContextLine>,
}

debug_summary!(Clip, "offset" => offset, "duration_ms" => duration_ms);

/// One neighbouring transcript row.
#[derive(Deserialize)]
pub struct ContextLine {
    /// Signed time difference from the clip in seconds.
    pub relative_seconds: f64,
    /// Existing dialogue.
    pub text: String,
}

debug_summary!(ContextLine, "relative_seconds" => relative_seconds);

/// Proposed changes from reviewing a recording.
#[derive(Serialize)]
pub struct Review {
    /// Alternative text for the targeted entry, when available.
    pub text: Option<String>,
    /// Word timing and confidence from the selected pass for the targeted entry.
    pub words: Vec<crate::timing::Word>,
    /// Separate draft for previously missed speech.
    pub gap: Option<GapDraft>,
}

debug_summary!(Review, "has_text" => text.is_some(), "has_gap" => gap.is_some());

/// Possible speech between existing entries.
#[derive(Serialize)]
pub struct GapDraft {
    /// Estimates relative to the start of the recovered audio.
    pub words: Vec<crate::timing::Word>,
    /// Proposed dialogue for manual review.
    pub text: String,
    /// Start of the draft relative to the targeted entry in seconds.
    pub offset_after_entry: f64,
}

debug_summary!(GapDraft, "offset_after_entry" => offset_after_entry);

#[cfg(any(feature = "whisper", test))]
fn clip_duration(duration_ms: Option<u64>, seconds_to_next: Option<f64>) -> StorageResult<f64> {
    if let Some(ms) = duration_ms.filter(|&ms| ms > 0) {
        if ms > MAX_WINDOW_MS {
            return Err(invalid("An internal Rewhisper window exceeds 30 seconds."));
        }
        return Ok(ms as f64 / 1_000.);
    }
    // Older archives have a start time only. Stop at the next entry if it arrives
    // within the legacy six-second capture window.
    Ok(seconds_to_next
        .filter(|value| value.is_finite() && *value > 0.)
        .map_or(6., |value| value.min(6.)))
}

#[cfg(any(feature = "whisper", test))]
fn surrounding_text(lines: &[ContextLine]) -> (String, String) {
    let mut nearby: Vec<_> = lines
        .iter()
        .filter(|line| {
            line.relative_seconds.abs() <= CONTEXT_SECONDS && !line.text.trim().is_empty()
        })
        .collect();
    nearby.sort_by(|a, b| a.relative_seconds.total_cmp(&b.relative_seconds));
    let pivot = nearby.partition_point(|line| line.relative_seconds < 0.);
    let before: Vec<_> = nearby[..pivot]
        .iter()
        .map(|line| line.text.trim())
        .collect();
    let after: Vec<_> = nearby[pivot..]
        .iter()
        .map(|line| line.text.trim())
        .collect();
    let before: Vec<_> = before
        .join("\n")
        .chars()
        .rev()
        .take(CONTEXT_CHARACTERS)
        .collect();
    let after = after.join("\n").chars().take(CONTEXT_CHARACTERS).collect();
    (before.into_iter().rev().collect(), after)
}

#[cfg(any(feature = "whisper", test))]
pub(crate) struct Pass {
    pub words: Vec<crate::timing::Word>,
    pub text: String,
    pub confidence: f32,
}

#[cfg(any(feature = "whisper", test))]
impl Pass {
    fn fits_clip(&self, wording: &str, seconds: f64) -> bool {
        let max_words = (seconds * 6.).ceil() as usize + 1;
        self.confidence.is_finite()
            && self.confidence >= -1.0
            && wording.split_whitespace().count() <= max_words
    }

    #[cfg(feature = "whisper")]
    pub(crate) fn plausible(&self, seconds: f64) -> bool {
        spoken_text(&self.text).is_some_and(|words| self.fits_clip(&words, seconds))
    }
}

#[cfg(any(feature = "whisper", test))]
fn spoken_text(text: &str) -> Option<String> {
    let text = text.trim();
    let wording = text.trim_end_matches(['.', '?', '!']);
    let stage_direction = [('[', ']'), ('(', ')')].into_iter().any(|(start, end)| {
        wording
            .strip_prefix(start)
            .and_then(|rest| rest.strip_suffix(end))
            .is_some_and(|body| !body.contains(end))
    });
    if stage_direction || !text.chars().any(char::is_alphanumeric) {
        return None;
    }
    Some(
        wording
            .split_whitespace()
            .map(|word| word.trim_end_matches(['.', ',', '?', '!', ';', ':']))
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase(),
    )
}

#[cfg(any(feature = "whisper", test))]
fn choose_pass(passes: &[Pass], seconds: f64) -> Option<usize> {
    let words: Vec<_> = passes.iter().map(|pass| spoken_text(&pass.text)).collect();
    if words.iter().filter(|words| words.is_none()).count() >= 2 {
        return None;
    }
    // The probability of the model's own wording is meaningful only for
    // candidates that could fit in the recording.
    let candidates: Vec<_> = passes
        .iter()
        .zip(&words)
        .enumerate()
        .filter_map(|(index, (pass, wording))| {
            let wording = wording.as_ref()?;
            pass.fits_clip(wording, seconds).then_some((index, wording))
        })
        .collect();
    let majority = candidates.iter().find_map(|(_, wording)| {
        (candidates
            .iter()
            .filter(|(_, other)| other == wording)
            .count()
            >= 2)
            .then_some(*wording)
    });
    candidates
        .into_iter()
        .filter(|(_, wording)| majority.is_none_or(|majority| *wording == majority))
        .max_by(|(a, _), (b, _)| passes[*a].confidence.total_cmp(&passes[*b].confidence))
        .map(|(pass, _)| pass)
}

#[cfg(any(feature = "whisper", test))]
fn decode_pcm(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.)
        .collect()
}

// Validated PWQ WAV and RF64 tracks are already 16 kHz mono PCM. Read the
// requested samples directly, without a process and temporary file per row.
#[cfg(any(feature = "whisper", test))]
fn read_track(
    file: &mut std::fs::File,
    size: u64,
    offset: f64,
    duration: f64,
) -> std::io::Result<Vec<f32>> {
    use std::io::{Read, Seek, SeekFrom};
    let skip = ((offset * 16_000.).round() as u64).min(size / 2) * 2;
    file.seek(SeekFrom::Current(skip as i64))?;
    let length = ((duration * 16_000.).round() as u64).min((size - skip) / 2) * 2;
    let mut bytes = Vec::new();
    file.take(length).read_to_end(&mut bytes)?;
    Ok(decode_pcm(&bytes))
}

#[cfg(any(feature = "whisper", test))]
fn read_samples(
    mut ffmpeg: Command,
    path: &Path,
    offset: f64,
    duration: f64,
) -> StorageResult<Vec<f32>> {
    if !offset.is_finite() || offset < 0. {
        return Err(invalid("This entry has an invalid recording offset."));
    }
    use std::io::Read;

    // Leave room to detect an oversized decode without stopping FFmpeg at
    // the exact limit of a valid clip. FFmpeg's file size limit can overshoot.
    let probe_bytes = MAX_PCM_BYTES + 1;
    let staging = tempfile::tempdir()?;
    let pcm = staging.path().join("clip.pcm");
    let decode = ffmpeg
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-ss",
            &format!("{offset:.6}"),
            "-i",
        ])
        .arg(path)
        .args([
            "-t",
            &format!("{duration:.6}"),
            "-map",
            "0:a:0",
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-f",
            "s16le",
            "-fs",
            &probe_bytes.to_string(),
        ])
        .arg(&pcm)
        .output()
        .map_err(|error| invalid(format!("FFmpeg could not read the recording. {error}")))?;
    if !decode.status.success() {
        return Err(invalid(format!(
            "Could not read this recording. {}",
            String::from_utf8_lossy(&decode.stderr).trim()
        )));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(pcm)?
        .take(probe_bytes)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PCM_BYTES {
        return Err(invalid(
            "The decoded recording exceeds the Rewhisper audio limit.",
        ));
    }
    Ok(decode_pcm(&bytes))
}

/// Evaluate repeated transcription passes and return candidates for review.
///
/// # Errors
/// Returns an error if the clip cannot be decoded or the requested
/// Whisper model cannot be loaded for review.
#[cfg(feature = "whisper")]
pub fn review(
    ffmpeg: impl FnMut() -> Command,
    model: &Path,
    acceleration: Acceleration,
    clip: &Clip,
    review_gap: bool,
) -> StorageResult<Review> {
    let model = CString::new(model.as_os_str().as_encoded_bytes())?;
    let mut whisper = Whisper::open_with(&model, acceleration).ok_or_else(|| {
        invalid(format!(
            "Whisper could not open the model with {}.",
            acceleration.label()
        ))
    })?;
    review_with(ffmpeg, &mut whisper, clip, review_gap, Default::default())
}

// The label is the only identity on legacy clips. A rename, collision,
// missing file or silence at this waypoint must leave the shared track usable.
#[cfg(any(feature = "whisper", test))]
fn remote_stem(clip: &Clip, duration: f64) -> Option<Vec<f32>> {
    if clip.microphone != Some(false) || clip.speaker.is_empty() {
        return None;
    }
    let mut matches = crate::recording::speaker_tracks(&clip.recording)
        .ok()?
        .into_iter()
        .filter(|track| track.speaker == clip.speaker);
    let track = matches.next()?;
    if matches.next().is_some() {
        return None;
    }
    let (mut file, bytes) = crate::recording::open_mono(&track.path).ok()?;
    let samples = read_track(&mut file, bytes, clip.offset, duration).ok()?;
    samples
        .iter()
        .any(|sample| *sample != 0.)
        .then_some(samples)
}

#[cfg(any(feature = "whisper", test))]
fn review_audio(
    mut ffmpeg: impl FnMut() -> Command,
    clip: &Clip,
    review_gap: bool,
    processing: crate::processing::Channels,
) -> StorageResult<(Vec<f32>, Vec<f32>)> {
    let duration = clip_duration(clip.duration_ms, clip.seconds_to_next)?;
    if !clip.offset.is_finite() || clip.offset < 0. {
        return Err(invalid("This entry has an invalid recording offset."));
    }
    // Isolate the known input for this phrase. A following gap can contain
    // someone else, so keep scanning the complete mix for recovery drafts.
    let mut isolated = remote_stem(clip, duration).unwrap_or_default();
    let mut have_source = !isolated.is_empty();
    if let Some(microphone) = clip.microphone.filter(|_| !have_source) {
        if let Ok(Some((mut tracks, size))) = crate::recording::open_tracks(&clip.recording) {
            isolated = read_track(
                &mut tracks[usize::from(!microphone)],
                size,
                clip.offset,
                duration,
            )
            .unwrap_or_default();
            have_source = isolated.iter().any(|sample| *sample != 0.);
            if microphone && processing.suppress_echo && !isolated.is_empty() {
                let preroll = clip.offset.min(0.18);
                if let Ok(reference) = read_track(
                    &mut tracks[1],
                    size,
                    clip.offset - preroll,
                    duration + preroll,
                ) {
                    let mut echo = crate::processing::Echo::default();
                    let start = (preroll * 16_000.).round() as usize;
                    if let Some((before, concurrent)) = reference.split_at_checked(start) {
                        echo.observe(before);
                        for (mic, remote) in isolated.chunks_mut(320).zip(concurrent.chunks(320)) {
                            echo.observe(remote);
                            echo.suppress(mic);
                        }
                    }
                }
            }
        }
    }
    let mut combined = |offset: f64, length: f64| -> StorageResult<Vec<f32>> {
        if crate::recording::is_microphone(&clip.recording) {
            if crate::recording::solo_bytes(&clip.recording)?.is_some() {
                let (mut mic, bytes) = crate::recording::open_mono(&clip.recording)?;
                return Ok(read_track(&mut mic, bytes, offset, length)?);
            }
            let mut bytes = Vec::new();
            crate::recording::mix_pcm(
                &clip.recording,
                (offset * 16000.).round() as u64,
                (length * 16000.).round() as u64,
                &mut bytes,
            )?;
            return Ok(decode_pcm(&bytes));
        }
        read_samples(ffmpeg(), &clip.recording, offset, length)
    };
    let mut audio = if have_source {
        isolated
    } else {
        combined(clip.offset, duration)?
    };
    if clip.microphone == Some(true) && !clip.speaker.is_empty() {
        crate::spatial::focus(&clip.recording, &clip.speaker, clip.offset, &mut audio)?;
    }
    // Do not process the following mixed gap as either individual source.
    if let Some(microphone) = clip.microphone {
        processing.source(microphone).apply(&mut audio);
    }
    let gap_length = (clip.seconds_to_next.unwrap_or_default() - duration).min(8.);
    let gap_audio = if review_gap && clip.duration_ms.is_some_and(|ms| ms > 0) && gap_length >= 0.65
    {
        combined(clip.offset + duration, gap_length).unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok((audio, gap_audio))
}

// A deliberately selected input is a strict request. Never recover gaps
// from the compatibility mix or silently substitute another person's audio.
#[cfg(any(feature = "whisper", test))]
fn isolated_audio(
    file: &mut std::fs::File,
    bytes: u64,
    clip: &Clip,
    filters: crate::processing::Filters,
) -> StorageResult<Vec<f32>> {
    if clip.microphone != Some(false) || !clip.offset.is_finite() || clip.offset < 0. {
        return Err(invalid("Invalid isolated recording target."));
    }
    let duration = clip_duration(clip.duration_ms, clip.seconds_to_next)?;
    let mut samples = read_track(file, bytes, clip.offset, duration)?;
    filters.apply(&mut samples);
    Ok(samples)
}

/// Review only a verified remote speaker WAV positioned at its PCM payload.
/// The source uses the session sample clock. A gap never switches to the mix.
///
/// # Errors
/// Returns an error on invalid offsets, unreadable audio,
/// silence or an unreliable result.
#[cfg(feature = "whisper")]
pub fn review_isolated(
    whisper: &mut Whisper,
    clip: &Clip,
    file: std::fs::File,
    bytes: u64,
    filters: crate::processing::Filters,
) -> StorageResult<Review> {
    review_solo(clip, file, bytes, filters, |audio, context| {
        transcribe(whisper, audio, context)
    })
}

#[cfg(any(feature = "whisper", test))]
fn review_solo(
    clip: &Clip,
    mut file: std::fs::File,
    bytes: u64,
    filters: crate::processing::Filters,
    decode: impl FnMut(&[f32], &[ContextLine]) -> StorageResult<Option<Pass>>,
) -> StorageResult<Review> {
    use std::io::{Seek, SeekFrom};
    let payload = file.stream_position()?;
    review_windows(
        clip,
        false,
        |part, _| {
            // read_track seeks relative to the PCM payload, not the previous read.
            file.seek(SeekFrom::Start(payload))?;
            let samples = isolated_audio(&mut file, bytes, part, filters)?;
            Ok((samples, Vec::new()))
        },
        decode,
    )
}

/// Reuse an already-loaded model across multiple review clips. Each pass
/// still receives only the context associated with its own clip.
///
/// # Errors
/// Returns an error when the target recording cannot be
/// decoded or none of the passes produces reliable speech.
#[cfg(feature = "whisper")]
pub fn review_with(
    ffmpeg: impl FnMut() -> Command,
    whisper: &mut Whisper,
    clip: &Clip,
    review_gap: bool,
    processing: crate::processing::Channels,
) -> StorageResult<Review> {
    let mut ffmpeg = ffmpeg;
    review_windows(
        clip,
        review_gap,
        |part, gap| review_audio(&mut ffmpeg, part, gap, processing),
        |audio, context| transcribe(whisper, audio, context),
    )
}

// Balance the windows so a clip just over 30 seconds never ends with a
// tiny, undecodable tail. All offsets are relative to the original entry.
#[cfg(any(feature = "whisper", test))]
fn review_windows(
    clip: &Clip,
    review_gap: bool,
    mut load: impl FnMut(&Clip, bool) -> StorageResult<(Vec<f32>, Vec<f32>)>,
    mut decode: impl FnMut(&[f32], &[ContextLine]) -> StorageResult<Option<Pass>>,
) -> StorageResult<Review> {
    let total = clip.duration_ms.unwrap_or_default();
    // Reject spans that cannot even be represented on the 16 kHz clock.
    if total.checked_mul(16).is_none() || !clip.offset.is_finite() || clip.offset < 0. {
        return Err(invalid("Invalid Rewhisper recording interval."));
    }
    let count = total.div_ceil(MAX_WINDOW_MS).max(1);
    let mut part = Clip {
        speaker: clip.speaker.clone(),
        recording: clip.recording.clone(),
        microphone: clip.microphone,
        offset: clip.offset,
        duration_ms: clip.duration_ms,
        seconds_to_next: clip.seconds_to_next,
        context: Vec::new(),
    };
    let mut text = String::new();
    let mut words = Vec::new();
    let mut gap_audio = Vec::new();
    let mut start = 0;
    let mut audible = false;
    for index in 0..count {
        let span = total / count + u64::from(index < total % count);
        let offset = start as f64 / 1000.;
        part.offset = clip.offset + offset;
        part.duration_ms = clip.duration_ms.map(|_| span);
        part.seconds_to_next = clip.seconds_to_next.map(|s| s - offset);
        let (audio, following) = load(&part, review_gap && index + 1 == count)?;
        if count > 1 && audio.len() < (span * 16) as usize {
            return Err(invalid("The recording ends before the requested passage."));
        }
        if audio.iter().any(|sample| *sample != 0.) {
            audible = true;
            if let Some(pass) = decode(&audio, &clip.context)? {
                if !text.is_empty() {
                    text.push(' ');
                }
                text.push_str(pass.text.trim());
                for mut word in pass.words {
                    word.start_ms += start;
                    word.end_ms += start;
                    words.push(word);
                }
            } else if count > 1 {
                // A partial proposal would erase part of a merged entry.
                return Err(invalid(
                    "Whisper could not reliably transcribe the entire passage.",
                ));
            }
        }
        start += span;
        gap_audio = following;
    }
    if !audible && !gap_audio.iter().any(|sample| *sample != 0.) {
        return Err(invalid(
            "There is no audible recording at this entry’s timestamp.",
        ));
    }
    let text = (!text.is_empty()).then_some(text);
    let duration = total as f64 / 1000.;
    let gap = if let Some(range) = crate::speech::recovery_window(&gap_audio) {
        let offset_after_entry = duration + range.start as f64 / 16_000.;
        decode(&gap_audio[range], &[])?
            .filter(|pass| text.as_deref().and_then(spoken_text) != spoken_text(&pass.text))
            .map(|pass| GapDraft {
                text: pass.text,
                words: pass.words,
                offset_after_entry,
            })
    } else {
        None
    };
    if text.is_none() && gap.is_none() {
        return Err(invalid(
            "Whisper could not find a reliable replacement or additional speech.",
        ));
    }
    Ok(Review { text, words, gap })
}

#[cfg(any(feature = "whisper", test))]
fn token_limits(samples: usize) -> (usize, i32) {
    // Short clips are particularly vulnerable to long context overwhelming
    // actual speech. Constrain both the prefix and the generated response.
    let seconds = samples as f32 / 16_000.;
    (
        (seconds * 24.).ceil() as usize,
        (seconds * 12.).ceil() as i32 + 5,
    )
}

#[cfg(any(feature = "whisper", test))]
fn build_prompt(
    max_prefix: usize,
    text_context: usize,
    before: &[i32],
    after: &[i32],
    earlier_label: &[i32],
    later_label: &[i32],
) -> Vec<i32> {
    let available = (text_context / 2).saturating_sub(1 + earlier_label.len() + later_label.len());
    let budget = max_prefix.min(available);
    let previous = before.len().min(budget - after.len().min(budget / 2));
    let following = after.len().min(budget - previous);
    let mut tokens =
        Vec::with_capacity(previous + following + earlier_label.len() + later_label.len());
    // Use the nearest tokens on either side. The preceding dialogue should be
    // closest to the decoder when it predicts the first word of this clip.
    if following > 0 {
        tokens.extend_from_slice(later_label);
        tokens.extend_from_slice(&after[..following]);
    }
    if previous > 0 {
        if following > 0 {
            tokens.extend_from_slice(earlier_label);
        }
        tokens.extend_from_slice(&before[before.len() - previous..]);
    }
    tokens
}

// Two beam widths supplied with the same dialogue can agree simply
// because they repeated that dialogue. Verify a copied phrase with the
// final beam unprompted. Genuine repetitions can still win a majority.
#[cfg(any(feature = "whisper", test))]
fn copies_dialogue(text: &str, before: &str, after: &str) -> bool {
    fn terms(text: &str) -> Vec<&str> {
        text.split(|c: char| !c.is_alphanumeric())
            .filter(|term| !term.is_empty())
            .collect()
    }
    let lowercase = text.to_lowercase();
    let said = terms(&lowercase);
    if said.starts_with(&["earlier", "dialogue"]) || said.starts_with(&["later", "dialogue"]) {
        return true;
    }
    said.len() >= 3
        && [before, after].into_iter().any(|context| {
            terms(&context.to_lowercase())
                .windows(said.len())
                .any(|window| window == said)
        })
}

#[cfg(any(feature = "whisper", test))]
fn three_passes(
    prompt: &[i32],
    before: &str,
    after: &str,
    mut decode: impl FnMut(i32, &[i32]) -> Option<Pass>,
) -> Vec<Pass> {
    let first = decode(1, &[]);
    let second = decode(3, prompt);
    let verify = !prompt.is_empty()
        && second
            .as_ref()
            .is_some_and(|result| copies_dialogue(&result.text, before, after));
    let third = decode(5, if verify { &[] } else { prompt });
    [first, second, third].into_iter().flatten().collect()
}

// A word split into several tokens may have no safe single-token
// alternatives. Take complete words actually emitted by the other passes
// only when the neighbouring words and audio interval agree.
#[cfg(any(feature = "whisper", test))]
fn include_other_pass(chosen: &mut Pass, other: &Pass) {
    use crate::timing::{valid_choice, MAX_CHOICES, UNCERTAIN};
    if chosen.words.len() != other.words.len() {
        return;
    }
    for i in 0..chosen.words.len() {
        let aligned =
            |n: usize| chosen.words.get(n).map(|w| &w.text) == other.words.get(n).map(|w| &w.text);
        if (i > 0 && !aligned(i - 1)) || !aligned(i + 1) {
            continue;
        }
        let word = &mut chosen.words[i];
        let candidate = &other.words[i];
        if word.confidence >= UNCERTAIN
            || candidate.text == word.text
            || candidate.start_ms >= word.end_ms
            || candidate.end_ms <= word.start_ms
            || !valid_choice(&candidate.text)
            || word.alternatives.contains(&candidate.text)
        {
            continue;
        }
        word.alternatives.insert(0, candidate.text.clone());
        word.alternatives.truncate(MAX_CHOICES);
    }
}

#[cfg(feature = "whisper")]
fn transcribe(
    whisper: &mut Whisper,
    samples: &[f32],
    context: &[ContextLine],
) -> StorageResult<Option<Pass>> {
    if !samples.iter().any(|sample| *sample != 0.) {
        return Ok(None);
    }
    let (before, after) = surrounding_text(context);
    let (max_prefix, limit) = token_limits(samples.len());
    // The first pass and all gap passes are independent of the surrounding text.
    let prompt = if before.is_empty() && after.is_empty() {
        Vec::new()
    } else {
        build_prompt(
            max_prefix,
            whisper.text_context(),
            &whisper.tokenize(&CString::new(before.replace('\0', " "))?),
            &whisper.tokenize(&CString::new(after.replace('\0', " "))?),
            &whisper.tokenize(c"\nEarlier dialogue: "),
            &whisper.tokenize(c"Later dialogue: "),
        )
    };
    let mut passes = three_passes(&prompt, &before, &after, |width, prefix| {
        whisper.decode_pass(samples, prefix, width, limit)
    });
    let seconds = samples.len() as f64 / 16_000.;
    Ok(choose_pass(&passes, seconds).map(|index| {
        let mut chosen = passes.swap_remove(index);
        for other in passes
            .iter()
            .filter(|pass| pass.plausible(seconds) && !copies_dialogue(&pass.text, &before, &after))
        {
            include_other_pass(&mut chosen, other);
        }
        chosen
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aligned_second_pass_contributes_complete_names_only() {
        let pass = |word: &str, start_ms| Pass {
            text: word.to_owned(),
            confidence: -0.4,
            words: vec![crate::timing::Word {
                text: word.to_owned(),
                start_ms,
                end_ms: start_ms + 150,
                confidence: 0.4,
                alternatives: vec![],
                corrected: false,
            }],
        };
        let mut chosen = pass("Brightmere", 10);
        include_other_pass(&mut chosen, &pass("Brightmoor", 20));
        include_other_pass(&mut chosen, &pass("Bridgemoor", 250));
        assert_eq!(chosen.words[0].alternatives, ["Brightmoor"]);
        assert_eq!(chosen.text, "Brightmere");
    }

    fn chosen_text(passes: &[Pass], seconds: f64) -> Option<&str> {
        choose_pass(passes, seconds).map(|index| passes[index].text.as_str())
    }

    #[test]
    fn copied_dialogue_gets_an_independent_deciding_vote() {
        let mut calls = Vec::new();
        let passes = three_passes(&[42], "We enter the old keep.", "", |width, prefix| {
            calls.push((width, prefix.is_empty()));
            Some(if prefix.is_empty() {
                Pass {
                    words: vec![],
                    text: "Wait here.".into(),
                    confidence: -0.5,
                }
            } else {
                Pass {
                    words: vec![],
                    text: "The old keep!".into(),
                    confidence: -0.05,
                }
            })
        });
        assert_eq!(calls, [(1, true), (3, false), (5, true)]);
        assert_eq!(chosen_text(&passes, 1.), Some("Wait here."));
        assert!(copies_dialogue("We head east!", "", "we head east. Later."));
        assert!(copies_dialogue("Earlier dialogue: Yes.", "", ""));
        assert!(!copies_dialogue("the keep", "the keep", ""));
        assert!(!copies_dialogue(
            "We leave the old keep.",
            "We enter the old keep.",
            ""
        ));
    }

    #[test]
    fn ordinary_context_still_gets_two_prompted_votes() {
        let passes = three_passes(&[42], "We enter the old keep.", "", |_, prefix| {
            Some(Pass {
                words: vec![],
                text: if prefix.is_empty() { "Hold." } else { "Roll." }.into(),
                confidence: -0.2,
            })
        });
        assert_eq!(chosen_text(&passes, 1.), Some("Roll."));
    }

    #[test]
    fn review_seeks_on_the_original_sample_clock_and_stops_at_track_end() -> std::io::Result<()> {
        let folder = tempfile::tempdir()?;
        let stem = folder.path().join("recording.wav");
        let mut recorder = crate::recording::Recorder::new(stem.clone(), 0.)?;
        recorder.ingest(&[0.25; 320], true, 0.);
        recorder.ingest(&[0.5; 320], true, 0.02);
        recorder.ingest(&[-0.5; 640], false, 0.);
        recorder.finish()?;
        let (mut tracks, bytes) = crate::recording::open_tracks(&stem)?.expect("paired recording");
        let mic = read_track(&mut tracks[0], bytes, 0.02, 1.)?;
        let remote = read_track(&mut tracks[1], bytes, 0., 0.01)?;
        assert_eq!(mic, vec![0.5; 320]);
        assert_eq!(remote, vec![-0.5; 160]);
        Ok(())
    }

    #[test]
    fn a_remote_stem_is_used_only_for_the_target_and_only_when_unambiguous() -> StorageResult<()> {
        let folder = tempfile::tempdir()?;
        let stem = folder.path().join("recording.wav");
        let mut recorder = crate::recording::Recorder::new(stem.clone(), 0.)?;
        let river = uuid::Uuid::new_v4();
        recorder.ingest(&[0.125; 16_000], true, 0.);
        recorder.ingest_speaker(river, "River", &[0.25; 1_600], 0.1)?;
        // These independent inputs share a label and must never be guessed apart.
        for _ in 0..2 {
            recorder.ingest_speaker(uuid::Uuid::new_v4(), "Sky", &[0.0625; 16_000], 0.)?;
        }
        recorder.finish()?;
        let mut clip = Clip {
            speaker: "River".into(),
            recording: crate::recording::track_paths(&stem)[0].clone(),
            microphone: Some(false),
            offset: 0.1,
            duration_ms: Some(100),
            seconds_to_next: Some(0.9),
            context: vec![],
        };
        let read = |target: &Clip| {
            review_audio(
                || panic!("native tracks require no FFmpeg"),
                target,
                true,
                Default::default(),
            )
        };
        let check = |samples: &[f32], frames, level: f32| {
            assert_eq!(samples.len(), frames);
            for &sample in samples {
                assert!((sample - level).abs() < 1. / 32_768., "{sample} != {level}");
            }
        };
        let isolated = |clip: &Clip| {
            let track = crate::recording::speaker_tracks(&clip.recording)?
                .into_iter()
                .find(|t| t.id == river)
                .expect("source UUID");
            let (mut file, bytes) = crate::recording::open_mono(&track.path)?;
            isolated_audio(&mut file, bytes, clip, Default::default())
        };
        check(&isolated(&clip)?, 1600, 0.25);
        let (target, gap) = read(&clip)?;
        check(&target, 1_600, 0.25);
        // River has stopped speaking. Gap recovery still hears both the mic
        // and the other speakers at the ordinary 70% playback gains.
        check(&gap, 12_800, 0.7 * (0.125 + 0.125));
        clip.microphone = Some(true);
        assert!(isolated(&clip).is_err());
        check(&read(&clip)?.0, 1_600, 0.125);
        clip.microphone = None;
        check(&read(&clip)?.0, 1_600, 0.7 * (0.125 + 0.375));
        clip.microphone = Some(false);
        clip.offset = 0.;
        assert!(isolated(&clip)?.iter().all(|s| *s == 0.));
        check(&read(&clip)?.0, 1_600, 0.125); // Silent stem at this offset.
        clip.offset = 0.1;
        for name in ["Sky", "river", "Renamed", ""] {
            clip.speaker = name.into();
            check(&read(&clip)?.0, 1_600, 0.375);
        }
        clip.speaker = "River".into();
        let path = stem.with_extension(format!("speaker-{river}.wav"));
        std::fs::write(&path, b"truncated")?;
        check(&read(&clip)?.0, 1_600, 0.375);
        std::fs::remove_file(path)?;
        check(&read(&clip)?.0, 1_600, 0.375);
        clip.duration_ms = Some(MAX_WINDOW_MS);
        assert!(read(&clip).is_ok());
        clip.duration_ms = Some(MAX_WINDOW_MS + 1);
        let error = read(&clip).expect_err("oversized native clip");
        assert!(error.to_string().contains("exceeds 30 seconds"));
        Ok(())
    }

    fn untimed_entry() -> Clip {
        Clip {
            speaker: "River".into(),
            recording: PathBuf::new(),
            microphone: Some(false),
            offset: 1.,
            duration_ms: Some(45_000),
            seconds_to_next: Some(46.),
            context: vec![],
        }
    }

    fn sample_pass(text: &str) -> Pass {
        Pass {
            text: text.into(),
            confidence: 0.9,
            words: vec![crate::timing::Word {
                text: text.into(),
                start_ms: 20,
                end_ms: 400,
                confidence: 0.9,
                alternatives: vec![],
                corrected: false,
            }],
        }
    }

    #[test]
    fn long_entry_makes_one_proposal_and_only_reviews_the_final_gap() -> StorageResult<()> {
        let clip = untimed_entry();
        let mut reads = Vec::new();
        let result = review_windows(
            &clip,
            true,
            |part, gap| {
                reads.push((part.offset, part.duration_ms, part.seconds_to_next, gap));
                let level = if reads.len() == 1 { 0.25 } else { 0.5 };
                Ok((vec![level; 22_500 * 16], vec![]))
            },
            |samples, _| {
                Ok(Some(sample_pass(if samples[0] < 0.4 {
                    "First"
                } else {
                    "second."
                })))
            },
        )?;
        assert_eq!(
            reads,
            [
                (1., Some(22_500), Some(46.), false),
                (23.5, Some(22_500), Some(23.5), true)
            ]
        );
        assert_joined(&result);
        Ok(())
    }

    fn assert_joined(result: &Review) {
        assert_eq!(result.text.as_deref(), Some("First second."));
        assert_eq!(result.words.len(), 2);
        assert_eq!(result.words[0].start_ms, 20);
        assert_eq!(result.words[1].start_ms, 22_520);
        assert_eq!(result.words[1].end_ms, 22_900);
        assert!(result.gap.is_none());
    }

    #[test]
    fn long_solo_seeks_from_the_same_payload_for_each_window() -> StorageResult<()> {
        use std::io::{Seek, SeekFrom, Write};
        let mut file = tempfile::tempfile()?;
        file.write_all(&[0; 44])?;
        file.write_all(&vec![0; 32_000])?;
        file.write_all(&8192_i16.to_le_bytes().repeat(22_500 * 16))?;
        file.write_all(&16384_i16.to_le_bytes().repeat(22_500 * 16))?;
        file.seek(SeekFrom::Start(44))?;
        let result = review_solo(
            &untimed_entry(),
            file,
            46 * 32_000,
            Default::default(),
            |audio, _| {
                assert_eq!(audio.len(), 22_500 * 16);
                Ok(Some(sample_pass(if audio[0] < 0.4 {
                    "First"
                } else {
                    "second."
                })))
            },
        )?;
        assert_joined(&result);
        Ok(())
    }

    #[test]
    fn long_review_never_offers_a_partial_replacement() {
        let mut clip = untimed_entry();
        for truncated in [true, false] {
            let result = review_windows(
                &clip,
                false,
                |part, _| {
                    let first = part.offset < 2.;
                    let frames = if !first && truncated { 1 } else { 22_500 * 16 };
                    Ok((vec![if first { 0.25 } else { 0.5 }; frames], vec![]))
                },
                |audio, _| Ok((audio[0] < 0.4).then(|| sample_pass("First"))),
            );
            assert!(result.is_err());
        }
        clip.duration_ms = Some(u64::MAX);
        assert!(review_windows(
            &clip,
            false,
            |_, _| panic!("invalid sample clock"),
            |_, _| panic!("invalid sample clock")
        )
        .is_err());
    }

    #[test]
    fn oversized_raw_reads_are_rejected_before_opening_or_decoding_audio() -> StorageResult<()> {
        let clip = Clip {
            speaker: String::new(),
            recording: PathBuf::from("recording.flac"),
            microphone: Some(false),
            offset: 0.,
            duration_ms: Some(u64::MAX),
            seconds_to_next: None,
            context: vec![],
        };
        let result = review_audio(
            || panic!("oversized clips must not reach FFmpeg"),
            &clip,
            true,
            Default::default(),
        );
        assert!(result
            .expect_err("oversized clip")
            .to_string()
            .contains("exceeds 30 seconds"));
        let result = isolated_audio(&mut tempfile::tempfile()?, 0, &clip, Default::default());
        assert!(result
            .expect_err("oversized clip")
            .to_string()
            .contains("exceeds 30 seconds"));
        Ok(())
    }

    #[test]
    fn prompt_fits_clip_and_model_and_keeps_nearest_words() {
        assert_eq!(token_limits(9_760), (15, 13)); // 610 ms
        assert_eq!(token_limits(16_000), (24, 17));
        let prompt = |budget, context| {
            build_prompt(budget, context, &[1, 2, 3, 4], &[5, 6, 7, 8], &[99], &[98])
        };
        assert_eq!(prompt(5, 448), [98, 5, 6, 99, 2, 3, 4]);
        assert_eq!(prompt(99, 14), [98, 5, 6, 99, 3, 4]);
        assert!(prompt(24, 4).is_empty());
        assert_eq!(build_prompt(2, 448, &[1, 2, 3], &[], &[99], &[98]), [2, 3]);
        assert_eq!(
            build_prompt(2, 448, &[], &[5, 6, 7], &[99], &[98]),
            [98, 5, 6]
        );
    }

    #[test]
    fn two_agreeing_passes_beat_a_more_confident_dissent() {
        let pass = |text: &str, confidence| Pass {
            text: text.into(),
            confidence,
            words: vec![],
        };
        let mut passes = [
            pass("A saving throw.", -0.7),
            pass("A sailing boat.", -0.1),
            pass("A saving throw!", -0.5),
        ];
        passes[2].words.push(crate::timing::Word {
            alternatives: Vec::new(),
            corrected: false,
            text: "A".into(),
            start_ms: 10,
            end_ms: 200,
            confidence: 0.94,
        });
        let chosen = choose_pass(&passes, 2.).expect("matching pair");
        assert_eq!(passes[chosen].text, "A saving throw!");
        assert_eq!(passes[chosen].words[0].start_ms, 10);
        let passes = [
            pass("Saving throw.", -0.7),
            pass("Sailing boat.", -0.1),
            pass("A saving throw.", -0.5),
        ];
        assert_eq!(chosen_text(&passes, 2.), Some("Sailing boat."));
        let passes = [
            pass("", -1.),
            pass("A saving throw.", -0.7),
            pass("[BLANK_AUDIO]", -1.),
        ];
        assert_eq!(chosen_text(&passes, 2.), None);
    }

    #[test]
    fn short_clip_rejects_an_impossible_majority() {
        let passes = [
            Pass {
                words: vec![],
                text: "Right.".into(),
                confidence: -0.27,
            },
            Pass {
                words: vec![],
                text: "You can go to the next one right now.".into(),
                confidence: -0.1,
            },
            Pass {
                words: vec![],
                text: "You can go to the next one right now.".into(),
                confidence: -0.1,
            },
        ];
        assert_eq!(chosen_text(&passes, 0.61), Some("Right."));
        let passes = [
            Pass {
                words: vec![],
                text: "Right.".into(),
                confidence: -3.6,
            },
            Pass {
                words: vec![],
                text: "Let go now.".into(),
                confidence: -3.8,
            },
        ];
        assert_eq!(chosen_text(&passes, 0.61), None);
    }

    #[test]
    fn context_is_chronological_and_legacy_clips_stop_before_the_next_entry() -> StorageResult<()> {
        let line = |relative_seconds, text: &str| ContextLine {
            relative_seconds,
            text: text.into(),
        };
        let lines = [
            line(47., "last"),
            line(-1., "just before"),
            line(-60., "first"),
            line(1., "just after"),
            line(-61., "outside"),
            line(60.1, "outside"),
        ];
        assert_eq!(
            surrounding_text(&lines),
            ("first\njust before".into(), "just after\nlast".into())
        );
        assert_eq!(clip_duration(Some(3_250), Some(1.))?, 3.25);
        assert_eq!(clip_duration(None, Some(2.5))?, 2.5);
        assert_eq!(clip_duration(Some(0), Some(20.))?, 6.);
        Ok(())
    }
}
