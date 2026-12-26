//! Serve uncompressed WAV from the selected recording. Pin source handles at
//! share time and mix only sample-aligned blocks touched by each byte range.
use super::audio;
use quill_core::recording;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    ops::Range,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::{io::AsyncWriteExt, net::TcpStream, sync::OnceCell};

pub(super) enum Recording {
    Native(Arc<Wave>),
    Legacy {
        source: PathBuf,
        stamp: audio::TrackStamp,
        decoded: OnceCell<io::Result<Arc<Wave>>>,
    },
}

impl Recording {
    pub(super) fn open(source: PathBuf) -> io::Result<Self> {
        let (mic, remote, len) =
            if let Some(([mic, remote], len)) = recording::open_tracks(&source)? {
                (mic, Some(remote), len)
            } else if let Some(len) = recording::solo_bytes(&source)? {
                (File::open(&recording::track_paths(&source)[0])?, None, len)
            } else {
                return Ok(Self::Legacy {
                    stamp: audio::TrackStamp::read(source.clone())?,
                    source,
                    decoded: OnceCell::new(),
                });
            };
        let [a, b] = recording::track_paths(&source);
        let first = audio::TrackStamp::read(a)?;
        first.verify(Some(&mic))?;
        let mut stamps = vec![first];
        if let Some(file) = &remote {
            let second = audio::TrackStamp::read(b)?;
            second.verify(Some(file))?;
            stamps.push(second);
        }
        let header = recording::wav_header(len);
        Ok(Self::Native(Arc::new(Wave {
            len: len + header.len() as u64,
            header,
            inputs: Mutex::new((mic, remote)),
            stamps,
            _staging: None,
        })))
    }

    // A decoder failure does not itself mean that the owner replaced a file.
    pub(super) async fn changed_since_open(&self) -> bool {
        let Self::Legacy { stamp, .. } = self else {
            return false;
        };
        let stamp = stamp.clone();
        tokio::task::spawn_blocking(move || stamp.verify(None).is_err())
            .await
            .unwrap_or(true)
    }

    // Only legacy containers need FFmpeg. Delay it until playback and share
    // the decoded file between seeks, without blocking the session or GPUI.
    pub(super) async fn stream(&self) -> io::Result<&Arc<Wave>> {
        match self {
            Self::Native(wave) => Ok(wave),
            Self::Legacy {
                source,
                decoded,
                stamp,
            } => decoded
                .get_or_init(|| async {
                    let source = source.clone();
                    let stamp = stamp.clone();
                    tokio::task::spawn_blocking(move || {
                        stamp.verify(None)?;
                        let staging = tempfile::tempdir()?;
                        let path = staging.path().join("legacy.wav");
                        audio::decode_wav(source, &path)
                            .map_err(|e| io::Error::other(e.to_string()))?;
                        stamp.verify(None)?;
                        let file = File::open(path)?;
                        Ok(Arc::new(Wave {
                            len: file.metadata()?.len(),
                            header: Vec::new(),
                            inputs: Mutex::new((file, None)),
                            stamps: vec![stamp],
                            _staging: Some(staging),
                        }))
                    })
                    .await
                    .map_err(io::Error::other)?
                })
                .await
                .as_ref()
                .map_err(|e| io::Error::from(e.kind())),
        }
    }
}

pub(super) struct Wave {
    len: u64,
    header: Vec<u8>,
    inputs: Mutex<(File, Option<File>)>,
    stamps: Vec<audio::TrackStamp>,
    _staging: Option<tempfile::TempDir>,
}

impl Wave {
    pub(super) fn muted(copy: audio::MutedWave) -> io::Result<Arc<Self>> {
        let file = copy.into_file();
        Ok(Arc::new(Self {
            len: file.metadata()?.len(),
            header: Vec::new(),
            inputs: Mutex::new((file, None)),
            stamps: Vec::new(),
            _staging: None,
        }))
    }

    pub(super) fn len(&self) -> u64 {
        self.len
    }

    pub(super) fn current(&self) -> bool {
        self.stamps.iter().all(|s| s.verify(None).is_ok())
    }

    fn block(&self, span: Range<u64>) -> io::Result<Vec<u8>> {
        let mut bytes = Vec::with_capacity((span.end - span.start) as usize + 2);
        let header = self.header.len() as u64;
        if span.start < header {
            bytes.extend_from_slice(
                &self.header[span.start as usize..span.end.min(header) as usize],
            );
        }
        if span.end > header {
            let start = span.start.max(header);
            let from = start & !1;
            let to = span.end.next_multiple_of(2).min(self.len);
            let mut mic = vec![0; (to - from) as usize];
            let mut inputs = self
                .inputs
                .lock()
                .map_err(|_| io::Error::other("Recording unavailable"))?;
            inputs.0.seek(SeekFrom::Start(from))?;
            inputs.0.read_exact(&mut mic)?;
            if let Some(remote) = &mut inputs.1 {
                let mut other = vec![0; mic.len()];
                remote.seek(SeekFrom::Start(from))?;
                remote.read_exact(&mut other)?;
                recording::mix_block(&mut mic, &other);
            }
            // A request may keep its connection open for an entire recording.
            // Check after reading each block, before releasing its bytes.
            for stamp in &self.stamps {
                stamp.verify(None)?;
            }
            bytes.extend_from_slice(&mic[(start - from) as usize..(span.end - from) as usize]);
        }
        Ok(bytes)
    }

    pub(super) async fn send(
        self: &Arc<Self>,
        socket: &mut TcpStream,
        mut span: Range<u64>,
    ) -> io::Result<()> {
        while span.start < span.end {
            let part = span.start..span.start.saturating_add(128 * 1024).min(span.end);
            span.start = part.end;
            let wave = Arc::clone(self);
            let bytes = tokio::task::spawn_blocking(move || wave.block(part)).await??;
            socket.write_all(&bytes).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn replacement_before_first_play_cannot_reach_legacy_decoder() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let source = dir.path().join("old.wav");
        let mut original = recording::wav_header(32000);
        original.extend([5; 32000]);
        std::fs::write(&source, original)?;
        let recording = Recording::open(source.clone())?;
        let runtime = tokio::runtime::Runtime::new()?;
        assert!(!runtime.block_on(recording.changed_since_open()));
        let mut replacement = recording::wav_header(16000);
        replacement.extend([1; 16000]);
        std::fs::write(&source, replacement)?;
        assert!(runtime.block_on(recording.changed_since_open()));
        let result = runtime.block_on(recording.stream());
        assert_eq!(result.err().map(|e| e.kind()), Some(io::ErrorKind::Other));
        Ok(())
    }

    #[test]
    fn mixed_and_solo_ranges_match_pcm_even_at_odd_boundaries() -> io::Result<()> {
        for solo in [false, true] {
            let folder = tempfile::tempdir()?;
            let path = folder.path().join("recording.wav");
            let mut recorder = recording::Recorder::start(path.clone(), 0., solo)?;
            recorder.ingest(&[0.25; 16000], true, 0.);
            if !solo {
                recorder.ingest(&[0.5; 16000], false, 0.);
            }
            assert!(recorder.finish()?);
            let expected = if solo {
                std::fs::read(&recording::track_paths(&path)[0])?
            } else {
                let mut bytes = recording::wav_header(32000);
                recording::mix_pcm(&path, 0, u64::MAX, &mut bytes)?;
                bytes
            };
            let Recording::Native(wave) = Recording::open(path)? else {
                panic!("unexpected conversion")
            };
            assert_eq!(wave.len(), expected.len() as u64);
            for part in [0..44, 21..59, 45..317, 144..225, 32001..32044, 0..32044] {
                assert_eq!(
                    wave.block(part.start as u64..part.end as u64)?,
                    expected[part]
                );
            }
        }
        Ok(())
    }
}
