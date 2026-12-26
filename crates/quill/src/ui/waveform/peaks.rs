//! 20 ms peak envelopes and successively coarser overviews. Memory is
//! proportional to playback time, never the size of the decoded recording.
mod cache;
use crate::media;
pub(in crate::ui) use cache::preview_bytes;
use quill_core::recording;
use std::{
    fs::File,
    io::{self, BufReader, Read, Seek, SeekFrom},
    path::Path,
    process::Stdio,
    sync::atomic::{AtomicBool, Ordering},
};

const BLOCK: usize = 320;

#[derive(Default)]
pub(super) struct Peaks {
    levels: Vec<Vec<[u8; 2]>>,
    // A PNG starts at a coarser power-of-four level of the same envelope.
    base_level: u32,
}

fn scan(
    input: impl Read,
    lane: usize,
    data: &mut Vec<[u8; 2]>,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let mut input = BufReader::with_capacity(128 * 1024, input);
    let mut buf = [0; BLOCK * 2];
    let mut index = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let mut used = 0;
        while used < buf.len() {
            let n = input.read(&mut buf[used..])?;
            if n == 0 {
                break;
            }
            used += n;
        }
        if used == 0 {
            break;
        }
        let peak = buf[..used]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b).unsigned_abs())
            .max()
            .unwrap_or_default();
        if index == data.len() {
            data.push([0; 2]);
        }
        data[index][lane] = ((peak as f32 / 32768.).sqrt() * 255.).round() as u8;
        index += 1;
    }
    Ok(())
}

impl Peaks {
    pub fn load(path: &Path, cancel: &AtomicBool) -> io::Result<Self> {
        let mut data = Vec::new();
        if let Some((tracks, _)) = recording::open_tracks(path)? {
            for (lane, file) in tracks.into_iter().enumerate() {
                scan(file, lane, &mut data, cancel)?;
            }
        } else if let Some(bytes) = recording::solo_bytes(path)? {
            let mut file = File::open(path)?;
            file.seek(SeekFrom::End(-(bytes as i64)))?;
            scan(file, 0, &mut data, cancel)?;
        } else {
            let mut child = media::command("ffmpeg")
                .args(["-nostdin", "-v", "error", "-i"])
                .arg(path)
                .args(["-vn", "-ac", "1", "-ar", "16000", "-f", "s16le", "pipe:1"])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?;
            let result = scan(
                child.stdout.take().expect("piped audio"),
                0,
                &mut data,
                cancel,
            );
            if result.is_err() {
                let _ = child.kill();
            }
            let status = child.wait()?;
            result?;
            if !status.success() {
                return Err(io::ErrorKind::InvalidData.into());
            }
        }
        Ok(Self::from_blocks(data))
    }

    fn from_blocks(data: Vec<[u8; 2]>) -> Self {
        let mut levels = vec![data];
        while let Some(prev) = levels.last().filter(|p| p.len() > 1024) {
            let next = prev
                .chunks(4)
                .map(|chunk| {
                    [0, 1].map(|lane| chunk.iter().map(|x| x[lane]).max().unwrap_or_default())
                })
                .collect();
            levels.push(next);
        }
        Self {
            levels,
            base_level: 0,
        }
    }

    pub fn columns(
        &self,
        start: f64,
        width: f64,
        count: usize,
        mut emit: impl FnMut(usize, [u8; 2]),
    ) {
        if count == 0 || self.levels.is_empty() {
            return;
        }
        let rate = 50. / f64::from(4_u32.pow(self.base_level));
        let mut from = start * rate;
        let mut stride = width * rate / count as f64;
        let mut level = 0;
        while stride >= 4. && level + 1 < self.levels.len() {
            from /= 4.;
            stride /= 4.;
            level += 1;
        }
        let data = &self.levels[level];
        for x in 0..count {
            let i = from as usize;
            from += stride;
            if i >= data.len() {
                break;
            }
            let chunk = &data[i..(from.ceil() as usize).min(data.len()).max(i + 1)];
            emit(
                x,
                [0, 1].map(|lane| chunk.iter().map(|x| x[lane]).max().unwrap_or_default()),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn peak_columns_keep_short_impulses_and_lanes_at_every_zoom() -> io::Result<()> {
        let mut pcm = vec![0; BLOCK * 2 * 1100 + 2];
        pcm[BLOCK * 2 * 500 + 1] = 127;
        pcm[BLOCK * 2 * 1100 + 1] = 128;
        let mut v = Vec::new();
        scan(pcm.as_slice(), 1, &mut v, &AtomicBool::new(false))?;
        assert_eq!(v[500], [0, 254]);
        assert_eq!(v[1100], [0, 255]);
        let peaks = Peaks::from_blocks(v);
        let mut output = vec![];
        peaks.columns(0., 22.02, 2, |_, x| output.push(x));
        assert_eq!(output, [[0, 254], [0, 255]]);
        assert!(scan(pcm.as_slice(), 0, &mut vec![], &AtomicBool::new(true)).is_err());
        Ok(())
    }
}
