use std::collections::{BTreeMap, BTreeSet};

const RATE: usize = 16_000;

/// Accumulates voiced samples for one input source.
#[derive(Default)]
pub struct SpeechGate {
    lead: Vec<f32>,
    speech: Vec<f32>,
    start: f64,
    voiced_at: f64,
    voiced: usize,
    mic_without_discord: usize,
    silence: usize,
    durations: BTreeMap<String, usize>,
}

debug_summary!(SpeechGate, "start" => start, "voiced" => voiced, "silence" => silence);

/// Timing and speaker evidence for a phrase.
pub struct Metadata {
    /// Phrase start time in seconds.
    pub time: f64,
    /// First voiced block on the session clock, excluding the leading context.
    pub voiced_at: f64,
    /// Speaker selected from the available activity.
    pub speaker: String,
    /// Voiced sample count attributed to each speaker.
    pub speaker_counts: BTreeMap<String, usize>,
}

debug_summary!(Metadata, "time" => time, "speaker_counts" => speaker_counts.len());

/// A completed phrase ready for transcription.
pub struct SpeechPacket {
    /// Start time and attribution of the phrase.
    pub metadata: Metadata,
    /// Mono 16 kHz audio with leading context.
    pub samples: Vec<f32>,
}

debug_summary!(SpeechPacket, "metadata" => metadata, "samples" => samples.len());

impl SpeechGate {
    /// Feed a block and its synchronized activity, returning a completed phrase if ready.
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
                self.voiced_at = time;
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

    /// Drain a pending phrase if it contains enough speech.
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
                "You"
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
                voiced_at: self.voiced_at,
                speaker,
                speaker_counts: durations,
            },
            samples,
        })
    }
}

/// Return the RMS voice threshold for the chosen input.
pub fn threshold(microphone: bool) -> f32 {
    if microphone {
        0.004
    } else {
        0.006
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_timing_excludes_the_audio_lead_in() {
        let mut gate = SpeechGate::default();
        let names = BTreeSet::new();
        gate.ingest(&[0.; 3200], 1.8, false, &names, 0., false);
        gate.ingest(&[0.1; 3200], 2., false, &names, 0.1, false);
        let phrase = gate.finish(false).expect("completed phrase");
        assert_eq!(phrase.metadata.time, 1.8);
        assert_eq!(phrase.metadata.voiced_at, 2.);
    }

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
        let packet = gate.finish(false).expect("completed phrase");
        assert_eq!(
            packet.metadata.speaker_counts,
            BTreeMap::from([("A".into(), 1600), ("B".into(), 3200)])
        );
    }
}
