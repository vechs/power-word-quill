//! Build desktop views from bounded pages. Keep the plain archive reader
//! available when the derived database is missing, locked or unavailable.
use super::*;
use quill_core::storage::Index;
use std::borrow::Cow;

#[derive(Deserialize)]
struct Package {
    id: Uuid,
    name: Option<String>,
    start: Option<f64>,
    merged: Option<MergeMetadata>,
    highlights: Vec<Highlight>,
    binned: BTreeSet<Uuid>,
}

impl Library {
    pub fn open_timeline(&self, preview: impl FnOnce(&[Line])) -> StorageResult<Transcript> {
        self.window(None, preview)
            .or_else(|_| Self::from_archive(&self.folder, None))
    }

    pub(crate) fn window(
        &self,
        scope: Option<Uuid>,
        preview: impl FnOnce(&[Line]),
    ) -> StorageResult<Transcript> {
        use pages::{PAGE_SIZE, Pages};
        let index = match scope {
            Some(id) => Index::open_session(&self.folder, id)?,
            None => Index::open(&self.folder)?,
        };
        let packages: Vec<Package> = serde_json::from_value(Value::Array(index.sessions()?))?;
        // Scoped refreshes replace the directory only. The viewport can
        // be anywhere in the session, so don't read page zero on every edit.
        let mut first = if scope.is_some() {
            Vec::new()
        } else {
            index
                .page(None, 0, PAGE_SIZE + 1)?
                .into_iter()
                .map(pages::compact)
                .collect::<StorageResult<Vec<_>>>()?
        };
        let mut pages = None;
        if scope.is_some() || first.len() > PAGE_SIZE {
            first.truncate(PAGE_SIZE);
            // Preview only the unambiguous prefix. Merged copies may be
            // hidden by an original later in the global directory.
            let hidden = packages
                .iter()
                .flat_map(|p| p.binned.iter().copied())
                .collect::<BTreeSet<_>>();
            first.retain(|l| !hidden.contains(&l.id));
            if let Some(pos) = first.iter().position(|l| l.origin_line_id.is_some()) {
                first.truncate(pos);
            }
            if !first.is_empty() {
                preview(&first);
            }
            let mut window = Pages::new(self.clone(), index.directory()?);
            if first.len() == PAGE_SIZE {
                window.insert(first[0].id, std::mem::take(&mut first));
            }
            first.clear();
            pages = Some(Box::new(window));
        }
        let mut data = Transcript::assemble(packages, first, pages);
        if let Some(pages) = data.pages.as_mut() {
            pages.hydrate_labels(&index, &mut data.highlights)?;
        }
        data.revisions.extend(index.revisions()?);
        data.read_locks(&self.folder);
        Ok(data)
    }

    // Merges and exports need complete rows, including the original words.
    pub fn load(&self, in_bin: bool) -> StorageResult<Transcript> {
        if in_bin {
            return Self::from_archive(&self.folder.join("Bin"), None);
        }
        self.load_with_words(None)
    }

    pub(super) fn load_with_words(&self, scope: Option<Uuid>) -> StorageResult<Transcript> {
        self.indexed(scope, false)
            .or_else(|_| Self::from_archive(&self.folder, scope))
    }

    pub fn load_view(&self) -> StorageResult<Transcript> {
        self.indexed(None, true)
            .or_else(|_| Self::from_archive(&self.folder, None))
    }

    // Network reads must not refresh, create or repair a database. Pin a
    // matching index if one exists, otherwise replay only this private journal.
    pub(crate) fn session_snapshot(
        &self,
        session: Uuid,
        revision: &str,
    ) -> StorageResult<Transcript> {
        Index::session_snapshot(&self.folder, session, revision)
            .and_then(|index| Self::from_index(&index, Some(session), true))
            .or_else(|_| Self::from_archive(&self.folder, Some(session)))
    }

    pub fn load_session_view(&self, session: Uuid) -> StorageResult<Transcript> {
        self.indexed(Some(session), true)
            .or_else(|_| Self::from_archive(&self.folder, Some(session)))
    }

    fn indexed(&self, scope: Option<Uuid>, compact: bool) -> StorageResult<Transcript> {
        let index = match scope {
            Some(session) => Index::open_session(&self.folder, session)?,
            None => Index::open(&self.folder)?,
        };
        let mut data = Self::from_index(&index, scope, compact)?;
        data.read_locks(&self.folder);
        Ok(data)
    }

    pub(super) fn from_index(
        index: &Index,
        scope: Option<Uuid>,
        compact: bool,
    ) -> StorageResult<Transcript> {
        let packages = serde_json::from_value(Value::Array(index.sessions()?))?;
        let mut lines = Vec::new();
        if compact {
            // Never build a second campaign-sized tree of untyped JSON. Keep
            // only the typed rows needed by the timeline, search and review.
            index.visit_pages(scope, 512, |page| {
                lines.reserve(page.len());
                for value in page {
                    lines.push(pages::compact(value)?);
                }
                Ok(())
            })?;
        } else {
            lines = serde_json::from_value(Value::Array(index.load(scope)?))?;
        }
        let mut data = Transcript::assemble(packages, lines, None);
        if compact {
            data.revisions.extend(index.revisions()?);
        }
        Ok(data)
    }

    pub(super) fn from_archive(folder: &Path, scope: Option<Uuid>) -> StorageResult<Transcript> {
        let mut packages = Vec::new();
        for package in archive::list_packages(folder)? {
            let Some(id) = package
                .file_stem()
                .and_then(|name| name.to_str())
                .and_then(|name| name.parse().ok())
            else {
                continue;
            };
            if scope.is_some_and(|wanted| wanted != id) {
                continue;
            }
            let merged = read(&package.join("merged-session.json"))?;
            packages.push(Package {
                id,
                name: read(&package.join("session-name.json"))?,
                start: if merged.is_some() {
                    None
                } else {
                    read(&package.join("recording-start.json"))?
                },
                merged,
                binned: read(&package.join("binned-entries.json"))?.unwrap_or_default(),
                highlights: read(&package.join("highlights.json"))?.unwrap_or_default(),
            });
        }
        let lines = serde_json::from_value(Value::Array(archive::load_scope(folder, scope)?))?;
        let mut data = Transcript::assemble(packages, lines, None);
        data.read_locks(folder);
        Ok(data)
    }

    // A line from a live feed, direct archive replay or an older untimed
    // session is already complete. A compact line must never be written as
    // though it was untimed if the index has since been removed.
    pub fn timed_line<'a>(&self, line: &'a Line) -> StorageResult<Cow<'a, Line>> {
        if line.indexed_confidence.is_none() || !line.words.is_empty() {
            return Ok(Cow::Borrowed(line));
        }
        let words = Index::open_session(&self.folder, line.session)
            .and_then(|index| index.words(line.session, line.id, &line.text))
            .ok()
            .filter(|words| !words.is_empty());
        let mut complete = line.clone();
        complete.words = match words {
            Some(words) => words,
            None => {
                Self::from_archive(&self.folder, Some(line.session))?
                    .lines
                    .into_iter()
                    .find(|row| row.id == line.id && row.text == line.text && !row.words.is_empty())
                    .ok_or_else(|| {
                        io::Error::other("This entry's word timings changed. Reload the session.")
                    })?
                    .words
            }
        };
        complete.indexed_confidence = None;
        Ok(Cow::Owned(complete))
    }
}

impl Transcript {
    fn read_locks(&mut self, folder: &Path) {
        for session in &mut self.sessions {
            session.read_only = archive::session_locked(folder, session.id).unwrap_or(true);
        }
    }

    fn assemble(
        packages: Vec<Package>,
        lines: Vec<Line>,
        pages: Option<Box<pages::Pages>>,
    ) -> Self {
        let mut sessions = BTreeMap::<Uuid, Session>::new();
        let mut binned = BTreeSet::new();
        let mut highlights = Vec::new();
        let mut names = BTreeMap::new();
        for package in packages {
            let id = package.id;
            if let Some(name) = package.name {
                names.insert(id, name);
            }
            if let Some(merged) = package.merged {
                sessions.insert(
                    id,
                    Session {
                        id,
                        start: merged.start,
                        latest: merged.last_transcribed,
                        custom_name: None,
                        read_only: false,
                        merged_name: Some(merged.name),
                    },
                );
            } else if let Some(start) = package.start {
                sessions.insert(
                    id,
                    Session {
                        id,
                        start,
                        latest: start,
                        custom_name: None,
                        read_only: false,
                        merged_name: None,
                    },
                );
            }
            binned.extend(package.binned);
            highlights.extend(package.highlights.into_iter().map(|item| (id, item)));
        }
        let dir = pages.as_ref().map_or(&[][..], |p| p.directory.as_slice());
        if !highlights.is_empty() {
            let parents: BTreeMap<_, _> = lines
                .iter()
                .flat_map(|line| line.absorbed_ids.iter().map(move |id| (*id, line.id)))
                .chain(
                    dir.iter()
                        .flat_map(|h| h.absorbed_ids.iter().map(move |id| (*id, h.id))),
                )
                .collect();
            for (_, highlight) in &mut highlights {
                if let Some(id) = parents.get(&highlight.line) {
                    highlight.line = *id;
                }
            }
        }
        for line in lines.iter().map(pages::header).chain(dir.iter().cloned()) {
            let session = sessions.entry(line.session).or_insert(Session {
                id: line.session,
                start: line.session_start,
                latest: line.time,
                custom_name: None,
                read_only: false,
                merged_name: None,
            });
            session.latest = session.latest.max(line.time);
        }
        for (id, name) in names {
            if let Some(session) = sessions.get_mut(&id) {
                session.custom_name = Some(name);
            }
        }
        let mut sessions: Vec<_> = sessions.into_values().collect();
        sessions.sort_by_key(Session::sort_key);
        Self {
            revisions: Default::default(),
            pages,
            lines,
            sessions,
            binned,
            highlights,
        }
    }
}

impl Library {
    /// Summarise compact pages from a single pinned read. Exclude merged copies,
    /// Foundry activity and binned lines just as the all-session view does.
    pub(crate) fn campaign_statistics(&self) -> StorageResult<quill_design::planning::Statistics> {
        let index = Index::open(&self.folder)?;
        let packages = serde_json::from_value(Value::Array(index.sessions()?))?;
        let pages = pages::Pages::new(self.clone(), index.directory()?);
        let visible = Transcript::assemble(packages, vec![], Some(Box::new(pages)));
        let mut ids: std::collections::HashSet<_> = visible
            .display_indices(None)
            .map(|i| &visible.directory()[i])
            .filter(|h| !h.foundry && !visible.binned.contains(&h.id))
            .map(|h| h.id)
            .collect();
        let mut stats = quill_design::planning::Statistics::default();
        index.visit_pages(None, 512, |batch| {
            for row in batch {
                let line = pages::compact(row)?;
                if ids.remove(&line.id) {
                    stats.record(
                        &line.session.to_string(),
                        &line.speaker,
                        line.actor.as_deref().unwrap_or_default(),
                        line.duration_ms,
                    );
                }
            }
            Ok(())
        })?;
        Ok(stats)
    }
}
