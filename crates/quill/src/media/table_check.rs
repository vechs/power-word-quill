//! Bounded, disposable table checks. Only measurements cross the worker boundary.
use super::*;
use quill_core::spatial::{CalibrationReport, DirectionCheck};
use std::sync::atomic::AtomicUsize;

const FRAMES: usize = 150;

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

    pub(crate) fn seconds(&self) -> f32 {
        self.frames.load(Ordering::Acquire) as f32 * CHUNK as f32 / RATE as f32
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Failure {
    Open,
    Interrupted,
    Cancelled,
}

#[derive(Debug, PartialEq)]
pub(crate) enum Measurement {
    Calibration(CalibrationReport),
    Verification(DirectionCheck),
}

/// Read three seconds from the explicit array and close it before analysing.
///
/// # Errors
/// Returns an input failure or cancellation. Partial samples never calibrate a seat.
pub(crate) fn run(
    device: &str,
    progress: &Progress,
    verify: Option<&Layout>,
) -> Result<Measurement, Failure> {
    if progress.cancelled() {
        return Err(Failure::Cancelled);
    }
    if device.is_empty() || verify.is_some_and(|layout| layout.device != device) {
        return Err(Failure::Open);
    }
    let (send, recv) = mpsc::channel();
    let input =
        AudioInput::open(Source::Array, Some(device), send, None).map_err(|_| Failure::Open)?;
    let frames = collect(&recv, progress, Instant::now() + Duration::from_secs(8))?;
    drop(input);
    if progress.cancelled() {
        return Err(Failure::Cancelled);
    }
    if let Some(layout) = verify {
        let check = DirectionCheck::analyse(layout, &frames).ok_or(Failure::Interrupted)?;
        Ok(Measurement::Verification(check))
    } else {
        Ok(Measurement::Calibration(CalibrationReport::analyse(
            &frames,
        )))
    }
}

fn collect(
    recv: &mpsc::Receiver<Block>,
    progress: &Progress,
    deadline: Instant,
) -> Result<Vec<Frame>, Failure> {
    let mut frames = Vec::with_capacity(FRAMES);
    while frames.len() < FRAMES {
        if progress.cancelled() {
            return Err(Failure::Cancelled);
        }
        if Instant::now() >= deadline {
            return Err(Failure::Interrupted);
        }
        match recv.recv_timeout(Duration::from_millis(80)) {
            Ok(block) => {
                frames.push(*block.raw.ok_or(Failure::Interrupted)?);
                progress.frames.store(frames.len(), Ordering::Release);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Failure::Interrupted),
        }
    }
    Ok(frames)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block() -> Block {
        let mut usb = vec![0_u8; CHUNK * 24];
        for frame in usb.as_chunks_mut::<24>().0 {
            for (i, word) in frame.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                word.copy_from_slice(&((i + 1) as f32 / 10.).to_le_bytes());
            }
        }
        Block {
            source: Source::Array,
            instant: Instant::now(),
            samples: [0.; CHUNK],
            raw: Some(array_frame(&usb)),
        }
    }

    #[test]
    fn captures_only_three_seconds_of_raw_usb_channels_in_order() {
        let (send, recv) = mpsc::channel();
        let progress = Progress::default();
        for _ in 0..=FRAMES {
            send.send(block()).expect("send fixture");
        }
        let frames =
            collect(&recv, &progress, Instant::now() + Duration::from_secs(2)).expect("complete");
        assert_eq!(progress.seconds(), 3.);
        assert_eq!(frames.len(), 150);
        assert!(
            frames
                .iter()
                .flatten()
                .all(|row| *row == [0.3, 0.4, 0.5, 0.6])
        );
        assert!(recv.try_recv().is_ok());
    }

    #[test]
    fn disconnected_cancelled_and_timed_out_probes_discard_partial_samples() {
        let (send, recv) = mpsc::channel();
        let progress = Progress::default();
        send.send(block()).expect("send fixture");
        drop(send);
        assert!(matches!(
            collect(&recv, &progress, Instant::now() + Duration::from_secs(2)),
            Err(Failure::Interrupted)
        ));
        assert_eq!(progress.seconds(), 0.02);
        assert!(matches!(
            collect(&recv, &progress, Instant::now()),
            Err(Failure::Interrupted)
        ));
        progress.cancel();
        assert!(matches!(
            collect(&recv, &progress, Instant::now()),
            Err(Failure::Cancelled)
        ));
        assert_eq!(run("", &progress, None), Err(Failure::Cancelled));
        assert_eq!(run("", &Progress::default(), None), Err(Failure::Open));
    }
}
