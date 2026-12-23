//! Recorder-clock incident markers. A quiet microphone still receives buffers.
//! Events are advisory only, never inserted into the speech feed.
use crate::{archive, StorageResult};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// A possible gap or fault in a session recording.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Incident {
    /// Seconds into the recording at the onset of the condition.
    pub offset: f64,
    /// Explanation displayed beside the playback marker.
    pub reason: String,
}

impl Incident {
    /// Create a diagnostic marker at a recording offset.
    pub fn new(offset: f64, reason: impl Into<String>) -> Self {
        Self {
            offset: offset.max(0.),
            reason: reason.into(),
        }
    }

    /// Append the incident to the local session log.
    ///
    /// # Errors
    /// Fails if the marker cannot be encoded or appended to the session log.
    pub fn save(&self, package: &Path) -> StorageResult<()> {
        let mut record = serde_json::to_vec(self)?;
        record.push(b'\n');
        archive::append(&package.join("capture-health.jsonl"), &record, true)
    }

    /// Read local incidents in playback order.
    ///
    /// # Errors
    /// Returns an error if the log cannot be read or a complete record is malformed.
    pub fn load(package: &Path) -> StorageResult<Vec<Self>> {
        let mut events: Vec<Self> =
            archive::read_complete_lines(&package.join("capture-health.jsonl"))?
                .iter()
                .map(|text| serde_json::from_str(text))
                .collect::<Result<_, _>>()?;
        events.sort_by(|a, b| a.offset.total_cmp(&b.offset));
        Ok(events)
    }
}

/// Tracks stalled inputs and reports each condition once until recovery.
#[derive(Debug, Default)]
pub struct Monitor {
    since: [Option<f64>; 3],
    emitted: [bool; 3],
}
impl Monitor {
    /// Sample input health at a recording offset in seconds and return a newly triggered alert.
    pub fn observe(
        &mut self,
        at: f64,
        mic: bool,
        frames: bool,
        speaking: bool,
        discord: bool,
    ) -> Option<Incident> {
        let conditions = [
            (!mic, 3., "Microphone input stalled"),
            (!frames, 5., "Discord frames stalled. Check window sharing"),
            (
                speaking && !discord,
                3.,
                "Discord speaker activity without audible call audio",
            ),
        ];
        for (i, (bad, threshold, reason)) in conditions.into_iter().enumerate() {
            if !bad {
                self.since[i] = None;
                self.emitted[i] = false;
                continue;
            }
            let start = *self.since[i].get_or_insert(at);
            if !self.emitted[i] && at - start >= threshold {
                self.emitted[i] = true;
                return Some(Incident::new(start, reason));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quiet_input_is_healthy_and_alerts_rearm_after_recovery() -> StorageResult<()> {
        let mut m = Monitor::default();
        assert!(m.observe(0., true, true, false, false).is_none());
        assert!(m.observe(90., true, true, false, false).is_none());
        assert!(m.observe(91., true, true, true, false).is_none());
        let missing = m
            .observe(95., true, true, true, false)
            .expect("capture incident");
        assert_eq!(missing.offset, 91.);
        assert!(m.observe(101., true, true, true, false).is_none());
        m.observe(102., true, true, true, true);
        m.observe(103., true, true, true, false);
        assert!(m.observe(107., true, true, true, false).is_some());
        m.observe(108., false, false, false, false);
        let mic = m
            .observe(111., false, false, false, false)
            .expect("capture incident");
        let stale = m
            .observe(114., false, false, false, false)
            .expect("capture incident");
        assert!(mic.reason.contains("Microphone"));
        assert!(stale.reason.contains("frames"));
        let d = tempfile::tempdir()?;
        mic.save(d.path())?;
        missing.save(d.path())?;
        let events = Incident::load(d.path())?;
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].offset, 91.);
        Ok(())
    }
}
