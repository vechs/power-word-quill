//! Curate saves an approved batch as private, unverified journal entries.
//! Sharing and confirming a claim are always separate user decisions.
use super::*;
use quill_core::obsidian::{Proposal, Review, SECTIONS};
use std::borrow::Cow;

pub(in crate::ui) struct KnowledgeBatch(Vec<Material>);

fn claim<'a>(
    section: &str,
    title: &str,
    text: &str,
    session: Uuid,
    sources: &[Uuid],
    lookup: impl Fn(Uuid) -> Option<Cow<'a, Line>>,
) -> Option<Material> {
    let category = SECTIONS
        .iter()
        .zip(CATEGORIES)
        .find_map(|(&name, category)| (name == section).then_some(category))?;
    let mut item = Material::new(Kind::Knowledge, title.to_owned(), text.to_owned());
    item.category = category.to_owned();
    for &id in sources {
        let line = lookup(id).filter(|l| l.session == session && l.id == id)?;
        if item.line.is_none() {
            item.cite(&line);
        } else {
            item.sources.push(Source {
                label: format!("{} · {}", store::clock(line.time), line.speaker),
                target: SourceTarget::Passage {
                    session,
                    line: id,
                    digest: Some(source_digest(
                        &line.speaker,
                        &line.text,
                        line.actor.as_deref(),
                        &line.tag,
                    )),
                },
            });
        }
    }
    (item.line.is_some() && item.valid()).then_some(item)
}

// A legacy secondary citation has a label and a stable identity but no
// content digest. Retain that original evidence without fabricating a revision.
fn same_citations(old: &[Source], fresh: &[Source]) -> bool {
    old.len()==fresh.len() && old.iter().zip(fresh).all(|(a,b)| {
        a==b||matches!((&a.target,&b.target),
            (SourceTarget::Passage{session,line,digest:None},SourceTarget::Passage{session:s,line:l,..})
            if a.label==b.label && session==s && line==l)
    })
}

impl KnowledgeBatch {
    pub(in crate::ui) fn prepare(session: Uuid, review: &Review) -> StorageResult<Self> {
        // Avoid turning many citations into one disk read per transcript line.
        let sources = review
            .knowledge_sources()?
            .into_iter()
            .map(|(id, row)| serde_json::from_value::<Line>(row).map(|line| (id, line)))
            .collect::<Result<BTreeMap<_, _>, _>>()?;
        review
            .files
            .iter()
            .filter(|file| file.approved)
            .map(|file| {
                claim(
                    &file.section,
                    &file.title,
                    &file.text,
                    session,
                    &file.sources,
                    |id| sources.get(&id).map(Cow::Borrowed),
                )
                .ok_or_else(|| io::Error::other("Source unavailable").into())
            })
            .collect::<StorageResult<Vec<_>>>()
            .map(Self)
    }

    fn save(mut self, book: &mut Book, path: &std::path::Path) -> StorageResult<usize> {
        // Repeating an identical review must not duplicate or downgrade a
        // classified claim. Different accounts remain independent entries.
        self.0.retain(|item| {
            !book.items.iter().any(|old| {
                old.kind == Kind::Knowledge
                    && old.session == item.session
                    && old.line == item.line
                    && old.category == item.category
                    && old.title == item.title
                    && old.text == item.text
                    && old.digest == item.digest
                    && same_citations(&old.sources, &item.sources)
            })
        });
        let count = self.0.len();
        // One generation check and one atomic write. Leave open drafts intact.
        book.change(path, |book| {
            book.items.splice(0..0, self.0);
        })?;
        Ok(count)
    }
}

impl Desktop {
    pub(in crate::ui) fn save_knowledge_batch(
        &mut self,
        batch: KnowledgeBatch,
        cx: &mut Context<Self>,
    ) -> Result<usize, String> {
        if !self.prepare_materials(cx) {
            return Err(tr("Open a writable campaign notebook first.").into());
        }
        let path = self
            .materials
            .path
            .as_deref()
            .ok_or_else(|| tr("Open a writable campaign notebook first.").to_owned())?;
        batch
            .save(&mut self.materials.book, path)
            .map_err(|_| tr("Could not save the draft. Check the campaign folder.").into())
    }

    pub(in crate::ui) fn import_knowledge_proposal(
        &mut self,
        session: Uuid,
        file: &Proposal,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(item) = claim(
            &file.section,
            &file.title,
            &file.text,
            session,
            &file.sources,
            |id| {
                self.line(id).filter(|_| {
                    self.transcript
                        .as_ref()
                        .is_some_and(|data| !data.binned.contains(&id))
                })
            },
        ) else {
            self.error = Some(tr("Source unavailable").into());
            cx.notify();
            return false;
        };
        self.new_material(item, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_reviews_keep_all_sources_private_and_save_as_one_change() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Notebook.json");
        let session = Uuid::new_v4();
        let ids = [Uuid::new_v4(), Uuid::new_v4()];
        let lines: Vec<Line> = ids
            .iter()
            .map(|id| {
                serde_json::from_value(json!({
                    "id":id,"session":session,"sessionStart":1.0,"time":71.0,
                    "speaker":"Robin","source":"Discord","text":"An account of the harbour."
                }))
            })
            .collect::<Result<_, _>>()?;
        let lookup = |id| lines.iter().find(|l| l.id == id).map(Cow::Borrowed);
        assert!(claim("Lore", "Clue", "A theory", Uuid::new_v4(), &ids, lookup).is_none());
        assert!(claim("Lore", "Clue", "A theory", session, &[], lookup).is_none());
        assert!(
            claim(
                "Lore",
                "Clue",
                "A theory",
                session,
                &[ids[0], Uuid::new_v4()],
                lookup
            )
            .is_none()
        );
        let items = SECTIONS
            .iter()
            .map(|section| {
                claim(section, "Clue", "A theory", session, &ids, lookup).expect("valid claim")
            })
            .collect::<Vec<_>>();
        let mut book = Book::default();
        book.change(&path, |b| {
            b.drafts[1] = Some(Material::new(
                Kind::Knowledge,
                "Private".into(),
                "Draft".into(),
            ))
        })?;
        let mut stale = Book::read(&path)?;
        assert_eq!(KnowledgeBatch(items.clone()).save(&mut book, &path)?, 9);
        assert!(
            KnowledgeBatch(items.clone())
                .save(&mut stale, &path)
                .is_err()
        );
        let mut saved = Book::read(&path)?;
        assert_eq!(saved.drafts[1].as_ref().expect("draft").title, "Private");
        for (item, category) in saved.items.iter().zip(CATEGORIES) {
            assert_eq!(item.category, category);
            assert!(item.visibility == Audience::Private && item.author.is_none());
            assert!(item.status == Status::Unverified);
            assert_eq!(item.session, Some(session));
            assert_eq!(item.line, Some(ids[0]));
            assert!(item.digest.is_some() && item.time.is_some());
            assert!(
                matches!(item.sources[0].target, SourceTarget::Passage {session: s, line,digest:Some(_)} if s==session && line==ids[1])
            );
        }
        saved.change(&path, |b| {
            b.items[0].status = Status::Confirmed;
            b.items[0].sources[0].target = SourceTarget::Passage {
                session,
                line: ids[1],
                digest: None,
            };
        })?;
        let mut revised = items[1].clone();
        revised.id = Uuid::new_v4();
        if let SourceTarget::Passage { digest, .. } = &mut revised.sources[0].target {
            *digest = Some("changed".into());
        }
        assert_eq!(KnowledgeBatch(items).save(&mut saved, &path)?, 0);
        assert_eq!(saved.items.len(), 9);
        assert!(saved.items[0].status == Status::Confirmed);
        assert!(matches!(
            saved.items[0].sources[0].target,
            SourceTarget::Passage { digest: None, .. }
        ));
        assert_eq!(KnowledgeBatch(vec![revised]).save(&mut saved, &path)?, 1);
        Ok(())
    }
}
