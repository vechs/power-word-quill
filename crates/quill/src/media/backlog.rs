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
        if self.head.is_none() {
            self.head = Some(job);
            return Ok(());
        }
        if self.file.is_none() {
            self.file = Some(tempfile::tempfile_in(folder)?);
        }
        let file = self.file.as_mut().expect("backlog file");
        let (source, packet, _, paused) = job;
        let offset = file.seek(SeekFrom::End(0))?;
        let bytes: Vec<_> = packet
            .samples
            .iter()
            .flat_map(|n| n.to_le_bytes())
            .collect();
        file.write_all(&bytes)?;
        self.queue.push_back(Pending {
            source,
            metadata: packet.metadata,
            paused,
            offset,
            length: bytes.len(),
        });
        Ok(())
    }

    pub(super) fn drain(&mut self, tx: &SyncSender<DecodeJob>, blocking: bool) -> io::Result<()> {
        while let Some(job) = self.head.take() {
            let start = job.2;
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
            let Some(pending) = self.queue.pop_front() else {
                self.file = None;
                break;
            };
            let file = self.file.as_mut().expect("pending samples");
            file.seek(SeekFrom::Start(pending.offset))?;
            let mut bytes = vec![0; pending.length];
            file.read_exact(&mut bytes)?;
            let samples = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(f32::from_le_bytes)
                .collect();
            self.head = Some((
                pending.source,
                SpeechPacket {
                    metadata: pending.metadata,
                    samples,
                },
                start,
                pending.paused,
            ));
        }
        Ok(())
    }

    pub(super) fn submit(
        &mut self,
        tx: &SyncSender<DecodeJob>,
        events: &UnboundedSender<Event>,
        folder: &Path,
        job: DecodeJob,
    ) {
        let at = job.1.metadata.time - job.3;
        let source = job.0;
        let stalled = self.head.is_some();
        let result = self.push(job, folder).and_then(|()| self.drain(tx, false));
        if let Err(error) = result {
            let _ = events.send(Event::Incident(Incident::new(
                at,
                format!("{} · {error}", source.name()),
            )));
            let _ = events.send(Event::Warning(error.to_string()));
        } else if !stalled && self.head.is_some() {
            let _ = events.send(Event::Incident(Incident::new(
                at,
                format!("{} · Whisper backlog", source.name()),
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
                &tx,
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
}
