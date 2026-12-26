//! Deterministic plane-wave fixture, independent of devices and model files.
//! This is a DSP regression check, not a measurement of the physical array.
use super::*;

// A hypothetical square with four-centimetre edges. Delays follow seat
// bearings. The hardware path must calibrate its own geometry.
fn delays(mic: [f32; 2], point: [f32; 2]) -> [f32; 4] {
    let x = mic[0] - point[0];
    let y = mic[1] - point[1];
    [0., x, x + y, y].map(|d| d * 4. * 16_000. / (34_300. * x.hypot(y)))
}

fn tone(side: usize, frame: usize, delay: [f32; 4]) -> Frame {
    std::array::from_fn(|n| {
        delay.map(|d| {
            (0..6)
                .map(|j| {
                    let bin = (12 + side * 29 + 4 * j) as f32;
                    (TAU * bin * (n as f32 - d) / N as f32 + (frame + j * j) as f32).sin() * 0.018
                })
                .sum()
        })
    })
}

#[derive(Default)]
struct ErrorPower {
    raw: f64,
    processed: f64,
}

impl ErrorPower {
    fn accumulate(&mut self, raw: &[f32], processed: &[f32], target: &[f32]) {
        for ((input, output), expected) in raw.iter().zip(processed).zip(target) {
            self.raw += f64::from(input - expected).powi(2);
            self.processed += f64::from(output - expected).powi(2);
        }
    }
    fn improvement(&self) -> f64 {
        10. * (self.raw / self.processed).log10()
    }
}

#[test]
fn synthetic_array_evaluation() -> io::Result<()> {
    let mut plan = Layout {
        room: Room::default(),
        device: "fixture".into(),
        outline: vec![
            [110., 60.],
            [350., 40.],
            [395., 95.],
            [370., 215.],
            [270., 215.],
            [270., 185.],
            [110., 185.],
        ],
        blocked: vec![],
        mic: [195., 105.],
        seats: vec![],
    };
    let names = ["Robin".to_owned(), "Taylor".to_owned()];
    let points = [[85., 90.], [410., 175.]];
    let arrival = points.map(|p| delays(plan.mic, p));
    for i in 0..2 {
        let frames: Vec<_> = (0..150).map(|f| tone(i, f, arrival[i])).collect();
        plan.seats.push(Seat {
            speaker: names[i].clone(),
            point: points[i],
            calibration: Calibration::measure(&frames),
        });
    }
    assert!(plan.ready("fixture", &names));
    let temp = tempfile::tempdir()?;
    let mut array = Array::start(&plan, temp.path())?;
    let mut frame = 0_usize;
    let mut beam = ErrorPower::default();
    let mut solo = [0; 2];
    let mut unknown = 0;
    let mut random = 0x2f92_u32;
    let mut mono = [0.; N];
    // Alternating hard resets model steering after an input reconnect.
    for turn in 0..6 {
        let i = turn % 2;
        array.reset();
        for _ in 0..25 {
            let signal = tone(i, frame, arrival[i]);
            let bleed = tone(1 - i, frame, arrival[1 - i]);
            let raw: Frame = std::array::from_fn(|n| {
                std::array::from_fn(|m| {
                    random = random.wrapping_mul(1664525).wrapping_add(1013904223);
                    let noise = (random as f32 / u32::MAX as f32 - 0.5) * 0.018;
                    signal[n][m] + 0.05 * bleed[n][m] + noise
                })
            });
            let found = array.process(&raw, (frame * N) as u64, &mut mono)?;
            if found.is_empty() {
                unknown += 1;
            }
            if found.len() == 1 && found.contains(&names[i]) {
                solo[i] += 1;
            }
            beam.accumulate(
                &raw.map(|r| r[0] * array.steering.gain),
                &mono,
                &signal.map(|r| r[0] * array.steering.gain),
            );
            frame += 1;
        }
    }
    assert!(array
        .process(&[[0.; 4]; N], (frame * N) as u64, &mut mono)?
        .is_empty());
    frame += 1;
    let start = frame as f64 * N as f64 / 16_000.;
    let mut reference = [Vec::new(), Vec::new()];
    let mut original = Vec::new();
    let mut overlap = 0;
    for _ in 0..100 {
        let a = tone(0, frame, arrival[0]);
        let b = tone(1, frame, arrival[1]);
        let raw = std::array::from_fn(|n| std::array::from_fn(|m| a[n][m] + b[n][m]));
        let found = array.process(&raw, (frame * N) as u64, &mut mono)?;
        if found.len() == 2 {
            overlap += 1;
        }
        reference[0].extend(a.map(|r| r[0] * array.steering.gain));
        reference[1].extend(b.map(|r| r[0] * array.steering.gain));
        original.extend(mono);
        frame += 1;
    }
    drop(array);
    let file = temp.path().join("recording.microphone.wav");
    let mut focused = original.clone();
    assert!(!focus(&file, "Unknown", start, &mut focused)?);
    assert_eq!(focused, original);
    let mut separation = [0.; 2];
    for i in 0..2 {
        focused.copy_from_slice(&original);
        assert!(focus(&file, &names[i], start, &mut focused)?);
        let mut metric = ErrorPower::default();
        metric.accumulate(&original, &focused, &reference[i]);
        separation[i] = metric.improvement();
    }
    println!("Synthetic array | solo {solo:?}/75 each, unknown {unknown}/150, beam error reduction {:.2} dB, overlap {overlap}/100, focus error reduction {:.2} / {:.2} dB",beam.improvement(),separation[0],separation[1]);
    assert!(solo.iter().all(|n| *n >= 70) && solo.iter().sum::<usize>() + unknown == 150);
    assert!(beam.improvement() > 0.);
    assert!(overlap >= 95 && separation.into_iter().all(|db| db > 3.));
    Ok(())
}
