use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_char, CStr, CString};
use std::slice;

const RATE: usize = 16_000;

#[derive(Default)]
pub struct SpeechGate {
    lead: Vec<f32>,
    speech: Vec<f32>,
    start: f64,
    voiced: usize,
    mic_without_discord: usize,
    silence: usize,
    durations: BTreeMap<String, usize>,
}

#[derive(Serialize)]
pub struct Metadata {
    pub time: f64,
    pub speaker: String,
    pub speaker_counts: BTreeMap<String, usize>,
}

pub struct SpeechPacket {
    pub metadata: Metadata,
    pub samples: Vec<f32>,
}

impl SpeechGate {
    pub fn ingest(
        &mut self,
        samples: &[f32],
        time: f64,
        microphone: bool,
        names: &BTreeSet<String>,
        rms: f32,
        remote_present: bool,
    ) -> Option<SpeechPacket> {
        let voiced = rms >= threshold(microphone);
        let previous = if voiced
            && !microphone
            && self.voiced >= 3_200
            && self.durations.len() == 1
            && names.len() == 1
            && names.iter().all(|name| !self.durations.contains_key(name))
        {
            self.finish(microphone)
        } else {
            None
        };
        if voiced {
            if self.speech.is_empty() {
                self.start = time - self.lead.len() as f64 / RATE as f64;
                self.speech = std::mem::take(&mut self.lead);
            }
            self.voiced += samples.len();
            if microphone && !remote_present {
                self.mic_without_discord += samples.len();
            }
            self.silence = 0;
            for name in names {
                *self.durations.entry(name.clone()).or_default() += samples.len();
            }
        } else if self.speech.is_empty() {
            self.lead.extend_from_slice(samples);
            let overflow = self.lead.len().saturating_sub(3_200);
            self.lead.drain(..overflow);
            return None;
        } else {
            self.silence += samples.len();
        }
        self.speech.extend_from_slice(samples);
        if self.silence >= 8_000 || self.speech.len() >= 6 * RATE {
            return self.finish(microphone).or(previous);
        }
        previous
    }

    pub fn finish(&mut self, microphone: bool) -> Option<SpeechPacket> {
        let voiced = std::mem::take(&mut self.voiced);
        let mic_without_discord = std::mem::take(&mut self.mic_without_discord);
        let silence = std::mem::take(&mut self.silence);
        let durations = std::mem::take(&mut self.durations);
        let mut samples = std::mem::take(&mut self.speech);
        if voiced < 3_200 {
            return None;
        }
        samples.truncate(samples.len().saturating_sub(silence.saturating_sub(2_400)));
        let speaker = if microphone {
            if mic_without_discord >= 3_200 {
                "Nettle"
            } else {
                "Microphone"
            }
            .into()
        } else if durations.is_empty() {
            "Discord speaker".into()
        } else {
            durations.keys().cloned().collect::<Vec<_>>().join(" / ")
        };
        Some(SpeechPacket {
            metadata: Metadata {
                time: self.start,
                speaker,
                speaker_counts: durations,
            },
            samples,
        })
    }
}

fn threshold(microphone: bool) -> f32 {
    if microphone {
        0.004
    } else {
        0.006
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn call_notes_speech_threshold(microphone: bool) -> f32 {
    threshold(microphone)
}

#[unsafe(no_mangle)]
pub extern "C" fn call_notes_gate_new() -> *mut SpeechGate {
    Box::into_raw(Box::default())
}

/// # Safety
/// A non-null gate must be a live pointer returned by `call_notes_gate_new`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_gate_free(gate: *mut SpeechGate) {
    if !gate.is_null() {
        drop(unsafe { Box::from_raw(gate) });
    }
}

/// # Safety
/// The gate must be exclusive, and samples and JSON names must remain valid for this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_gate_ingest(
    gate: *mut SpeechGate,
    samples: *const f32,
    count: usize,
    time: f64,
    microphone: bool,
    names: *const c_char,
    rms: f32,
    remote_present: bool,
) -> *mut SpeechPacket {
    let Some(gate) = (unsafe { gate.as_mut() }) else {
        return std::ptr::null_mut();
    };
    if samples.is_null() || count == 0 || !time.is_finite() {
        return std::ptr::null_mut();
    }
    let samples = unsafe { slice::from_raw_parts(samples, count) };
    let names = if names.is_null() {
        BTreeSet::new()
    } else {
        serde_json::from_slice(unsafe { CStr::from_ptr(names) }.to_bytes()).unwrap_or_default()
    };
    gate.ingest(samples, time, microphone, &names, rms, remote_present)
        .map_or(std::ptr::null_mut(), |packet| {
            Box::into_raw(Box::new(packet))
        })
}

/// # Safety
/// A non-null gate must be a live, exclusive gate pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_gate_finish(
    gate: *mut SpeechGate,
    microphone: bool,
) -> *mut SpeechPacket {
    (unsafe { gate.as_mut() })
        .and_then(|gate| gate.finish(microphone))
        .map_or(std::ptr::null_mut(), |packet| {
            Box::into_raw(Box::new(packet))
        })
}

/// # Safety
/// A non-null packet must be live. Free the returned text with `call_notes_audio_text_free`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_packet_metadata(packet: *const SpeechPacket) -> *mut c_char {
    (unsafe { packet.as_ref() })
        .and_then(|packet| serde_json::to_vec(&packet.metadata).ok())
        .and_then(|json| CString::new(json).ok())
        .map_or(std::ptr::null_mut(), CString::into_raw)
}

/// # Safety
/// The packet and length pointer must be valid; samples are borrowed until packet destruction.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_packet_samples(
    packet: *const SpeechPacket,
    length: *mut usize,
) -> *const f32 {
    match (unsafe { packet.as_ref() }, unsafe { length.as_mut() }) {
        (Some(packet), Some(length)) => {
            *length = packet.samples.len();
            packet.samples.as_ptr()
        }
        _ => std::ptr::null(),
    }
}

/// # Safety
/// A non-null packet must be a live packet returned by the gate.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_packet_free(packet: *mut SpeechPacket) {
    if !packet.is_null() {
        drop(unsafe { Box::from_raw(packet) });
    }
}

/// # Safety
/// A non-null pointer must have been returned by a Power Word Quill Rust audio function.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_audio_text_free(text: *mut c_char) {
    if !text.is_null() {
        drop(unsafe { CString::from_raw(text) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_only_voiced_audio_for_all_active_speakers() {
        let mut gate = SpeechGate::default();
        let chunk = vec![0.1; 1600];
        gate.ingest(
            &chunk,
            0.0,
            false,
            &BTreeSet::from(["A".into(), "B".into()]),
            0.1,
            false,
        );
        gate.ingest(
            &chunk,
            0.1,
            false,
            &BTreeSet::from(["B".into()]),
            0.1,
            false,
        );
        gate.ingest(
            &chunk,
            0.2,
            false,
            &BTreeSet::from(["A".into()]),
            0.0,
            false,
        );
        let packet = gate.finish(false).unwrap();
        assert_eq!(
            packet.metadata.speaker_counts,
            BTreeMap::from([("A".into(), 1600), ("B".into(), 3200)])
        );
    }
}
