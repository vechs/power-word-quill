//! Estimated word boundaries and confidence from local Whisper token data.

use serde::{Deserialize, Serialize};

/// One whitespace-delimited word, including attached punctuation.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    /// Original spelling in this transcription.
    pub text: String,
    /// Estimated onset in milliseconds from the start of this entry.
    pub start_ms: u64,
    /// Exclusive estimated end in milliseconds from the start of this entry.
    pub end_ms: u64,
    /// Geometric mean of the constituent token probabilities, between zero and one.
    pub confidence: f32,
}

debug_summary!(Word, "start_ms" => start_ms, "end_ms" => end_ms, "confidence" => confidence);

#[cfg(any(feature = "whisper", test))]
#[derive(Default)]
pub(crate) struct Tokens {
    bytes: Vec<u8>,
    pieces: Vec<Piece>,
}

#[cfg(any(feature = "whisper", test))]
struct Piece {
    end: usize,
    start_ms: u64,
    end_ms: u64,
    logp: f32,
}

#[cfg(any(feature = "whisper", test))]
impl Tokens {
    pub fn push(&mut self, bytes: &[u8], start: i64, end: i64, logp: f32) {
        if bytes.is_empty() {
            return;
        }
        self.bytes.extend_from_slice(bytes);
        self.pieces.push(Piece {
            end: self.bytes.len(),
            start_ms: (start.max(0) as u64).saturating_mul(10),
            end_ms: (end.max(0) as u64).saturating_mul(10),
            logp: if logp.is_finite() {
                logp.min(0.)
            } else {
                f32::NEG_INFINITY
            },
        });
    }

    pub fn words(&self, text: &str, duration_ms: u64) -> Vec<Word> {
        // A BPE token can end part-way through a UTF-8 character. Find word
        // boundaries on the assembled text, then look up overlapping tokens.
        let Ok(decoded) = std::str::from_utf8(&self.bytes) else {
            return Vec::new();
        };
        if decoded.trim() != text.trim() || !self.pieces.iter().any(|p| p.end_ms > 0) {
            return Vec::new();
        }
        let count = decoded.split_whitespace().count();
        if count as u64 > duration_ms {
            return Vec::new();
        }
        let mut words = Vec::with_capacity(count);
        let mut first = 0;
        let mut last_end = 0;
        let mut tail = decoded;
        for word in decoded.split_whitespace() {
            let start = decoded.len() - tail.trim_start().len();
            let end = start + word.len();
            tail = &decoded[end..];
            while self.pieces[first].end <= start {
                first += 1;
            }
            let mut last = first;
            while self.pieces[last].end < end {
                last += 1;
            }
            let logp: f32 = self.pieces[first..=last].iter().map(|p| p.logp).sum();
            // Energy alignment can produce overlaps or zero-length tokens at
            // the end of a segment. Keep all word positions usable for seeking.
            let latest_start = duration_ms - (count - words.len()) as u64;
            let start_ms = self.pieces[first].start_ms.clamp(last_end, latest_start);
            let end_ms = self.pieces[last]
                .end_ms
                .clamp(start_ms + 1, latest_start + 1);
            words.push(Word {
                text: word.into(),
                start_ms,
                end_ms,
                confidence: (logp / (last - first + 1) as f32).exp(),
            });
            last_end = end_ms;
        }
        words
    }
}

// Optional metadata in the journal, public feed and imported archives.
// Trim-only patches can carry timestamps without repeating the text.
pub(crate) fn valid_words(record: &serde_json::Value) -> bool {
    let Some(raw) = record.get("words") else {
        return true;
    };
    let Some(words) = raw.as_array() else {
        return false;
    };
    let limit = record["durationMs"]
        .as_u64()
        .or_else(|| record["duration_ms"].as_u64())
        .or_else(|| {
            record["end_ms"]
                .as_u64()?
                .checked_sub(record["start_ms"].as_u64()?)
        })
        .filter(|&duration| duration > 0)
        .unwrap_or(i64::MAX as u64);
    let mut previous = 0;
    let mut text = record["text"].as_str().map(str::split_whitespace);
    for word in words {
        let (Some(value), Some(start), Some(end), Some(confidence)) = (
            word["text"].as_str(),
            word["start_ms"].as_u64(),
            word["end_ms"].as_u64(),
            word["confidence"].as_f64(),
        ) else {
            return false;
        };
        if value.is_empty()
            || value.chars().any(char::is_whitespace)
            || text.as_mut().is_some_and(|t| t.next() != Some(value))
            || start < previous
            || end <= start
            || end > limit
            || !(0.0..=1.0).contains(&confidence)
        {
            return false;
        }
        previous = end;
    }
    words.is_empty() || text.is_none_or(|mut t| t.next().is_none())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optional_word_data_rejects_bad_archive_metadata() {
        use serde_json::json;
        let mut record = json!({"text":"Go!", "duration_ms":250});
        assert!(valid_words(&record));
        record["words"] = json!([{"text":"Go!", "start_ms":200, "end_ms":250, "confidence":0.8}]);
        assert!(valid_words(&record));
        record["text"] = json!("Wait!");
        assert!(!valid_words(&record));
        record["text"] = json!(null);
        assert!(valid_words(&record));
        record["words"][0]["end_ms"] = json!(300);
        assert!(!valid_words(&record));
        record["words"][0]["end_ms"] = json!(230);
        record["words"][0]["confidence"] = json!(1.2);
        assert!(!valid_words(&record));
    }

    #[test]
    fn token_boundaries_may_split_unicode_and_include_punctuation() {
        let mut t = Tokens::default();
        t.push(b"  Caf\xc3", 1, 15, 0.);
        t.push(b"\xa9", 15, 19, 0.25_f32.ln());
        t.push(b",", 19, 21, 0.5_f32.ln());
        t.push(b" anyone?", 25, 48, 0.);
        let words = t.words("Café, anyone?", 430);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Café,");
        assert_eq!((words[0].start_ms, words[0].end_ms), (10, 210));
        assert!((words[0].confidence - 0.5).abs() < 0.00001);
        assert_eq!((words[1].start_ms, words[1].end_ms), (250, 430));
        assert!(t.words("Other text", 430).is_empty());
    }

    #[test]
    fn timestamps_are_bounded_and_monotonic_even_for_collapsed_edges() {
        let mut t = Tokens::default();
        t.push(b"one", -1, 100, f32::NAN);
        t.push(b" two", 10, 10, -0.1);
        let words = t.words("one two", 100);
        assert_eq!(words[0].confidence, 0.);
        assert!(words[0].end_ms <= words[1].start_ms);
        assert!(words[1].start_ms < words[1].end_ms);
        assert!(words[1].end_ms <= 100);
        assert!(t.words("one two", 0).is_empty());
    }
}
