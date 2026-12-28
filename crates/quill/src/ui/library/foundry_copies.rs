//! Private reverse links are resolved only on request. Nothing on this path
//! sends private note titles, history or reference counts to Foundry.
use super::*;

pub(in crate::ui) struct Copies {
    pub generation: u64,
    pub rows: Vec<(Uuid, String)>,
    pub offset: usize,
    // Volatile, scoped to the expanded list on one live Foundry page.
    pub review: Option<Box<Review>>,
}

pub(in crate::ui) struct Review {
    pub material: Uuid,
    pub diff: comparison::Comparison,
    pub latest: String,
}

impl Book {
    fn foundry_projection(&self, id: Uuid, item: bool) -> Option<String> {
        let mut matching = self.items.iter().filter(|m| m.key() == (false, id));
        let copy = matching.next()?;
        if id.is_nil()
            || matching.next().is_some()
            || copy.visibility != Audience::Private
            || !copy
                .sources
                .iter()
                .any(|s| s.target == SourceTarget::Foundry)
        {
            return None;
        }
        if item && copy.kind == Kind::Knowledge && copy.category == "Items" {
            Some(format!("{}\n\n{}", copy.title, copy.profile.fields))
        } else if !item && copy.kind == Kind::Note {
            Some(format!("{}\n\n{}", copy.title, copy.transfer_body()))
        } else {
            None
        }
    }

    fn foundry_copies(&self, candidates: &BTreeSet<Uuid>) -> Copies {
        let mut matches = BTreeMap::new();
        for item in &self.items {
            if !item.id.is_nil() && item.author.is_none() && candidates.contains(&item.id) {
                matches
                    .entry(item.id)
                    .and_modify(|row| *row = None)
                    .or_insert(Some(item));
            }
        }
        let mut visible: Vec<_> = matches
            .into_values()
            .flatten()
            .filter(|m| {
                m.visibility == Audience::Private
                    && m.sources.iter().any(|s| s.target == SourceTarget::Foundry)
            })
            .collect();
        visible.sort_by_key(|m| std::cmp::Reverse(m.created));
        let rows = visible
            .into_iter()
            .map(|m| {
                let mut name = format!("{} · {}", collection_name(m), m.title);
                let count = m
                    .sources
                    .iter()
                    .filter(|s| matches!(s.target, SourceTarget::Reference { .. }))
                    .count();
                if count > 0 {
                    name.push_str(&format!(" · {} {count}", tr("References")));
                }
                (m.id, name)
            })
            .collect();
        Copies {
            generation: self.generation(),
            rows,
            offset: 0,
            review: None,
        }
    }
}

impl Desktop {
    pub(in crate::ui) fn compare_foundry_copy(
        &self,
        copies: &Copies,
        id: Uuid,
        item: bool,
        latest: String,
    ) -> Option<Review> {
        if self.answer_book_generation() != Some(copies.generation)
            || !copies.rows.iter().any(|(candidate, _)| *candidate == id)
        {
            return None;
        }
        let before = self.materials.book.foundry_projection(id, item)?;
        Some(Review {
            material: id,
            diff: comparison::Comparison::new(before, &latest),
            latest,
        })
    }

    pub(in crate::ui) fn load_foundry_copies(
        &mut self,
        candidates: &BTreeSet<Uuid>,
        cx: &mut Context<Self>,
    ) -> Option<Copies> {
        if !self.prepare_local_book(cx) {
            self.error = Some(tr("Open a writable campaign notebook first.").into());
            return None;
        }
        Some(self.materials.book.foundry_copies(candidates))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inventory_review_only_compares_the_typed_fields_in_a_private_record() {
        let mut book = Book::default();
        let mut material = Material::new(Kind::Knowledge, "Compass".into(), "Local note".into());
        let id = material.id;
        material.category = "Items".into();
        material.sources.push(Source {
            label: "Compass".into(),
            target: SourceTarget::Foundry,
        });
        material.profile.fields = "Quantity: 2".into();
        book.items.push(material);
        assert_eq!(
            book.foundry_projection(id, true).as_deref(),
            Some("Compass\n\nQuantity: 2")
        );
        assert!(book.foundry_projection(id, false).is_none());
        book.items[0].author = Some(Uuid::new_v4());
        assert!(book.foundry_projection(id, true).is_none());
    }

    #[test]
    fn reverse_links_exclude_unrelated_drafts_twins_and_duplicate_private_ids() {
        let record = |title: &str, created| {
            let mut m = Material::new(Kind::Note, title.into(), "Private body".into());
            m.sources.push(Source {
                label: "Page".into(),
                target: SourceTarget::Foundry,
            });
            m.created = Some(created);
            m
        };
        let mut book = Book::default();
        let mut first = record("Beacon", 1);
        first.sources.push(Source {
            label: "Private title".into(),
            target: SourceTarget::Reference {
                document: Uuid::new_v4(),
                section: 0,
                heading: "Private heading".into(),
                digest: None,
            },
        });
        let mut twin = first.clone();
        twin.author = Some(Uuid::new_v4());
        twin.title = "Remote".into();
        let latest = record("Harbour", 2);
        let duplicate = record("Duplicate", 3);
        let mut detached = record("Detached", 3);
        detached.sources.clear();
        let draft = record("Draft", 4);
        let candidates = BTreeSet::from([first.id, latest.id, duplicate.id, draft.id, detached.id]);
        let ids = [latest.id, first.id];
        book.items = vec![
            first,
            latest,
            duplicate.clone(),
            duplicate,
            twin,
            detached,
            record("Unrelated", 5),
        ];
        book.drafts[0] = Some(draft);
        let rows = book.foundry_copies(&candidates).rows;
        assert_eq!(rows.iter().map(|row| row.0).collect::<Vec<_>>(), ids);
        assert_eq!(
            book.foundry_projection(ids[1], false).as_deref(),
            Some("Beacon\n\nPrivate body")
        );
        assert!(book.foundry_projection(ids[1], true).is_none());
        for id in candidates.iter().filter(|id| !ids.contains(id)) {
            assert!(book.foundry_projection(*id, false).is_none());
        }
        assert!(rows[1].1.ends_with(" 1") && rows[1].1.contains("Beacon"));
        assert!(rows.iter().all(|row| !row.1.contains("Private")));
    }
}
