//! Estimated word boundaries and confidence from local Whisper token data.

use serde::{Deserialize, Serialize};

/// Word probabilities below this threshold merit optional review.
pub const UNCERTAIN: f32 = 0.65;
pub(crate) const MAX_CHOICES: usize = 3;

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
    /// Decoder alternatives replacing this complete word, including punctuation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternatives: Vec<String>,
    /// The user chose a replacement. Confidence describes the original decode.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub corrected: bool,
}

/// Average probability over words still attributed to the decoder.
pub fn mean_confidence(words: &[Word]) -> Option<f32> {
    mean(words.iter().filter(|w| !w.corrected).map(|w| w.confidence))
}

pub(crate) fn mean(scores: impl Iterator<Item = f32>) -> Option<f32> {
    let (total, count) = scores.fold((0., 0usize), |(sum, n), score| {
        (sum + f64::from(score), n + 1)
    });
    (count > 0).then(|| (total / count as f64) as f32)
}

pub(crate) fn valid_choice(choice: &str) -> bool {
    !choice.is_empty()
        && choice.len() <= 256
        && !choice.chars().any(|c| c.is_control() || c.is_whitespace())
        && choice.chars().any(char::is_alphanumeric)
}

/// Apply only a decoder-proposed spelling at a verified word boundary. Reject
/// stale metadata without changing either buffer. Keep other words and spacing.
pub fn replace_word(
    text: &mut String,
    words: &mut [Word],
    index: usize,
    alternative: &str,
) -> bool {
    let Some(word) = words.get(index) else {
        return false;
    };
    if word.corrected
        || !valid_choice(alternative)
        || !word.alternatives.iter().any(|s| s == alternative)
    {
        return false;
    }
    let mut rest = text.as_str();
    let mut target = 0..0;
    for (i, item) in words.iter().enumerate() {
        let trimmed = rest.trim_start();
        let Some(tail) = trimmed.strip_prefix(&item.text) else {
            return false;
        };
        if item.text.is_empty() || (!tail.is_empty() && !tail.starts_with(char::is_whitespace)) {
            return false;
        }
        if i == index {
            target = text.len() - trimmed.len()..text.len() - tail.len();
        }
        rest = tail;
    }
    if !rest.trim().is_empty() {
        return false;
    }
    text.replace_range(target, alternative);
    let word = &mut words[index];
    alternative.clone_into(&mut word.text);
    word.corrected = true;
    word.alternatives.clear();
    true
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
    alternatives: Vec<String>,
}

#[cfg(any(feature = "whisper", test))]
impl Tokens {
    pub fn push(
        &mut self,
        bytes: &[u8],
        start: i64,
        end: i64,
        logp: f32,
        alternatives: Vec<String>,
    ) {
        if bytes.is_empty() {
            return;
        }
        self.bytes.extend_from_slice(bytes);
        self.pieces.push(Piece {
            end: self.bytes.len(),
            alternatives,
            start_ms: (start.max(0) as u64).saturating_mul(10),
            end_ms: (end.max(0) as u64).saturating_mul(10),
            logp: if logp.is_finite() {
                logp.min(0.)
            } else {
                f32::NEG_INFINITY
            },
        });
    }

    // Only substitute a complete lexical token. Replacing a BPE fragment
    // inside a name or a Unicode character would fabricate a new spelling.
    fn alternatives(&self, word: &str, first: usize) -> Vec<String> {
        let suffix = |c: char| matches!(c, '.' | ',' | '!' | '?' | ':' | ';' | '"' | ')' | '”');
        let stem = word.trim_end_matches(suffix);
        if stem.is_empty() {
            return vec![];
        }
        let offset = first.checked_sub(1).map_or(0, |i| self.pieces[i].end);
        let token = &self.pieces[first];
        let Ok(original) = std::str::from_utf8(&self.bytes[offset..token.end]) else {
            return vec![];
        };
        if original.trim_start().trim_end_matches(suffix) != stem || token.alternatives.is_empty() {
            return vec![];
        }
        let mut choices = Vec::new();
        for raw in &token.alternatives {
            let alternative = raw.trim_start().trim_end_matches(suffix);
            if (first > 0 && !raw.starts_with(char::is_whitespace))
                || !valid_choice(alternative)
                || alternative == stem
                || alternative.starts_with(['[', '<', '('])
            {
                continue;
            }
            let full = format!("{alternative}{}", &word[stem.len()..]);
            if valid_choice(&full) && !choices.contains(&full) {
                choices.push(full);
                if choices.len() == MAX_CHOICES {
                    break;
                }
            }
        }
        choices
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
            let confidence = (logp / (last - first + 1) as f32).exp();
            let alternatives = if confidence < UNCERTAIN {
                self.alternatives(word, first)
            } else {
                vec![]
            };
            words.push(Word {
                alternatives,
                corrected: false,
                text: word.into(),
                start_ms,
                end_ms,
                confidence,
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
        if word.get("corrected").is_some_and(|v| !v.is_boolean())
            || word.get("alternatives").is_some_and(|raw| {
                raw.as_array().is_none_or(|choices| {
                    choices.len() > MAX_CHOICES
                        || choices.iter().any(|item| {
                            item.as_str()
                                .is_none_or(|choice| !valid_choice(choice) || choice == value)
                        })
                })
            })
            || value.is_empty()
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
    fn replace_one_uncertain_word_preserves_unicode_spacing_and_all_other_estimates() {
        let mut t = Tokens::default();
        t.push("Café".as_bytes(), 0, 12, 0., vec!["Coffee".into()]);
        t.push(
            b"  key",
            12,
            19,
            0.16_f32.ln(),
            vec![" keys".into(), "y".into(), " ".into(), " key".into()],
        );
        t.push(b",", 19, 20, 0., vec![]);
        t.push(b" key", 24, 27, 0.3_f32.ln(), vec![" quay".into()]);
        let mut text = "Café  key, key".to_owned();
        let mut words = t.words(&text, 300);
        assert!(words[0].alternatives.is_empty());
        assert_eq!(words[1].alternatives, ["keys,"]);
        assert_eq!(words[2].alternatives, ["quay"]);
        let original = words.clone();
        assert!(!replace_word(&mut text, &mut words, 1, "quay"));
        assert!(!replace_word(
            &mut "Café key, now".to_owned(),
            &mut words,
            1,
            "keys,"
        ));
        assert_eq!(words, original);
        assert!(replace_word(&mut text, &mut words, 1, "keys,"));
        assert_eq!(text, "Café  keys, key");
        assert_eq!(words[2], original[2]);
        assert!(words[1].corrected && words[1].alternatives.is_empty());
        assert_eq!(words[1].start_ms, 120);
        assert_eq!(mean_confidence(&words), Some(0.65));
        assert_eq!(mean_confidence(&words[1..2]), None);
        assert!(valid_words(
            &serde_json::json!({"text": text, "words": words})
        ));
    }

    #[test]
    fn subword_ranks_are_not_spliced_into_invented_names() {
        let mut t = Tokens::default();
        t.push(b" Bright", 0, 10, -1., vec![" Stone".into()]);
        t.push(b"mere", 11, 18, -1., vec!["ton".into()]);
        let words = t.words("Brightmere", 200);
        assert!(words[0].alternatives.is_empty());
        let mut record = serde_json::json!({"text": "Brightmere", "words": words});
        assert!(record["words"][0].get("alternatives").is_none());
        assert!(record["words"][0].get("corrected").is_none());
        record["words"][0]["alternatives"] = serde_json::json!(["two words"]);
        assert!(!valid_words(&record));
        record["words"][0]["alternatives"] = serde_json::json!(["a", "b", "c", "d"]);
        assert!(!valid_words(&record));
    }

    #[test]
    fn token_boundaries_may_split_unicode_and_include_punctuation() {
        let mut t = Tokens::default();
        t.push(b"  Caf\xc3", 1, 15, 0., vec![]);
        t.push(b"\xa9", 15, 19, 0.25_f32.ln(), vec![]);
        t.push(b",", 19, 21, 0.5_f32.ln(), vec![]);
        t.push(b" anyone?", 25, 48, 0., vec![]);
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
        t.push(b"one", -1, 100, f32::NAN, vec![]);
        t.push(b" two", 10, 10, -0.1, vec![]);
        let words = t.words("one two", 100);
        assert_eq!(words[0].confidence, 0.);
        assert!(words[0].end_ms <= words[1].start_ms);
        assert!(words[1].start_ms < words[1].end_ms);
        assert!(words[1].end_ms <= 100);
        assert!(t.words("one two", 0).is_empty());
    }
}
