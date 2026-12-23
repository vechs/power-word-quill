//! One consent-bound ScreenCaptureKit stream per desktop. The native side
//! only holds numeric generations, never pointers to Rust tasks or sessions.
use crate::visual::{HEIGHT, WIDTH};
use std::{
    future::{Future, poll_fn},
    io,
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    task::Poll,
};
use tokio::sync::oneshot;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
type Callback = unsafe extern "C" fn(u64, u64, i32, *const u8, usize);

// SAFETY: Signatures match platform/macos/MacCapture.swift. The query
// takes no arguments and the scalar controls validate stream IDs in Swift.
#[allow(unsafe_code)]
unsafe extern "C" {
    safe fn pwq_has_picker() -> bool;
    fn pwq_choose_discord(id: u64, width: usize, height: usize, callback: Callback);
    safe fn pwq_stop_discord(id: u64);
    safe fn pwq_discord_audio(id: u64, subscription: u64);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CaptureSource {
    Picker,
    FindDiscord,
    Window(u64),
    Application(u64),
}

impl CaptureSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Picker => crate::i18n::tr("Choose Discord window or app…"),
            Self::FindDiscord => crate::i18n::tr("Find Discord"),
            Self::Window(_) => crate::i18n::tr("Discord window"),
            Self::Application(_) => crate::i18n::tr("Discord app"),
        }
    }

    pub fn id(self) -> Option<u64> {
        match self {
            Self::Window(id) | Self::Application(id) => Some(id),
            _ => None,
        }
    }
}

type Samples = Box<dyn FnMut(&[u8]) + Send>;
struct Subscription {
    id: u64,
    ready: Option<Box<dyn FnOnce() + Send>>,
    samples: Samples,
}

struct Share {
    id: u64,
    opening: Option<oneshot::Sender<Result<CaptureSource>>>,
    ended: Option<oneshot::Sender<Result<()>>>,
    frames: mpsc::SyncSender<Vec<u8>>,
    audio: Option<Subscription>,
}

static ACTIVE: Mutex<Option<Share>> = Mutex::new(None);
static GENERATION: AtomicU64 = AtomicU64::new(1);

/// Matches Event in platform/macos/MacCapture.swift. Swift calls synchronously with
/// borrowed bytes. Never retain them or block the media queues waiting for OCR.
///
/// # Safety
/// For nonempty events Swift must supply a readable buffer of at least
/// `count` bytes that remains valid until this callback returns.
#[allow(unsafe_code)]
unsafe extern "C" fn receive(
    id: u64,
    subscription: u64,
    event: i32,
    data: *const u8,
    count: usize,
) {
    let Ok(mut slot) = ACTIVE.lock() else { return };
    let Some(share) = slot.as_mut().filter(|share| share.id == id) else {
        return;
    };
    if count > WIDTH * HEIGHT * 3 || (count != 0 && data.is_null()) {
        return;
    }
    let bytes = if count == 0 {
        &[]
    } else {
        // SAFETY: the native callback keeps its buffer alive for this call.
        unsafe { std::slice::from_raw_parts(data, count) }
    };
    if share.receive(subscription, event, bytes) {
        *slot = None;
    }
}

impl Share {
    // Return true on a terminal event. Dropping the frame sender drains OCR.
    fn receive(&mut self, subscription: u64, event: i32, data: &[u8]) -> bool {
        if subscription != 0 && self.audio.as_ref().map(|a| a.id) != Some(subscription) {
            return false;
        }
        match event {
            1 | 2 => {
                if let Some(ready) = self.opening.take() {
                    let source = if event == 1 {
                        CaptureSource::Window(self.id)
                    } else {
                        CaptureSource::Application(self.id)
                    };
                    let _ = ready.send(Ok(source));
                }
            }
            3 if data.len() == WIDTH * HEIGHT * 3 => {
                let _ = self.frames.try_send(data.to_vec());
            }
            4 if subscription != 0 => {
                if let Some(audio) = &mut self.audio {
                    (audio.samples)(data);
                }
            }
            5 if subscription != 0 => {
                if let Some(ready) = self.audio.as_mut().and_then(|a| a.ready.take()) {
                    ready();
                }
            }
            6 | 7 => {
                let error = if event == 6 {
                    crate::i18n::tr("Discord sharing cancelled.").into()
                } else {
                    String::from_utf8_lossy(data).into_owned()
                };
                if let Some(ready) = self.opening.take() {
                    let _ = ready.send(Err(io::Error::other(error).into()));
                } else if let Some(ended) = self.ended.take() {
                    let _ = ended.send(if event == 6 {
                        Ok(())
                    } else {
                        Err(io::Error::other(error).into())
                    });
                }
                return true;
            }
            _ => {}
        }
        false
    }
}

pub struct Capture {
    id: u64,
    pub selected: CaptureSource,
    pub frames: Option<mpsc::Receiver<Vec<u8>>>,
    ended: oneshot::Receiver<Result<()>>,
}

impl Capture {
    pub async fn available_sources() -> Result<Vec<CaptureSource>> {
        Ok(vec![if pwq_has_picker() {
            CaptureSource::Picker
        } else {
            CaptureSource::FindDiscord
        }])
    }

    pub async fn start(source: CaptureSource) -> Result<Self> {
        let id = GENERATION.fetch_add(1, Ordering::Relaxed);
        let (opening, ready) = oneshot::channel();
        let (ended, finish) = oneshot::channel();
        let (frames, rx) = mpsc::sync_channel(1);
        {
            let mut slot = ACTIVE
                .lock()
                .map_err(|_| io::Error::other(crate::i18n::tr("Discord capture unavailable")))?;
            if slot.is_some() {
                return Err(crate::i18n::tr("Already sharing Discord.").into());
            }
            *slot = Some(Share {
                id,
                opening: Some(opening),
                ended: Some(ended),
                frames,
                audio: None,
            });
        }
        let mut capture = Self {
            id,
            selected: source,
            frames: Some(rx),
            ended: finish,
        };
        #[expect(unsafe_code)]
        // SAFETY: Dimensions are fixed positive values fitting Swift Int.
        // Swift retains the static callback and lends its buffers only for the call.
        unsafe {
            pwq_choose_discord(id, WIDTH, HEIGHT, receive)
        };
        capture.selected = ready.await??;
        Ok(capture)
    }

    pub async fn hold_until_closed(
        mut self,
        stop: impl Future<Output = ()>,
        ready: impl FnOnce(),
    ) -> Result<()> {
        ready();
        let mut stop = std::pin::pin!(stop);
        poll_fn(|cx| {
            if stop.as_mut().poll(cx).is_ready() {
                return Poll::Ready(Ok(()));
            }
            std::pin::Pin::new(&mut self.ended)
                .poll(cx)
                .map(|outcome| outcome?)
        })
        .await
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        if let Ok(mut slot) = ACTIVE.lock()
            && slot.as_ref().is_some_and(|s| s.id == self.id)
        {
            *slot = None;
        }
        pwq_stop_discord(self.id);
    }
}

pub struct AudioTap(u64);

impl AudioTap {
    pub fn open(
        stream: u64,
        ready: impl FnOnce() + Send + 'static,
        samples: impl FnMut(&[u8]) + Send + 'static,
    ) -> io::Result<Self> {
        let mut slot = ACTIVE
            .lock()
            .map_err(|_| io::Error::other(crate::i18n::tr("Discord audio unavailable")))?;
        let share = slot
            .as_mut()
            .filter(|s| s.id == stream && s.opening.is_none() && s.audio.is_none())
            .ok_or_else(|| {
                io::Error::other(crate::i18n::tr("Choose Discord again before recording."))
            })?;
        let id = GENERATION.fetch_add(1, Ordering::Relaxed);
        share.audio = Some(Subscription {
            id,
            ready: Some(Box::new(ready)),
            samples: Box::new(samples),
        });
        pwq_discord_audio(stream, id);
        Ok(Self(id))
    }

    pub fn ended(&mut self) -> bool {
        !ACTIVE.lock().is_ok_and(|slot| {
            slot.as_ref()
                .and_then(|s| s.audio.as_ref())
                .is_some_and(|a| a.id == self.0)
        })
    }
}

impl Drop for AudioTap {
    fn drop(&mut self) {
        if let Ok(mut slot) = ACTIVE.lock()
            && let Some(share) = slot.as_mut()
            && share.audio.as_ref().is_some_and(|a| a.id == self.0)
        {
            share.audio = None;
            // Detach audio while keeping this share's preview.
            pwq_discord_audio(share.id, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type Fixture = (
        Share,
        oneshot::Receiver<Result<CaptureSource>>,
        oneshot::Receiver<Result<()>>,
        mpsc::Receiver<Vec<u8>>,
    );

    fn fixture() -> Fixture {
        let (opening, start) = oneshot::channel();
        let (ended, stop) = oneshot::channel();
        let (frames, rx) = mpsc::sync_channel(1);
        (
            Share {
                id: 41,
                opening: Some(opening),
                ended: Some(ended),
                frames,
                audio: None,
            },
            start,
            stop,
            rx,
        )
    }

    #[test]
    fn cancellation_and_failure_never_signal_a_selection() {
        for event in [6, 7] {
            let (mut share, mut start, _, _) = fixture();
            assert!(share.receive(0, event, b"not Discord"));
            assert!(start.try_recv().expect("queued callback").is_err());
        }
    }

    #[test]
    fn only_the_chosen_stream_is_used_until_stop() {
        for (event, expected) in [
            (1, CaptureSource::Window(41)),
            (2, CaptureSource::Application(41)),
        ] {
            let (mut share, mut start, mut stop, frames) = fixture();
            assert!(!share.receive(0, event, &[]));
            assert_eq!(
                start
                    .try_recv()
                    .expect("queued callback")
                    .expect("successful callback"),
                expected
            );
            assert!(share.audio.is_none());
            assert!(!share.receive(0, 3, &[0]));
            assert!(frames.try_recv().is_err());
            let pixels = vec![42; WIDTH * HEIGHT * 3];
            assert!(!share.receive(0, 3, &pixels));
            assert!(!share.receive(0, 3, &pixels));
            assert_eq!(
                frames.try_recv().expect("queued callback").len(),
                pixels.len()
            );
            assert!(frames.try_recv().is_err());
            assert!(share.receive(0, 6, &[]));
            stop.try_recv()
                .expect("queued callback")
                .expect("successful callback");
        }
    }

    #[test]
    fn a_late_audio_callback_cannot_start_feed_or_end_a_new_recording() {
        let (mut share, _start, _stop, _frames) = fixture();
        let _ = share.receive(0, 1, &[]);
        let (tx, rx) = mpsc::channel();
        let (samples, pcm) = mpsc::channel();
        share.audio = Some(Subscription {
            id: 4,
            ready: Some(Box::new(move || {
                tx.send(()).expect("receiver still connected")
            })),
            samples: Box::new(move |bytes| {
                samples
                    .send(bytes.to_vec())
                    .expect("receiver still connected")
            }),
        });
        for event in [4, 5, 7] {
            assert!(!share.receive(3, event, &[99]));
        }
        assert!(rx.try_recv().is_err() && pcm.try_recv().is_err());
        assert!(!share.receive(4, 5, &[]));
        assert!(!share.receive(4, 5, &[]));
        rx.try_recv().expect("queued callback");
        assert!(rx.try_recv().is_err() && pcm.try_recv().is_err());
        assert!(!share.receive(4, 4, &[42]));
        assert_eq!(pcm.try_recv().expect("queued callback"), [42]);
        share.audio = None;
        assert!(!share.receive(4, 7, b"old subscription"));
    }
}
