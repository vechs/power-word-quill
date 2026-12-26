//! A waveform range may start or finish inside a phrase. Decode only selected
//! audio, then splice a proposal without changing the source entry identity.
use super::{Clip, Library, Line, Proposal, Scope, StorageResult, Word};
use std::ops::Range;

pub(super) enum Selection {
    Full,
    Part(Splice),
    Skip,
}

pub(super) struct Splice {
    words: Vec<Word>,
    selected: Range<usize>,
    bytes: Range<usize>,
    audio: Range<u64>,
    pub trimmed: bool,
}

impl Selection {
    pub(super) fn prepare(
        scope: &Scope,
        library: &Library,
        line: &Line,
        clip: &mut Clip,
    ) -> StorageResult<Self> {
        let Scope::Range(_, _, start, end) = *scope else {
            return Ok(Self::Full);
        };
        // Missing duration gives no reliable end for a partial replacement.
        let Some(duration) = line.duration_ms.filter(|&ms| ms > 0) else {
            return Ok(Self::Skip);
        };
        // Use milliseconds relative to the mapped recording, including pauses.
        // Round into the selection, never to the nearest whole word outside it.
        let first = (start * 1000. - clip.offset * 1000.).ceil() as u64;
        let last = ((end * 1000. - clip.offset * 1000.).floor() as u64).min(duration);
        if first >= last {
            return Ok(Self::Skip);
        }
        if first == 0 && last == duration {
            return Ok(Self::Full);
        }
        let source = library.timed_line(line)?;
        let Some(part) = Splice::prepare(&source, first..last) else {
            return Ok(Self::Skip);
        };
        clip.offset += part.audio.start as f64 / 1000.;
        clip.duration_ms = Some(part.audio.end - part.audio.start);
        clip.seconds_to_next = None;
        Ok(Self::Part(part))
    }
}

/// Refuse missing, reordered or stale timings. Preserve whitespace and Unicode
/// on either side of the selected bytes.
fn aligned(text: &str, words: &[Word], duration: u64) -> Option<Vec<Range<usize>>> {
    let mut tail = text;
    let mut last = 0;
    let mut spans = Vec::with_capacity(words.len());
    for word in words {
        if word.text.is_empty()
            || word.text.contains(char::is_whitespace)
            || word.start_ms < last
            || word.start_ms >= word.end_ms
            || word.end_ms > duration
        {
            return None;
        }
        last = word.end_ms;
        tail = tail.trim_start();
        let start = text.len() - tail.len();
        tail = tail.strip_prefix(&word.text)?;
        if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
            return None;
        }
        spans.push(start..start + word.text.len());
    }
    (!spans.is_empty() && tail.trim().is_empty()).then_some(spans)
}

impl Splice {
    fn prepare(line: &Line, mut audio: Range<u64>) -> Option<Self> {
        let words = &line.words;
        let spans = aligned(&line.text, words, line.duration_ms?)?;
        let first = words.partition_point(|w| w.start_ms < audio.start);
        let last = words.partition_point(|w| w.end_ms <= audio.end);
        if first >= last || words[first..last].iter().any(|w| w.corrected) {
            return None;
        }
        // If the gesture bisects a word, leave that word untouched and keep
        // its fragment out of Whisper. Otherwise retain the selected silence.
        let original = audio.clone();
        if first > 0 {
            audio.start = audio.start.max(words[first - 1].end_ms);
        }
        if let Some(next) = words.get(last) {
            audio.end = audio.end.min(next.start_ms);
        }
        Some(Self {
            words: words.clone(),
            selected: first..last,
            bytes: spans[first].start..spans[last - 1].end,
            trimmed: audio != original,
            audio,
        })
    }

    pub(super) fn propose(
        self,
        line: &Line,
        replacement: &str,
        mut decoded: Vec<Word>,
    ) -> Option<Proposal> {
        let replacement = replacement.trim();
        aligned(replacement, &decoded, self.audio.end - self.audio.start)?;
        for word in &mut decoded {
            word.start_ms += self.audio.start;
            word.end_ms += self.audio.start;
        }
        let mut text = line.text.clone();
        text.replace_range(self.bytes, replacement);
        let mut words = self.words.clone();
        words.splice(self.selected, decoded);
        let mut proposal = Proposal::replacement(line, text, words);
        proposal.before.words = self.words;
        proposal.selection_start_ms = Some(self.audio.start);
        Some(proposal)
    }
}
