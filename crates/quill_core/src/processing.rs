//! Optional inference-only filters for 16 kHz mono speech.
//! No stage changes the sample count, timestamps, saved tracks or playback.

use serde::{Deserialize, Serialize};

/// Controls for both sources. Old settings leave all filters disabled.
#[derive(Default, Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Channels {
    /// Microphone and table speech.
    pub microphone: Filters,
    /// The shared Discord audio stream.
    pub discord: Filters,
    /// Subtract strongly correlated Discord playback from microphone speech.
    pub suppress_echo: bool,
}

impl Channels {
    /// Edit one input without affecting the other.
    pub fn source_mut(&mut self, microphone: bool) -> &mut Filters {
        if microphone {
            &mut self.microphone
        } else {
            &mut self.discord
        }
    }

    /// Select the filters corresponding to a speech packet's input.
    pub fn source(self, microphone: bool) -> Filters {
        if microphone {
            self.microphone
        } else {
            self.discord
        }
    }
}

/// Speech levels above this soft gate pass without noise reduction.
#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum NoiseFloor {
    /// Attenuate only very quiet sounds, preserving quieter voices.
    Gentle,
    /// The original soft gate for existing settings.
    #[default]
    Standard,
    /// Reduce louder background sounds, with more risk to quiet speech.
    Strong,
}

impl NoiseFloor {
    /// Threshold in linear amplitude for a 20 ms window.
    pub fn threshold(self) -> f32 {
        match self {
            Self::Gentle => 0.003,
            Self::Standard => 0.006,
            Self::Strong => 0.012,
        }
    }
}

/// Filter settings for one source.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Filters {
    /// Attenuate DC offset and low rumble below 80 Hz.
    pub high_pass: bool,
    /// Apply soft suppression to quiet noise between syllables.
    pub noise_gate: bool,
    /// Soft gate threshold. Used only while noise reduction is enabled.
    pub noise_floor: NoiseFloor,
    /// Adjust speech levels gradually over each phrase.
    pub automatic_gain: bool,
    /// Match the average level of each phrase while leaving peak headroom.
    pub normalize: bool,
    /// Speech detector sensitivity as a percentage of its default.
    pub sensitivity: u16,
}

impl Default for Filters {
    fn default() -> Self {
        Self {
            high_pass: false,
            noise_gate: false,
            noise_floor: NoiseFloor::Standard,
            automatic_gain: false,
            normalize: false,
            sensitivity: 100,
        }
    }
}

pub(crate) fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

impl Filters {
    /// Scale the voice detector input only. The recorded waveform is unchanged.
    pub fn detection_level(self, level: f32) -> f32 {
        level * (f32::from(self.sensitivity.clamp(50, 200)) / 100.)
    }

    /// Process the decoder's private copy of a phrase.
    pub fn apply(self, samples: &mut [f32]) {
        if self.high_pass {
            // First-order 80 Hz high-pass at 16 kHz.
            let mut prior = 0.;
            let mut output = 0.;
            for sample in &mut *samples {
                output = 0.9691 * (output + *sample - prior);
                prior = *sample;
                *sample = output;
            }
        }
        if self.noise_gate || self.automatic_gain {
            let floor = if self.noise_gate {
                self.noise_floor.threshold()
            } else {
                NoiseFloor::Standard.threshold()
            };
            let mut gain = 1.;
            for block in samples.chunks_mut(320) {
                let level = rms(block);
                // Leave audible speech untouched by the soft gate. Do not let
                // automatic levelling bring the noise back in quiet passages.
                let target = if level < floor {
                    if self.noise_gate {
                        0.1 + 0.9 * (level / floor).powi(2)
                    } else {
                        1.
                    }
                } else if self.automatic_gain {
                    (0.1 / level).clamp(0.25, 4.)
                } else {
                    1.
                };
                let delta = (target - gain) * if target < gain { 0.8 } else { 0.2 };
                let step = delta / block.len() as f32;
                for x in block {
                    gain += step;
                    *x = (*x * gain).clamp(-1., 1.);
                }
            }
        }
        if self.normalize {
            let level = rms(samples);
            if level > 0.002 {
                let peak = samples.iter().fold(0_f32, |p, s| p.max(s.abs()));
                let gain = (0.1 / level).min(8.).min(0.95 / peak);
                for x in samples {
                    *x *= gain;
                }
            }
        }
    }
}

/// Rolling Discord reference for conservative, single-delay acoustic echo reduction.
#[derive(Default)]
pub struct Echo {
    reference: Vec<f32>,
}

debug_summary!(Echo, "samples" => reference.len());

impl Echo {
    /// Retain at most 200 ms of recent reference audio.
    pub fn observe(&mut self, samples: &[f32]) {
        self.reference.extend_from_slice(samples);
        let excess = self.reference.len().saturating_sub(3200);
        self.reference.drain(..excess);
    }

    /// Subtract a delayed, scaled reference only when the full block matches.
    /// Uncorrelated near-end voices pass through unchanged.
    pub fn suppress(&self, mic: &mut [f32]) {
        if mic.len() < 160 || mic.len() > self.reference.len() || rms(mic) < 0.001 {
            return;
        }
        let correlation = |window: &[f32], stride| {
            let (mut dot, mut power) = (0., 0.);
            for (x, y) in mic.iter().zip(window).step_by(stride) {
                dot += x * y;
                power += y * y;
            }
            (dot, power)
        };
        // Rank candidate delays using 1/8 of the samples before checking
        // full-rate correlation. Delay resolution remains one sample.
        let mut best = 0.;
        let mut offset = 0;
        for (i, window) in self.reference.windows(mic.len()).enumerate() {
            let (dot, power) = correlation(window, 8);
            if power > 0.0001 && dot * dot > best * power {
                best = dot * dot / power;
                offset = i;
            }
        }
        let matched = &self.reference[offset..offset + mic.len()];
        let (dot, power) = correlation(matched, 1);
        let local = mic.iter().map(|x| x * x).sum::<f32>();
        if power > 0.0001 && dot * dot > 0.8 * 0.8 * local * power {
            let scale = (dot / power).clamp(-2., 2.);
            for (sample, reference) in mic.iter_mut().zip(matched) {
                *sample = (*sample - scale * reference).clamp(-1., 1.);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_defaults_leave_samples_and_levels_alone() {
        let mut settings: Channels = serde_json::from_str("{}").expect("old settings");
        let raw = [0., -0.2, 0.4, 0.1];
        let mut processed = raw;
        settings.source(true).apply(&mut processed);
        assert_eq!(processed, raw);
        settings.source_mut(true).sensitivity = 150;
        assert_eq!(settings.source(false).detection_level(0.25), 0.25);
        assert_eq!(settings.source(true).detection_level(0.25), 0.375);
    }

    #[test]
    fn noise_reduction_is_independent_and_preserves_old_profiles() {
        let mut settings: Channels = serde_json::from_str(
            r#"{"microphone":{"noiseGate":true},"discord":{"noiseGate":false}}"#,
        )
        .expect("legacy gates");
        assert_eq!(settings.microphone.noise_floor, NoiseFloor::Standard);
        let raw = [0.004; 3200];
        let measured = |filters: Filters| {
            let mut out = raw;
            filters.apply(&mut out);
            rms(&out)
        };
        let original = measured(settings.microphone);
        settings.microphone.noise_floor = NoiseFloor::Gentle;
        assert_eq!(measured(settings.microphone), rms(&raw));
        settings.microphone.noise_floor = NoiseFloor::Strong;
        assert!(measured(settings.microphone) < original);
        assert_eq!(measured(settings.discord), rms(&raw));
        settings.discord.noise_floor = NoiseFloor::Strong;
        settings.discord.automatic_gain = true;
        assert_eq!(measured(settings.discord), rms(&raw));
        let settings: Channels =
            serde_json::from_value(serde_json::to_value(settings).expect("save")).expect("restore");
        assert_eq!(settings.microphone.noise_floor, NoiseFloor::Strong);
        assert!(!settings.discord.noise_gate);
    }

    #[test]
    fn filter_stages_leave_silence_alone_and_manage_levels() {
        let mut filters = Filters {
            high_pass: true,
            ..Default::default()
        };
        let mut dc = [0.2; 1600];
        filters.apply(&mut dc);
        assert!(dc[1599].abs() < 0.001);
        filters.high_pass = false;
        filters.noise_gate = true;
        let mut noise = [0.001; 3200];
        filters.apply(&mut noise);
        assert!(rms(&noise) < 0.0004);
        filters.automatic_gain = true;
        let mut voice = [0.025; 3200];
        filters.apply(&mut voice);
        assert!(voice[3199] > 0.08);
        filters.normalize = true;
        voice[0] = 1.;
        filters.apply(&mut voice);
        assert!(voice.iter().all(|s| s.abs() <= 0.951));
        filters.high_pass = true;
        let mut silence = [0.; 1600];
        filters.apply(&mut silence);
        assert_eq!(silence, [0.; 1600]);
    }

    #[test]
    fn echo_subtracts_a_delayed_copy_without_gating_independent_speech() {
        let mut echo = Echo::default();
        let mut seed = 13_u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed as f32 / u32::MAX as f32 - 0.5) * 0.2
        };
        let reference: [f32; 3200] = std::array::from_fn(|_| noise());
        echo.observe(&reference);
        let mut leaked = reference[1201..1521]
            .iter()
            .map(|s| s * 0.4)
            .collect::<Vec<_>>();
        echo.suppress(&mut leaked);
        assert!(rms(&leaked) < 0.00001);
        let speech: [f32; 320] = std::array::from_fn(|_| noise());
        let mut mic = speech;
        echo.suppress(&mut mic);
        assert_eq!(speech, mic);
    }
}
