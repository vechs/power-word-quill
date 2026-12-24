//! Keep only navigation metadata for the full archive. Text and edit data
//! travel in pages ordered by the current filtered timeline, not by rowid.
use super::*;
use quill_core::storage::{EntryHeader, Index};
use std::{borrow::Cow, collections::HashMap, sync::Arc};

pub(crate) const PAGE_SIZE: usize = 512;
const CAPACITY: usize = 5;

#[derive(Clone)]
pub(crate) struct Pages {
    pub directory: Arc<Vec<EntryHeader>>,
    pub library: Library,
    cache: Vec<Page>,
    // Labels for the notebook, independent of the currently visible page.
    pub speakers: HashMap<Uuid, String>,
    pub tail: Option<(Uuid, String, Option<String>)>,
    pub pending: Option<Uuid>,
}

#[derive(Clone)]
struct Page {
    key: Uuid,
    rows: HashMap<Uuid, Line>,
}

pub(crate) fn compact(value: Value) -> StorageResult<Line> {
    let confidence = value["indexedConfidence"].as_f64();
    let mut line: Line = serde_json::from_value(value)?;
    line.indexed_confidence = confidence.map(|c| c as f32);
    Ok(line)
}

impl Pages {
    pub(super) fn new(library: Library, directory: Vec<EntryHeader>) -> Self {
        Self {
            library,
            directory: Arc::new(directory),
            cache: Default::default(),
            speakers: HashMap::new(),
            tail: None,
            pending: None,
        }
    }

    // A highlight may point to an absorbed line. Resolve it only after
    // assembly has remapped anchors. Retain its label and legacy excerpt,
    // never an entire off-screen row.
    pub(super) fn hydrate_labels(
        &mut self,
        index: &Index,
        marks: &mut [(Uuid, Highlight)],
    ) -> StorageResult<()> {
        if let Some(last) = self.directory.last()
            && !last.foundry
        {
            let l = compact(index.entries_by_id(&[last.id])?.remove(0))?;
            self.tail = Some((last.id, l.speaker, l.actor));
        }
        if marks.is_empty() {
            return Ok(());
        }
        let mut wanted = HashMap::<_, Vec<_>>::new();
        for (_, mark) in marks {
            wanted.entry(mark.line).or_default().push(mark);
        }
        let ids = self
            .directory
            .iter()
            .filter(|h| wanted.contains_key(&h.id))
            .map(|h| h.id)
            .collect::<Vec<_>>();
        for chunk in ids.chunks(PAGE_SIZE) {
            for row in index.entries_by_id(chunk)? {
                let l = compact(row)?;
                if let Some(group) = wanted.remove(&l.id) {
                    for mark in group {
                        if mark.quote.is_none() {
                            mark.quote = mark.excerpt(&l);
                        }
                    }
                }
                self.speakers.insert(l.id, l.speaker);
            }
        }
        Ok(())
    }

    pub fn insert(&mut self, key: Uuid, rows: Vec<Line>) {
        self.cache.retain(|p| p.key != key);
        if self.cache.len() == CAPACITY {
            self.cache.remove(0);
        }
        self.cache.push(Page {
            key,
            rows: rows.into_iter().map(|l| (l.id, l)).collect(),
        });
    }

    pub fn touch(&mut self, key: Uuid) -> bool {
        if let Some(i) = self.cache.iter().position(|p| p.key == key) {
            self.cache[i..].rotate_left(1);
            true
        } else {
            false
        }
    }

    pub fn clear(&mut self) {
        self.pending = None;
        self.cache.clear();
    }

    pub fn cached(&self, id: Uuid) -> Option<&Line> {
        self.cache.iter().rev().find_map(|p| p.rows.get(&id))
    }

    #[cfg(test)]
    pub fn resident(&self) -> usize {
        self.cache.iter().map(|p| p.rows.len()).sum()
    }
}

impl Library {
    // A page must have the same ordering and contents as the directory that
    // requested it. A failed check tells the UI to refresh its snapshot.
    pub fn read_page(
        &self,
        ids: &[Uuid],
        revisions: &HashMap<Uuid, String>,
    ) -> StorageResult<Vec<Line>> {
        let index = Index::snapshot(&self.folder)?;
        let current: HashMap<_, _> = index.revisions()?.into_iter().collect();
        let rows = index.entries_by_id(ids)?;
        let lines = rows
            .into_iter()
            .map(compact)
            .collect::<StorageResult<Vec<_>>>()?;
        if lines.len() != ids.len()
            || lines.iter().zip(ids).any(|(l, id)| {
                l.id != *id
                    || current
                        .get(&l.session)
                        .is_none_or(|stamp| revisions.get(&l.session) != Some(stamp))
            })
        {
            return Err(io::Error::other("Transcript snapshot changed").into());
        }
        Ok(lines)
    }
}

pub(super) fn header(l: &Line) -> EntryHeader {
    EntryHeader {
        id: l.id,
        session: l.session,
        session_start: l.session_start,
        time: l.time,
        foundry: l.foundry.is_some(),
        discord: l.source == "Discord",
        panel: 0,
        origin_line_id: l.origin_line_id,
        absorbed_ids: l.absorbed_ids.clone(),
        duration_ms: l.duration_ms,
        recording_offset: l.recording_offset,
        audio_session_id: l.audio_session_id,
    }
}

impl Transcript {
    // For a paged view only the live tail lives in lines. Bulk consumers
    // explicitly request their scope rather than seeing a partial archive.
    pub fn search_snapshot(&self) -> Self {
        Self {
            pages: self.pages.as_ref().map(|p| {
                Box::new(Pages {
                    directory: Arc::clone(&p.directory),
                    library: p.library.clone(),
                    cache: Vec::new(),
                    speakers: HashMap::new(),
                    tail: None,
                    pending: None,
                })
            }),
            lines: Vec::new(),
            revisions: self.revisions.clone(),
            binned: self.binned.clone(),
            sessions: self.sessions.clone(),
            highlights: self.highlights.clone(),
        }
    }

    pub fn directory(&self) -> &[EntryHeader] {
        self.pages.as_ref().map_or(&[], |p| p.directory.as_slice())
    }

    pub fn count(&self) -> usize {
        self.directory().len() + self.lines.len()
    }

    pub fn headers(&self) -> impl DoubleEndedIterator<Item = EntryHeader> + '_ {
        self.directory()
            .iter()
            .cloned()
            .chain(self.lines.iter().map(header))
    }

    pub fn header(&self, i: usize) -> Option<EntryHeader> {
        let dir = self.directory();
        if i < dir.len() {
            Some(dir[i].clone())
        } else {
            self.lines.get(i - dir.len()).map(header)
        }
    }

    pub fn cached(&self, i: usize) -> Option<&Line> {
        let dir = self.directory();
        if i < dir.len() {
            self.pages.as_ref()?.cached(dir[i].id)
        } else {
            self.lines.get(i - dir.len())
        }
    }

    pub fn lookup(&self, id: Uuid) -> Option<Cow<'_, Line>> {
        if let Some(line) = self
            .lines
            .iter()
            .find(|l| l.id == id)
            .or_else(|| self.pages.as_ref()?.cached(id))
        {
            return Some(Cow::Borrowed(line));
        }
        let pages = self.pages.as_ref()?;
        let session = pages.directory.iter().find(|h| h.id == id)?.session;
        if let Ok(mut rows) = pages.library.read_page(&[id], &self.revisions) {
            return rows.pop().map(Cow::Owned);
        }
        pages
            .library
            .load_session_view(session)
            .ok()?
            .lines
            .into_iter()
            .find(|l| l.id == id)
            .map(Cow::Owned)
    }

    pub fn scope(&self, session: Option<Uuid>) -> StorageResult<Cow<'_, Self>> {
        let Some(p) = &self.pages else {
            return Ok(Cow::Borrowed(self));
        };
        let loaded = match session {
            Some(id) => p.library.load_session_view(id)?,
            None => p.library.load_view()?,
        };
        Ok(Cow::Owned(loaded))
    }

    pub fn turn_context<'a>(
        &self,
        snapshot: &'a Self,
        scope: Option<Uuid>,
        session: Uuid,
        target: Uuid,
    ) -> Vec<&'a Line> {
        if self.pages.is_none() || scope.is_some() {
            return snapshot.display_rows(scope).collect();
        }
        let mut visible = std::collections::HashSet::new();
        let archived = self.display_indices(None).map(|i| {
            let h = &self.directory()[i];
            (h.session, h.id)
        });
        for (owner, id) in archived.chain(self.lines.iter().map(|l| (l.session, l.id))) {
            if owner == session {
                visible.insert(id);
            } else if visible.contains(&target) {
                break;
            } else {
                visible.clear();
            }
        }
        snapshot
            .lines
            .iter()
            .filter(|l| visible.contains(&l.id))
            .collect()
    }

    pub fn selected_rows(
        &self,
        session: Option<Uuid>,
        ids: &BTreeSet<Uuid>,
    ) -> StorageResult<Vec<Line>> {
        let eligible = |id: &Uuid| ids.contains(id) && !self.binned.contains(id);
        if let Some(p) = &self.pages {
            let keys = self
                .display_indices(session)
                .filter_map(|i| p.directory.get(i))
                .filter(|h| eligible(&h.id))
                .map(|h| h.id)
                .collect::<Vec<_>>();
            let mut lines = Vec::with_capacity(keys.len());
            for chunk in keys.chunks(PAGE_SIZE) {
                let rows = match p.library.read_page(chunk, &self.revisions) {
                    Ok(rows) => rows,
                    Err(_) => return self.scope(session)?.selected_rows(session, ids),
                };
                lines.extend(rows);
            }
            lines.extend(
                self.lines
                    .iter()
                    .filter(|l| eligible(&l.id) && session.is_none_or(|s| s == l.session))
                    .cloned(),
            );
            return Ok(lines);
        }
        Ok(self
            .display_rows(session)
            .filter(|l| eligible(&l.id))
            .cloned()
            .collect())
    }

    // Merged copies disappear in All Sessions if an original or an absorbed
    // child is still visible. A selected session always keeps its own order.
    pub fn display_indices(&self, session: Option<Uuid>) -> impl Iterator<Item = usize> + '_ {
        let dir = self.directory();
        let mut shown = std::collections::HashSet::new();
        if session.is_none() && dir.iter().any(|h| h.origin_line_id.is_some()) {
            for h in dir
                .iter()
                .filter(|h| h.origin_line_id.is_none() && !self.binned.contains(&h.id))
            {
                shown.insert(h.id);
                shown.extend(h.absorbed_ids.iter().copied());
            }
        }
        dir.iter().enumerate().filter_map(move |(i, h)| {
            let visible = match session {
                Some(id) => id == h.session,
                None => h
                    .origin_line_id
                    .is_none_or(|id| !self.binned.contains(&h.id) && shown.insert(id)),
            };
            visible.then_some(i)
        })
    }
}
