use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[cfg(feature = "whisper")]
use crate::{
    StorageResult, invalid,
    whisper::{Acceleration, Whisper},
};
#[cfg(feature = "whisper")]
use std::{ffi::CString, path::Path, process::Command};

pub const CONTEXT_SECONDS: f64 = 60.;
#[cfg(any(feature = "whisper", test))]
const CONTEXT_CHARACTERS: usize = 4_096;

#[derive(Deserialize)]
pub struct Clip {
    pub recording: PathBuf,
    pub offset: f64,
    pub duration_ms: Option<u64>,
    pub seconds_to_next: Option<f64>,
    pub context: Vec<ContextLine>,
}

#[derive(Deserialize)]
pub struct ContextLine {
    pub relative_seconds: f64,
    pub text: String,
}

#[derive(Serialize)]
pub struct Review {
    pub text: Option<String>,
    pub gap: Option<GapDraft>,
}

#[derive(Serialize)]
pub struct GapDraft {
    pub text: String,
    pub offset_after_entry: f64,
}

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
        .chunks_exact(2)
        .map(|pair| f32::from(i16::from_le_bytes([pair[0], pair[1]])) / 32_768.)
        .collect())
}

#[cfg(feature = "whisper")]
pub fn review(
    mut ffmpeg: impl FnMut() -> Command,
    model: &Path,
    acceleration: Acceleration,
    clip: Clip,
    review_gap: bool,
) -> StorageResult<Review> {
    let duration = clip_duration(clip.duration_ms, clip.seconds_to_next);
    let audio = read_samples(ffmpeg(), &clip.recording, clip.offset, duration)?;
    let gap_length = (clip.seconds_to_next.unwrap_or_default() - duration).min(8.);
    let gap_audio = if review_gap && clip.duration_ms.is_some_and(|ms| ms > 0) && gap_length >= 0.65
    {
        read_samples(
            ffmpeg(),
            &clip.recording,
            clip.offset + duration,
            gap_length,
        )
        .unwrap_or_default()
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
    // An independent audio-only pass can recover a short utterance when the
    // surrounding text dominates the two prompted searches.
    let empty = c"";
    let passes: Vec<_> = [
        (1, empty, empty),
        (3, before.as_c_str(), after.as_c_str()),
        (5, before.as_c_str(), after.as_c_str()),
    ]
    .into_iter()
    .filter_map(|(width, before, after)| whisper.rewhisper_pass(samples, before, after, width))
    .collect();
    Ok(choose_pass(&passes, samples.len() as f64 / 16_000.).map(str::to_owned))
}

#[cfg(test)]
mod tests {
    use super::*;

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
