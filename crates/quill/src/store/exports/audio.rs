//! Use the same source identities and compact recording clock as playback.
//! Read isolated PCM directly and decode legacy mixes through local FFmpeg.
use super::*;
mod mute;
use crate::media;
pub(crate) use mute::MutedCopy;
pub(super) use mute::MutedWave;
use quill_core::recording;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    process::Stdio,
};

// Guard delayed conversion and streaming against replacement or editing
// after the owner reviewed a source. Do not follow a substituted symlink.
#[derive(Clone, PartialEq)]
pub(super) struct TrackStamp {
    path: PathBuf,
    len: u64,
    modified: std::time::SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl TrackStamp {
    pub(super) fn read(path: PathBuf) -> io::Result<Self> {
        let meta = fs::symlink_metadata(&path)?;
        if !meta.is_file() {
            return Err(absent());
        }
        Self::from_metadata(path, &meta)
    }

    fn from_metadata(path: PathBuf, meta: &fs::Metadata) -> io::Result<Self> {
        Ok(Self {
            path,
            len: meta.len(),
            modified: meta.modified()?,
            #[cfg(unix)]
            identity: {
                use std::os::unix::fs::MetadataExt;
                (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
            },
        })
    }

    pub(super) fn verify(&self, open: Option<&File>) -> io::Result<()> {
        let replaced = match open {
            Some(file) => *self != Self::from_metadata(self.path.clone(), &file.metadata()?)?,
            None => false,
        };
        if replaced || *self != Self::read(self.path.clone())? {
            return Err(io::Error::other(tr(
                "The recording changed. Select the range again.",
            )));
        }
        Ok(())
    }
}

struct Span {
    path: PathBuf,
    start: u64,
    end: Option<u64>,
}

fn absent() -> io::Error {
    io::Error::other(tr("No recording is available for this selection."))
}

fn locate(lookup: &mut AudioLookup<'_>, line: &Line) -> StorageResult<Span> {
    let (path, start) = lookup.locate(line)?.ok_or_else(absent)?;
    Ok(Span {
        path: path.into(),
        start: (start * 1000.).round() as u64,
        end: None,
    })
}

fn append_pcm(span: &Span, output: &mut impl Write) -> StorageResult<()> {
    let start = span.start.saturating_mul(16);
    let frames = span.end.map_or(u64::MAX, |end| {
        end.saturating_sub(span.start).saturating_mul(16)
    });
    if frames == 0 {
        return Err(absent().into());
    }
    if let Some(bytes) = recording::solo_bytes(&span.path)? {
        let mut mic = File::open(&recording::track_paths(&span.path)[0])?;
        let header = mic
            .metadata()?
            .len()
            .checked_sub(bytes)
            .ok_or_else(absent)?;
        mic.seek(SeekFrom::Start(header + start.min(bytes / 2) * 2))?;
        io::copy(&mut mic.take(frames.saturating_mul(2)), output)?;
    } else if recording::open_tracks(&span.path)?.is_some() {
        recording::mix_pcm(&span.path, start, frames, &mut *output)?;
    } else {
        let mut cmd = media::command("ffmpeg");
        cmd.args(["-nostdin", "-loglevel", "error", "-ss"])
            .arg(format!("{:.3}", span.start as f64 / 1000.))
            .arg("-i")
            .arg(&span.path);
        if let Some(end) = span.end {
            cmd.arg("-t")
                .arg(format!("{:.3}", (end - span.start) as f64 / 1000.));
        }
        let mut child = cmd
            .args([
                "-map", "0:a:0", "-vn", "-ar", "16000", "-ac", "1", "-f", "s16le", "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        // Never let the decoder write unfiltered samples to a shared path.
        let copied = io::copy(&mut child.stdout.take().ok_or_else(absent)?, output);
        let status = child.wait()?;
        copied?;
        if !status.success() {
            return Err(absent().into());
        }
    }
    Ok(())
}

pub(super) fn mp3(input: &Path, output: &Path) -> StorageResult<()> {
    if recording::open_tracks(input)?.is_some() {
        // Keep the temporary mix off disk for long HTML exports.
        let mut process = media::command("ffmpeg")
            .args([
                "-nostdin",
                "-loglevel",
                "error",
                "-f",
                "s16le",
                "-ar",
                "16000",
                "-ac",
                "1",
                "-i",
                "pipe:0",
                "-c:a",
                "libmp3lame",
                "-b:a",
                "48k",
            ])
            .arg(output)
            .stdin(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let result = recording::mix_pcm(
            input,
            0,
            u64::MAX,
            process.stdin.take().expect("piped stdin"),
        );
        let status = process.wait()?;
        if !status.success() {
            return Err(absent().into());
        }
        result?;
    } else {
        media::run_ffmpeg([
            "-i".as_ref(),
            input.as_os_str(),
            "-map".as_ref(),
            "0:a:0".as_ref(),
            "-map_metadata".as_ref(),
            "-1".as_ref(),
            "-vn".as_ref(),
            "-ar".as_ref(),
            "16000".as_ref(),
            "-ac".as_ref(),
            "1".as_ref(),
            "-c:a".as_ref(),
            "libmp3lame".as_ref(),
            "-b:a".as_ref(),
            "48k".as_ref(),
            output.as_os_str(),
        ])?;
    }
    Ok(())
}

// Chapter boundary calculation runs against the freshly projected markers,
// so merged anchors, hidden rows and deleted chapters cannot shift a clip.
fn chapter(
    library: &Library,
    session: Uuid,
    id: Uuid,
    lines: &[&Line],
) -> StorageResult<std::ops::Range<usize>> {
    let snapshot = quill_core::chapters::request(
        json!({"action":"load","session":session,"folder":library.folder}),
    )?;
    let mut chapters = snapshot["markers"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|m| m["kind"] == "chapter");
    let marker = chapters.find(|m| m["id"] == json!(id)).ok_or_else(absent)?;
    let position = |marker: &Value| -> io::Result<usize> {
        let key: Uuid = serde_json::from_value(marker["lineID"].clone())?;
        lines
            .iter()
            .position(|line| line.id == key)
            .ok_or_else(absent)
    };
    let start = position(marker)?;
    let end = chapters
        .find(|m| m["lineID"] != marker["lineID"])
        .map(position)
        .transpose()?
        .unwrap_or(lines.len());
    if start >= end {
        return Err(absent().into());
    }
    Ok(start..end)
}

fn spans(
    library: &Library,
    session: Uuid,
    chapter_id: Option<Uuid>,
    lines: &[&Line],
) -> StorageResult<Vec<Span>> {
    if chapter_id.is_none()
        && let Some((path, _)) = library.recording(session, false)?
    {
        return Ok(vec![Span {
            path,
            start: 0,
            end: None,
        }]);
    }
    let mut lookup = library.audio_lookup(false);
    let range = if let Some(id) = chapter_id {
        chapter(library, session, id, lines)?
    } else {
        0..lines.len()
    };
    let mut parts: Vec<Span> = Vec::new();
    let mut previous = None;
    for i in range.clone() {
        let source = lines[i].audio_session_id.unwrap_or(session);
        if previous == Some(source) {
            continue;
        }
        let mut span = locate(&mut lookup, lines[i])?;
        if i != range.start || chapter_id.is_none() {
            span.start = 0;
        }
        previous = Some(source);
        parts.push(span);
    }
    let last = parts.last_mut().ok_or_else(absent)?;
    if let Some(boundary) = lines.get(range.end) {
        let next = locate(&mut lookup, boundary)?;
        if last.path == next.path {
            last.end = Some(next.start);
        }
    }
    Ok(parts)
}

pub(super) fn decode_wav(path: PathBuf, destination: &Path) -> StorageResult<()> {
    write_wav(
        &[Span {
            path,
            start: 0,
            end: None,
        }],
        destination,
    )
}

fn write_wav(parts: &[Span], destination: &Path) -> StorageResult<()> {
    // Reserve an RF64-sized header. For RIFF we put the extra space in a
    // standard JUNK chunk before data rather than buffering the recording.
    let mut temp = NamedTempFile::new_in(destination.parent().unwrap_or_else(|| Path::new(".")))?;
    let file = temp.as_file_mut();
    file.seek(SeekFrom::Start(80))?;
    for span in parts {
        let position = file.stream_position()?;
        append_pcm(span, file)?;
        if file.stream_position()? <= position {
            return Err(absent().into());
        }
    }
    finish_wav(file)?;
    temp.persist(destination)?;
    Ok(())
}

fn finish_wav(file: &mut File) -> StorageResult<()> {
    let bytes = file
        .stream_position()?
        .checked_sub(80)
        .filter(|n| *n > 0)
        .ok_or_else(absent)?;
    let mut header = recording::wav_header(bytes);
    if header.len() == 44 {
        let size = u32::try_from(bytes + 72).map_err(|_| absent())?;
        header[4..8].copy_from_slice(&size.to_le_bytes());
        header.splice(36..36, *b"JUNK\x1c\0\0\0");
        header.splice(44..44, [0; 28]);
    }
    file.rewind()?;
    file.write_all(&header)?;
    file.sync_all()?;
    Ok(())
}

pub(super) fn save(
    request: &Request,
    library: &Library,
    lines: &[&Line],
    destination: &Path,
) -> StorageResult<()> {
    if request.format != Format::Clips {
        let id = if let Format::Chapter(id) = request.format {
            Some(id)
        } else {
            None
        };
        let parts = spans(library, request.session.ok_or_else(absent)?, id, lines)?;
        return write_wav(&parts, destination);
    }
    let staging = tempfile::tempdir()?;
    let mut lookup = library.audio_lookup(false);
    let mut entries = Vec::new();
    for (index, line) in lines
        .iter()
        .enumerate()
        .filter(|(_, line)| request.clips.contains(&line.id))
    {
        let mut span = locate(&mut lookup, line)?;
        let duration = if let Some(d) = line.duration_ms.filter(|&n| n > 0) {
            d
        } else {
            let next = lines[index + 1..].iter().find(|next| {
                next.session == line.session
                    && next.audio_session_id == line.audio_session_id
                    && next.source == line.source
            });
            match next {
                Some(next) => locate(&mut lookup, next)?
                    .start
                    .saturating_sub(span.start)
                    .min(5000),
                None => 5000,
            }
        };
        span.end = Some(span.start.saturating_add(duration));
        if request.clips.len() == 1 {
            return write_wav(&[span], destination);
        }
        let name = format!("{:04}-{}.wav", entries.len() + 1, line.id);
        let path = staging.path().join(&name);
        write_wav(&[span], &path)?;
        entries.push(Entry::File { name, path });
    }
    if entries.len() != request.clips.len() {
        return Err(absent().into());
    }
    zip_export::write_archive(Manifest {
        destination: destination.to_owned(),
        entries,
    })
}
