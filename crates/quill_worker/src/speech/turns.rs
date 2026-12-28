//! Match a decoder segment only when one turn covers a majority of its
//! duration and no competing turn intersects it. Labels are local to a job.
use super::Speech;
use crate::Result;
use serde::Deserialize;
use std::{fs::File, io::BufReader, path::Path};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Turn {
    start_ms: u32,
    end_ms: u32,
    speaker_number: u8,
}

// Prefix maxima allow overlapping / nested turns without a quadratic scan.
struct Turns {
    turns: Vec<Turn>,
    max_ends: Vec<u32>,
    ends: Vec<u32>,
}

impl Turns {
    fn new(turns: Vec<Turn>) -> Result<Self> {
        if turns.len() > 65536
            || !turns.iter().map(|t| t.start_ms).is_sorted()
            || turns
                .iter()
                .any(|t| t.start_ms >= t.end_ms || !(1..=64).contains(&t.speaker_number))
        {
            return Err("Invalid diarisation output".into());
        }
        let mut end = 0;
        let max_ends = turns
            .iter()
            .map(|turn| {
                end = end.max(turn.end_ms);
                end
            })
            .collect();
        let mut ends: Vec<_> = turns.iter().map(|turn| turn.end_ms).collect();
        ends.sort_unstable();
        Ok(Self {
            turns,
            max_ends,
            ends,
        })
    }

    fn speaker(&self, start: u32, end: u32) -> Option<u8> {
        let started = self.turns.partition_point(|turn| turn.start_ms < end);
        let finished = self.ends.partition_point(|&e| e <= start);
        if start >= end || started != finished + 1 {
            return None;
        }
        let index = self.max_ends.partition_point(|&e| e <= start);
        let turn = self.turns.get(index)?;
        let overlap = end
            .min(turn.end_ms)
            .saturating_sub(start.max(turn.start_ms));
        (overlap > (end - start) / 2).then_some(turn.speaker_number)
    }
}

impl Speech {
    pub(crate) fn attribute(&mut self, path: &Path) -> Result<()> {
        let file = File::open(path)?;
        if file.metadata()?.len() > 8 * 1024 * 1024 {
            return Err("Diarisation output too large".into());
        }
        let turns = Turns::new(serde_json::from_reader(BufReader::new(file))?)?;
        for segment in &mut self.segments {
            segment.speaker_number = turns.speaker(segment.start_ms, segment.end_ms);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn turn(start_ms: u32, end_ms: u32, speaker_number: u8) -> Turn {
        Turn {
            start_ms,
            end_ms,
            speaker_number,
        }
    }
    #[test]
    fn only_unambiguous_majorities_get_an_anonymous_label() {
        let turns = Turns::new(vec![turn(20, 100, 1), turn(40, 60, 2), turn(100, 150, 3)])
            .expect("valid turns");
        assert_eq!(turns.speaker(0, 40), None);
        assert_eq!(turns.speaker(1, 40), Some(1));
        assert_eq!(turns.speaker(20, 41), None);
        assert_eq!(turns.speaker(45, 55), None);
        assert_eq!(turns.speaker(60, 100), Some(1));
        assert_eq!(turns.speaker(99, 150), None);
        assert_eq!(turns.speaker(100, 151), Some(3));
        assert_eq!(turns.speaker(150, 180), None);
        assert_eq!(turns.speaker(100, 100), None);
        assert_eq!(turns.speaker(100, u32::MAX), None);
    }
    #[test]
    fn reject_invalid_numbers_intervals_and_extraneous_metadata() {
        assert!(Turns::new(vec![turn(0, 50, 0)]).is_err());
        assert!(Turns::new(vec![turn(0, 50, 65)]).is_err());
        assert!(Turns::new(vec![turn(0, 0, 1)]).is_err());
        assert!(Turns::new(vec![turn(20, 50, 1), turn(10, 19, 2)]).is_err());
        assert!(
            serde_json::from_str::<Turn>(
                r#"{"start_ms":0,"end_ms":1,"speaker_number":1,"name":"Example"}"#
            )
            .is_err()
        );
    }
}
