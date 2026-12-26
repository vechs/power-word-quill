//! A bounded microphone sample goes straight to memory, never through the recorder.
use super::*;
use std::io::Write;
use std::sync::atomic::AtomicU32;

#[derive(Default)]
pub(crate) struct Meters {
    peaks: [AtomicU32; 2],
}

impl Meters {
    // Non-negative float bit patterns sort by magnitude. Reserve zero for
    // "no buffers" so a silent, working device still registers a reading.
    pub(super) fn update(&self, mic: bool, samples: &[f32]) -> f32 {
        let peak = samples.iter().fold(0_f32, |p, s| p.max(s.abs())).min(1.);
        self.peaks[usize::from(!mic)].fetch_max(peak.to_bits() + 1, Ordering::Relaxed);
        peak
    }

    pub(crate) fn read(&self) -> [Option<f32>; 2] {
        self.peaks.each_ref().map(|p| {
            p.swap(0, Ordering::Relaxed)
                .checked_sub(1)
                .map(f32::from_bits)
        })
    }
}

pub(crate) struct Sample {
    pcm: Arc<Vec<u8>>,
    pub(crate) peak: f32,
}

impl Sample {
    pub(crate) fn play(&self, target: Option<&str>) -> io::Result<Player> {
        self.play_into(&mut playback_command(target))
    }

    fn play_into(&self, command: &mut Command) -> io::Result<Player> {
        let mut output = command.stdin(Stdio::piped()).spawn()?;
        let mut pipe = output.stdin.take().expect("audio input piped");
        let pcm = Arc::clone(&self.pcm);
        Ok(Player {
            output,
            decoder: None,
            producer: Some(thread::spawn(move || pipe.write_all(&pcm))),
        })
    }
}

pub(crate) fn test_microphone(
    target: Option<&str>,
    cancel: &AtomicBool,
    meters: &Meters,
) -> Option<Sample> {
    if cancel.load(Ordering::Acquire) {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let _input = AudioInput::open(Source::Microphone, target, tx, None).ok()?;
    collect(&rx, cancel, meters, Instant::now() + Duration::from_secs(8))
}

fn collect(
    rx: &mpsc::Receiver<Block>,
    cancel: &AtomicBool,
    meters: &Meters,
    deadline: Instant,
) -> Option<Sample> {
    const BYTES: usize = 3 * 16_000 * 2;
    let mut pcm = Vec::with_capacity(BYTES);
    let mut peak = 0_f32;
    while pcm.len() < BYTES {
        if cancel.load(Ordering::Acquire) || Instant::now() >= deadline {
            return None;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(block) => {
                peak = peak.max(meters.update(true, &block.samples));
                for sample in block.samples {
                    pcm.extend_from_slice(
                        &((sample * i16::MAX as f32).round() as i16).to_le_bytes(),
                    );
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return None,
        }
    }
    Some(Sample {
        pcm: Arc::new(pcm),
        peak,
    })
}

pub(crate) fn capacity(path: &Path, deferred: bool) -> Option<(u64, u64, u64)> {
    space::preflight(path, deferred)
}

pub(crate) fn model_present(path: &Path, preset: Option<&str>) -> bool {
    let expected = quill_core::models::presets()
        .iter()
        .find(|m| Some(m.name.as_str()) == preset);
    path.metadata().is_ok_and(|meta| {
        meta.is_file() && meta.len() > 0 && expected.is_none_or(|m| m.bytes == meta.len())
    }) && std::fs::File::open(path).is_ok()
}

// Use the installed adapter and driver inventory. Loading gigabytes of
// weights here would undermine Deferred and compete with other GPU users.
#[cfg(feature = "live-whisper")]
pub(crate) fn backends(selection: &str) -> Vec<&'static str> {
    use quill_core::whisper::{Acceleration, available_gpus};
    let selected = whisper_acceleration(selection);
    let mut labels = BTreeSet::new();
    if selected != Acceleration::Cpu {
        for device in available_gpus() {
            if selected == Acceleration::Auto || device.backend == selected {
                labels.insert(device.backend.label());
            }
        }
    }
    if matches!(selected, Acceleration::Auto | Acceleration::Cpu) {
        labels.insert("CPU");
    }
    labels.into_iter().collect()
}

#[cfg(not(feature = "live-whisper"))]
pub(crate) fn backends(_: &str) -> Vec<&'static str> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_peaks_distinguish_silence_and_reset_between_reads() {
        let meters = Meters::default();
        meters.update(true, &[0.3, -0.8]);
        meters.update(true, &[0.2]);
        meters.update(false, &[0.]);
        assert_eq!(meters.read(), [Some(0.8), Some(0.)]);
        meters.update(false, &[-0.4]);
        assert_eq!(meters.read(), [None, Some(0.4)]);
        assert_eq!(meters.read(), [None, None]);
    }

    #[test]
    fn disposable_pcm_stops_at_three_seconds_and_rejects_incomplete_tests() {
        let (tx, rx) = mpsc::channel();
        let cancel = AtomicBool::new(false);
        let meters = Meters::default();
        let deadline = Instant::now() + Duration::from_secs(5);
        for i in 0..151 {
            tx.send(Block {
                source: Source::Microphone,
                samples: [if i < 150 { -0.5 } else { 1. }; CHUNK],
                instant: Instant::now(),
                raw: None,
            })
            .expect("test receiver");
        }
        drop(tx);
        assert!(collect(&rx, &cancel, &meters, Instant::now()).is_none());
        let test = collect(&rx, &cancel, &meters, deadline).expect("three second sample");
        assert_eq!(test.peak, 0.5);
        assert_eq!(test.pcm.len(), 96_000);
        assert_eq!(test.pcm[..2], (-16384_i16).to_le_bytes());
        cancel.store(true, Ordering::Release);
        assert!(collect(&rx, &cancel, &meters, deadline).is_none());
        assert_eq!(meters.read(), [Some(0.5), None]);
        cancel.store(false, Ordering::Release);
        assert!(collect(&rx, &cancel, &meters, deadline).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn listen_again_streams_the_same_pcm_without_an_audio_device() -> io::Result<()> {
        let sample = Sample {
            pcm: Arc::new(1024_i16.to_le_bytes().repeat(48_000)),
            peak: 0.03125,
        };
        for _ in 0..2 {
            let mut player = sample.play_into(Command::new("cat").stdout(Stdio::piped()))?;
            let mut bytes = Vec::new();
            player
                .output
                .stdout
                .take()
                .expect("test pipe")
                .read_to_end(&mut bytes)?;
            let limit = Instant::now() + Duration::from_secs(5);
            while !player.finished()? {
                assert!(Instant::now() < limit);
                thread::sleep(Duration::from_millis(1));
            }
            assert_eq!(bytes, *sample.pcm);
        }
        Ok(())
    }

    #[test]
    fn checks_selected_model_and_storage_without_creating_a_session() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("model.bin");
        assert!(!model_present(&path, None));
        std::fs::write(&path, [])?;
        assert!(!model_present(&path, None));
        std::fs::write(&path, b"synthetic")?;
        assert!(model_present(&path, None));
        assert!(!model_present(
            &path,
            Some(&quill_core::models::presets()[0].name)
        ));
        let (_, call, solo) = capacity(dir.path(), false).expect("local volume");
        assert!(solo >= call);
        assert_eq!(dir.path().read_dir()?.count(), 1);
        Ok(())
    }
}
