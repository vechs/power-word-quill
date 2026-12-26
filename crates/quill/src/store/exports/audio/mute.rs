//! Mute the mixed PCM before it reaches even the temporary destination.
//! Never modify an archive, renumber waypoints or trim time from the copy.
use super::*;
use std::{ops::Range, time::SystemTime};

#[derive(PartialEq)]
struct Source {
    start: f64,
    files: Vec<(PathBuf, u64, SystemTime)>,
}

impl Source {
    fn current(library: &Library, session: Uuid, path: &Path) -> StorageResult<Self> {
        let (_, start) = library
            .recording(session, false)?
            .filter(|(current, _)| current == path)
            .ok_or_else(absent)?;
        let tracks = recording::track_paths(path);
        let paths = if recording::solo_bytes(path)?.is_some() {
            vec![tracks[0].clone()]
        } else if recording::open_tracks(path)?.is_some() {
            Vec::from(tracks)
        } else {
            vec![path.to_owned()]
        };
        let mut files = Vec::new();
        for p in paths {
            let meta = fs::metadata(&p)?;
            files.push((p, meta.len(), meta.modified()?));
        }
        Ok(Self { start, files })
    }
}

pub(crate) struct MutedCopy {
    pub(crate) library: Library,
    pub(crate) session: Uuid,
    pub(crate) path: PathBuf,
    source: Source,
    ms: Range<u64>,
}

impl MutedCopy {
    pub(crate) fn prepare(
        library: Library,
        session: Uuid,
        path: PathBuf,
        (start, end): (f64, f64),
    ) -> StorageResult<Self> {
        if !start.is_finite() || !end.is_finite() || start < 0. || start >= end {
            return Err(absent().into());
        }
        // Round outwards. No sample touching the selected interval can survive.
        let ms = (start * 1000.).floor() as u64..(end * 1000.).ceil() as u64;
        if ms.end > u64::MAX / 32 || ms.is_empty() {
            return Err(absent().into());
        }
        let source = Source::current(&library, session, &path)?;
        Ok(Self {
            library,
            session,
            path,
            source,
            ms,
        })
    }

    pub(crate) fn bounds(&self) -> String {
        format!(
            "{} – {}",
            stamp(self.ms.start, true),
            stamp(self.ms.end, true)
        )
    }

    fn verify(&self) -> StorageResult<()> {
        if Source::current(&self.library, self.session, &self.path)? != self.source {
            return Err(
                io::Error::other(tr("The recording changed. Select the range again.")).into(),
            );
        }
        Ok(())
    }

    pub(crate) fn save(&self, destination: &Path) -> StorageResult<()> {
        self.verify()?;
        let mut temp =
            NamedTempFile::new_in(destination.parent().unwrap_or_else(|| Path::new(".")))?;
        let file = temp.as_file_mut();
        file.seek(SeekFrom::Start(80))?;
        let mut sink = MutingWriter {
            out: file,
            offset: 0,
            // 16 mono signed 16-bit samples per millisecond.
            muted: self.ms.start * 32..self.ms.end * 32,
        };
        let span = Span {
            path: self.path.clone(),
            start: 0,
            end: None,
        };
        append_pcm(&span, &mut sink)?;
        if sink.offset <= sink.muted.start || !sink.offset.is_multiple_of(2) {
            return Err(absent().into());
        }
        finish_wav(sink.out)?;
        self.verify()?;
        temp.persist_noclobber(destination)?;
        Ok(())
    }
}

struct MutingWriter<W> {
    out: W,
    offset: u64,
    muted: Range<u64>,
}

impl<W: Write> Write for MutingWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let edge = |at: u64| at.saturating_sub(self.offset).min(data.len() as u64) as usize;
        let left = edge(self.muted.start);
        let right = edge(self.muted.end);
        self.out.write_all(&data[..left])?;
        if right > left {
            io::copy(
                &mut io::repeat(0).take((right - left) as u64),
                &mut self.out,
            )?;
        }
        self.out.write_all(&data[right..])?;
        self.offset += data.len() as u64;
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn muting_crosses_odd_decoder_boundaries() -> io::Result<()> {
        let mut sink = MutingWriter {
            out: Vec::new(),
            offset: 0,
            muted: 2..10,
        };
        for part in [3, 1, 5, 2, 1] {
            sink.write_all(&vec![7; part])?;
        }
        assert_eq!(sink.out, [7, 7, 0, 0, 0, 0, 0, 0, 0, 0, 7, 7]);
        Ok(())
    }
}
