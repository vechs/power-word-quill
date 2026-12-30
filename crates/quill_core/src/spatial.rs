//! Spatial cues only. No speaker embeddings or enrollment audio.
mod calibration;
pub use calibration::{CalibrationIssue, CalibrationReport};
pub mod placement;
mod room;
mod steering;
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
pub use steering::DirectionCheck;
use steering::{Direction, Steering};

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

/// Live delay-and-sum beamformer with a sparse local overlap recording.
pub struct Array {
    steering: Steering,
    names: Vec<String>,
    sidecar: File,
}
debug_summary!(Array, "directions" => names.len());

impl Array {
    /// Start a local sidecar. Only store calibration delays and names, never the system device ID.
    /// # Errors
    /// Returns an error for invalid calibration or inaccessible storage.
    pub fn start(layout: &Layout, package: &Path) -> io::Result<Self> {
        let steering =
            Steering::new(layout).ok_or_else(|| io::Error::other("Invalid array calibration"))?;
        let header = Header {
            version: 1,
            seats: layout
                .seats
                .iter()
                .zip(&steering.beams)
                .map(|(seat, beam)| (seat.speaker.clone(), beam.delay))
                .collect(),
        };
        let mut sidecar = File::create_new(package.join("recording.spatial"))?;
        serde_json::to_writer(&mut sidecar, &header)?;
        sidecar.write_all(b"\n")?;
        Ok(Self {
            steering,
            names: header.seats.into_iter().map(|(name, _)| name).collect(),
            sidecar,
        })
    }

    /// Clear directional evidence across pauses and input interruptions.
    pub fn reset(&mut self) {
        self.steering.reset();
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
        let mut names = BTreeSet::new();
        match self.steering.process(raw, mono) {
            Direction::Quiet | Direction::Unidentified => {}
            Direction::Solo(i) => {
                names.insert(self.names[i].clone());
            }
            Direction::Overlap(a, b) => {
                names.insert(self.names[a].clone());
                names.insert(self.names[b].clone());
                let mut record = Vec::with_capacity(STRIDE as usize);
                record.extend(offset.to_le_bytes());
                record.extend((a as u32).to_le_bytes());
                record.extend((b as u32).to_le_bytes());
                for v in raw.iter().flatten() {
                    record.extend(
                        (((v * self.steering.gain).clamp(-1., 1.) * 32767.) as i16).to_le_bytes(),
                    );
                }
                self.sidecar.write_all(&record)?;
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
    fn quieter_seat_recovers_without_changing_the_near_seat_or_silence() {
        let mut plan = layout();
        plan.seats[1].calibration.as_mut().expect("seat").rms *= 0.25;
        let mut engine = Steering::new(&plan).expect("valid layout");
        let mut mono = [0.; N];
        let mut levels = [0.; 2];
        for seat in [1, 0] {
            for f in 0..20 {
                let scale = if seat == 1 { 0.25 } else { 1. };
                let raw = voice(seat, f).map(|row| row.map(|v| v * scale));
                let decision = engine.process(&raw, &mut mono);
                if f == 19 {
                    assert!(matches!(decision, Direction::Solo(i) if i == seat));
                    levels[seat] = (mono.iter().map(|x| x * x).sum::<f32>() / N as f32).sqrt();
                }
            }
            assert!(matches!(
                engine.process(&[[0.; 4]; N], &mut mono),
                Direction::Quiet
            ));
            assert!(mono.iter().all(|&x| x == 0.));
        }
        assert!((levels[0] - 0.05).abs() < 0.003);
        assert!((levels[1] - levels[0]).abs() < 0.003);
    }

    #[test]
    fn gain_fades_across_uncertain_frames_without_carrying_the_speaker() {
        let mut plan = layout();
        plan.seats[1].calibration.as_mut().expect("seat").rms *= 0.25;
        let mut engine = Steering::new(&plan).expect("valid layout");
        let mut mono = [0.; N];
        let solo = voice(1, 0).map(|row| row.map(|v| v * 0.25));
        // No difference in arrival times, equally plausible for either seat.
        let unknown = solo.map(|row| [row[0]; 4]);
        let base = unknown
            .iter()
            .map(|v| v[0].abs() * engine.gain)
            .sum::<f32>();
        for _ in 0..10 {
            assert!(matches!(
                engine.process(&solo, &mut mono),
                Direction::Solo(1)
            ));
        }
        let mut previous = 4.;
        for i in 0..9 {
            assert!(matches!(
                engine.process(&unknown, &mut mono),
                Direction::Unidentified
            ));
            let gain = mono.iter().map(|v| v.abs()).sum::<f32>() / base;
            assert!(gain < previous);
            if i == 0 {
                assert!(gain > 3.);
            }
            previous = gain;
        }
        assert!((previous - 1.).abs() < 0.001);
        engine.process(&solo, &mut mono);
        engine.reset();
        assert!(matches!(
            engine.process(&unknown, &mut mono),
            Direction::Unidentified
        ));
        assert!((mono.iter().map(|v| v.abs()).sum::<f32>() - base).abs() < 0.001);
    }

    #[test]
    fn low_calibration_warns_and_loud_onsets_leave_headroom() {
        let mut plan = layout();
        for seat in &mut plan.seats {
            let cal = seat.calibration.as_mut().expect("seat");
            assert!(!cal.low_level());
            cal.rms = 0.0001;
            assert!(cal.low_level());
            assert!((cal.level_db() + 80.).abs() < 0.01);
        }
        let mut engine = Steering::new(&plan).expect("valid layout");
        let mut mono = [0.; N];
        for f in 0..10 {
            let scale = if f == 9 { 1. } else { 0.003 };
            let raw = voice(0, f).map(|row| row.map(|v| v * scale));
            assert!(matches!(
                engine.process(&raw, &mut mono),
                Direction::Solo(0)
            ));
            assert!(mono.iter().all(|x| x.abs() <= 0.981));
        }
        engine.reset();
        let noise = [[0.000001; 4]; N];
        assert!(matches!(
            engine.process(&noise, &mut mono),
            Direction::Quiet
        ));
        assert!(mono
            .iter()
            .all(|x| (x - engine.gain * noise[0][0]).abs() < 1e-8));
    }

    #[test]
    fn solo_check_distinguishes_raw_routing_clipping_motion_and_silence() {
        let mut frames: Vec<_> = (0..150).map(|f| voice(0, f)).collect();
        let report = CalibrationReport::analyse(&frames);
        assert!(report.outcome.is_ok());
        assert_eq!(report.outcome.ok(), Calibration::measure(&frames));
        assert!(report
            .peaks
            .iter()
            .all(|&peak| (0.01..0.15).contains(&peak)));
        assert_eq!(report.clipped_frames, 0);
        for (f, frame) in frames.iter_mut().enumerate().skip(75) {
            *frame = voice(1, f);
        }
        let issue = |frames: &[Frame]| CalibrationReport::analyse(frames).outcome;
        assert_eq!(issue(&frames), Err(CalibrationIssue::Moved));
        frames[75..].fill([[0.; 4]; N]);
        assert_eq!(issue(&frames), Err(CalibrationIssue::Insufficient));
        for frame in &mut frames[..75] {
            frame[0][2] = -1.;
        }
        let clipped = CalibrationReport::analyse(&frames);
        assert_eq!(clipped.clipped_frames, 75);
        assert_eq!(clipped.peaks[2], 1.);
        assert_eq!(clipped.outcome, Err(CalibrationIssue::Insufficient));
        for row in frames.iter_mut().flatten() {
            row[2] = 0.;
        }
        assert_eq!(issue(&frames), Err(CalibrationIssue::Silent(5)));
        for row in frames.iter_mut().flatten() {
            *row = [row[0]; 4];
        }
        assert_eq!(issue(&frames), Err(CalibrationIssue::Duplicated));
    }

    #[test]
    fn disposable_check_matches_live_steering_without_reassigning_the_layout() -> io::Result<()> {
        let mut plan = layout();
        let before = plan.clone();
        let mut frames: Vec<_> = (0..50).map(|f| voice(1, f)).collect();
        frames.extend(vec![[[0.; 4]; N]; 25]);
        frames.extend((0..25).map(|f| voice(0, f)));
        for f in 0..50 {
            let a = voice(0, f);
            let b = voice(1, f);
            frames.push(std::array::from_fn(|n| {
                std::array::from_fn(|m| a[n][m] + b[n][m])
            }));
        }
        let check = DirectionCheck::analyse(&plan, &frames).expect("ready");
        assert_eq!(check.solo, [25, 50]);
        assert_eq!(check.quiet, 25);
        assert_eq!(check.overlap, 48);
        assert_eq!(check.unidentified, 2);
        assert_eq!(plan, before);
        let temp = tempfile::tempdir()?;
        let mut live = Array::start(&plan, temp.path())?;
        let mut solo = [0, 0];
        let mut mixed = 0;
        for (i, frame) in frames.iter().enumerate() {
            let names = live.process(frame, (i * N) as u64, &mut [0.; N])?;
            if names.len() == 1 {
                for (n, seat) in plan.seats.iter().enumerate() {
                    solo[n] += usize::from(names.contains(&seat.speaker));
                }
            }
            mixed += usize::from(names.len() == 2);
        }
        assert_eq!(check.solo, solo);
        assert_eq!(check.overlap, mixed);
        plan.seats[1].calibration = None;
        assert!(DirectionCheck::analyse(&plan, &frames).is_none());
        Ok(())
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
            assert!((mono[120] - a[120][0] * array.steering.gain).abs() < 0.0001);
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
        let original = mix.map(|m| m[0] * array.steering.gain);
        let mut audio = original;
        assert!(!focus(&file, "Robin", 0., &mut audio)?);
        assert!(!focus(&file, "Missing", offset, &mut audio)?);
        assert_eq!(audio, original);
        for (target, expected) in [("Robin", a), ("Taylor", b)] {
            audio = original;
            assert!(focus(&file, target, offset, &mut audio)?);
            let error = |samples: [f32; N]| {
                (16..N - 16)
                    .map(|i| (samples[i] - expected[i][0] * array.steering.gain).powi(2))
                    .sum::<f32>()
            };
            assert!(error(audio) < error(original) * 0.15);
        }
        Ok(())
    }
}

#[cfg(test)]
mod evaluation;
