//! An explicit replacement retains the old document and freezes its links to
//! unchanged speech. Never guess a replacement from a filename or PDF title.
use super::*;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(super) struct Edition {
    number: u32,
    successor: Option<Uuid>,
    pinned: BTreeMap<Uuid, Pin>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Pin {
    text: [u8; 32],
    sections: Vec<(usize, Evidence)>,
}

fn fingerprint(text: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    out.copy_from_slice(ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref());
    out
}

impl Document {
    /// Version in an explicit series, starting at one.
    pub fn edition(&self) -> Option<u32> {
        self.edition.as_ref().map(|e| e.number)
    }

    /// Past editions keep their original section indices and are read-only.
    pub fn archived(&self) -> bool {
        self.edition.as_ref().is_some_and(|e| e.successor.is_some())
    }

    /// Automatic vault copies follow their own lifecycle.
    pub fn replaceable(&self) -> bool {
        self.vault.is_none() && !self.archived()
    }

    pub(crate) fn retain_citations(&mut self, keep: impl Fn(&Uuid) -> bool) {
        if let Some(edition) = &mut self.edition {
            edition.pinned.retain(|id, _| keep(id));
        }
    }
}

impl Library {
    /// Find the adjacent edition and, if unambiguous, the same section.
    /// Only an explicit successor connects two editions. Never infer a
    /// relationship from book titles, section positions or page numbers.
    pub fn adjacent_edition(
        &self,
        citation: &Citation,
        newer: bool,
    ) -> Option<(&Document, Option<usize>)> {
        let (source, section) = self.get(citation)?;
        let source_edition = source.edition.as_ref()?;
        let mut candidates = self.documents.iter().filter(|candidate| {
            if newer {
                source_edition.successor == Some(candidate.id)
            } else {
                candidate
                    .edition
                    .as_ref()
                    .is_some_and(|e| e.successor == Some(source.id))
            }
        });
        let adjacent = candidates.next()?;
        if candidates.next().is_some() || source.vault.is_some() || adjacent.vault.is_some() {
            return None;
        }
        let (previous, next) = if newer {
            (source, adjacent)
        } else {
            (adjacent, source)
        };
        if previous.edition()?.checked_add(1)? != next.edition()?
            || previous.id.is_nil()
            || next.id.is_nil()
            || self
                .documents
                .iter()
                .filter(|d| d.id == previous.id || d.id == next.id)
                .count()
                != 2
            || self
                .documents
                .iter()
                .filter(|d| {
                    d.edition
                        .as_ref()
                        .is_some_and(|e| e.successor == Some(next.id))
                })
                .count()
                != 1
        {
            return None;
        }
        let unique = |book: &Document| {
            let mut matches = book.sections.iter().enumerate().filter(|(_, candidate)| {
                match (&section.citation, &candidate.citation) {
                    (Some(a), Some(b)) => !a.is_empty() && a == b,
                    (None, None) => {
                        !section.heading.trim().is_empty() && section.heading == candidate.heading
                    }
                    _ => false,
                }
            });
            let (index, _) = matches.next()?;
            matches.next().is_none().then_some(index)
        };
        let matched = unique(source).and_then(|_| unique(adjacent));
        Some((adjacent, matched))
    }

    /// Import a new edition without retargeting citations into the old one.
    /// Freezes matching chips for visible, unchanged lines only. Keep this
    /// operation off the UI thread as it scans the campaign once.
    ///
    /// # Errors
    /// Fails on stale, unsupported or duplicate identities, unreadable archive
    /// data, invalid replacement documents or failure to publish the library.
    pub fn replace(folder: &Path, id: Uuid, mut replacement: Document) -> StorageResult<Self> {
        let _guard = writer()?;
        let mut library = Self::load(folder)?;
        let old = library
            .documents
            .iter()
            .find(|d| d.id == id && d.replaceable())
            .ok_or_else(|| invalid("Select a current imported reference."))?;
        if id.is_nil()
            || library.documents.iter().filter(|doc| doc.id == id).count() != 1
            || replacement.vault.is_some()
            || replacement.edition.is_some()
            || replacement.id.is_nil()
            || library.documents.iter().any(|d| d.id == replacement.id)
            || replacement.sections.is_empty()
        {
            return Err(invalid("Choose a newly imported reference."));
        }
        let number = old.edition().unwrap_or(1);
        let next = number
            .checked_add(1)
            .ok_or_else(|| invalid("Too many editions."))?;
        let mut pinned = BTreeMap::new();
        if old.active {
            let mut hidden = HashSet::new();
            for pkg in archive::list_packages(folder)? {
                hidden.extend(crate::bin_cleanup::ids(&pkg.join("binned-entries.json"))?);
            }
            let visit = |pinned: &mut BTreeMap<Uuid, Pin>, row: &Value| -> StorageResult<()> {
                let line: Uuid = serde_json::from_value(row["id"].clone())?;
                if hidden.contains(&line) {
                    return Ok(());
                }
                let Some(text) = row["text"].as_str() else {
                    return Ok(());
                };
                let sections: Vec<_> = library
                    .matches_with_evidence(text)
                    .into_iter()
                    .filter(|(c, _)| c.document == id)
                    .map(|(c, e)| (c.section, e))
                    .collect();
                if !sections.is_empty() {
                    pinned.insert(
                        line,
                        Pin {
                            text: fingerprint(text),
                            sections,
                        },
                    );
                }
                Ok(())
            };
            // Stream through the derived index where possible. Replay the
            // archive on failure so a partially visited index never wins.
            let indexed = crate::storage::Index::open(folder).and_then(|index| {
                index.visit_matches(None, |data, _| {
                    visit(&mut pinned, &serde_json::from_str(data)?)
                })
            });
            if indexed.is_err() {
                pinned.clear();
                for row in archive::load(folder)? {
                    visit(&mut pinned, &row)?;
                }
            }
        }
        replacement.active = old.active;
        replacement.edition = Some(Edition {
            number: next,
            successor: None,
            pinned: BTreeMap::new(),
        });
        let previous = library
            .documents
            .iter_mut()
            .find(|d| d.id == id)
            .ok_or_else(|| invalid("Missing reference."))?;
        previous.active = false;
        previous.edition = Some(Edition {
            number,
            successor: Some(replacement.id),
            pinned,
        });
        Self::extend_unique(&mut library.documents, [replacement]);
        Self::save(folder, &library.documents)?;
        Ok(Self::new(library.documents))
    }

    /// Active suggestions plus historical links for the same entry and text.
    /// History never joins the active lookup index or provider input.
    pub fn passage_links(&self, line: Uuid, text: &str) -> Vec<(Citation, Evidence)> {
        let mut found = self.matches_with_evidence(text);
        for document in self.documents.iter().filter(|d| d.archived()) {
            let Some(pin) = document.edition.as_ref().and_then(|e| e.pinned.get(&line)) else {
                continue;
            };
            if pin.text != fingerprint(text) {
                continue;
            }
            for &(section, evidence) in &pin.sections {
                if section < document.sections.len() {
                    found.push((
                        Citation {
                            document: document.id,
                            section,
                        },
                        evidence,
                    ));
                }
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_pages_stay_attached_only_to_the_original_unchanged_passage() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("campaign/.callnotes");
        let sid = Uuid::new_v4();
        let pkg = archive::prepare_package(&folder, sid)?;
        let line = Uuid::new_v4();
        let hidden = Uuid::new_v4();
        for id in [line, hidden] {
            archive::append_line(
                &folder,
                sid,
                &serde_json::json!({"id":id,"session":sid,"time":1,"text":"See article 9","speaker":"Robin"}),
            )?;
        }
        archive::write_json(
            &pkg.join("binned-entries.json"),
            &serde_json::json!([hidden]),
        )?;
        let pdf = Path::new("Guide.pdf");
        let old = Document::import(
            pdf,
            Some(vec!["".into(), "Article 9: Tides\nStart here.".into()]),
        )?;
        let id = old.id;
        let before = Library::append(&folder, vec![old])?;
        let citation = before
            .matches("See article 9")
            .into_iter()
            .next()
            .expect("rule");
        let new = Document::import(pdf, Some(vec!["Article 8: Winds\nChanged.".into()]))?;
        Library::replace(&folder, id, new.clone())?;
        let library = Library::load(&folder)?;
        assert_eq!(library.get(&citation).expect("retained").1.page, Some(2));
        assert_eq!(library.passage_links(line, "See article 9")[0].0, citation);
        assert!(library.passage_links(line, "No match").is_empty());
        assert!(library.passage_links(hidden, "See article 9").is_empty());
        assert!(library.matches("See article 9").is_empty());
        assert_eq!(library.matches("Article 8")[0].document, new.id);
        assert!(Library::toggle(&folder, id).is_err());
        assert!(Library::replace(&folder, id, new).is_err());
        Ok(())
    }

    #[test]
    fn compare_requires_an_explicit_unique_edition_and_section_in_both_directions(
    ) -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let folder = dir.path().join("campaign/.callnotes");
        std::fs::create_dir_all(&folder)?;
        let pdf = Path::new("Harbour.pdf");
        let old = Document::import(pdf, Some(vec!["Article 7: Dock\nOld.".into()]))?;
        let current = Document::import(
            pdf,
            Some(vec![
                "Article 2: Pier\nNew.".into(),
                "Article 7: Berth\nRevised.".into(),
            ]),
        )?;
        let first = Citation {
            document: old.id,
            section: 0,
        };
        let next_id = current.id;
        Library::append(&folder, vec![old])?;
        let library = Library::replace(&folder, first.document, current)?;
        assert!(Library::rename(&folder, first.document, "Changed").is_err());
        let (document, index) = library.adjacent_edition(&first, true).expect("newer");
        assert_eq!(document.id, next_id);
        let next = Citation {
            document: document.id,
            section: index.expect("same rule"),
        };
        assert_eq!(library.get(&first).expect("old").1.page, Some(1));
        assert_eq!(library.get(&next).expect("new").1.page, Some(2));
        assert_eq!(
            library.adjacent_edition(&next, false).expect("older").1,
            Some(0)
        );
        let added = Citation {
            document: next_id,
            section: 0,
        };
        assert!(library
            .adjacent_edition(&added, false)
            .expect("older")
            .1
            .is_none());
        let mut docs = library.documents;
        let duplicate = docs[1].sections[next.section].clone();
        docs[1].sections.push(duplicate);
        let ambiguous = Library::new(docs.clone());
        assert!(ambiguous
            .adjacent_edition(&first, true)
            .expect("edition")
            .1
            .is_none());
        assert!(ambiguous
            .adjacent_edition(&next, false)
            .expect("edition")
            .1
            .is_none());
        let mut unrelated = docs[0].clone();
        unrelated.id = Uuid::new_v4();
        docs.push(unrelated);
        let malformed = Library::new(docs);
        assert!(malformed.adjacent_edition(&first, true).is_none());
        assert!(malformed.adjacent_edition(&next, false).is_none());
        Ok(())
    }
}
