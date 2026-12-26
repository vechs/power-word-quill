//! A positive list of text fields for human-reviewed copies. The transfer
//! archive, HTML player and ordinary text formatter are deliberately separate.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Audience {
    Players,
    Public,
}

impl Audience {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Players => tr("Player copy…"),
            Self::Public => tr("Public copy…"),
        }
    }
}

// Deliberately narrower than Format. No archive, audio or metadata options.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum CopyFormat {
    Text,
    Markdown,
    Csv,
    Pdf,
    Html,
    Srt,
    WebVtt,
}

impl CopyFormat {
    pub(crate) const DOCUMENTS: [Self; 5] =
        [Self::Text, Self::Markdown, Self::Csv, Self::Pdf, Self::Html];

    pub(crate) const SUBTITLES: [Self; 2] = [Self::Srt, Self::WebVtt];

    pub(crate) fn timed(self) -> bool {
        matches!(self, Self::Srt | Self::WebVtt)
    }

    pub(crate) fn filename(self) -> &'static str {
        match self {
            Self::Text => "Transcript.txt",
            Self::Markdown => "Transcript.md",
            Self::Csv => "Transcript.csv",
            Self::Pdf => "Transcript.pdf",
            Self::Html => "Transcript.html",
            Self::Srt => "Transcript.srt",
            Self::WebVtt => "Transcript.vtt",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Text => tr("Text"),
            Self::Markdown => tr("Markdown"),
            Self::Csv => "CSV",
            Self::Pdf => "PDF",
            Self::Html => "HTML",
            Self::Srt => "SRT",
            Self::WebVtt => "WebVTT",
        }
    }
}

pub(crate) struct Approved<'a> {
    text: &'a str,
    timings: &'a [Timing],
}

// Identifiers in the review editor are local to this copy. Keep recordings,
// timings and page identity outside the editable text.
#[derive(PartialEq)]
struct Timing {
    recording: Uuid,
    offset: u64,
    duration: Option<u64>,
    page: usize,
}

impl Timing {
    fn prefix(&self, index: usize) -> String {
        format!("[{} {}]", index + 1, stamp(self.offset, true))
    }
}

// A deleted line omits just that cue. Require unmodified, increasing keys
// so deleting a line never shifts the remaining speech to a different time.
fn checked_captions<'a>(
    timings: &[Timing],
    page: Option<usize>,
    text: &'a str,
) -> Option<Vec<Caption<'a>>> {
    let mut result = Vec::new();
    let mut next = 0;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let index = line
            .strip_prefix('[')?
            .split_once(' ')?
            .0
            .parse::<usize>()
            .ok()?
            .checked_sub(1)?;
        let timing = timings.get(index)?;
        if index < next || page.is_some_and(|p| p != timing.page) {
            return None;
        }
        next = index + 1;
        let body = line.strip_prefix(&timing.prefix(index))?.trim();
        if !body.is_empty() {
            result.push(Caption {
                offset: timing.offset,
                duration: timing.duration,
                text: body.into(),
            });
        }
    }
    Some(result)
}

// Only the approved renderer can construct a browser page.
pub(crate) struct Page(String);

impl Page {
    pub(super) fn bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl Approved<'_> {
    fn write(&self, format: CopyFormat, out: &mut impl Write) -> io::Result<()> {
        let has_timing = !self.timings.is_empty();
        if format.timed() != has_timing {
            return Err(io::Error::other(tr(
                "The transcript changed. Review the copy again.",
            )));
        }
        match format {
            CopyFormat::Srt | CopyFormat::WebVtt => {
                let mut rows = checked_captions(self.timings, None, self.text)
                    .filter(|rows| !rows.is_empty())
                    .ok_or_else(|| io::Error::other(tr("The copy is empty.")))?;
                rows.sort_by_key(|row| row.offset);
                out.write_all(captions(rows.into_iter(), format == CopyFormat::WebVtt).as_bytes())
            }
            CopyFormat::Text => out.write_all(self.text.as_bytes()),
            CopyFormat::Pdf => pdf::reviewed(out, self.text),
            CopyFormat::Html => out.write_all(self.html().bytes()),
            CopyFormat::Markdown => {
                // A literal block prevents links, embeds or raw HTML in speech
                // from making network requests in a Markdown reader.
                for line in self.text.lines() {
                    writeln!(out, "    {}", line.replace('\r', "\n    "))?;
                }
                Ok(())
            }
            CopyFormat::Csv => {
                out.write_all(b"text\r\n")?;
                for line in self.text.lines() {
                    csv_field(out, line)?;
                    out.write_all(b"\r\n")?;
                }
                Ok(())
            }
        }
    }

    pub(crate) fn html(&self) -> Page {
        let text = self
            .text
            .replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;");
        Page(format!(
            r#"<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1"><title>PWQ</title>
<style>body{{color-scheme:light dark;background:Canvas;color:CanvasText;margin:3rem auto;max-width:44rem;padding:0 1.2rem}}pre{{white-space:pre-wrap;overflow-wrap:anywhere;font:1.1rem/1.7 system-ui}}</style>
</head><body><pre>{text}</pre></body></html>"#
        ))
    }
}

pub(crate) struct Scope {
    pub library: Library,
    pub campaign: Uuid,
    pub session: Option<Uuid>,
    pub selection: Option<BTreeSet<Uuid>>,
    pub audience: Audience,
    pub speaker_label: &'static str,
}

#[derive(PartialEq)]
pub(crate) struct Snapshot {
    pub pages: Vec<String>,
    // Never written out. Invalidate review even if another row with the
    // exact same dialogue has replaced a binned or merged entry.
    pub ids: Vec<Uuid>,
    // Names stay private. Only reviewed subtitle copies include relative timing.
    names: BTreeSet<String>,
    timings: Vec<Timing>,
}

impl Snapshot {
    pub(crate) fn valid_page(&self, page: usize, text: &str) -> bool {
        self.timings.is_empty() || checked_captions(&self.timings, Some(page), text).is_some()
    }

    pub(crate) fn masker(&self) -> Option<quill_core::replace::NameMask> {
        quill_core::replace::NameMask::new(self.names.iter().map(String::as_str))
    }
}

impl Scope {
    pub(crate) fn load(&self) -> StorageResult<Snapshot> {
        self.load_for(false)
    }

    pub(crate) fn load_for(&self, timed: bool) -> StorageResult<Snapshot> {
        let transcript = match self.session {
            Some(id) => self.library.load_session_view(id)?,
            None if self.selection.is_some() => self.library.load_view()?,
            None => {
                return Err(
                    io::Error::other(tr("Select a single session for this export.")).into(),
                );
            }
        };
        let mut pages = Vec::new();
        let mut timings: Vec<Timing> = Vec::new();
        let mut lookup = self.library.audio_lookup(false);
        let mut page = String::new();
        let mut ids = Vec::new();
        let mut aliases = BTreeMap::new();
        let mut names = BTreeSet::new();
        let mut included = BTreeSet::new();
        let visible = |line: &&Line| {
            !transcript.binned.contains(&line.id)
                && line.foundry.is_none()
                && !line.source.eq_ignore_ascii_case("foundry")
                && !line.text.trim().is_empty()
        };
        for line in transcript.display_rows(self.session).filter(visible) {
            if self
                .selection
                .as_ref()
                .is_some_and(|s| !s.contains(&line.id))
            {
                continue;
            }
            let name = match self.audience {
                Audience::Public => {
                    included.insert(line.session);
                    let next = aliases.len() + 1;
                    let number = aliases.entry(&line.speaker).or_insert(next);
                    format!("{} {number}", self.speaker_label)
                }
                Audience::Players => match &line.actor {
                    Some(actor) => format!("{} ({actor})", line.speaker),
                    None => line.speaker.clone(),
                },
            };
            // Bound editor work per page without breaking an utterance.
            if !page.is_empty()
                && (ids.len() % 40 == 0 || page.len() + name.len() + line.text.len() > 8000)
            {
                pages.push(std::mem::take(&mut page));
            }
            if !page.is_empty() {
                page.push('\n');
            }
            if timed {
                let recording = line.audio_session_id.unwrap_or(line.session);
                if timings
                    .first()
                    .is_some_and(|first| first.recording != recording)
                {
                    return Err(io::Error::other(tr(
                        "Select entries from one recording for reviewed subtitles.",
                    ))
                    .into());
                }
                let seconds = lookup
                    .locate(line)?
                    .map(|(_, position)| position)
                    .or(line.recording_offset)
                    .unwrap_or_else(|| (line.time - line.session_start).max(0.));
                let timing = Timing {
                    recording,
                    offset: (seconds * 1000.).round() as u64,
                    duration: line.duration_ms,
                    page: pages.len(),
                };
                page.push_str(&timing.prefix(timings.len()));
                page.push(' ');
                timings.push(timing);
                page.push_str(
                    &format!("{name}: {}", line.text)
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" "),
                );
            } else {
                page.push_str(&name);
                page.push_str(": ");
                page.push_str(&line.text);
            }
            ids.push(line.id);
        }
        if ids.is_empty() {
            return Err(io::Error::other(tr(
                "Select one or more transcript entries with Shift-click first.",
            ))
            .into());
        }
        pages.push(page);
        // A selected line can mention people who spoke outside that range.
        // Their labels are local review hints only. Do not add their rows to
        // the handout or consider campaigns, sessions or Bin entries outside it.
        if !included.is_empty() {
            for line in transcript.display_rows(self.session).filter(visible) {
                if included.contains(&line.session) {
                    for value in std::iter::once(&line.speaker).chain(line.actor.iter()) {
                        if !names.contains(value) {
                            names.insert(value.clone());
                        }
                    }
                }
            }
        }
        Ok(Snapshot {
            pages,
            ids,
            names,
            timings,
        })
    }

    pub(crate) fn approve<'a>(
        &self,
        original: &'a Snapshot,
        edited: &'a str,
    ) -> StorageResult<Approved<'a>> {
        if edited.trim().is_empty() || self.load_for(!original.timings.is_empty())? != *original {
            return Err(
                io::Error::other(tr("The transcript changed. Review the copy again.")).into(),
            );
        }
        Ok(Approved {
            text: edited,
            timings: &original.timings,
        })
    }

    pub(crate) fn save(
        &self,
        original: &Snapshot,
        edited: &str,
        format: CopyFormat,
        destination: &Path,
    ) -> StorageResult<()> {
        let destination = output_path(destination, None)?;
        let approved = self.approve(original, edited)?;
        let mut temp =
            NamedTempFile::new_in(destination.parent().unwrap_or_else(|| Path::new(".")))?;
        {
            let mut writer = BufWriter::new(temp.as_file_mut());
            approved.write(format, &mut writer)?;
            writer.flush()?;
        }
        temp.as_file().sync_all()?;
        // Never allow a share to replace the source or an existing handout.
        temp.persist_noclobber(destination)?;
        Ok(())
    }
}
