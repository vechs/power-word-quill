//! Private reverse links are resolved only on request. Nothing on this path
//! sends private note titles, history or reference counts to Foundry.
use super::*;

pub(in crate::ui) struct Copies {
    pub generation: u64,
    pub rows: Vec<(Uuid, String)>,
    pub offset: usize,
}

impl Book {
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
        }
    }
}

impl Desktop {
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
        assert!(rows[1].1.ends_with(" 1") && rows[1].1.contains("Beacon"));
        assert!(rows.iter().all(|row| !row.1.contains("Private")));
    }
}
