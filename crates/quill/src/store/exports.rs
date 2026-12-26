//! Human-readable exports from the replayed archive. The lossless transfer
//! ZIP continues to use its own index, feed and source-track handling.
mod audio;
pub(crate) use audio::MutedCopy;
mod html;
mod pdf;
pub(crate) mod reviewed;
pub(crate) mod web;
use super::*;
use crate::i18n::tr;
use quill_core::zip_export::{self, Entry, Manifest};
use std::io::{BufWriter, Write};
use tempfile::NamedTempFile;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Zip,
    Markdown,
    Text,
    Srt,
    WebVtt,
    Html(bool),
    Pdf,
    Csv,
    Recording,
    Clips,
    Chapter(Uuid),
}

impl Format {
    pub(crate) fn needs_audio(self) -> bool {
        matches!(
            self,
            Self::Zip | Self::Recording | Self::Clips | Self::Chapter(_) | Self::Html(true)
        )
    }
}

pub(crate) struct Request {
    pub(crate) format: Format,
    pub(crate) session: Option<Uuid>,
    pub(crate) clips: BTreeSet<Uuid>,
    pub(crate) multi_track: bool,
}

impl Request {
    pub(crate) fn extension(&self) -> &'static str {
        match self.format {
            Format::Zip => "zip",
            Format::Markdown => "md",
            Format::Text => "txt",
            Format::Srt | Format::WebVtt if self.multi_track => "zip",
            Format::Srt => "srt",
            Format::WebVtt => "vtt",
            Format::Html(_) => "html",
            Format::Pdf => "pdf",
            Format::Csv => "csv",
            Format::Clips if self.clips.len() > 1 => "zip",
            Format::Recording | Format::Clips | Format::Chapter(_) => "wav",
        }
    }

    // The native save sheet allows an existing file and may follow directory
    // links. Resolve its parent before creating a temp file, then use that
    // directory for the entire export. A recording must never become its own
    // mixed copy, even if its file extension is correct.
    fn output_path(&self, destination: &Path) -> StorageResult<PathBuf> {
        let unsafe_target = || {
            io::Error::other(tr(
                "Choose an export file outside PWQ session folders. Keep existing recordings and data files intact.",
            ))
        };
        let name = destination.file_name().ok_or_else(unsafe_target)?;
        let parent = destination
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let folder = fs::canonicalize(parent)?;
        if folder.ancestors().any(|dir| {
            dir.file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case(".callnotes"))
                || dir
                    .extension()
                    .is_some_and(|s| s.eq_ignore_ascii_case("session"))
        }) || name.eq_ignore_ascii_case(".call-notes-campaigns.json")
            || destination
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("jsonl"))
        {
            return Err(unsafe_target().into());
        }
        let path = folder.join(name);
        match fs::symlink_metadata(&path) {
            Ok(meta)
                if meta.is_file()
                    && path
                        .extension()
                        .is_some_and(|s| s.eq_ignore_ascii_case(self.extension())) => {}
            Ok(_) => return Err(unsafe_target().into()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
        Ok(path)
    }

    pub(crate) fn save(
        &self,
        library: &Library,
        destination: &Path,
        campaign: campaigns::Campaign,
        references: &quill_core::references::Library,
    ) -> StorageResult<()> {
        let destination = self.output_path(destination)?;
        let data = match self.session {
            Some(id) => library.load_session_view(id)?,
            None => library.load_view()?,
        };
        if self.format == Format::Zip {
            return library.export_zip(destination, &data, self.session, campaign, references);
        }
        let lines = data
            .display_rows(self.session)
            .filter(|l| !data.binned.contains(&l.id))
            .collect::<Vec<_>>();
        if matches!(
            self.format,
            Format::Recording | Format::Clips | Format::Chapter(_)
        ) {
            return audio::save(self, library, &lines, &destination);
        }
        if lines.is_empty() {
            return Err(
                io::Error::other(tr("Choose a session with a transcript or recording.")).into(),
            );
        }
        let title = &campaign.name;
        let labels = data
            .sessions
            .iter()
            .map(|s| (s.id, s.label()))
            .collect::<BTreeMap<_, _>>();
        let mut lookup = library.audio_lookup(false);
        let mut sources = Vec::new();
        let mut indexes = BTreeMap::new();
        let mut rows = Vec::with_capacity(lines.len());
        for line in &lines {
            let mut offset = line
                .recording_offset
                .unwrap_or_else(|| (line.time - line.session_start).max(0.));
            let mut track = None;
            if matches!(
                self.format,
                Format::Csv | Format::Srt | Format::WebVtt | Format::Html(true)
            ) && let Some((path, position)) = lookup.locate(line)?
            {
                offset = position;
                let id = line.audio_session_id.unwrap_or(line.session);
                track = Some(*indexes.entry(id).or_insert_with(|| {
                    sources.push(path.to_owned());
                    sources.len() - 1
                }));
            }
            rows.push(Row {
                line,
                session: labels.get(&line.session).map_or("", String::as_str),
                offset: (offset * 1000.).round() as u64,
                track,
            });
        }
        if matches!(self.format, Format::Html(true)) && sources.is_empty() {
            return Err(
                io::Error::other(tr("No recording is available for this selection.")).into(),
            );
        }
        if matches!(self.format, Format::Srt | Format::WebVtt) {
            return subtitles(
                &rows,
                self.format == Format::WebVtt,
                self.multi_track,
                destination,
            );
        }
        let mut temp =
            NamedTempFile::new_in(destination.parent().unwrap_or_else(|| Path::new(".")))?;
        {
            let mut output = BufWriter::new(temp.as_file_mut());
            match self.format {
                Format::Markdown => output
                    .write_all(markdown(title, &lines, &data.highlights, references).as_bytes())?,
                Format::Text => plain(&mut output, title, &rows)?,
                Format::Pdf => pdf::write(&mut output, title, &rows)?,
                Format::Csv => csv(&mut output, &rows)?,
                Format::Html(_) => html::write(&mut output, title, &rows, &sources)?,
                _ => unreachable!(),
            }
            output.flush()?;
        }
        temp.as_file().sync_all()?;
        temp.persist(destination)?;
        Ok(())
    }
}

struct Row<'a> {
    line: &'a Line,
    session: &'a str,
    offset: u64,
    track: Option<usize>,
}

impl Row<'_> {
    fn speaker(&self) -> String {
        let speaker = &self.line.speaker;
        match self.line.actor.as_deref() {
            Some(actor) => format!("{speaker} ({actor})"),
            None => speaker.clone(),
        }
    }
}

fn plain(out: &mut impl Write, title: &str, rows: &[Row]) -> io::Result<()> {
    writeln!(out, "{title}")?;
    let mut previous = None;
    for row in rows {
        if previous != Some(row.line.session) {
            writeln!(out, "\n{}\n", row.session)?;
            previous = Some(row.line.session);
        }
        writeln!(
            out,
            "[{}] {}: {}",
            clock(row.line.time),
            row.speaker(),
            row.line.text
        )?;
    }
    Ok(())
}

fn csv_field(out: &mut impl Write, field: &str) -> io::Result<()> {
    // CSV quoting alone does not neutralise spreadsheet formulas.
    let guard = if field.trim_start().starts_with(['=', '+', '-', '@'])
        || field.starts_with(['\t', '\r', '\n'])
    {
        "'"
    } else {
        ""
    };
    write!(out, "\"{guard}{}\"", field.replace('"', "\"\""))
}

fn csv(out: &mut impl Write, rows: &[Row]) -> io::Result<()> {
    write!(
        out,
        "session_id,session,entry_id,timestamp,recording_id,offset_ms,duration_ms,source,speaker,actor,tag,text\r\n"
    )?;
    for row in rows {
        let l = row.line;
        for (index, field) in [
            l.session.to_string(),
            row.session.into(),
            l.id.to_string(),
            local(l.time).to_rfc3339(),
            l.audio_session_id.unwrap_or(l.session).to_string(),
            row.offset.to_string(),
            l.duration_ms.map(|n| n.to_string()).unwrap_or_default(),
            l.source.clone(),
            l.speaker.clone(),
            l.actor.clone().unwrap_or_default(),
            l.tag.clone(),
            l.text.clone(),
        ]
        .iter()
        .enumerate()
        {
            if index != 0 {
                write!(out, ",")?;
            }
            csv_field(out, field)?;
        }
        write!(out, "\r\n")?;
    }
    Ok(())
}

fn stamp(ms: u64, vtt: bool) -> String {
    let separator = if vtt { '.' } else { ',' };
    format!(
        "{:02}:{:02}:{:02}{separator}{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1_000 % 60,
        ms % 1_000
    )
}

struct Caption<'a> {
    offset: u64,
    duration: Option<u64>,
    text: std::borrow::Cow<'a, str>,
}

fn captions<'a>(rows: impl Iterator<Item = Caption<'a>>, vtt: bool) -> String {
    use std::fmt::Write as _;
    let mut rows = rows.enumerate().peekable();
    let mut text = if vtt {
        "WEBVTT\n\n".to_string()
    } else {
        String::new()
    };
    while let Some((i, row)) = rows.next() {
        let duration = row.duration.filter(|&d| d > 0).unwrap_or_else(|| {
            rows.peek().map_or(3000, |(_, next)| {
                next.offset.saturating_sub(row.offset).clamp(1, 3000)
            })
        });
        let content = row
            .text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        writeln!(
            text,
            "{}\n{} --> {}\n{content}\n",
            i + 1,
            stamp(row.offset, vtt),
            stamp(row.offset.saturating_add(duration), vtt)
        )
        .expect("String");
    }
    text
}

fn cues(rows: &mut [&Row], vtt: bool) -> String {
    rows.sort_by_key(|row| row.offset);
    let captions_to_write = rows.iter().map(|row| Caption {
        offset: row.offset,
        duration: row.line.duration_ms,
        text: format!("{}: {}", row.speaker(), row.line.text).into(),
    });
    captions(captions_to_write, vtt)
}

fn subtitles(rows: &[Row], vtt: bool, archive: bool, destination: PathBuf) -> StorageResult<()> {
    let mut groups = BTreeMap::new();
    for row in rows {
        groups
            .entry((
                row.line.session,
                row.line.audio_session_id.unwrap_or(row.line.session),
            ))
            .or_insert_with(Vec::new)
            .push(row);
    }
    if !archive && groups.len() == 1 {
        let mut temp =
            NamedTempFile::new_in(destination.parent().unwrap_or_else(|| Path::new(".")))?;
        temp.write_all(
            cues(
                &mut groups.into_values().next().expect("one recording"),
                vtt,
            )
            .as_bytes(),
        )?;
        temp.persist(destination)?;
        return Ok(());
    }
    if !archive {
        return Err(io::Error::other(tr(
            "The campaign or session changed. Choose the session again.",
        ))
        .into());
    }
    let extension = if vtt { "vtt" } else { "srt" };
    let entries = groups
        .into_iter()
        .map(|((session, recording), mut group)| Entry::Text {
            name: format!("{session}/{recording}.{extension}"),
            text: cues(&mut group, vtt),
        })
        .collect();
    zip_export::write_archive(Manifest {
        destination,
        entries,
    })
}

#[cfg(test)]
mod tests;
