use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[cfg(feature = "whisper")]
use crate::{
    invalid,
    whisper::{Acceleration, Whisper},
    StorageResult,
};
#[cfg(feature = "whisper")]
use std::{ffi::CString, path::Path, process::Command};

/// Maximum written context on either side of a clip in seconds.
pub const CONTEXT_SECONDS: f64 = 60.;
#[cfg(any(feature = "whisper", test))]
const CONTEXT_CHARACTERS: usize = 4_096;

/// Recording segment and context for a second transcription.
#[derive(Deserialize)]
pub struct Clip {
    /// Current speaker for local table overlap separation.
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
    /// Separate draft for previously missed speech.
    pub gap: Option<GapDraft>,
}

debug_summary!(Review, "has_text" => text.is_some(), "has_gap" => gap.is_some());

/// Possible speech between existing entries.
#[derive(Serialize)]
pub struct GapDraft {
    /// Proposed dialogue for manual review.
    pub text: String,
    /// Start of the draft relative to the targeted entry in seconds.
    pub offset_after_entry: f64,
}

debug_summary!(GapDraft, "offset_after_entry" => offset_after_entry);

#[cfg(any(feature = "whisper", test))]
fn clip_duration(duration_ms: Option<u64>, seconds_to_next: Option<f64>) -> f64 {
    if let Some(ms) = duration_ms.filter(|&ms| ms > 0) {
        return ms as f64 / 1_000.;
    }
    // Older archives have a start time only. Stop at the next entry if it arrives
    // within the normal six-second capture window.
    seconds_to_next
        .filter(|value| value.is_finite() && *value > 0.)
        .map_or(6., |value| value.min(6.))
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
    pub text: String,
    pub confidence: f32,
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
fn choose_pass(passes: &[Pass], seconds: f64) -> Option<&str> {
    let words: Vec<_> = passes.iter().map(|pass| spoken_text(&pass.text)).collect();
    if words.iter().filter(|words| words.is_none()).count() >= 2 {
        return None;
    }
    // The probability of the model's own wording is meaningful only for
    // candidates that could fit in the recording.
    let max_words = (seconds * 6.).ceil() as usize + 1;
    let candidates: Vec<_> = passes
        .iter()
        .zip(&words)
        .filter_map(|(pass, wording)| {
            let wording = wording.as_ref()?;
            (pass.confidence.is_finite()
                && pass.confidence >= -1.0
                && wording.split_whitespace().count() <= max_words)
                .then_some((pass, wording))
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
        .max_by(|(a, _), (b, _)| a.confidence.total_cmp(&b.confidence))
        .map(|(pass, _)| pass.text.as_str())
}

#[cfg(feature = "whisper")]
fn read_samples(
    mut ffmpeg: Command,
    path: &Path,
    offset: f64,
    duration: f64,
) -> StorageResult<Vec<f32>> {
    if !offset.is_finite() || offset < 0. {
        return Err(invalid("This entry has an invalid recording offset."));
    }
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
    Ok(std::fs::read(pcm)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32_768.)
        .collect())
}

/// Evaluate repeated transcription passes and return candidates for review.
///
/// # Errors
/// Returns an error if the clip cannot be decoded or the requested Whisper model cannot be
/// loaded for review.
#[cfg(feature = "whisper")]
pub fn review(
    mut ffmpeg: impl FnMut() -> Command,
    model: &Path,
    acceleration: Acceleration,
    clip: &Clip,
    review_gap: bool,
) -> StorageResult<Review> {
    let duration = clip_duration(clip.duration_ms, clip.seconds_to_next);
    // Isolate the known input for this phrase. A following gap can contain
    // someone else, so keep scanning the complete mix for recovery drafts.
    let mut isolated = Vec::new();
    if let Some(microphone) = clip.microphone {
        if matches!(crate::recording::open_tracks(&clip.recording), Ok(Some(_))) {
            let tracks = crate::recording::track_paths(&clip.recording);
            isolated = read_samples(
                ffmpeg(),
                &tracks[usize::from(!microphone)],
                clip.offset,
                duration,
            )
            .unwrap_or_default();
        }
    }
    let mut combined = |offset: f64, length: f64| -> StorageResult<Vec<f32>> {
        if crate::recording::is_microphone(&clip.recording)
            && crate::recording::solo_bytes(&clip.recording)?.is_none()
        {
            if !offset.is_finite() || offset < 0. {
                return Err(invalid("This entry has an invalid recording offset."));
            }
            let mut bytes = Vec::new();
            crate::recording::mix_pcm(
                &clip.recording,
                (offset * 16000.).round() as u64,
                (length * 16000.).round() as u64,
                &mut bytes,
            )?;
            return Ok(bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32768.)
                .collect());
        }
        read_samples(ffmpeg(), &clip.recording, offset, length)
    };
    let mut audio = if isolated.iter().any(|sample| *sample != 0.) {
        isolated
    } else {
        combined(clip.offset, duration)?
    };
    if clip.microphone == Some(true) && !clip.speaker.is_empty() {
        crate::spatial::focus(&clip.recording, &clip.speaker, clip.offset, &mut audio)?;
    }
    let gap_length = (clip.seconds_to_next.unwrap_or_default() - duration).min(8.);
    let gap_audio = if review_gap && clip.duration_ms.is_some_and(|ms| ms > 0) && gap_length >= 0.65
    {
        combined(clip.offset + duration, gap_length).unwrap_or_default()
    } else {
        Vec::new()
    };
    if !audio.iter().chain(&gap_audio).any(|sample| *sample != 0.) {
        return Err(invalid(
            "There is no audible recording at this entry’s timestamp.",
        ));
    }
    let model = CString::new(model.as_os_str().as_encoded_bytes())?;
    let mut whisper = Whisper::open_with(&model, acceleration).ok_or_else(|| {
        invalid(format!(
            "Whisper could not open the model with {}.",
            acceleration.label()
        ))
    })?;
    let text = transcribe(&mut whisper, &audio, &clip.context)?;
    let gap = transcribe(&mut whisper, &gap_audio, &[])?
        .filter(|candidate| text.as_deref().and_then(spoken_text) != spoken_text(candidate))
        .map(|text| GapDraft {
            text,
            offset_after_entry: duration,
        });
    if text.is_none() && gap.is_none() {
        return Err(invalid(
            "Whisper could not find a reliable replacement or additional speech.",
        ));
    }
    Ok(Review { text, gap })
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

#[cfg(feature = "whisper")]
fn transcribe(
    whisper: &mut Whisper,
    samples: &[f32],
    context: &[ContextLine],
) -> StorageResult<Option<String>> {
    if !samples.iter().any(|sample| *sample != 0.) {
        return Ok(None);
    }
    let (before, after) = surrounding_text(context);
    let before = CString::new(before.replace('\0', " "))?;
    let after = CString::new(after.replace('\0', " "))?;
    let (max_prefix, limit) = token_limits(samples.len());
    // Tokenize once for both beam searches. The first pass and all gap passes
    // are independent of the surrounding text.
    let prompt = if before.is_empty() && after.is_empty() {
        Vec::new()
    } else {
        build_prompt(
            max_prefix,
            whisper.text_context(),
            &whisper.tokenize(&before),
            &whisper.tokenize(&after),
            &whisper.tokenize(c"\nEarlier dialogue: "),
            &whisper.tokenize(c"Later dialogue: "),
        )
    };
    let passes: Vec<_> = [(1, &[][..]), (3, &prompt[..]), (5, &prompt[..])]
        .into_iter()
        .filter_map(|(width, prefix)| whisper.rewhisper_pass(samples, prefix, width, limit))
        .collect();
    Ok(choose_pass(&passes, samples.len() as f64 / 16_000.).map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;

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
        };
        let passes = [
            pass("A saving throw.", -0.7),
            pass("A sailing boat.", -0.1),
            pass("A saving throw!", -0.5),
        ];
        assert_eq!(choose_pass(&passes, 2.), Some("A saving throw!"));
        let passes = [
            pass("Saving throw.", -0.7),
            pass("Sailing boat.", -0.1),
            pass("A saving throw.", -0.5),
        ];
        assert_eq!(choose_pass(&passes, 2.), Some("Sailing boat."));
        let passes = [
            pass("", -1.),
            pass("A saving throw.", -0.7),
            pass("[BLANK_AUDIO]", -1.),
        ];
        assert_eq!(choose_pass(&passes, 2.), None);
    }

    #[test]
    fn short_clip_rejects_an_impossible_majority() {
        let passes = [
            Pass {
                text: "Right.".into(),
                confidence: -0.27,
            },
            Pass {
                text: "You can go to the next one right now.".into(),
                confidence: -0.1,
            },
            Pass {
                text: "You can go to the next one right now.".into(),
                confidence: -0.1,
            },
        ];
        assert_eq!(choose_pass(&passes, 0.61), Some("Right."));
        let passes = [
            Pass {
                text: "Right.".into(),
                confidence: -3.6,
            },
            Pass {
                text: "Let go now.".into(),
                confidence: -3.8,
            },
        ];
        assert_eq!(choose_pass(&passes, 0.61), None);
    }

    #[test]
    fn context_is_chronological_and_legacy_clips_stop_before_the_next_entry() {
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
        assert_eq!(clip_duration(Some(3_250), Some(1.)), 3.25);
        assert_eq!(clip_duration(None, Some(2.5)), 2.5);
        assert_eq!(clip_duration(Some(0), Some(20.)), 6.);
    }
}
