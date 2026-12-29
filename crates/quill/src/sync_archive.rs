//! Read-only adapter from the registered campaigns in one desktop root to the
//! companion protocol. The transport supplies session IDs, never paths.
use crate::store;
use quill_core::{StorageResult, archive, campaigns, storage};
use quill_sync::{Catalog, Library, Line, Note, Reference, Session};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufReader},
    path::PathBuf,
    sync::{Arc, Mutex},
};
use uuid::Uuid;

type LiveSession = Arc<Mutex<Option<(Uuid, Uuid)>>>;

pub(crate) fn library(root: PathBuf, live: LiveSession) -> Arc<dyn Library> {
    scoped_library(root, live, None)
}

/// Keep each server publication independent of every other local archive.
/// Paired Local Sync readers continue to use the complete library above.
pub(crate) fn scoped_library(
    root: PathBuf,
    live: LiveSession,
    campaign: Option<Uuid>,
) -> Arc<dyn Library> {
    Arc::new(Desktop {
        campaign,
        root,
        live,
        cache: Mutex::default(),
    })
}

struct Desktop {
    campaign: Option<Uuid>,
    root: PathBuf,
    live: LiveSession,
    cache: Mutex<Cache>,
}

// One metadata cache per registered campaign, one last transcript across the
// whole host. Never hold an SQLite snapshot while waiting on a client.
#[derive(Default)]
struct Cache {
    campaigns: HashMap<Uuid, Campaign>,
    transcript: Option<Snapshot>,
}

struct Snapshot {
    session: String,
    revision: String,
    rows: Arc<Vec<Line>>,
}

struct Campaign {
    id: Uuid,
    name: String,
    library: store::Library,
    reference_stamp: String,
    references: Vec<Reference>,
    headers: HashMap<Uuid, Header>,
}

// Deserialize only the public outline. In particular, skip all imported
// document bodies and Obsidian file paths without building a search index.
#[derive(Deserialize)]
struct Outline {
    title: String,
    active: Option<bool>,
    sections: Vec<Heading>,
}

#[derive(Deserialize)]
struct Heading {
    heading: String,
}

impl Campaign {
    fn refresh_references(&mut self) -> io::Result<()> {
        let folder = &self.library.folder;
        let stamp = storage::reference_revision(folder).map_err(|_| unavailable())?;
        if self.reference_stamp != stamp {
            let documents: Vec<Outline> = if stamp.is_empty() {
                Vec::new()
            } else {
                let file = File::open(folder.join("References.json")).map_err(|_| unavailable())?;
                serde_json::from_reader(BufReader::new(file)).map_err(|_| unavailable())?
            };
            if storage::reference_revision(folder).map_err(|_| unavailable())? != stamp {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            self.references = documents
                .into_iter()
                .map(|doc| Reference {
                    campaign: self.name.clone(),
                    campaign_id: self.id.to_string(),
                    name: doc.title,
                    active: doc.active.unwrap_or(true),
                    articles: doc.sections.into_iter().map(|s| s.heading).collect(),
                })
                .collect();
            self.reference_stamp = stamp;
        }
        Ok(())
    }
}

struct Header {
    stamp: String,
    start: f64,
    session: Session,
}

fn unavailable() -> io::Error {
    io::Error::other("Shared campaign unavailable")
}

impl Campaign {
    fn check_folder(&self) -> io::Result<()> {
        let folder = &self.library.folder;
        if folder.is_symlink() || folder.parent().is_none_or(|p| p.is_symlink()) {
            return Err(unavailable());
        }
        Ok(())
    }

    fn describe(&self, id: Uuid, stamp: &str) -> StorageResult<Option<store::Session>> {
        let package = archive::package(&self.library.folder, id);
        let merged: Option<store::MergeMetadata> =
            store::read(&package.join("merged-session.json"))?;
        let start = match &merged {
            Some(merge) => Some(merge.start),
            None => store::read(&package.join("recording-start.json"))?,
        };
        if let Some(start) = start {
            return Ok(Some(store::Session {
                id,
                start,
                latest: start,
                read_only: false,
                custom_name: store::read(&package.join("session-name.json"))?,
                merged_name: merged.map(|m| m.name),
            }));
        }
        // Older text-only sessions may have their start time only on the rows.
        Ok(self
            .library
            .session_snapshot(id, stamp)?
            .sessions
            .into_iter()
            .find(|s| s.id == id))
    }

    fn refresh(&mut self, live: Option<(Uuid, Uuid)>) -> io::Result<()> {
        self.check_folder()?;
        // A newly created campaign is registered before its archive is initialized.
        if !self.library.folder.try_exists()? {
            self.headers.clear();
            self.references.clear();
            self.reference_stamp.clear();
            return Ok(());
        }
        self.refresh_references()?;
        let revisions =
            storage::session_revisions(&self.library.folder).map_err(|_| unavailable())?;
        self.headers
            .retain(|id, h| revisions.get(id) == Some(&h.stamp));
        for (id, stamp) in revisions {
            if self.headers.contains_key(&id) {
                continue;
            }
            if let Some(info) = self.describe(id, &stamp).map_err(|_| unavailable())? {
                let session = Session {
                    id: format!("{}/{id}", self.id),
                    campaign_id: self.id.to_string(),
                    campaign: self.name.clone(),
                    name: info.label(),
                    live: false,
                    revision: quill_sync::digest(stamp.as_bytes()),
                };
                self.headers.insert(
                    id,
                    Header {
                        stamp,
                        start: info.start,
                        session,
                    },
                );
            }
        }
        for (id, header) in &mut self.headers {
            header.session.live = Some((self.id, *id)) == live;
        }
        self.check_folder()
    }
}

impl Desktop {
    fn registry(&self) -> io::Result<Vec<(Uuid, String)>> {
        Ok(campaigns::load(&self.root)
            .map_err(|_| unavailable())?
            .into_iter()
            .filter(|c| self.campaign.is_none_or(|id| id == c.id))
            .map(|c| (c.id, c.name))
            .collect())
    }

    fn require_current(&self, campaign: &Campaign, id: Uuid, stamp: &str) -> io::Result<()> {
        // Check registration on every request, including cache hits. A folder
        // could have been renamed or replaced since the previous catalog.
        campaign.check_folder()?;
        if !self
            .registry()?
            .iter()
            .any(|(cid, name)| *cid == campaign.id && *name == campaign.name)
            || !storage::session_revision(&campaign.library.folder, id).is_ok_and(|s| s == stamp)
        {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        Ok(())
    }
}

impl Library for Desktop {
    fn catalog(&self) -> io::Result<Catalog> {
        let mut cache = self.cache.lock().map_err(|_| unavailable())?;
        let live = *self.live.lock().map_err(|_| unavailable())?;
        let registered = self.registry()?;
        cache.campaigns.retain(|id, c| {
            registered
                .iter()
                .any(|(cid, name)| id == cid && *name == c.name)
        });
        let mut references = Vec::new();
        for (id, name) in &registered {
            let campaign = cache.campaigns.entry(*id).or_insert_with(|| Campaign {
                id: *id,
                name: name.clone(),
                library: store::Library {
                    folder: self.root.join(name).join(".callnotes"),
                },
                headers: HashMap::new(),
                reference_stamp: String::new(),
                references: Vec::new(),
            });
            campaign.refresh(live)?;
            references.extend_from_slice(&campaign.references);
        }
        if self.registry()? != registered {
            return Err(io::ErrorKind::WouldBlock.into());
        }
        let mut headers = cache
            .campaigns
            .values()
            .flat_map(|c| c.headers.values())
            .collect::<Vec<_>>();
        headers.sort_unstable_by(|a, b| {
            b.session
                .live
                .cmp(&a.session.live)
                .then_with(|| b.start.total_cmp(&a.start))
                .then_with(|| a.session.id.cmp(&b.session.id))
        });
        let sessions = headers
            .into_iter()
            .map(|header| header.session.clone())
            .collect::<Vec<_>>();
        if cache.transcript.as_ref().is_some_and(|t| {
            !sessions
                .iter()
                .any(|s| t.session == s.id && t.revision == s.revision)
        }) {
            cache.transcript = None;
        }
        Ok(Catalog {
            id: "desktop".to_owned(),
            name: "Power Word Quill".to_owned(),
            references,
            sessions,
        })
    }

    fn transcript(&self, session: &str) -> io::Result<Arc<Vec<Line>>> {
        // Only canonical keys actually listed by the host select an archive.
        // The wire identifier may contain a slash. Never interpret it as a path.
        let (cid, sid) = session.split_once('/').ok_or(io::ErrorKind::NotFound)?;
        let cid = Uuid::parse_str(cid).map_err(|_| io::ErrorKind::NotFound)?;
        let id = Uuid::parse_str(sid).map_err(|_| io::ErrorKind::NotFound)?;
        let mut cache = self.cache.lock().map_err(|_| unavailable())?;
        let campaign = cache.campaigns.get(&cid).ok_or(io::ErrorKind::NotFound)?;
        let header = campaign
            .headers
            .get(&id)
            .filter(|header| header.session.id == session)
            .ok_or(io::ErrorKind::NotFound)?;
        self.require_current(campaign, id, &header.stamp)?;
        if let Some(cached) = &cache.transcript
            && cached.session == session
            && cached.revision == header.session.revision
        {
            return Ok(Arc::clone(&cached.rows));
        }
        let data = campaign
            .library
            .session_snapshot(id, &header.stamp)
            .map_err(|_| unavailable())?;
        let rows = Arc::new(visible_lines(id, data));
        self.require_current(campaign, id, &header.stamp)?;
        cache.transcript = Some(Snapshot {
            session: session.to_owned(),
            revision: header.session.revision.clone(),
            rows: Arc::clone(&rows),
        });
        Ok(rows)
    }
}

fn visible_lines(id: Uuid, data: store::Transcript) -> Vec<Line> {
    let mut highlights = HashMap::<_, Vec<_>>::new();
    for (session, highlight) in data.highlights {
        if session == id {
            highlights
                .entry(highlight.line)
                .or_default()
                .push(highlight);
        }
    }
    data.lines
        .into_iter()
        .filter(|l| l.session == id && !data.binned.contains(&l.id))
        .map(|line| {
            let notes = highlights
                .remove(&line.id)
                .into_iter()
                .flatten()
                .filter(|item| !item.local_only)
                .filter_map(|mut item| {
                    // Never publish an old quoted passage after a correction.
                    let text = item
                        .shared_note
                        .take()
                        .filter(|n| !n.trim().is_empty())
                        .or_else(|| item.bytes(&line).map(|r| line.text[r].to_owned()))?;
                    Some(Note {
                        id: item.id.to_string(),
                        text,
                        // The desktop persists zero-based swatches, with None for theme.
                        colour: item.colour.filter(|&i| i < 10).map_or(0, |i| i + 1),
                    })
                })
                .collect();
            Line {
                id: line.id.to_string(),
                time: store::clock(line.time),
                speaker: line.speaker,
                microphone: None,
                actor: line.actor,
                text: line.text,
                tag: line.tag,
                notes,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests;
