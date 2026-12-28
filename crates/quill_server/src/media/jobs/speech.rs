//! The leased job owns the recording and session identity. A worker can supply
//! timings against that recording, never a different source or a transcript edit.
use super::*;
use serde::Serialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Speech {
    upload_id: Uuid,
    segments: Vec<Segment>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Segment {
    start_ms: u32,
    end_ms: u32,
    text: String,
    words: Vec<Word>,
    #[serde(skip_serializing_if = "Option::is_none")]
    speaker_number: Option<u8>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Word {
    start_ms: u32,
    end_ms: u32,
    text: String,
    confidence: Option<f32>,
}
impl Segment {
    fn valid(&self) -> bool {
        self.start_ms <= self.end_ms
            && self
                .speaker_number
                .is_none_or(|n| (1..=64).contains(&n) && self.start_ms < self.end_ms)
            && self.text.len() <= 16384
            && !self.text.trim().is_empty()
            && !self.text.contains('\0')
            && self.words.len() <= 512
            && (self.words.is_empty()
                || self
                    .text
                    .split_whitespace()
                    .eq(self.words.iter().map(|word| word.text.as_str())))
            && self.words.iter().map(|word| word.start_ms).is_sorted()
            && self.words.iter().all(|word| {
                word.start_ms >= self.start_ms
                    && word.start_ms <= word.end_ms
                    && word.end_ms <= self.end_ms
                    && word.confidence.is_none_or(|p| (0.0..=1.0).contains(&p))
            })
    }
}

impl Speech {
    pub(super) fn has_speakers(&self) -> bool {
        self.segments.iter().any(|s| s.speaker_number.is_some())
    }

    pub(super) fn in_window(&self, (start, end): (Option<i64>, Option<i64>)) -> bool {
        self.segments.iter().all(|segment| {
            start.is_none_or(|s| i64::from(segment.start_ms) >= s)
                && end.is_none_or(|e| i64::from(segment.end_ms) <= e)
        })
    }

    pub(super) fn checked(
        self,
        upload: Option<Uuid>,
        result: Option<&str>,
    ) -> ApiResult<sqlx::types::Json<Vec<Segment>>> {
        if upload != Some(self.upload_id)
            || !(1..=16384).contains(&self.segments.len())
            || !self.segments.iter().map(|s| s.start_ms).is_sorted()
            || !self.segments.iter().all(Segment::valid)
            || !self
                .segments
                .iter()
                .flat_map(|s| s.text.split_whitespace())
                .eq(result.ok_or_else(bad)?.split_whitespace())
        {
            return Err(bad());
        }
        Ok(sqlx::types::Json(self.segments))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_unrelated_or_invalid_word_timings() {
        let sample = || Speech {
            upload_id: Uuid::nil(),
            segments: vec![Segment {
                start_ms: 30,
                end_ms: 800,
                text: "Landing".into(),
                speaker_number: None,
                words: vec![Word {
                    start_ms: 30,
                    end_ms: 800,
                    text: "Landing".into(),
                    confidence: Some(0.7),
                }],
            }],
        };
        let check = |s: Speech| s.checked(Some(Uuid::nil()), Some("Landing")).is_ok();
        assert!(check(sample()));
        assert!(!sample().has_speakers());
        let mut grouped = sample();
        grouped.segments[0].speaker_number = Some(1);
        assert!(grouped.has_speakers());
        assert!(check(grouped));
        for invalid in [0, 65] {
            let mut grouped = sample();
            grouped.segments[0].speaker_number = Some(invalid);
            assert!(!check(grouped));
        }
        assert!(sample().checked(None, Some("Landing")).is_err());
        assert!(
            sample()
                .checked(Some(Uuid::nil()), Some("Unexpected"))
                .is_err()
        );
        let mut s = sample();
        s.segments[0].words[0].confidence = Some(1.1);
        assert!(!check(s));
        let mut s = sample();
        s.segments[0].words[0].start_ms = 10;
        assert!(!check(s));
        let mut s = sample();
        s.segments[0].words[0].text = "Wrong".into();
        assert!(!check(s));
    }
}
