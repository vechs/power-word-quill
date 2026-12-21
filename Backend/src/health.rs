//! Recorder-clock incident markers. A quiet microphone still receives buffers.
//! Events are advisory only, never inserted into the speech feed.
use crate::{archive, StorageResult};
use serde::{Deserialize, Serialize};
use std::{
    ffi::{c_char, CString},
    path::Path,
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Incident {
    pub offset: f64,
    pub reason: String,
}

impl Incident {
    pub fn new(offset: f64, reason: impl Into<String>) -> Self {
        Self {
            offset: offset.max(0.),
            reason: reason.into(),
        }
    }

    pub fn save(&self, package: &Path) -> StorageResult<()> {
        let mut record = serde_json::to_vec(self)?;
        record.push(b'\n');
        archive::append(&package.join("capture-health.jsonl"), &record, true)
    }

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

#[derive(Default)]
pub struct Monitor {
    since: [Option<f64>; 3],
    emitted: [bool; 3],
}
impl Monitor {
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

#[unsafe(no_mangle)]
pub extern "C" fn call_notes_health_new() -> *mut Monitor {
    Box::into_raw(Box::default())
}

/// # Safety
/// Monitor must be exclusively owned and live for this call. The returned
/// optional JSON string is freed by call_notes_audio_text_free.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_health_tick(
    monitor: *mut Monitor,
    at: f64,
    mic: bool,
    frames: bool,
    speaking: bool,
    discord: bool,
) -> *mut c_char {
    unsafe { monitor.as_mut() }
        .and_then(|state| state.observe(at, mic, frames, speaking, discord))
        .and_then(|event| serde_json::to_vec(&event).ok())
        .and_then(|bytes| CString::new(bytes).ok())
        .map_or(std::ptr::null_mut(), CString::into_raw)
}

/// # Safety
/// A non-null pointer must be returned by call_notes_health_new and freed once.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_health_free(monitor: *mut Monitor) {
    if !monitor.is_null() {
        drop(unsafe { Box::from_raw(monitor) });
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
        let missing = m.observe(95., true, true, true, false).unwrap();
        assert_eq!(missing.offset, 91.);
        assert!(m.observe(101., true, true, true, false).is_none());
        m.observe(102., true, true, true, true);
        m.observe(103., true, true, true, false);
        assert!(m.observe(107., true, true, true, false).is_some());
        m.observe(108., false, false, false, false);
        let mic = m.observe(111., false, false, false, false).unwrap();
        let stale = m.observe(114., false, false, false, false).unwrap();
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
