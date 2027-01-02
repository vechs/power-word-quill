//! A slow Whisper pass should not block capture or drop a whole phrase.
//! Keep one head packet ready for the bounded decoder. Spill any following
//! samples to an unnamed local file until the decoder has caught up.
use super::{DecodeJob, Event, Incident, Source, SpeechPacket, UnboundedSender};
use quill_core::speech::Metadata;
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::Path,
    sync::mpsc::{SyncSender, TrySendError},
};

struct Pending {
    source: Source,
    metadata: Metadata,
    started: f64,
    paused: f64,
    offset: u64,
    length: usize,
}

#[derive(Default)]
pub(super) struct Backlog {
    head: Option<DecodeJob>,
    file: Option<File>,
    queue: VecDeque<Pending>,
}

impl Backlog {
    fn push(&mut self, job: DecodeJob, folder: &Path) -> io::Result<()> {
        if self.head.is_none() && self.queue.is_empty() {
            self.head = Some(job);
            return Ok(());
        }
        let end = self
            .queue
            .back()
            .map_or(0, |p| p.offset.saturating_add(p.length as u64));
        if self.file.is_none() && self.queue.is_empty() {
            self.file = Some(tempfile::tempfile_in(folder)?);
        }
        let file = self.spill()?;
        let (source, packet, started, paused) = job;
        let offset = file.seek(SeekFrom::End(0))?;
        if offset < end {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "Truncated Whisper backlog",
            ));
        }
        let bytes: Vec<_> = packet
            .samples
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        file.write_all(&bytes)?;
        self.queue.push_back(Pending {
            source,
            metadata: packet.metadata,
            started,
            paused,
            offset,
            length: bytes.len(),
        });
        Ok(())
    }

    fn spill(&mut self) -> io::Result<&mut File> {
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("Missing Whisper backlog file"))
    }

    fn next_job(&mut self) -> io::Result<Option<DecodeJob>> {
        if let Some(job) = self.head.take() {
            return Ok(Some(job));
        }
        let Some(pending) = self.queue.front() else {
            self.file = None;
            return Ok(None);
        };
        // Keep the descriptor at the front on IO failure. Later submissions
        // must never overtake a phrase that has not yet reached the decoder.
        let offset = pending.offset;
        let mut bytes = vec![0; pending.length];
        let file = self.spill()?;
        file.seek(SeekFrom::Start(offset))?;
        file.read_exact(&mut bytes)?;
        let samples = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(f32::from_le_bytes)
            .collect();
        Ok(self.queue.pop_front().map(|pending| {
            (
                pending.source,
                SpeechPacket {
                    metadata: pending.metadata,
                    samples,
                },
                pending.started,
                pending.paused,
            )
        }))
    }

    pub(super) fn drain(&mut self, tx: &SyncSender<DecodeJob>, blocking: bool) -> io::Result<()> {
        while let Some(job) = self.next_job()? {
            let disconnected = || io::Error::other("Whisper worker stopped unexpectedly");
            if blocking {
                tx.send(job).map_err(|_| disconnected())?;
            } else {
                match tx.try_send(job) {
                    Ok(()) => {}
                    Err(TrySendError::Full(job)) => {
                        self.head = Some(job);
                        return Ok(());
                    }
                    Err(TrySendError::Disconnected(_)) => return Err(disconnected()),
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        usize::from(self.head.is_some()) + self.queue.len()
    }

    pub(super) fn submit(
        &mut self,
        tx: Option<&SyncSender<DecodeJob>>,
        events: &UnboundedSender<Event>,
        folder: &Path,
        job: DecodeJob,
    ) {
        let at = job.1.metadata.time - job.3;
        let source = job.0.name();
        let stalled = self.head.is_some() || !self.queue.is_empty();
        let result = self.push(job, folder).and_then(|()| match tx {
            Some(tx) => self.drain(tx, false),
            None => Ok(()),
        });
        if let Err(error) = result {
            let _ = events.send(Event::Incident(Incident::new(
                at,
                format!("{source} · {error}"),
            )));
            let _ = events.send(Event::Warning(error.to_string()));
        } else if tx.is_some() && !stalled && self.head.is_some() {
            let _ = events.send(Event::Incident(Incident::new(
                at,
                format!("{source} · Whisper backlog"),
            )));
            let _ = events.send(Event::Status(
                crate::i18n::tr(
                    "Whisper is behind live audio. The recording is still being saved.",
                )
                .into(),
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_spill_read_keeps_order_and_original_session_clock() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let job = |started| {
            (
                Source::Discord,
                SpeechPacket {
                    metadata: Metadata {
                        time: 0.,
                        voiced_at: 0.,
                        speaker: "Test".into(),
                        speaker_counts: Default::default(),
                    },
                    samples: vec![0.5],
                },
                started,
                0.,
            )
        };
        let mut pending = Backlog::default();
        pending.push(job(20.), dir.path())?;
        pending.push(job(21.), dir.path())?;
        pending.spill()?.set_len(0)?;
        let (tx, rx) = std::sync::mpsc::sync_channel(3);
        assert!(
            matches!(pending.drain(&tx,true),Err(e) if e.kind() == io::ErrorKind::UnexpectedEof)
        );
        assert!(
            matches!(pending.push(job(22.), dir.path()), Err(e) if e.kind() == io::ErrorKind::UnexpectedEof)
        );
        assert_eq!(pending.len(), 1);
        let file = pending.spill()?;
        file.rewind()?;
        file.write_all(&0.5_f32.to_le_bytes())?;
        pending.push(job(22.), dir.path())?;
        pending.drain(&tx, true)?;
        assert_eq!(
            rx.try_iter().map(|job| job.2).collect::<Vec<_>>(),
            [20., 21., 22.]
        );
        assert!(pending.file.is_none());
        Ok(())
    }

    #[test]
    fn deferred_waits_for_stop_and_preserves_both_sources_and_pause_clock() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let (events, mut status) = tokio::sync::mpsc::unbounded_channel();
        let mut pending = Backlog::default();
        for n in 0..24 {
            let source = if n % 2 == 0 {
                Source::Microphone
            } else {
                Source::Discord
            };
            let speaker = format!("Test {n}");
            let packet = SpeechPacket {
                metadata: Metadata {
                    time: n as f64 * 2.,
                    voiced_at: n as f64 * 2. + 0.2,
                    speaker_counts: [(speaker.clone(), 320)].into(),
                    speaker,
                },
                samples: vec![n as f32; 320],
            };
            pending.submit(None, &events, dir.path(), (source, packet, 100., n as f64));
        }
        assert!(status.try_recv().is_err());
        assert_eq!(pending.len(), 24);
        let (tx, rx) = std::sync::mpsc::sync_channel(24);
        pending.drain(&tx, true)?;
        assert_eq!(pending.len(), 0);
        assert!(pending.file.is_none());
        for n in 0..24 {
            let (source, packet, start, pause) = rx.try_recv().expect("deferred speech");
            assert_eq!(source.mic(), n % 2 == 0);
            assert_eq!(packet.samples, vec![n as f32; 320]);
            assert_eq!(packet.metadata.voiced_at, n as f64 * 2. + 0.2);
            assert_eq!(packet.metadata.speaker_counts[&format!("Test {n}")], 320);
            assert_eq!((start, pause), (100., n as f64));
        }
        Ok(())
    }

    #[test]
    fn overflow_replays_once_in_order_with_original_offsets() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let (events, _rx) = tokio::sync::mpsc::unbounded_channel();
        let mut pending = Backlog::default();
        for i in 0..10 {
            let packet = SpeechPacket {
                metadata: Metadata {
                    time: i as f64,
                    voiced_at: i as f64 + 0.2,
                    speaker: i.to_string(),
                    speaker_counts: Default::default(),
                },
                samples: vec![i as f32; 320],
            };
            pending.submit(
                Some(&tx),
                &events,
                dir.path(),
                (Source::Discord, packet, 100., i as f64 / 2.),
            );
        }
        assert!(pending.file.is_some());
        for i in 0..10 {
            let (source, packet, start, pause) = rx.try_recv().expect("next job");
            assert!(!source.mic());
            assert_eq!(packet.metadata.speaker, i.to_string());
            assert_eq!(packet.metadata.voiced_at, i as f64 + 0.2);
            assert_eq!(packet.samples, vec![i as f32; 320]);
            assert_eq!((start, pause), (100., i as f64 / 2.));
            pending.drain(&tx, false)?;
        }
        assert!(rx.try_recv().is_err() && pending.file.is_none());
        Ok(())
    }

    #[test]
    fn twelve_hour_backlog_bursts_retain_pause_offsets_and_speaker_evidence() -> io::Result<()> {
        // Exercise the bounded live queue at every synthetic checkpoint
        // without opening Whisper, starting a capture or waiting in real time.
        let dir = tempfile::tempdir()?;
        let (tx, rx) = std::sync::mpsc::sync_channel(16);
        let (events, mut status) = tokio::sync::mpsc::unbounded_channel();
        let mut pending = Backlog::default();
        let id = uuid::Uuid::new_v4();
        for checkpoint in 1..=144 {
            let boundary = f64::from(checkpoint) * 300.;
            let paused = |n| 7. * f64::from(checkpoint - i32::from(n < 16));
            for n in 0..32 {
                let source = if n % 2 == 0 {
                    Source::Discord
                } else {
                    Source::Microphone
                };
                let compact = boundary + f64::from(n - 16);
                let time = compact + paused(n);
                let packet = SpeechPacket {
                    metadata: Metadata {
                        time,
                        voiced_at: time + 0.125,
                        speaker: "Group".to_owned(),
                        speaker_counts: [("Robin".to_owned(), 1600), ("Taylor".to_owned(), 800)]
                            .into(),
                    },
                    samples: vec![n as f32 / 32.; 3200],
                };
                pending.submit(
                    Some(&tx),
                    &events,
                    dir.path(),
                    (source, packet, 100., paused(n)),
                );
            }
            assert_eq!(pending.len(), 16);
            assert!(pending.file.is_some());
            let Event::Incident(marker) = status.try_recv().expect("overrun") else {
                panic!("missing backlog marker")
            };
            assert_eq!(marker.offset, boundary);
            assert!(matches!(status.try_recv(), Ok(Event::Status(_))));
            assert!(status.try_recv().is_err());
            for n in 0..32 {
                let (source, packet, started, delay) = rx.try_recv().expect("queued burst");
                assert_eq!(source.mic(), n % 2 != 0);
                assert_eq!(delay, paused(n));
                assert!(packet.samples.iter().all(|x| *x == n as f32 / 32.));
                let (line, winner) = super::super::phrase_line(
                    id,
                    started,
                    delay,
                    &source,
                    packet,
                    "Fixture".into(),
                    Vec::new(),
                );
                assert_eq!(winner.as_deref(), Some("Robin"));
                assert_eq!(
                    line.speaker_durations_ms.as_ref().expect("evidence")["Taylor"],
                    50
                );
                let compact = boundary + f64::from(n - 16);
                assert_eq!(line.time, 100. + compact + delay);
                assert_eq!(
                    line.recording_offset.unwrap_or(line.time - started),
                    compact
                );
                pending.drain(&tx, false)?;
            }
            assert!(rx.try_recv().is_err() && pending.file.is_none() && pending.len() == 0);
        }
        Ok(())
    }
}
