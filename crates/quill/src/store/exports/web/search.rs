//! Project search evidence for visible lines only. Query strings and edits
//! stay in the browser. Neither response contains stable archive identifiers.
use super::*;
use quill_core::{references, review, search};
use std::collections::{HashMap, HashSet};

#[derive(Default)]
pub(crate) struct SearchContext {
    pub gm: Option<String>,
    pub speakers: Vec<String>,
    pub roster: Vec<String>,
    pub actors: Vec<String>,
    pub review_actors: Vec<String>,
    pub reference_ids: BTreeSet<Uuid>,
}

impl Site {
    pub(super) async fn search_data(&self, flags: bool) -> Result<&[u8], &'static str> {
        let cell = if flags {
            &self.flags
        } else {
            &self.annotations
        };
        cell.get_or_init(|| async {
            let snapshot = Arc::clone(&self.snapshot);
            let context = Arc::clone(&self.context);
            tokio::task::spawn_blocking(move || {
                if !snapshot.current() {
                    return Err("409 Conflict");
                }
                let result = context.project(&snapshot, flags);
                if !snapshot.current() {
                    return Err("409 Conflict");
                }
                result.map_err(|_| "500 Internal Server Error")
            })
            .await
            .unwrap_or(Err("500 Internal Server Error"))
        })
        .await
        .as_deref()
        .map_err(|code| *code)
    }
}

#[derive(Serialize)]
struct Annotation<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    chapter: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scene: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reviewed: Option<bool>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    references: Vec<(&'a str, &'a str)>,
    #[serde(skip_serializing_if = "slice_empty")]
    colours: &'a [Option<u8>],
}

fn slice_empty(slice: &[Option<u8>]) -> bool {
    slice.is_empty()
}

impl SearchContext {
    // Use only documents that were active in the owner’s view and remain
    // active in the same saved revision. Keep private bodies out of the
    // listener and load them on the worker only while projecting metadata.
    fn active_references(&self, snapshot: &Snapshot) -> StorageResult<references::Library> {
        if snapshot
            .reference_stamp
            .as_ref()
            .is_none_or(String::is_empty)
        {
            return Ok(references::Library::default());
        }
        let file = fs::File::open(snapshot.library.folder.join("References.json"))?;
        let mut docs: Vec<references::Document> =
            serde_json::from_reader(io::BufReader::new(file))?;
        docs.retain(|doc| doc.active && self.reference_ids.contains(&doc.id));
        Ok(references::Library::new(docs))
    }

    fn project(&self, snapshot: &Snapshot, flags: bool) -> StorageResult<Vec<u8>> {
        let active = self.active_references(snapshot)?;
        let session = snapshot.session.id;
        let folder = &snapshot.library.folder;
        let data = snapshot
            .library
            .session_snapshot(session, &snapshot.revision)?;
        let rows: Vec<_> = data
            .display_rows(Some(session))
            .filter(|line| !data.binned.contains(&line.id))
            .collect();
        if rows.len() != snapshot.count {
            return Err(io::Error::other("Changed session").into());
        }
        if flags {
            // As on desktop, scan the full visible session before applying any other predicate.
            let entries = rows
                .iter()
                .filter(|line| line.foundry.is_none())
                .map(|line| line.review_entry())
                .collect::<Vec<_>>();
            let flagged: HashSet<_> = review::scan(
                folder,
                &entries,
                &self.speakers,
                &self.review_actors,
                &active,
            )?
            .into_iter()
            .map(|finding| finding.id)
            .collect();
            return Ok(serde_json::to_vec(
                &rows
                    .iter()
                    .map(|line| flagged.contains(&line.id))
                    .collect::<Vec<_>>(),
            )?);
        }

        // A browser can only check names that already appear in the shared transcript.
        let visible: HashSet<_> = rows
            .iter()
            .flat_map(|line| [Some(line.speaker.as_str()), line.actor.as_deref()])
            .flatten()
            .map(|name| name.trim().to_lowercase())
            .collect();
        let restrict = |names: &[String]| {
            names
                .iter()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty() && visible.contains(s))
                .collect::<BTreeSet<_>>()
        };
        // Stream the rows one at a time so a large number of citations cannot
        // allocate an unbounded second copy of the session before the size check.
        let mut bytes = br#"{"lists":"#.to_vec();
        serde_json::to_writer(
            &mut bytes,
            &json!({
                "gm": restrict(self.gm.as_slice()), "speakers": restrict(&self.speakers),
                "actors": restrict(&self.actors), "roster": restrict(&self.roster),
            }),
        )?;
        bytes.extend_from_slice(br#","rows":["#);
        let index = search::Index::session_annotations(folder, session)?;
        let mut colours = HashMap::<_, Vec<_>>::new();
        for (id, note) in &data.highlights {
            if *id == session && !note.local_only {
                colours.entry(note.line).or_default().push(note.colour);
            }
        }
        let (mut chapter, mut scene) = (None, None);
        for (position, line) in rows.into_iter().enumerate() {
            if position > 0 {
                bytes.push(b',');
            }
            for &id in std::iter::once(&line.id).chain(&line.absorbed_ids) {
                if let Some(title) = index.chapter(session, id) {
                    chapter = Some(title);
                    scene = None;
                }
                if let Some(title) = index.scene(session, id) {
                    scene = Some(title);
                }
            }
            let reviewed = line
                .foundry
                .is_none()
                .then(|| index.reviewed(line.id, &line.speaker, line.actor.as_deref(), &line.text));
            let mut references = Vec::new();
            if !active.documents.is_empty() {
                for citation in active.matches(&line.text) {
                    if let Some((doc, section)) = active.get(&citation)
                        && doc.active
                    {
                        references.push((doc.title.as_str(), section.heading.as_str()));
                    }
                }
            }
            serde_json::to_writer(
                &mut bytes,
                &Annotation {
                    chapter,
                    scene,
                    reviewed,
                    references,
                    colours: colours.get(&line.id).map_or(&[], Vec::as_slice),
                },
            )?;
            if bytes.len() + 2 > MAX_BYTES {
                return Err(io::Error::other("Search annotations exceed browser limit").into());
            }
        }
        bytes.extend_from_slice(b"]}");
        Ok(bytes)
    }
}
