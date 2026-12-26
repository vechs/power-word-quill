//! Temporary diagnostics for a solo table check. No samples or identities in the result.
use super::*;

const MIN_LEVEL: f32 = 0.00005;

fn clipped(frame: &Frame) -> bool {
    frame.iter().flatten().any(|x| x.abs() >= 0.999)
}

/// Failure of a three-second solo direction check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalibrationIssue {
    /// A raw input had no usable signal. The index is the one-based USB channel (3–6).
    Silent(usize),
    /// All raw inputs carried an identical signal.
    Duplicated,
    /// Too few usable frames in at least one half.
    Insufficient,
    /// The two halves gave different directions.
    Moved,
    /// The microphones did not agree on a clear direction.
    Unclear,
}

/// Short-lived metadata for the latest check. Only an accepted calibration belongs in the plan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CalibrationReport {
    /// Absolute sample peaks in USB order, with 1.0 representing full scale.
    pub peaks: [f32; 4],
    /// Number of 20 ms frames rejected because at least one channel reached the clipping threshold.
    pub clipped_frames: usize,
    /// The same acoustic decision as [Calibration::measure], with an actionable failure.
    pub outcome: Result<Calibration, CalibrationIssue>,
}

impl CalibrationReport {
    /// Analyse the raw channels locally without retaining any audio.
    pub fn analyse(frames: &[Frame]) -> Self {
        let mut peaks = [0_f32; 4];
        let mut identical = true;
        for row in frames.iter().flatten() {
            for (peak, sample) in peaks.iter_mut().zip(row) {
                *peak = peak.max(sample.abs());
                identical &= *sample == row[0];
            }
        }
        let clipped_frames = frames.iter().filter(|f| clipped(f)).count();
        let outcome = Calibration::estimate(frames).map_err(|issue| {
            if let Some(index) = peaks.iter().position(|&peak| peak < MIN_LEVEL) {
                CalibrationIssue::Silent(index + 3)
            } else if identical {
                CalibrationIssue::Duplicated
            } else {
                issue
            }
        });
        Self {
            peaks,
            clipped_frames,
            outcome,
        }
    }
}

impl Calibration {
    pub(super) fn valid(self) -> bool {
        (MIN_LEVEL..0.95).contains(&self.rms)
            && self.delay[0] == 0.
            && self.delay.iter().all(|d| d.abs() <= 5.)
            && distance(self.delay, [0.; 4]) > 0.35
    }

    /// Estimate time differences from two independent halves of a solo sound check.
    /// Reject silence, duplicate channels, weak coherence and moving sources.
    pub fn measure(frames: &[Frame]) -> Option<Self> {
        Self::estimate(frames).ok()
    }

    fn estimate(frames: &[Frame]) -> Result<Self, CalibrationIssue> {
        if frames.len() < 20 {
            return Err(CalibrationIssue::Insufficient);
        }
        let fft = FftPlanner::new().plan_fft_forward(N);
        let half = |frames: &[Frame]| {
            let mut cross = [[C::default(); N]; 4];
            let mut levels = Vec::new();
            for frame in frames {
                let rms = (frame.iter().map(|x| x[0] * x[0]).sum::<f32>() / N as f32).sqrt();
                if rms < MIN_LEVEL || clipped(frame) {
                    continue;
                }
                let x = spectrum(fft.as_ref(), frame);
                levels.push(rms);
                for m in 1..4 {
                    for k in BAND {
                        let z = x[m][k] * x[0][k].conj();
                        cross[m][k] += z / (z.norm() + rms * rms * 2.);
                    }
                }
            }
            if levels.len() < 8 {
                return Err(CalibrationIssue::Insufficient);
            }
            levels.sort_by(f32::total_cmp);
            let mut delay = [0.; 4];
            for m in 1..4 {
                let weight = BAND.map(|k| cross[m][k].norm()).sum::<f32>();
                if weight < levels.len() as f32 * 2. {
                    return Err(CalibrationIssue::Unclear);
                }
                let (d, score) = (-50..=50)
                    .map(|i| {
                        let d = i as f32 / 10.;
                        (
                            d,
                            BAND.map(|k| (cross[m][k] * rotation(k, d)).re).sum::<f32>() / weight,
                        )
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .ok_or(CalibrationIssue::Unclear)?;
                if score < 0.74 {
                    return Err(CalibrationIssue::Unclear);
                }
                delay[m] = d;
            }
            let result = Self {
                delay,
                rms: levels[levels.len() * 3 / 4],
            };
            result
                .valid()
                .then_some(result)
                .ok_or(CalibrationIssue::Unclear)
        };
        let (first, last) = frames.split_at(frames.len() / 2);
        let (a, b) = (half(first)?, half(last)?);
        if distance(a.delay, b.delay) >= 0.7 {
            return Err(CalibrationIssue::Moved);
        }
        let result = Self {
            delay: std::array::from_fn(|i| (a.delay[i] + b.delay[i]) / 2.),
            rms: (a.rms + b.rms) / 2.,
        };
        result
            .valid()
            .then_some(result)
            .ok_or(CalibrationIssue::Unclear)
    }
}
