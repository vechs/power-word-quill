use std::collections::BTreeMap;
use std::ffi::{CStr, CString, c_char};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::slice;
use tempfile::NamedTempFile;

const RATE: u32 = 16_000;
const BLOCK: i64 = 1_600;

pub struct Recorder {
    path: PathBuf,
    aiff: bool,
    file: Option<NamedTempFile>,
    host_start: f64,
    blocks: BTreeMap<i64, [f32; BLOCK as usize]>,
    source_ends: [Option<i64>; 2],
    written: i64,
    end: i64,
}

impl Recorder {
    pub fn new(path: PathBuf, host_start: f64) -> io::Result<Self> {
        let parent = path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Missing recording parent")
        })?;
        let mut file = NamedTempFile::new_in(parent)?;
        let aiff = path
            .extension()
            .is_some_and(|ext| ext == "aiff" || ext == "aif");
        if aiff {
            file.write_all(&aiff_header(0))?;
        } else {
            file.write_all(&wav_header(0))?;
        }
        Ok(Self {
            path,
            aiff,
            file: Some(file),
            host_start,
            blocks: BTreeMap::new(),
            source_ends: [None; 2],
            written: 0,
            end: 0,
        })
    }

    fn frame_at(&self, host_time: f64) -> i64 {
        ((host_time - self.host_start) * f64::from(RATE)).round() as i64
    }

    pub fn ingest(&mut self, input: &[f32], microphone: bool, host_time: f64) {
        if !host_time.is_finite() {
            return;
        }
        let mut start = self.frame_at(host_time);
        let source = if microphone { 0 } else { 1 };
        if let Some(previous) = self.source_ends[source] {
            if previous.abs_diff(start) <= 160 {
                start = previous;
            }
        }
        let end = start.saturating_add(input.len() as i64);
        let mut position = start
            .max(self.written)
            .max(self.source_ends[source].unwrap_or(0));
        if end <= position {
            return;
        }
        self.source_ends[source] = Some(end);
        self.end = self.end.max(end);
        while position < end {
            let offset = position % BLOCK;
            let count = (end - position).min(BLOCK - offset);
            let block = self
                .blocks
                .entry(position / BLOCK)
                .or_insert([0.0; BLOCK as usize]);
            let from = (position - start) as usize;
            for (output, sample) in block[offset as usize..(offset + count) as usize]
                .iter_mut()
                .zip(&input[from..from + count as usize])
            {
                *output += sample * 0.7;
            }
            position += count;
        }
    }

    fn write_block(&mut self, count: i64) -> io::Result<()> {
        if (self.written + count) * 2 > i64::from(u32::MAX - 46) {
            return Err(io::Error::other(
                "Recording exceeds the PCM container size limit",
            ));
        }
        let samples = self.blocks.get(&(self.written / BLOCK));
        let mut bytes = [0; 2 * BLOCK as usize];
        for index in 0..count as usize {
            let sample = samples.map_or(0.0, |samples| samples[index]);
            let pcm = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
            let encoded = if self.aiff {
                pcm.to_be_bytes()
            } else {
                pcm.to_le_bytes()
            };
            bytes[index * 2..index * 2 + 2].copy_from_slice(&encoded);
        }
        self.file
            .as_mut()
            .ok_or_else(|| io::Error::other("Recording has ended"))?
            .write_all(&bytes[..2 * count as usize])?;
        self.blocks.remove(&(self.written / BLOCK));
        self.written += count;
        Ok(())
    }

    pub fn flush(&mut self, host_time: f64) -> io::Result<()> {
        let through = self.end.min(self.frame_at(host_time - 2.5));
        while self.written + BLOCK <= through {
            self.write_block(BLOCK)?;
        }
        Ok(())
    }

    pub fn finish(&mut self) -> io::Result<bool> {
        while self.written < self.end {
            self.write_block((self.end - self.written).min(BLOCK))?;
        }
        let Some(mut file) = self.file.take() else {
            return Ok(false);
        };
        if self.written == 0 {
            return Ok(false);
        }
        file.seek(SeekFrom::Start(0))?;
        let bytes = (self.written * 2) as u32;
        if self.aiff {
            file.write_all(&aiff_header(bytes))?;
        } else {
            file.write_all(&wav_header(bytes))?;
        }
        file.as_file().sync_all()?;
        file.persist_noclobber(&self.path)?;
        Ok(true)
    }
}

fn wav_header(bytes: u32) -> [u8; 44] {
    let mut header =
        *b"RIFF\0\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0\0\0\0\0\0\0\0\0\x02\0\x10\0data\0\0\0\0";
    header[4..8].copy_from_slice(&(bytes + 36).to_le_bytes());
    header[24..28].copy_from_slice(&RATE.to_le_bytes());
    header[28..32].copy_from_slice(&(RATE * 2).to_le_bytes());
    header[40..44].copy_from_slice(&bytes.to_le_bytes());
    header
}

fn aiff_header(bytes: u32) -> [u8; 54] {
    let mut header = [0; 54];
    header[..4].copy_from_slice(b"FORM");
    header[4..8].copy_from_slice(&(bytes + 46).to_be_bytes());
    header[8..16].copy_from_slice(b"AIFFCOMM");
    header[16..20].copy_from_slice(&18_u32.to_be_bytes());
    header[20..22].copy_from_slice(&1_u16.to_be_bytes());
    header[22..26].copy_from_slice(&(bytes / 2).to_be_bytes());
    header[26..28].copy_from_slice(&16_u16.to_be_bytes());
    // 16 kHz as the 80-bit extended precision sample rate required by AIFF.
    header[28..38].copy_from_slice(&[0x40, 0x0c, 0xfa, 0, 0, 0, 0, 0, 0, 0]);
    header[38..42].copy_from_slice(b"SSND");
    header[42..46].copy_from_slice(&(bytes + 8).to_be_bytes());
    header
}

fn error_text(error: impl ToString) -> *mut c_char {
    CString::new(error.to_string().replace('\0', ""))
        .unwrap()
        .into_raw()
}

/// # Safety
/// Path must be a valid C string and error, if supplied, must be writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_recording_open(
    path: *const c_char,
    host_start: f64,
    error: *mut *mut c_char,
) -> *mut Recorder {
    let result = if path.is_null() || !host_start.is_finite() {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Invalid recording path or starting time",
        ))
    } else {
        unsafe { CStr::from_ptr(path) }
            .to_str()
            .map_err(io::Error::other)
            .and_then(|path| Recorder::new(path.into(), host_start))
    };
    match result {
        Ok(recorder) => Box::into_raw(Box::new(recorder)),
        Err(reason) => {
            if let Some(error) = unsafe { error.as_mut() } {
                *error = error_text(reason);
            }
            std::ptr::null_mut()
        }
    }
}

/// # Safety
/// Recorder must be live and exclusive, and samples must contain count valid floats.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_recording_ingest(
    recorder: *mut Recorder,
    samples: *const f32,
    count: usize,
    microphone: bool,
    host_time: f64,
) {
    if samples.is_null() || count == 0 {
        return;
    }
    if let Some(recorder) = unsafe { recorder.as_mut() } {
        recorder.ingest(
            unsafe { slice::from_raw_parts(samples, count) },
            microphone,
            host_time,
        );
    }
}

/// # Safety
/// Recorder must be live and exclusive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_recording_flush(
    recorder: *mut Recorder,
    host_time: f64,
) -> *mut c_char {
    if let Some(recorder) = unsafe { recorder.as_mut() } {
        if let Err(error) = recorder.flush(host_time) {
            return error_text(error);
        }
    }
    std::ptr::null_mut()
}

/// # Safety
/// Recorder must be live and exclusive; published must be valid writable storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_recording_finish(
    recorder: *mut Recorder,
    published: *mut bool,
) -> *mut c_char {
    if let (Some(recorder), Some(published)) =
        (unsafe { recorder.as_mut() }, unsafe { published.as_mut() })
    {
        match recorder.finish() {
            Ok(value) => *published = value,
            Err(error) => return error_text(error),
        }
    }
    std::ptr::null_mut()
}

/// # Safety
/// A non-null recorder must be live and owned by the caller.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_notes_recording_free(recorder: *mut Recorder) {
    if !recorder.is_null() {
        drop(unsafe { Box::from_raw(recorder) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixes_tracks_and_writes_seekable_pcm() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("recording.wav");
        let mut recorder = Recorder::new(path.clone(), 10.0).unwrap();
        recorder.ingest(&[0.5; 1600], true, 10.0);
        recorder.ingest(&[0.25; 1600], false, 10.05);
        recorder.flush(20.0).unwrap();
        assert!(recorder.finish().unwrap());
        let bytes = std::fs::read(path).unwrap();
        assert_eq!(&bytes[..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()), 4800);
        let sample =
            |i: usize| i16::from_le_bytes(bytes[44 + i * 2..46 + i * 2].try_into().unwrap());
        assert!(sample(100) < sample(900));
        assert!(sample(1700) < sample(100));
    }
}
