//! A bounded microphone sample goes straight to memory, never through the recorder.
use super::*;
use std::io::Write;
use std::sync::atomic::{AtomicU32, AtomicUsize};

#[derive(Default)]
pub(crate) struct Progress {
    stopped: AtomicBool,
    frames: AtomicUsize,
}

impl Progress {
    pub(crate) fn cancel(&self) {
        self.stopped.store(true, Ordering::Release);
    }

    pub(crate) fn cancelled(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    pub(super) fn received(&self, frames: usize) {
        self.frames.store(frames, Ordering::Release);
    }

    pub(crate) fn seconds(&self) -> f32 {
        self.frames.load(Ordering::Acquire) as f32 * CHUNK as f32 / RATE as f32
    }
}

#[derive(Default)]
pub(crate) struct Meters {
    peaks: [AtomicU32; 2],
    voiced: [AtomicBool; 2],
    array: Mutex<std::sync::Weak<ArrayPeaks>>,
}

impl Meters {
    // Non-negative float bit patterns sort by magnitude. Reserve zero for
    // "no buffers" so a silent, working device still registers a reading.
    pub(super) fn update(&self, mic: bool, samples: &[f32]) -> f32 {
        let peak = samples.iter().fold(0_f32, |p, s| p.max(s.abs())).min(1.);
        self.peaks[usize::from(!mic)].fetch_max(peak.to_bits() + 1, Ordering::Relaxed);
        peak
    }

    /// Subscribe only to peak values for an already-running table input.
    /// Closing the panel drops the only persistent strong reference.
    pub(crate) fn watch_array(&self) -> Arc<ArrayPeaks> {
        let readings = Arc::new(ArrayPeaks::default());
        if let Ok(mut target) = self.array.lock() {
            *target = Arc::downgrade(&readings);
        }
        readings
    }

    pub(super) fn observe_array(&self, raw: &Frame) {
        // Never wait on the panel while recording. Skip work when it is closed.
        let Some(readings) = self.array.try_lock().ok().and_then(|weak| weak.upgrade()) else {
            return;
        };
        let mut peaks = [0_f32; 4];
        for row in raw {
            for (value, sample) in peaks.iter_mut().zip(row) {
                *value = value.max(sample.abs());
            }
        }
        for (target, peak) in readings.peaks.iter().zip(peaks) {
            target.fetch_max(peak.min(1.).to_bits() + 1, Ordering::Relaxed);
        }
    }

    pub(super) fn observe_gate(&self, mic: bool, active: bool) {
        if active {
            self.voiced[usize::from(!mic)].store(true, Ordering::Relaxed);
        }
    }

    pub(crate) fn read_gate(&self) -> [bool; 2] {
        self.voiced
            .each_ref()
            .map(|flag| flag.swap(false, Ordering::Relaxed))
    }

    pub(crate) fn read(&self) -> [Option<f32>; 2] {
        read_peaks(&self.peaks)
    }
}

#[derive(Default)]
pub(crate) struct ArrayPeaks {
    peaks: [AtomicU32; 4],
}

impl ArrayPeaks {
    pub(crate) fn read(&self) -> [Option<f32>; 4] {
        read_peaks(&self.peaks)
    }
}

fn read_peaks<const N: usize>(peaks: &[AtomicU32; N]) -> [Option<f32>; N] {
    peaks.each_ref().map(|p| {
        p.swap(0, Ordering::Relaxed)
            .checked_sub(1)
            .map(f32::from_bits)
    })
}

pub(crate) struct Sample {
    pcm: Arc<Vec<u8>>,
    pub(crate) peak: f32,
}

pub(crate) struct Audition {
    pub(crate) original: Sample,
    pub(crate) filtered: Option<Sample>,
    pub(crate) voiced_seconds: f32,
}

impl Sample {
    /// Reuse the immutable original for a new comparison without opening the input again.
    pub(crate) fn duplicate(&self) -> Self {
        Self {
            pcm: Arc::clone(&self.pcm),
            peak: self.peak,
        }
    }

    /// Run the same detector on the disposable sample in the background.
    /// There is no Discord reference during this test, so echo removal is unavailable.
    pub(crate) fn audition(self, filters: quill_core::processing::Filters) -> Audition {
        let mut samples = self
            .pcm
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| f32::from(i16::from_le_bytes(*pair)) / f32::from(i16::MAX))
            .collect::<Vec<_>>();
        let mut gate = SpeechGate::default();
        let names = BTreeSet::new();
        let mut voiced = 0;
        for (n, block) in samples.chunks(CHUNK).enumerate() {
            let level = (block.iter().map(|v| v * v).sum::<f32>() / block.len() as f32).sqrt();
            gate.ingest(
                block,
                (n * CHUNK) as f64 / RATE,
                true,
                &names,
                filters.detection_level(level),
                false,
            );
            if gate.last_block_voiced() {
                voiced += block.len();
            }
        }
        let filtered = (filters.high_pass
            || filters.noise_gate
            || filters.normalize
            || filters.automatic_gain)
            .then(|| {
                filters.apply(&mut samples);
                let peak = samples.iter().fold(0.0_f32, |p, v| p.max(v.abs()));
                let pcm = samples
                    .into_iter()
                    .flat_map(|v| ((v * f32::from(i16::MAX)).round() as i16).to_le_bytes())
                    .collect();
                Sample {
                    pcm: Arc::new(pcm),
                    peak,
                }
            });
        Audition {
            original: self,
            filtered,
            voiced_seconds: voiced as f32 / RATE as f32,
        }
    }

    pub(crate) fn play(&self, target: Option<&str>) -> io::Result<Player> {
        self.play_into(&mut playback_command(target)?)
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
    progress: &Progress,
    meters: &Meters,
) -> Option<Sample> {
    if progress.cancelled() {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let _input = AudioInput::open(Source::Microphone, target, tx, None).ok()?;
    collect(
        &rx,
        progress,
        meters,
        Instant::now() + Duration::from_secs(8),
    )
}

fn collect(
    rx: &mpsc::Receiver<Block>,
    progress: &Progress,
    meters: &Meters,
    deadline: Instant,
) -> Option<Sample> {
    const BYTES: usize = 3 * 16_000 * 2;
    let mut pcm = Vec::with_capacity(BYTES);
    let mut peak = 0_f32;
    while pcm.len() < BYTES {
        if progress.cancelled() || Instant::now() >= deadline {
            return None;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(block) => {
                peak = peak.max(meters.update(true, &block.samples));
                progress.received(pcm.len() / (2 * CHUNK) + 1);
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
    fn array_peaks_exist_only_for_the_active_observer_and_leave_frames_intact() {
        let meters = Meters::default();
        let mut raw = [[0.; 4]; CHUNK];
        raw[11] = [-0.7, 0., 0.2, 1.];
        raw[17] = [0.1, 0., -0.4, 0.5];
        let original = raw;
        meters.observe_array(&raw);
        let first = meters.watch_array();
        assert_eq!(first.read(), [None; 4]);
        meters.observe_array(&raw);
        assert_eq!(raw, original);
        assert_eq!(first.read(), [Some(0.7), Some(0.), Some(0.4), Some(1.)]);
        let second = meters.watch_array();
        meters.observe_array(&raw);
        assert_eq!(first.read(), [None; 4]);
        assert_eq!(second.read(), [Some(0.7), Some(0.), Some(0.4), Some(1.)]);
        assert_eq!(meters.read(), [None; 2]);
        drop(second);
        assert!(meters.array.lock().expect("observer").upgrade().is_none());
    }

    #[test]
    fn independent_peaks_distinguish_silence_and_reset_between_reads() {
        let meters = Meters::default();
        meters.observe_gate(true, true);
        meters.observe_gate(true, false);
        assert_eq!(meters.read_gate(), [true, false]);
        meters.observe_gate(false, true);
        assert_eq!(meters.read_gate(), [false, true]);
        assert_eq!(meters.read_gate(), [false, false]);
        meters.update(true, &[0.3, -0.8]);
        meters.update(true, &[0.2]);
        meters.update(false, &[0.]);
        assert_eq!(meters.read(), [Some(0.8), Some(0.)]);
        meters.update(false, &[-0.4]);
        assert_eq!(meters.read(), [None, Some(0.4)]);
        assert_eq!(meters.read(), [None, None]);
    }

    #[test]
    fn audition_counts_detected_frames_and_filters_only_the_disposable_copy() {
        use quill_core::processing::Filters;
        let original = Arc::new(120i16.to_le_bytes().repeat(48_000));
        let sample = Sample {
            pcm: Arc::clone(&original),
            peak: 120. / 32767.,
        };
        let quiet = sample.audition(Filters {
            sensitivity: 50,
            ..Default::default()
        });
        assert!(quiet.filtered.is_none());
        let test = quiet.original.duplicate().audition(Filters {
            sensitivity: 200,
            high_pass: true,
            ..Default::default()
        });
        assert_eq!(test.voiced_seconds, 3.);
        assert!(test.voiced_seconds > quiet.voiced_seconds);
        assert!(Arc::ptr_eq(&test.original.pcm, &quiet.original.pcm));
        assert_eq!(test.original.pcm, original);
        let filtered = test.filtered.expect("filtered sample");
        assert_eq!(filtered.pcm.len(), original.len());
        assert!(filtered.pcm[3200..].iter().all(|b| *b == 0));
        assert_eq!(original.as_ref(), &120i16.to_le_bytes().repeat(48_000));
    }

    #[test]
    fn disposable_pcm_stops_at_three_seconds_and_rejects_incomplete_tests() {
        let (tx, rx) = mpsc::channel();
        let progress = Progress::default();
        let meters = Meters::default();
        let deadline = Instant::now() + Duration::from_secs(5);
        for i in 0..151 {
            tx.send(Block {
                reader: None,
                source: Source::Microphone,
                samples: [if i < 150 { -0.5 } else { 1. }; CHUNK],
                instant: Instant::now(),
                raw: None,
            })
            .expect("test receiver");
        }
        drop(tx);
        assert!(collect(&rx, &progress, &meters, Instant::now()).is_none());
        let test = collect(&rx, &progress, &meters, deadline).expect("three second sample");
        assert_eq!(test.peak, 0.5);
        assert_eq!(test.pcm.len(), 96_000);
        assert_eq!(test.pcm[..2], (-16384_i16).to_le_bytes());
        assert_eq!(progress.seconds(), 3.);
        progress.cancel();
        assert!(collect(&rx, &progress, &meters, deadline).is_none());
        assert_eq!(meters.read(), [Some(0.5), None]);
        let progress = Progress::default();
        assert!(collect(&rx, &progress, &meters, deadline).is_none());
        assert_eq!(progress.seconds(), 0.02);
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
