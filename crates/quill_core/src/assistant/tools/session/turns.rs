//! Conservative timing estimates. Labels and timestamps cannot establish intent.
use super::{BTreeMap, Row, Serialize, SessionStatistics, Uuid};

const MIN_MS: u64 = 250;

/// Counts for a single named speaker on explicit recording clocks.
#[derive(Default, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnStatistics {
    /// Contiguous intervals, combining adjoining or overlapping fragments.
    pub turns: usize,
    /// Total duration of the combined intervals, in milliseconds.
    pub duration_ms: u64,
    /// Turns beginning strictly during at least one other speaker's turn.
    pub crossings: usize,
    /// Crossings with at least 250 ms of lead, overlap and continuation.
    /// A timing cue only, not an assessment of speaker intent.
    pub possible_interruptions: usize,
}

#[derive(Default)]
pub(super) struct Timeline {
    intervals: BTreeMap<(Uuid, String), Vec<(u64, u64)>>,
}

impl Timeline {
    pub(super) fn observe(&mut self, row: &Row, report: &mut SessionStatistics) {
        let speaker = row.speaker.trim();
        if matches!(speaker, "" | "Discord speaker" | "Microphone") {
            report.unidentified += 1;
            return;
        }
        let Some((offset, duration)) = row
            .recording_offset
            .zip(row.duration_ms)
            .filter(|(s, ms)| s.is_finite() && *s >= 0. && *ms > 0)
        else {
            report.no_clock += 1;
            return;
        };
        let start = (offset * 1000.).round() as u64;
        let Some(end) = start.checked_add(duration) else {
            report.no_clock += 1;
            return;
        };
        self.intervals
            .entry((row.audio_session.unwrap_or(row.session), speaker.to_owned()))
            .or_default()
            .push((start, end));
    }

    pub(super) fn finish(mut self) -> BTreeMap<String, TurnStatistics> {
        let mut clocks = BTreeMap::<Uuid, Vec<_>>::new();
        for ((clock, name), spans) in &mut self.intervals {
            spans.sort_unstable();
            let out = clocks.entry(*clock).or_default();
            let mut head = None;
            for &(start, end) in spans.iter() {
                if let Some((_, prev)) = head.as_mut().filter(|(_, prev)| start <= *prev) {
                    *prev = end.max(*prev);
                } else if let Some((a, b)) = head.replace((start, end)) {
                    out.push((a, b, name.as_str()));
                }
            }
            if let Some((a, b)) = head {
                out.push((a, b, name.as_str()));
            }
        }
        let mut totals = BTreeMap::<String, TurnStatistics>::new();
        for turns in clocks.values_mut() {
            turns.sort_unstable();
            // Same-speaker spans cannot overlap after coalescing. Only earlier
            // starts can contribute, even when multiple speakers begin together.
            let mut by_end = std::collections::BTreeSet::new();
            let (mut earlier, mut eligible, mut latest_end) = (0, 0, 0);
            for &(start, end, name) in turns.iter() {
                while earlier < turns.len() && turns[earlier].0 < start {
                    latest_end = latest_end.max(turns[earlier].1);
                    earlier += 1;
                }
                let stats = totals.entry(name.to_owned()).or_default();
                stats.turns += 1;
                stats.duration_ms = stats.duration_ms.saturating_add(end - start);
                if latest_end <= start {
                    continue;
                }
                stats.crossings += 1;
                if end - start < 2 * MIN_MS {
                    continue;
                }
                while eligible < earlier && start - turns[eligible].0 >= MIN_MS {
                    by_end.insert(turns[eligible].1);
                    eligible += 1;
                }
                if by_end.range(start + MIN_MS..=end - MIN_MS).next().is_some() {
                    stats.possible_interruptions += 1;
                }
            }
        }
        totals
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_distinct_recorded_speakers_on_one_clock_can_overlap() -> crate::StorageResult<()> {
        let session = Uuid::new_v4();
        let other = Uuid::new_v4();
        let mut report = SessionStatistics::default();
        let mut timeline = Timeline::default();
        for (name, start, duration, clock) in [
            ("East", Some(1.), 500, session),
            ("West", Some(1.25), 500, session),
            ("North", Some(1.25), 200, session), // Brief acknowledgement.
            ("South", Some(1.25), 600, other),   // Same offset in merged source.
            ("West", Some(1.75), 350, session),  // Contiguous split.
            ("East", Some(1.15), 200, session),  // Nested fragment.
            ("Late", Some(2.1), 1000, session),  // Exact boundary.
            ("Microphone", Some(1.25), 1200, session),
            ("Discord speaker", Some(1.25), 1200, session),
            ("Guest", None, 750, session),
            ("Unknown time", Some(2.), 0, session),
        ] {
            let row: Row = serde_json::from_value(json!({
                "id":Uuid::new_v4(), "session":session, "time":1., "text":"Hello",
                "speaker":name,"audioSessionID":clock,"recordingOffset":start,"durationMs":duration
            }))?;
            timeline.observe(&row, &mut report);
            let value = serde_json::to_value(&row)?;
            assert!(
                value.get("recordingOffset").is_none() && value.get("audioSessionID").is_none()
            );
        }
        let result = timeline.finish();
        assert_eq!(result.len(), 5);
        assert_eq!(report.unidentified, 2);
        assert_eq!(report.no_clock, 2);
        assert_eq!(result["East"].duration_ms, 500);
        assert_eq!(result["West"].turns, 1);
        assert_eq!(result["West"].duration_ms, 850);
        assert_eq!(result["West"].possible_interruptions, 1);
        assert_eq!(result["North"].crossings, 1);
        assert_eq!(result["North"].possible_interruptions, 0);
        assert_eq!(result["South"].crossings, 0);
        assert_eq!(result["Late"].crossings, 0);
        Ok(())
    }

    #[test]
    fn simultaneous_starts_never_assign_a_direction() {
        let mut timeline = Timeline::default();
        let id = Uuid::new_v4();
        for name in ["Left", "Right"] {
            timeline
                .intervals
                .insert((id, name.into()), vec![(0, 500), (1000, 1500)]);
        }
        let result = timeline.finish();
        assert!(result
            .values()
            .all(|stat| stat.crossings == 0 && stat.turns == 2));
    }
}
