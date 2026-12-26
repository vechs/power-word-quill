//! Spatial cues only. No speaker embeddings or enrollment audio.
pub mod placement;
mod room;
pub use room::{Room, SizeError};
use rustfft::{num_complex::Complex32 as C, Fft, FftPlanner};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    f32::consts::TAU,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::{Arc, LazyLock},
};

/// 20 ms of synchronous raw XVF3800 channels 3–6 at 16 kHz.
pub type Frame = [[f32; 4]; N];
const N: usize = 320;
const BAND: std::ops::Range<usize> = 10..81;
type Spectrum = [[C; N]; 4];

/// Campaign-local plan in centimetres. The outline is for placement, never a seat constraint.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    /// Physical bounds and placement grid. Older maps used a fixed 6 × 3 m room.
    #[serde(default)]
    pub room: Room,
    /// Explicit system input identifier.
    pub device: String,
    /// Table vertices.
    pub outline: Vec<[f32; 2]>,
    /// Excluded rectangles as pairs of opposite corners.
    #[serde(default)]
    pub blocked: Vec<[[f32; 2]; 2]>,
    /// Array centre.
    pub mic: [f32; 2],
    /// Occupied seats only.
    pub seats: Vec<Seat>,
}
debug_summary!(Layout, "seats" => seats.len());

/// One listening direction.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct Seat {
    /// Position in plan coordinates.
    pub point: [f32; 2],
    /// Canonical campaign member.
    pub speaker: String,
    /// Invalidated by moving this seat or the array.
    pub calibration: Option<Calibration>,
}
debug_summary!(Seat, "point" => point);

/// Arrival times relative to the first microphone, in fractional samples.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Calibration {
    delay: [f32; 4],
    rms: f32,
}

/// First blocking table setup issue. Seat indices are zero-based and contain no roster data.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetupIssue {
    /// No explicit matching input.
    Device,
    /// The plan has no listening directions.
    NoSeats,
    /// Assign a current campaign member.
    Speaker(usize),
    /// Two seats have the same speaker.
    Duplicate(usize, usize),
    /// Move the seat away from the array.
    Near(usize),
    /// The planned directions are too close.
    Angle(usize, usize),
    /// Missing or invalid calibration.
    Calibration(usize),
    /// Measured delays are indistinguishable even if planned bearings differ.
    Similar(usize, usize),
}

/// Minimum distance in centimetres between the array and an occupied seat.
pub const MIN_SEAT_DISTANCE: f32 = 10.;

impl Layout {
    /// Validate input, membership, unique assignments and distinct bearings before starting.
    pub fn ready(&self, device: &str, roster: &[String]) -> bool {
        self.setup_issue(device, roster).is_none()
    }

    /// Check geometry before asking players to calibrate an unusable layout.
    pub fn setup_issue(&self, device: &str, roster: &[String]) -> Option<SetupIssue> {
        if device.is_empty() || self.device != device {
            return Some(SetupIssue::Device);
        }
        if self.seats.is_empty() {
            return Some(SetupIssue::NoSeats);
        }
        let bearing = |p: [f32; 2]| (p[1] - self.mic[1]).atan2(p[0] - self.mic[0]);
        for (i, seat) in self.seats.iter().enumerate() {
            if seat.speaker.is_empty() || !roster.contains(&seat.speaker) {
                return Some(SetupIssue::Speaker(i));
            }
            let range = (seat.point[0] - self.mic[0]).hypot(seat.point[1] - self.mic[1]);
            if !range.is_finite() || range < MIN_SEAT_DISTANCE {
                return Some(SetupIssue::Near(i));
            }
            for (j, other) in self.seats[..i].iter().enumerate() {
                if seat.speaker == other.speaker {
                    return Some(SetupIssue::Duplicate(j, i));
                }
                if (bearing(seat.point) - bearing(other.point)).cos()
                    > placement::MIN_DEGREES.to_radians().cos()
                {
                    return Some(SetupIssue::Angle(j, i));
                }
            }
        }
        for (i, seat) in self.seats.iter().enumerate() {
            let Some(a) = seat.calibration.filter(|c| c.valid()) else {
                return Some(SetupIssue::Calibration(i));
            };
            for (j, other) in self.seats[..i].iter().enumerate() {
                if other
                    .calibration
                    .is_some_and(|b| distance(a.delay, b.delay) <= 0.48)
                {
                    return Some(SetupIssue::Similar(j, i));
                }
            }
        }
        None
    }
}

fn distance(a: [f32; 4], b: [f32; 4]) -> f32 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y).powi(2))
        .sum::<f32>()
        .sqrt()
}

fn rotation(bin: usize, delay: f32) -> C {
    C::from_polar(1., TAU * bin as f32 * delay / N as f32)
}

static HANN: LazyLock<[f32; N]> =
    LazyLock::new(|| std::array::from_fn(|i| 0.5 - 0.5 * (TAU * i as f32 / N as f32).cos()));

fn spectrum(fft: &dyn Fft<f32>, raw: &Frame) -> Spectrum {
    std::array::from_fn(|m| {
        let mut channel = std::array::from_fn(|i| C::new(raw[i][m] * HANN[i], 0.));
        fft.process(&mut channel);
        channel
    })
}

impl Calibration {
    fn valid(self) -> bool {
        (0.00005..0.95).contains(&self.rms)
            && self.delay[0] == 0.
            && self.delay.iter().all(|d| d.abs() <= 5.)
            && distance(self.delay, [0.; 4]) > 0.35
    }

    /// Estimate time differences from two independent halves of a solo sound check.
    /// Reject silence, duplicate channels, weak coherence and moving sources.
    pub fn measure(frames: &[Frame]) -> Option<Self> {
        if frames.len() < 20 {
            return None;
        }
        let fft = FftPlanner::new().plan_fft_forward(N);
        let half = |frames: &[Frame]| {
            let mut cross = [[C::default(); N]; 4];
            let mut levels = Vec::new();
            for frame in frames {
                let rms = (frame.iter().map(|x| x[0] * x[0]).sum::<f32>() / N as f32).sqrt();
                if rms < 0.00005 || frame.iter().flatten().any(|x| x.abs() >= 0.999) {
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
                return None;
            }
            levels.sort_by(f32::total_cmp);
            let mut delay = [0.; 4];
            for m in 1..4 {
                let weight = BAND.map(|k| cross[m][k].norm()).sum::<f32>();
                if weight < levels.len() as f32 * 2. {
                    return None;
                }
                let (d, score) = (-50..=50)
                    .map(|i| {
                        let d = i as f32 / 10.;
                        (
                            d,
                            BAND.map(|k| (cross[m][k] * rotation(k, d)).re).sum::<f32>() / weight,
                        )
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))?;
                if score < 0.74 {
                    return None;
                }
                delay[m] = d;
            }
            let result = Self {
                delay,
                rms: levels[levels.len() * 3 / 4],
            };
            result.valid().then_some(result)
        };
        let (first, last) = frames.split_at(frames.len() / 2);
        let (a, b) = (half(first)?, half(last)?);
        (distance(a.delay, b.delay) < 0.7).then(|| Self {
            delay: std::array::from_fn(|i| (a.delay[i] + b.delay[i]) / 2.),
            rms: (a.rms + b.rms) / 2.,
        })
    }
}

struct Beam {
    name: String,
    delay: [f32; 4],
    phase: Vec<[C; 4]>,
    votes: f32,
}

/// Live delay-and-sum beamformer with a sparse local overlap recording.
pub struct Array {
    fft: Arc<dyn Fft<f32>>,
    beams: Vec<Beam>,
    gain: f32,
    sidecar: File,
    previous: Option<(usize, usize)>,
    streak: u8,
}
debug_summary!(Array, "directions" => beams.len());

impl Array {
    /// Start a local sidecar. Only store calibration delays and names, never the system device ID.
    /// # Errors
    /// Returns an error for invalid calibration or inaccessible storage.
    pub fn start(layout: &Layout, package: &Path) -> io::Result<Self> {
        let mut level = 0_f32;
        let mut beams = Vec::new();
        for seat in &layout.seats {
            let cal = seat
                .calibration
                .filter(|a| a.valid())
                .ok_or_else(|| io::Error::other("Invalid array calibration"))?;
            level = level.max(cal.rms);
            beams.push(Beam {
                name: seat.speaker.clone(),
                delay: cal.delay,
                phase: (0..BAND.end)
                    .map(|k| cal.delay.map(|d| rotation(k, d)))
                    .collect(),
                votes: 0.,
            });
        }
        let gain = (0.05 / level).clamp(1., 128.);
        let header = Header {
            version: 1,
            seats: beams.iter().map(|b| (b.name.clone(), b.delay)).collect(),
        };
        let mut sidecar = File::create_new(package.join("recording.spatial"))?;
        serde_json::to_writer(&mut sidecar, &header)?;
        sidecar.write_all(b"\n")?;
        Ok(Self {
            fft: FftPlanner::new().plan_fft_forward(N),
            beams,
            gain,
            sidecar,
            previous: None,
            streak: 0,
        })
    }

    /// Clear directional evidence across pauses and input interruptions.
    pub fn reset(&mut self) {
        for b in &mut self.beams {
            b.votes = 0.;
        }
        self.previous = None;
        self.streak = 0;
    }

    /// Steer towards the best-supported seat. Keep both voices audible during overlap.
    /// # Errors
    /// Propagates sidecar write failures to the capture worker.
    pub fn process(
        &mut self,
        raw: &Frame,
        offset: u64,
        mono: &mut [f32; N],
    ) -> io::Result<BTreeSet<String>> {
        for (y, x) in mono.iter_mut().zip(raw) {
            *y = (x[0] * self.gain).clamp(-1., 1.);
        }
        let rms = (mono.iter().map(|y| y * y).sum::<f32>() / N as f32).sqrt();
        if rms < 0.003 {
            self.reset();
            return Ok(BTreeSet::new());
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
        let mut names = BTreeSet::new();
        if ranked.len() == 2 {
            let pair = (ranked[0], ranked[1]);
            self.streak = if self.previous == Some(pair) {
                self.streak.saturating_add(1)
            } else {
                1
            };
            self.previous = Some(pair);
            if self.streak >= 3 {
                for &i in &ranked {
                    names.insert(self.beams[i].name.clone());
                }
                let mut record = Vec::with_capacity(STRIDE as usize);
                record.extend(offset.to_le_bytes());
                record.extend((pair.0 as u32).to_le_bytes());
                record.extend((pair.1 as u32).to_le_bytes());
                for v in raw.iter().flatten() {
                    record.extend((((v * self.gain).clamp(-1., 1.) * 32767.) as i16).to_le_bytes());
                }
                self.sidecar.write_all(&record)?;
            }
        } else {
            self.previous = None;
            if let [i] = ranked[..] {
                let beam = &self.beams[i];
                if beam.votes > 0.28 {
                    names.insert(beam.name.clone());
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
                }
            }
        }
        Ok(names)
    }
}

// One JSON header line, then fixed-size records for binary search even in
// recovered sessions. LE sample index, two seat indices, interleaved i16 PCM.
#[derive(Serialize, Deserialize)]
struct Header {
    version: u8,
    seats: Vec<(String, [f32; 4])>,
}
const STRIDE: u64 = 16 + N as u64 * 8;

/// Suppress the other calibrated direction only in overlapping frames of the requested row.
/// # Errors
/// Reports malformed or unreadable local recording data. Missing sidecars are normal.
pub fn focus(path: &Path, speaker: &str, offset: f64, audio: &mut [f32]) -> io::Result<bool> {
    use std::io::BufRead;
    let file = match File::open(path.with_file_name("recording.spatial")) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    let size = file.metadata()?.len();
    let mut reader = io::BufReader::new(file);
    let mut header = String::new();
    reader.by_ref().take(65536).read_line(&mut header)?;
    let Header { version, seats } = serde_json::from_str(&header)?;
    if version != 1
        || !header.ends_with('\n')
        || seats
            .iter()
            .any(|(_, delays)| delays.iter().any(|d| d.abs() > 5.))
    {
        return Err(io::Error::other("Invalid spatial recording"));
    }
    let Some(target) = seats.iter().position(|(name, _)| name == speaker) else {
        return Ok(false);
    };
    let start = (offset * 16000.).round() as u64;
    let base = header.len() as u64;
    let count = size.saturating_sub(base) / STRIDE;
    let mut low = 0;
    let mut high = count;
    let mut bytes = [0; 8];
    while low < high {
        let mid = (low + high) / 2;
        reader.seek(SeekFrom::Start(base + mid * STRIDE))?;
        reader.read_exact(&mut bytes)?;
        if u64::from_le_bytes(bytes).saturating_add(N as u64) <= start {
            low = mid + 1;
        } else {
            high = mid;
        }
    }
    reader.seek(SeekFrom::Start(base + low * STRIDE))?;
    let mut planner = FftPlanner::new();
    let fft = planner.plan_fft_forward(N);
    let ifft = planner.plan_fft_inverse(N);
    let mut changed = false;
    for _ in low..count {
        reader.read_exact(&mut bytes)?;
        let sample = u64::from_le_bytes(bytes);
        if sample >= start.saturating_add(audio.len() as u64) {
            break;
        }
        let mut ids = [[0; 4]; 2];
        for id in &mut ids {
            reader.read_exact(id)?;
        }
        let [a, b] = ids.map(|x| u32::from_le_bytes(x) as usize);
        let mut raw = [0; N * 8];
        reader.read_exact(&mut raw)?;
        if a != target && b != target {
            continue;
        }
        let Some((_, other)) = seats.get(if a == target { b } else { a }) else {
            continue;
        };
        let channels: Spectrum = std::array::from_fn(|m| {
            let mut data = std::array::from_fn(|i| {
                let at = i * 8 + m * 2;
                C::new(
                    f32::from(i16::from_le_bytes([raw[at], raw[at + 1]])) / 32768.,
                    0.,
                )
            });
            fft.process(&mut data);
            data
        });
        // Regularized two-direction least squares. When the steering vectors
        // coincide (especially at DC), retain the ordinary target beam.
        let mut output = [C::default(); N];
        for k in 0..=N / 2 {
            let mut t = C::default();
            let mut u = C::default();
            let mut cross = C::default();
            for m in 0..4 {
                let w = rotation(k, seats[target].1[m]);
                let v = rotation(k, other[m]);
                t += channels[m][k] * w / 4.;
                u += channels[m][k] * v / 4.;
                cross += w * v.conj() / 4.;
            }
            output[k] = (t * 1.05 - cross * u) / (1.05 - cross.norm_sqr());
            if k > 0 {
                output[N - k] = output[k].conj();
            }
        }
        ifft.process(&mut output);
        for (i, value) in output.iter().enumerate() {
            if let Some(y) = (sample + i as u64)
                .checked_sub(start)
                .and_then(|at| audio.get_mut(at as usize))
            {
                let blend = (i.min(N - 1 - i) as f32 / 16.).min(1.);
                *y += blend * ((value.re / N as f32).clamp(-1., 1.) - *y);
                changed = true;
            }
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Non-overlapping synthetic harmonics with known per-element delays.
    fn voice(side: usize, frame: usize) -> Frame {
        let offsets = [[0., 2., 2., 0.], [0., -2., -2., 0.]];
        std::array::from_fn(|i| {
            std::array::from_fn(|m| {
                (0..6)
                    .map(|j| {
                        let bin = (12 + side * 29 + 4 * j) as f32;
                        (TAU * bin * (i as f32 - offsets[side][m]) / N as f32
                            + (j * j + frame) as f32)
                            .sin()
                            * 0.018
                    })
                    .sum()
            })
        })
    }

    fn layout() -> Layout {
        Layout {
            room: Default::default(),
            device: "usb".into(),
            mic: [240., 85.],
            outline: vec![],
            blocked: vec![],
            seats: (0..2)
                .map(|i| Seat {
                    point: [[90., 100.], [420., 170.]][i],
                    speaker: ["Robin", "Taylor"][i].into(),
                    calibration: Calibration::measure(
                        &(0..24).map(|f| voice(i, f)).collect::<Vec<_>>(),
                    ),
                })
                .collect(),
        }
    }

    #[test]
    fn setup_identifies_affected_seats_before_asking_for_calibration() {
        let names = ["Robin".into(), "Taylor".into()];
        let mut plan = layout();
        let issue = |l: &Layout| l.setup_issue("usb", &names);
        assert_eq!(issue(&plan), None);
        assert_eq!(plan.setup_issue("", &names), Some(SetupIssue::Device));
        plan.seats[1].calibration = plan.seats[0].calibration;
        assert_eq!(issue(&plan), Some(SetupIssue::Similar(0, 1)));
        plan.seats[0].calibration = None;
        assert_eq!(issue(&plan), Some(SetupIssue::Calibration(0)));
        plan.seats[1].point = [10., 109.];
        assert_eq!(issue(&plan), Some(SetupIssue::Angle(0, 1)));
        plan.seats[1].speaker.clone_from(&names[0]);
        assert_eq!(issue(&plan), Some(SetupIssue::Duplicate(0, 1)));
        plan.seats[1].point = plan.mic;
        assert_eq!(issue(&plan), Some(SetupIssue::Near(1)));
        plan.seats[1].point = [f32::NAN, 20.];
        assert_eq!(issue(&plan), Some(SetupIssue::Near(1)));
        plan.seats[1].speaker.clear();
        assert_eq!(issue(&plan), Some(SetupIssue::Speaker(1)));
        plan.seats.clear();
        assert_eq!(issue(&plan), Some(SetupIssue::NoSeats));
    }

    #[test]
    fn rejects_unusable_checks_and_ambiguous_seats() {
        assert!(Calibration::measure(&vec![[[0.; 4]; N]; 24]).is_none());
        let duplicate = voice(0, 0).map(|x| [x[0]; 4]);
        assert!(Calibration::measure(&vec![duplicate; 24]).is_none());
        let mut l = layout();
        let names = ["Robin".into(), "Taylor".into()];
        assert!(l.ready("usb", &names));
        assert!(!l.ready("usb", &names[..1]));
        assert!(!l.ready("another", &names));
        l.seats[1].point = [10., 109.];
        assert!(!l.ready("usb", &names));
        l.seats[1].point = [500., 200.];
        l.seats[1].calibration = l.seats[0].calibration;
        assert!(!l.ready("usb", &names));
    }

    #[test]
    fn steers_and_focuses_only_matching_overlap_at_compacted_offset() -> io::Result<()> {
        let temp = tempfile::tempdir()?;
        let file = temp.path().join("recording.microphone.wav");
        let mut array = Array::start(&layout(), temp.path())?;
        let mut mono = [0.; N];
        let a = voice(0, 0);
        let b = voice(1, 0);
        let mix = std::array::from_fn(|n| std::array::from_fn(|m| a[n][m] + b[n][m]));
        for frame in 0..5 {
            let names = array.process(&a, frame * N as u64, &mut mono)?;
            assert_eq!(names, BTreeSet::from(["Robin".into()]));
            assert!((mono[120] - a[120][0] * array.gain).abs() < 0.0001);
        }
        let path = temp.path().join("recording.spatial");
        let header = path.metadata()?.len();
        assert!(header < STRIDE);
        array.reset();
        let base = 16000 * 60 * 60 * 12_u64;
        for i in 0..10 {
            let names = array.process(&mix, base + i * N as u64, &mut mono)?;
            if i >= 3 {
                assert_eq!(names.len(), 2);
            }
        }
        assert!(path.metadata()?.len() > header);
        assert!(array
            .process(&[[0.; 4]; N], base + 10 * N as u64, &mut mono)?
            .is_empty());
        let offset = (base + 8 * N as u64) as f64 / 16000.;
        let original = mix.map(|m| m[0] * array.gain);
        let mut audio = original;
        assert!(!focus(&file, "Robin", 0., &mut audio)?);
        assert!(!focus(&file, "Missing", offset, &mut audio)?);
        assert_eq!(audio, original);
        for (target, expected) in [("Robin", a), ("Taylor", b)] {
            audio = original;
            assert!(focus(&file, target, offset, &mut audio)?);
            let error = |samples: [f32; N]| {
                (16..N - 16)
                    .map(|i| (samples[i] - expected[i][0] * array.gain).powi(2))
                    .sum::<f32>()
            };
            assert!(error(audio) < error(original) * 0.15);
        }
        Ok(())
    }
}

#[cfg(test)]
mod evaluation;
