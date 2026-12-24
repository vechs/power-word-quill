//! Review Queue and is:flagged must use the same evidence, scope and decisions.
use super::*;
use store::pages::PAGE_SIZE;

pub(super) struct Scan {
    library: Library,
    session: Option<Uuid>,
    speakers: Vec<String>,
    actors: Vec<String>,
    snapshot: Option<Transcript>,
}

impl Desktop {
    pub(super) fn review_scan(&self, session: Option<Uuid>) -> Option<Scan> {
        let data = self.transcript.as_ref()?;
        let snapshot = if data.pages.is_some() {
            // Share the immutable directory. Include the live tail, which may
            // not have reached SQLite yet, without copying the viewport cache.
            let mut snapshot = data.search_snapshot();
            snapshot.lines.clone_from(&data.lines);
            Some(snapshot)
        } else if self.live.is_some() || data.count() <= PAGE_SIZE {
            Some(data.clone())
        } else {
            // An archive opened by direct replay may be too big to clone on
            // the UI thread. Replay the requested scope in the worker instead.
            None
        };
        Some(Scan {
            library: self.library()?,
            session,
            speakers: self
                .current_campaign()
                .map(|c| c.channel_members.clone())
                .unwrap_or_default(),
            actors: self.review_actor_names(),
            snapshot,
        })
    }
}

impl Scan {
    pub(super) fn run(self, refs: &ReferenceLibrary) -> StorageResult<Vec<Finding>> {
        let entries = match self
            .snapshot
            .as_ref()
            .map(|data| entries(data, self.session))
        {
            Some(Ok(entries)) => entries,
            _ => {
                let data = match self.session {
                    Some(id) => self.library.load_session_view(id)?,
                    None => self.library.load_view()?,
                };
                entries(&data, self.session)?
            }
        };
        review::scan(
            &self.library.folder,
            &entries,
            &self.speakers,
            &self.actors,
            refs,
        )
    }
}

pub(super) fn entries(
    data: &Transcript,
    session: Option<Uuid>,
) -> StorageResult<Vec<review::Entry>> {
    let mut result = Vec::new();
    if let Some(pages) = &data.pages {
        let mut ids = data.display_indices(session).filter_map(|i| {
            let h = &pages.directory[i];
            (!h.foundry && !data.binned.contains(&h.id)).then_some(h.id)
        });
        loop {
            let batch: Vec<_> = ids.by_ref().take(PAGE_SIZE).collect();
            if batch.is_empty() {
                break;
            }
            let rows = pages.library.read_page(&batch, &data.revisions)?;
            result.extend(rows.iter().map(Line::review_entry));
        }
    }
    result.extend(
        data.display_rows(session)
            .filter(|line| line.foundry.is_none() && !data.binned.contains(&line.id))
            .map(Line::review_entry),
    );
    Ok(result)
}
