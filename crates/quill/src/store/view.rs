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
    // Merges and exports need complete rows, including the original words.
    pub fn load(&self, in_bin: bool) -> StorageResult<Transcript> {
        if in_bin {
            return Self::from_archive(&self.folder.join("Bin"), None);
        }
        self.indexed(None, false)
            .or_else(|_| Self::from_archive(&self.folder, None))
    }

    pub fn load_view(&self) -> StorageResult<Transcript> {
        self.indexed(None, true)
            .or_else(|_| Self::from_archive(&self.folder, None))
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
        let packages = serde_json::from_value(Value::Array(index.sessions()?))?;
        let mut lines = Vec::new();
        if compact {
            // Never build a second campaign-sized tree of untyped JSON. Keep
            // only the typed rows needed by the timeline, search and review.
            index.visit_pages(scope, 512, |page| {
                lines.reserve(page.len());
                for value in page {
                    let confidence = value["indexedConfidence"].as_f64();
                    let mut line: Line = serde_json::from_value(value)?;
                    line.indexed_confidence = confidence.map(|c| c as f32);
                    lines.push(line);
                }
                Ok(())
            })?;
        } else {
            lines = serde_json::from_value(Value::Array(index.load(scope)?))?;
        }
        let mut data = Transcript::assemble(packages, lines);
        if compact {
            data.revisions.extend(index.revisions()?);
        }
        Ok(data)
    }

    fn from_archive(folder: &Path, scope: Option<Uuid>) -> StorageResult<Transcript> {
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
        Ok(Transcript::assemble(packages, lines))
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
    fn assemble(packages: Vec<Package>, lines: Vec<Line>) -> Self {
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
                        merged_name: None,
                    },
                );
            }
            binned.extend(package.binned);
            highlights.extend(package.highlights.into_iter().map(|item| (id, item)));
        }
        if !highlights.is_empty() {
            let parents: BTreeMap<_, _> = lines
                .iter()
                .flat_map(|line| line.absorbed_ids.iter().map(move |id| (*id, line.id)))
                .collect();
            for (_, highlight) in &mut highlights {
                if let Some(id) = parents.get(&highlight.line) {
                    highlight.line = *id;
                }
            }
        }
        for line in &lines {
            let session = sessions.entry(line.session).or_insert(Session {
                id: line.session,
                start: line.session_start,
                latest: line.time,
                custom_name: None,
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
            lines,
            sessions,
            binned,
            highlights,
        }
    }
}
