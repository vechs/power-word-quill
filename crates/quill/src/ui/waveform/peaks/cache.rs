//! A theme-independent waveform mask for the overview only. Its columns are
//! the exact maxima of the two lanes at one of the live renderer's zoom levels.
use super::Peaks;
use quill_core::recording;
use std::{
    fs,
    io::{self, BufReader},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::UNIX_EPOCH,
};

const NAME: &str = "waveform.png";
const SOURCE: &str = "PWQ-Waveform-v1";
const MAX_WIDTH: usize = 8192;
const HALF: usize = 16;
const HEIGHT: usize = HALF * 2;
const MAX_FILE: usize = 512 * 1024;

// Identify the actual audio package, including both sources for a split
// recording. A text-only merge can refer to multiple such packages.
fn source(path: &Path) -> io::Result<String> {
    if path
        .parent()
        .and_then(Path::extension)
        .is_none_or(|ext| ext != "session")
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let [mic, discord] = recording::track_paths(path);
    let mut key = String::new();
    let inputs = if discord.try_exists()? {
        vec![mic.as_path(), discord.as_path()]
    } else if path.with_file_name("recording.solo").try_exists()? {
        vec![mic.as_path()]
    } else {
        vec![path]
    };
    for input in inputs {
        let info = input.metadata()?;
        let modified = info
            .modified()?
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?;
        let name = input
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or(io::ErrorKind::InvalidInput)?;
        key.push_str(&format!("{name}:{}:{};", info.len(), modified.as_nanos()));
    }
    Ok(key)
}

impl Peaks {
    pub(in crate::ui::waveform) fn load_with_preview(
        path: &Path,
        cancel: &AtomicBool,
        publish: impl FnOnce(Option<Self>),
    ) -> io::Result<Self> {
        let key = source(path).ok();
        let preview = key.as_ref().and_then(|key| read(path, key).ok());
        let missing = preview.is_none();
        publish(preview);
        let full = Self::load(path, cancel)?;
        if missing
            && !cancel.load(Ordering::Relaxed)
            && let Some(key) = key
        {
            // A read-only package or a failed cache write must not lose the waveform.
            let _ = write(path, &key, &full);
        }
        Ok(full)
    }
}

/// Only count or clear our own recognised preview for this exact source.
pub(in crate::ui) fn preview_bytes(path: &Path) -> io::Result<u64> {
    let file = path.with_file_name(NAME);
    let meta = file.symlink_metadata()?;
    if !meta.is_file() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    read(path, &source(path)?)?;
    Ok(meta.len())
}

fn write(path: &Path, key: &str, peaks: &Peaks) -> io::Result<()> {
    let Some((level, data)) = peaks
        .levels
        .iter()
        .enumerate()
        .find(|(_, blocks)| !blocks.is_empty() && blocks.len() <= MAX_WIDTH)
    else {
        return Ok(());
    };
    let width = data.len();
    let mut pixels = vec![0; width * HEIGHT];
    // Anti-aliased edges preserve the full 8-bit amplitude even in a short PNG.
    for (x, &[mic, discord]) in data.iter().enumerate() {
        let amplitude = usize::from(mic.max(discord)) * HALF;
        for y in 0..HALF {
            let value = amplitude.saturating_sub(y * 255).min(255) as u8;
            pixels[(HALF + y) * width + x] = value;
            pixels[(HALF - y - 1) * width + x] = value;
        }
    }
    let target = path.with_file_name(NAME);
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().ok_or(io::ErrorKind::InvalidInput)?)?;
    let mut encoder = png::Encoder::new(&mut file, width as u32, HEIGHT as u32);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.add_text_chunk(SOURCE.into(), format!("{key}{level}"))?;
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&pixels)?;
    writer.finish()?;
    if source(path)? == key {
        file.persist(target)?;
    }
    Ok(())
}

fn read(path: &Path, key: &str) -> io::Result<Peaks> {
    let target = path.with_file_name(NAME);
    let meta = target.symlink_metadata()?;
    if !meta.is_file() || meta.len() > MAX_FILE as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut decoder = png::Decoder::new(BufReader::new(fs::File::open(target)?));
    decoder.set_limits(png::Limits {
        bytes: MAX_FILE * 2,
    });
    let mut reader = decoder.read_info()?;
    let info = reader.info();
    let width = info.width as usize;
    if width > MAX_WIDTH
        || info.height != HEIGHT as u32
        || info.color_type != png::ColorType::Grayscale
        || info.bit_depth != png::BitDepth::Eight
        || info.animation_control.is_some()
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let level = info
        .uncompressed_latin1_text
        .iter()
        .find(|t| t.keyword == SOURCE)
        .and_then(|t| t.text.strip_prefix(key))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|&level| level < 16)
        .ok_or(io::ErrorKind::InvalidData)?;
    let mut pixels = vec![0; width * HEIGHT];
    reader.next_frame(&mut pixels)?;
    reader.finish()?;
    // The area under each half-column recovers its height. Reuse the normal
    // renderer so resizing or switching themes doesn't stretch or recolour a screenshot.
    let blocks = (0..width)
        .map(|x| {
            let sum: usize = (0..HALF).map(|y| usize::from(pixels[y * width + x])).sum();
            [(sum / HALF) as u8, 0]
        })
        .collect();
    let mut preview = Peaks::from_blocks(blocks);
    preview.base_level = level;
    Ok(preview)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn overview(peaks: &Peaks, seconds: f64, width: usize) -> Vec<u8> {
        let mut out = Vec::new();
        peaks.columns(0., seconds, width, |_, [a, b]| out.push(a.max(b)));
        out
    }

    #[test]
    fn png_matches_live_overview_at_different_window_sizes() -> io::Result<()> {
        let package = tempfile::Builder::new().suffix(".session").tempdir()?;
        let path = package.path().join("recording.aiff");
        fs::write(&path, b"legacy")?;
        let key = source(&path)?;
        for count in [256, MAX_WIDTH + 1, 720_023] {
            // Include silence, narrow impulses and an incomplete final block.
            let mut blocks = vec![[0; 2]; count];
            for (i, block) in blocks.iter_mut().enumerate().step_by(173) {
                block[i % 2] = (i % 256) as u8;
            }
            blocks[count - 1] = [0, 255];
            let full = Peaks::from_blocks(blocks);
            write(&path, &key, &full)?;
            let cached = read(&path, &key)?;
            for width in [311, 540, 811, 1200, 1920] {
                let duration = (count as f64 - 0.25) / 50.;
                assert_eq!(
                    overview(&cached, duration, width),
                    overview(&full, duration, width)
                );
            }
        }
        Ok(())
    }

    #[test]
    fn cached_image_arrives_before_scan_and_invalidates_for_either_source() -> io::Result<()> {
        for solo in [false, true] {
            let package = tempfile::Builder::new().suffix(".session").tempdir()?;
            let mix = package.path().join("recording.wav");
            let [mic, discord] = recording::track_paths(&mix);
            let mut recorder = recording::Recorder::start(mix, 0., solo)?;
            recorder.ingest(&[0.25; 3200], true, 0.);
            if !solo {
                recorder.ingest(&[0.8; 3200], false, 0.);
            }
            assert!(recorder.finish()?);
            let cancel = AtomicBool::new(false);
            let full = Peaks::load_with_preview(&mic, &cancel, |image| assert!(image.is_none()))?;
            let target = package.path().join(NAME);
            let png = fs::read(&target)?;
            assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
            // Cancel as soon as the preview arrives, before the first PCM read.
            let result = Peaks::load_with_preview(&mic, &cancel, |image| {
                let cached = image.expect("warm preview");
                assert_eq!(overview(&cached, 0.2, 10), overview(&full, 0.2, 10));
                cancel.store(true, Ordering::Relaxed);
            });
            assert!(matches!(result, Err(e) if e.kind() == io::ErrorKind::Interrupted));
            assert_eq!(fs::read(&target)?, png);
            cancel.store(false, Ordering::Relaxed);
            fs::write(&target, &png[..png.len() / 2])?;
            Peaks::load_with_preview(&mic, &cancel, |image| assert!(image.is_none()))?;
            assert!(read(&mic, &source(&mic)?).is_ok());
            let source_path = if solo { &mic } else { &discord };
            fs::File::options()
                .write(true)
                .open(source_path)?
                .set_modified(UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000))?;
            Peaks::load_with_preview(&mic, &cancel, |image| assert!(image.is_none()))?;
            assert!(read(&mic, &source(&mic)?).is_ok());
            // A blocked cache destination cannot disable playback or editing.
            fs::remove_file(&target)?;
            fs::create_dir(&target)?;
            let uncached =
                Peaks::load_with_preview(&mic, &cancel, |image| assert!(image.is_none()))?;
            assert_eq!(uncached.levels, full.levels);
        }
        Ok(())
    }
}
