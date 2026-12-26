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
            Self::Players => tr("Player copy (.txt)"),
            Self::Public => tr("Public copy (.txt)"),
        }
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
}

impl Scope {
    pub(crate) fn load(&self) -> StorageResult<Snapshot> {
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
        let mut page = String::new();
        let mut ids = Vec::new();
        let mut aliases = BTreeMap::new();
        for line in transcript.display_rows(self.session) {
            if transcript.binned.contains(&line.id)
                || line.foundry.is_some()
                || line.source.eq_ignore_ascii_case("foundry")
                || line.text.trim().is_empty()
                || self
                    .selection
                    .as_ref()
                    .is_some_and(|s| !s.contains(&line.id))
            {
                continue;
            }
            let name = match self.audience {
                Audience::Public => {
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
            page.push_str(&name);
            page.push_str(": ");
            page.push_str(&line.text);
            ids.push(line.id);
        }
        if ids.is_empty() {
            return Err(io::Error::other(tr(
                "Select one or more transcript entries with Shift-click first.",
            ))
            .into());
        }
        pages.push(page);
        Ok(Snapshot { pages, ids })
    }

    pub(crate) fn save(
        &self,
        original: &Snapshot,
        edited: &str,
        destination: &Path,
    ) -> StorageResult<()> {
        if edited.trim().is_empty() || self.load()? != *original {
            return Err(
                io::Error::other(tr("The transcript changed. Review the copy again.")).into(),
            );
        }
        let mut temp =
            NamedTempFile::new_in(destination.parent().unwrap_or_else(|| Path::new(".")))?;
        temp.write_all(edited.as_bytes())?;
        temp.as_file().sync_all()?;
        // Never allow a share to replace the source or an existing handout.
        temp.persist_noclobber(destination)?;
        Ok(())
    }
}
