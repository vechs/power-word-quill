//! Mute the mixed PCM before it reaches even the temporary destination.
//! Never modify an archive, renumber waypoints or trim time from the copy.
use super::*;
use std::{collections::VecDeque, ops::Range};

#[derive(Clone, PartialEq)]
struct Source {
    start: f64,
    files: Vec<TrackStamp>,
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
        let files = paths
            .into_iter()
            .map(TrackStamp::read)
            .collect::<io::Result<_>>()?;
        Ok(Self { start, files })
    }
}

// Only this module can construct the capability consumed by the browser
// player. No caller can accidentally hand it an unfiltered recording.
pub(crate) struct MutedWave(File);

impl MutedWave {
    pub(in crate::store::exports) fn into_file(self) -> File {
        self.0
    }
}

#[derive(Clone)]
pub(crate) struct MutedCopy {
    pub(crate) library: Library,
    pub(crate) session: Uuid,
    pub(crate) path: PathBuf,
    source: Source,
    ms: Vec<Range<u64>>,
}

impl MutedCopy {
    pub(crate) fn prepare(
        library: Library,
        session: Uuid,
        path: PathBuf,
        selection: (f64, f64),
    ) -> StorageResult<Self> {
        let ms = vec![Self::interval(selection)?];
        let source = Source::current(&library, session, &path)?;
        Ok(Self {
            library,
            session,
            path,
            source,
            ms,
        })
    }

    fn interval((start, end): (f64, f64)) -> StorageResult<Range<u64>> {
        if !start.is_finite() || !end.is_finite() || start < 0. || start >= end {
            return Err(absent().into());
        }
        // Round outwards. No sample touching the selected interval can survive.
        let ms = (start * 1000.).floor() as u64..(end * 1000.).ceil() as u64;
        if ms.end > u64::MAX / 32 || ms.is_empty() {
            return Err(absent().into());
        }
        Ok(ms)
    }

    pub(crate) fn include(&self, selection: Option<(f64, f64)>) -> StorageResult<Self> {
        self.verify()?;
        let mut next = self.clone();
        if let Some(range) = selection {
            next.ms.push(Self::interval(range)?);
            next.ms.sort_unstable_by_key(|r| r.start);
            // Merge adjacent/overlapping intervals before both preview and export.
            next.ms.dedup_by(|later, earlier| {
                if later.start <= earlier.end {
                    earlier.end = earlier.end.max(later.end);
                    true
                } else {
                    false
                }
            });
        }
        Ok(next)
    }

    pub(crate) fn remove(&mut self, index: usize) {
        if self.ms.len() > 1 && index < self.ms.len() {
            self.ms.remove(index);
        }
    }

    pub(crate) fn ranges(&self) -> &[Range<u64>] {
        &self.ms
    }

    pub(crate) fn bounds(&self) -> impl Iterator<Item = String> + '_ {
        self.ms
            .iter()
            .map(|r| format!("{} – {}", stamp(r.start, true), stamp(r.end, true)))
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
        let destination = output_path(destination, None)?;
        self.verify()?;
        let mut temp =
            NamedTempFile::new_in(destination.parent().unwrap_or_else(|| Path::new(".")))?;
        self.write_wav(temp.as_file_mut())?;
        self.verify()?;
        temp.persist_noclobber(destination)?;
        Ok(())
    }

    pub(crate) fn render(&self) -> StorageResult<MutedWave> {
        self.verify()?;
        // Anonymous file, no input handles or transcript data reach the player.
        let mut muted = tempfile::tempfile()?;
        self.write_wav(&mut muted)?;
        self.verify()?;
        muted.rewind()?;
        Ok(MutedWave(muted))
    }

    pub(crate) fn save_html(&self, destination: &Path) -> StorageResult<()> {
        let destination = output_path(destination, None)?;
        let mut muted = self.render()?.into_file();
        let mut temp =
            NamedTempFile::new_in(destination.parent().unwrap_or_else(|| Path::new(".")))?;
        {
            let mut out = BufWriter::new(temp.as_file_mut());
            html::muted_player(&mut out, &mut muted)?;
            out.flush()?;
        }
        temp.as_file().sync_all()?;
        self.verify()?;
        temp.persist_noclobber(destination)?;
        Ok(())
    }

    fn write_wav(&self, file: &mut File) -> StorageResult<()> {
        file.seek(SeekFrom::Start(80))?;
        let mut sink = MutingWriter {
            out: file,
            offset: 0,
            // 16 mono signed 16-bit samples per millisecond.
            muted: self.ms.iter().map(|r| r.start * 32..r.end * 32).collect(),
        };
        let span = Span {
            path: self.path.clone(),
            start: 0,
            end: None,
        };
        append_pcm(&span, &mut sink)?;
        if sink.muted.back().is_some_and(|r| sink.offset <= r.start)
            || !sink.offset.is_multiple_of(2)
        {
            return Err(absent().into());
        }
        finish_wav(sink.out)
    }
}

struct MutingWriter<W> {
    out: W,
    offset: u64,
    muted: VecDeque<Range<u64>>,
}

impl<W: Write> Write for MutingWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let edge = |at: u64| at.saturating_sub(self.offset).min(data.len() as u64) as usize;
        let mut cursor = 0;
        while let Some(range) = self.muted.front() {
            let left = edge(range.start);
            if left == data.len() {
                break;
            }
            let right = edge(range.end);
            self.out.write_all(&data[cursor..left])?;
            io::copy(
                &mut io::repeat(0).take((right - left) as u64),
                &mut self.out,
            )?;
            cursor = right;
            if range.end > self.offset + data.len() as u64 {
                break;
            }
            self.muted.pop_front();
        }
        self.out.write_all(&data[cursor..])?;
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
            muted: VecDeque::from([2..5, 6..7, 8..10]),
        };
        for part in [3, 1, 5, 2, 1] {
            sink.write_all(&vec![7; part])?;
        }
        assert_eq!(sink.out, [7, 7, 0, 0, 0, 7, 0, 7, 0, 0, 7, 7]);
        Ok(())
    }
}
