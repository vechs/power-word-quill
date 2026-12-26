use super::*;

pub(super) struct Beam {
    pub(super) delay: [f32; 4],
    phase: Vec<[C; 4]>,
    votes: f32,
}

// This state has no names, input device handle or file. Both verification
// and live attribution start a fresh instance and use the same decisions.
pub(super) struct Steering {
    fft: Arc<dyn Fft<f32>>,
    pub(super) beams: Vec<Beam>,
    pub(super) gain: f32,
    previous: Option<(usize, usize)>,
    streak: u8,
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
            });
        }
        let gain = (0.05 / level).clamp(1., 128.);
        Some(Self {
            fft: FftPlanner::new().plan_fft_forward(N),
            beams,
            gain,
            previous: None,
            streak: 0,
        })
    }

    /// Clear directional evidence across pauses and input interruptions.
    pub(super) fn reset(&mut self) {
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
        let rms = (mono.iter().map(|y| y * y).sum::<f32>() / N as f32).sqrt();
        if rms < 0.003 {
            self.reset();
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
                    // Fractional-sample delay and sum. Crossfade the boundary
                    // into the reference mic to avoid jumps on steering changes.
                    for (n, y) in mono.iter_mut().enumerate().take(N - 6).skip(5) {
                        let aligned = (0..4)
                            .map(|m| {
                                let t = n as f32 + beam.delay[m];
                                let i = t.floor() as usize;
                                raw[i][m] + (raw[i + 1][m] - raw[i][m]) * t.fract()
                            })
                            .sum::<f32>();
                        let blend = ((n - 5).min(N - 6 - n) as f32 / 6.).min(1.);
                        *y += blend * ((aligned * 0.25 * self.gain).clamp(-1., 1.) - *y);
                    }
                    return Direction::Solo(i);
                }
            }
        }
        Direction::Unidentified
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
