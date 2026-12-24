use std::collections::{BTreeMap, BTreeSet};

const RATE: usize = 16_000;
const NORMAL_MIN: usize = RATE / 5;
const SHORT_MIN: usize = RATE * 80 / 1000;

// One continuous detector per source. Desktop packets contain 320 samples,
// whereas Earshot expects 256. Never pad, discard or replay a partial frame.
struct VoiceEvidence {
    detector: Box<earshot::Detector>,
    frame: [f32; earshot::FRAME_SIZE],
    used: usize,
}

impl Default for VoiceEvidence {
    fn default() -> Self {
        Self {
            detector: earshot::Detector::default_boxed(),
            frame: [0.; earshot::FRAME_SIZE],
            used: 0,
        }
    }
}

impl VoiceEvidence {
    fn detects(&mut self, mut samples: &[f32]) -> bool {
        let mut voice = false;
        while !samples.is_empty() {
            let take = samples.len().min(self.frame.len() - self.used);
            self.frame[self.used..self.used + take].copy_from_slice(&samples[..take]);
            samples = &samples[take..];
            self.used += take;
            if self.used == self.frame.len() {
                voice |= self.detector.predict(self.frame.as_slice()).as_f32() >= 0.75;
                self.used = 0;
            }
        }
        voice
    }
}

// Prefer a breath near six seconds, with bounded latency for continuous voices.
fn phrase_complete(samples: usize, silence: usize) -> bool {
    silence >= RATE / 2
        || (samples >= 5 * RATE && silence >= RATE / 5)
        || (samples >= 6 * RATE && silence >= RATE / 10)
        || samples >= 7 * RATE
}

/// Accumulates voiced samples for one input source.
#[derive(Default)]
pub struct SpeechGate {
    evidence: VoiceEvidence,
    last_voiced: bool,
    confirmed: usize,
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
    /// Whether the most recently ingested block contributed to voice activity.
    pub fn last_block_voiced(&self) -> bool {
        self.last_voiced
    }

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
        // Retain the RMS path for unfamiliar voices and overlapping speech.
        // A muted or excluded block must never be rescued by the detector.
        let level = threshold(microphone);
        let confirmed = self.evidence.detects(samples) && rms >= level * 0.1;
        let voiced = rms >= level || confirmed;
        self.last_voiced = voiced;
        let previous = if voiced
            && !microphone
            && (self.voiced >= NORMAL_MIN || self.confirmed >= SHORT_MIN)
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
            if confirmed {
                self.confirmed += samples.len();
            }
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
        if phrase_complete(self.speech.len(), self.silence) {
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
        let evidence = std::mem::take(&mut self.confirmed);
        let minimum = if voiced < NORMAL_MIN && evidence >= SHORT_MIN {
            SHORT_MIN
        } else {
            NORMAL_MIN
        };
        if voiced < minimum {
            return None;
        }
        samples.truncate(samples.len().saturating_sub(silence.saturating_sub(2_400)));
        let speaker = if microphone {
            if mic_without_discord >= minimum {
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
    fn preserves_partial_detector_frames_and_excludes_muted_blocks() {
        let mut gate = SpeechGate::default();
        for i in 0..4 {
            assert!(gate
                .ingest(
                    &[0.1; 320],
                    i as f64 * 0.02,
                    true,
                    &BTreeSet::new(),
                    0.,
                    false
                )
                .is_none());
            assert!(!gate.last_block_voiced());
            assert_eq!(gate.evidence.used, ((i + 1) * 320) % earshot::FRAME_SIZE);
        }
        assert!(gate.finish(true).is_none());
    }

    #[test]
    fn short_replies_need_neural_evidence_and_do_not_lower_the_next_threshold() {
        let mut gate = SpeechGate {
            confirmed: SHORT_MIN,
            ..Default::default()
        };
        let names = BTreeSet::new();
        gate.ingest(&[0.1; SHORT_MIN], 0., true, &names, 0.1, false);
        let reply = gate.finish(true).expect("brief reply");
        assert_eq!(reply.metadata.speaker, "You");
        assert_eq!(reply.samples.len(), SHORT_MIN);
        assert_eq!(gate.confirmed, 0);
        gate.ingest(&[0.; SHORT_MIN], 1., true, &names, 0.1, false);
        assert!(gate.finish(true).is_none());
    }

    #[test]
    fn waits_for_a_breath_and_preserves_next_speaker_and_clock() {
        let mut gate = SpeechGate::default();
        let first = BTreeSet::from(["Robin".to_owned()]);
        let next = BTreeSet::from(["Taylor".to_owned()]);
        for i in 0..300 {
            assert!(gate
                .ingest(&[0.1; 320], i as f64 * 0.02, false, &first, 0.1, false)
                .is_none());
        }
        let packet = gate
            .ingest(&[0.; 1600], 6., false, &first, 0., false)
            .expect("100 ms pause");
        assert_eq!(packet.metadata.speaker_counts["Robin"], RATE * 6);
        assert_eq!(packet.samples.len(), RATE * 6 + 1600);
        gate.ingest(&[0.1; 3200], 6.1, false, &next, 0.1, false);
        let second = gate.finish(false).expect("new speaker");
        assert_eq!(second.metadata.time, 6.1);
        assert_eq!(second.metadata.speaker, "Taylor");
    }

    #[test]
    fn early_cuts_require_a_longer_pause_and_continuous_speech_is_bounded() {
        assert!(!phrase_complete(4 * RATE, RATE / 5));
        assert!(phrase_complete(5 * RATE, RATE / 5));
        assert!(!phrase_complete(5 * RATE, RATE / 10));
        assert!(!phrase_complete(7 * RATE - 1, 0));
        assert!(phrase_complete(7 * RATE, 0));
        assert!(phrase_complete(RATE, RATE / 2));
    }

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
