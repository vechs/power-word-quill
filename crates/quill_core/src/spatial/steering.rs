use super::*;

const QUIET: f32 = 0.003;
const MAX_BOOST: f32 = 4.0;
const TARGET: f32 = 0.05;

// Preserve normal levels exactly. A soft knee leaves headroom when a distant
// player moves closer or a sudden transient arrives before the gain can fall.
fn limit(x: f32) -> f32 {
    const KNEE: f32 = 0.8;
    let excess = x.abs() - KNEE;
    if excess > 0. {
        (KNEE + 0.18 * excess / (0.18 + excess)).copysign(x)
    } else {
        x
    }
}

impl Calibration {
    /// Expected reference-channel level in dBFS during the solo check.
    pub fn level_db(self) -> f32 {
        20. * self.rms.max(f32::MIN_POSITIVE).log10()
    }

    /// True when even maximum input gain cannot reach the nominal speech level.
    pub fn low_level(self) -> bool {
        self.rms * 128. < TARGET
    }
}

pub(super) struct Beam {
    pub(super) delay: [f32; 4],
    phase: Vec<[C; 4]>,
    votes: f32,
    calibrated: f32,
}

// This state has no names, input device handle or file. Both verification
// and live attribution start a fresh instance and use the same decisions.
pub(super) struct Steering {
    fft: Arc<dyn Fft<f32>>,
    pub(super) beams: Vec<Beam>,
    pub(super) gain: f32,
    previous: Option<(usize, usize)>,
    streak: u8,
    // Only the steered mono signal receives extra gain.
    boost: f32,
    release: u8,
    max_boost: f32,
    floor: f32,
}

pub(super) enum Direction {
    Quiet,
    Unidentified,
    Solo(usize),
    Overlap(usize, usize),
}

impl Steering {
    pub(super) fn new(layout: &Layout) -> Option<Self> {
        if layout.seats.is_empty() {
            return None;
        }
        let mut level = 0_f32;
        let mut beams = Vec::new();
        for seat in &layout.seats {
            let cal = seat.calibration.filter(|a| a.valid())?;
            level = level.max(cal.rms);
            beams.push(Beam {
                delay: cal.delay,
                phase: (0..BAND.end)
                    .map(|k| cal.delay.map(|d| rotation(k, d)))
                    .collect(),
                votes: 0.,
                calibrated: cal.rms,
            });
        }
        let gain = (TARGET / level).clamp(1., 128.);
        let max_boost = beams
            .iter()
            .map(|b| TARGET / (b.calibrated * gain))
            .fold(1., f32::max)
            .min(MAX_BOOST);
        Some(Self {
            fft: FftPlanner::new().plan_fft_forward(N),
            beams,
            gain,
            previous: None,
            streak: 0,
            boost: 1.,
            release: 0,
            max_boost,
            floor: 0.,
        })
    }

    /// Clear directional evidence across pauses and input interruptions.
    pub(super) fn reset(&mut self) {
        self.floor = 0.;
        self.clear_direction();
    }

    fn clear_direction(&mut self) {
        self.boost = 1.;
        self.release = 0;
        for b in &mut self.beams {
            b.votes = 0.;
        }
        self.previous = None;
        self.streak = 0;
    }

    pub(super) fn process(&mut self, raw: &Frame, mono: &mut [f32; N]) -> Direction {
        for (y, x) in mono.iter_mut().zip(raw) {
            *y = (x[0] * self.gain).clamp(-1., 1.);
        }
        let rms =
            (raw.iter().map(|row| row[0] * row[0]).sum::<f32>() / N as f32).sqrt() * self.gain;
        // The old threshold remains an upper bound. Let a weak seat
        // establish its direction before boosting, but never boost silence.
        let threshold = (QUIET / self.max_boost).max(2. * self.floor).min(QUIET);
        if rms < threshold {
            self.observe_noise(rms);
            self.clear_direction();
            return Direction::Quiet;
        }
        let x = spectrum(self.fft.as_ref(), raw);
        // Give each time-frequency bin at most one vote. A second high
        // beam score on the same frequencies can simply be a broad main lobe.
        let mut votes = vec![0.; self.beams.len()];
        let mut total = 0.;
        for k in BAND {
            let power = x.iter().map(|m| m[k].norm_sqr()).sum::<f32>();
            if power < 4. * (rms / self.gain).powi(2) {
                continue;
            }
            let weight = power.sqrt();
            total += weight;
            let mut best = (0, 0.);
            let mut second = 0.;
            for (i, b) in self.beams.iter().enumerate() {
                let aligned: C = (0..4).map(|m| x[m][k] * b.phase[k][m]).sum();
                let score = aligned.norm_sqr() / (4. * power);
                if score > best.1 {
                    second = best.1;
                    best = (i, score);
                } else if score > second {
                    second = score;
                }
            }
            if best.1 > 0.85 && best.1 - second > 0.04 {
                votes[best.0] += weight;
            }
        }
        let mut ranked = Vec::new();
        for (i, b) in self.beams.iter_mut().enumerate() {
            let fraction = votes[i] / total.max(1e-12);
            b.votes = b.votes * 0.55 + fraction * 0.45;
            if fraction > 0.12 && b.votes > 0.115 {
                ranked.push(i);
            }
        }
        if ranked.len() == 2 {
            let pair = (ranked[0], ranked[1]);
            self.streak = if self.previous == Some(pair) {
                self.streak.saturating_add(1)
            } else {
                1
            };
            self.previous = Some(pair);
            if self.streak >= 3 {
                return Direction::Overlap(pair.0, pair.1);
            }
        } else {
            self.previous = None;
            if let [i] = ranked[..] {
                let beam = &self.beams[i];
                if beam.votes > 0.28 {
                    // Limit both calibration compensation and the gain for the
                    // current syllable. A strong onset immediately reduces gain.
                    let target = (TARGET / (beam.calibrated * self.gain))
                        .min(0.08 / rms)
                        .clamp(1., self.max_boost);
                    let start = self.boost.min(target);
                    let end = start + 0.55 * (target - start);
                    self.boost = end;
                    self.release = 8;
                    // Fractional-sample delay and sum. Crossfade the boundary
                    // into the reference mic to avoid jumps on steering changes.
                    for (n, y) in mono.iter_mut().enumerate() {
                        let gain = self.gain * (start + (end - start) * (n + 1) as f32 / N as f32);
                        if !(5..N - 6).contains(&n) {
                            *y = limit(raw[n][0] * gain);
                            continue;
                        }
                        let aligned = (0..4)
                            .map(|m| {
                                let t = n as f32 + beam.delay[m];
                                let i = t.floor() as usize;
                                raw[i][m] + (raw[i + 1][m] - raw[i][m]) * t.fract()
                            })
                            .sum::<f32>();
                        let blend = ((n - 5).min(N - 6 - n) as f32 / 6.).min(1.);
                        *y = limit((raw[n][0] + blend * (aligned * 0.25 - raw[n][0])) * gain);
                    }
                    return Direction::Solo(i);
                }
            }
        }
        if ranked.is_empty() && rms < QUIET {
            self.observe_noise(rms);
        }
        // Decay for at most 160 ms during a break in directional evidence.
        // Never infer a speaker from the previous frame or carry through overlap.
        if self.release > 0 && ranked.len() < 2 && rms > self.floor * 2.5 && rms >= QUIET {
            let start = self.boost.min((0.08 / rms).max(1.));
            let step = (1. - start) / f32::from(self.release);
            for (n, y) in mono.iter_mut().enumerate() {
                *y = limit(*y * (start + step * (n + 1) as f32 / N as f32));
            }
            self.boost = start + step;
            self.release -= 1;
        } else {
            self.boost = 1.;
            self.release = 0;
        }
        Direction::Unidentified
    }

    fn observe_noise(&mut self, rms: f32) {
        self.floor += (rms - self.floor) * if rms < self.floor { 0.2 } else { 0.025 };
    }
}

/// Per-direction counts from an independent test of a calibrated seating plan.
/// Each count represents 20 ms of input. No names, audio or derived voices are kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirectionCheck {
    /// Solo frames per seat in layout order.
    pub solo: Vec<usize>,
    /// Frames below the live steering gate.
    pub quiet: usize,
    /// Frames with energy but no confident direction.
    pub unidentified: usize,
    /// Frames attributed to two directions, excluded from all solo counts.
    pub overlap: usize,
}

impl DirectionCheck {
    /// Check the live steering decisions in memory. Missing calibration gives no result.
    pub fn analyse(layout: &Layout, frames: &[Frame]) -> Option<Self> {
        let mut steering = Steering::new(layout)?;
        let mut counts = Self {
            solo: vec![0; layout.seats.len()],
            quiet: 0,
            unidentified: 0,
            overlap: 0,
        };
        let mut mono = [0.; N];
        for raw in frames {
            match steering.process(raw, &mut mono) {
                Direction::Quiet => counts.quiet += 1,
                Direction::Unidentified => counts.unidentified += 1,
                Direction::Solo(seat) => counts.solo[seat] += 1,
                Direction::Overlap(..) => counts.overlap += 1,
            }
        }
        Some(counts)
    }
}
