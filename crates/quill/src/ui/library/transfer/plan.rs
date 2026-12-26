//! The preview and draft use the same allowlist. Only private, same-campaign
//! sources may carry private metadata. Sharing always has its own review.
use super::*;

pub(super) struct Plan<'a> {
    item: &'a Material,
    kind: Option<Kind>,
    origin: Option<TransferOrigin>,
    links: BTreeSet<Uuid>,
    pub(super) same_title: bool,
    pub(super) ambiguous: bool,
    pub(super) previous: Option<&'a Material>,
}

impl<'a> Plan<'a> {
    pub(super) fn new(item: &'a Material, route: Route, book: &'a Book) -> Self {
        let kind = match route.to {
            Journal => Some(Kind::Knowledge),
            Notebook => Some(Kind::Note),
            Obsidian | Foundry | LegendKeeper | WorldAnvil => None,
        };
        let origin = if item.author.is_some() || kind.is_none() {
            None
        } else if route.from.is_file() {
            item.transfer_origin.clone()
        } else {
            Some(TransferOrigin::Local(item.id))
        };
        let mut same_title = false;
        let mut previous = None;
        let mut ambiguous = false;
        let requested: BTreeSet<_> = if origin.is_some() {
            item.links.iter().copied().collect()
        } else {
            BTreeSet::new()
        };
        let mut links = BTreeSet::new();
        for entry in &book.items {
            if entry.author.is_some() || entry.id == item.id {
                continue;
            }
            if requested.contains(&entry.id) {
                links.insert(entry.id);
            }
            if Some(entry.kind) == kind {
                same_title |= entry.title.trim().eq_ignore_ascii_case(item.title.trim());
                if origin.is_some() && entry.transfer_origin == origin {
                    ambiguous |= previous.replace(entry).is_some();
                }
            }
        }
        Self {
            item,
            kind,
            origin,
            links,
            same_title,
            ambiguous,
            previous: previous.filter(|_| !ambiguous),
        }
    }

    pub(super) fn summary(&self) -> String {
        let item = self.item;
        let private = self.origin.is_some();
        let dates = usize::from(item.event_date.is_some()) + usize::from(item.event_end.is_some());
        let citations = item.sources.len() + usize::from(item.session.is_some());
        let media = usize::from(item.png.is_some() || item.has_image) + item.images.len();
        let keep = |n| if private { n } else { 0 };
        let counts = [
            (tr("Links"), self.links.len(), item.links.len()),
            (tr("Citations"), keep(citations), citations),
            (tr("Media"), 0, media),
            (tr("Tags"), keep(item.tags.len()), item.tags.len()),
            (tr("Dates"), keep(dates), dates),
            (
                tr("Relationships"),
                0,
                item.relations.len() + item.related.len(),
            ),
        ];
        counts
            .into_iter()
            .filter(|(_, _, all)| *all != 0)
            .map(|(label, kept, all)| format!("{label} {kept}/{all}"))
            .collect::<Vec<_>>()
            .join("  ·  ")
    }

    pub(super) fn copy(&self) -> Option<Material> {
        let kind = self.kind?;
        let item = self.item;
        let mut copy = Material::new(kind, item.title.clone(), item.text.clone());
        if self.origin.is_some() {
            copy.transfer_origin.clone_from(&self.origin);
            if kind == Kind::Knowledge {
                copy.category.clone_from(&item.category);
            }
            let mut remaining = self.links.clone();
            copy.links = item
                .links
                .iter()
                .copied()
                .filter(|id| remaining.remove(id))
                .collect();
            copy.tags.clone_from(&item.tags);
            copy.event_date.clone_from(&item.event_date);
            copy.event_end.clone_from(&item.event_end);
            copy.sources.clone_from(&item.sources);
            copy.session = item.session;
            copy.line = item.line;
            copy.source_version = item.source_version;
            copy.time.clone_from(&item.time);
            copy.digest.clone_from(&item.digest);
        }
        Some(copy)
    }

    pub(super) fn changed(&self) -> bool {
        self.previous
            .is_some_and(|p| p.text != self.item.text || p.title != self.item.title)
    }

    pub(super) fn update(&self) -> Option<Material> {
        let mut target = self.previous.filter(|_| self.changed())?.clone();
        target.title.clone_from(&self.item.title);
        target.text.clone_from(&self.item.text);
        target.status = Status::Unverified;
        Some(target)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(title: &str) -> Material {
        Material::new(Kind::Knowledge, title.into(), "Ferry".into())
    }

    #[test]
    fn only_local_copies_retain_verified_link_ids_and_citation_pointers() {
        let mut book = Book::default();
        let private = note("Cast");
        let mut shared = note("Rumour");
        shared.author = Some(Uuid::new_v4());
        let mut from = note("Clue");
        from.session = Some(Uuid::new_v4());
        from.line = Some(Uuid::new_v4());
        from.digest = Some("comparison".into());
        from.tags.push("beacon".into());
        from.profile.fields = "Private detail".into();
        from.event_date = Some("2026-03-08".into());
        from.links
            .extend([from.id, private.id, shared.id, Uuid::new_v4(), private.id]);
        from.relations.insert(private.id, Relation::Owns);
        from.png = Some("private media".into());
        let id = private.id;
        book.items.extend([shared, private]);
        let plan = Plan::new(&from, Route::default(), &book);
        assert!(plan.summary().contains("1/5"));
        let copy = plan.copy().expect("private copy");
        assert!(copy.valid());
        assert_eq!(copy.links, [id]);
        assert_eq!(copy.line, from.line);
        assert_eq!(copy.digest, from.digest);
        assert_eq!(copy.tags, from.tags);
        assert_eq!(copy.event_date, from.event_date);
        assert!(copy.profile.empty() && copy.relations.is_empty() && copy.png.is_none());
        for to in [Foundry, Obsidian] {
            let external = Plan::new(&from, Route { from: Journal, to }, &book);
            assert!(external.summary().contains("0/5"));
            assert!(!external.summary().contains("private"));
            assert!(external.copy().is_none() && external.previous.is_none());
        }
        assert_eq!(sources::markdown(&copy), "# Clue\n\nFerry\n");
    }

    #[test]
    fn a_reviewed_update_keeps_destination_identity_and_locally_edited_metadata()
    -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Notebook.json");
        let mut book = Book::default();
        let mut from = note("Lantern");
        let mut copy = Plan::new(&from, Route::default(), &book)
            .copy()
            .expect("copy");
        let id = copy.id;
        copy.tags.push("local edit".into());
        copy.status = Status::Confirmed;
        book.save(&path, copy, 0)?;
        book.set_tool_access(&path, id, true, true)?;
        let mut stale = Book::read(&path)?;
        assert!(Plan::new(&from, Route::default(), &book).update().is_none());
        from.text = "Last crossing".into();
        let update = Plan::new(&from, Route::default(), &book)
            .update()
            .expect("revision");
        assert!(update.status == Status::Unverified);
        assert_eq!(update.id, id);
        assert_eq!(update.tags, ["local edit"]);
        assert_eq!(book.items[0].text, "Ferry");
        book.save(&path, update.clone(), 0)?;
        assert!(stale.save(&path, update, 0).is_err());
        assert_eq!(book.items.len(), 1);
        assert_eq!(book.items[0].text, "Last crossing");
        assert!(book.tool_access.is_empty());
        Ok(())
    }

    #[test]
    fn markdown_updates_are_path_bound_and_fail_closed_for_ambiguous_copies() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Beacon.md");
        std::fs::write(&path, "# Light\nOld")?;
        let from = sources::read_markdown(&path, Kind::Knowledge).expect("file");
        let route = Route {
            from: Obsidian,
            to: Journal,
        };
        let mut book = Book::default();
        let copy = Plan::new(&from, route, &book).copy().expect("copy");
        let json = serde_json::to_string(&copy)?;
        assert!(!json.contains(dir.path().to_string_lossy().as_ref()));
        book.items.push(serde_json::from_str(&json)?);
        let other = dir.path().join("Other.md");
        std::fs::write(&other, "# Light\nDifferent")?;
        let unrelated = sources::read_markdown(&other, Kind::Knowledge).expect("other");
        let plan = Plan::new(&unrelated, route, &book);
        assert!(plan.same_title && plan.previous.is_none());
        std::fs::write(&path, "# New title\nRevised")?;
        let revised = sources::read_markdown(&path, Kind::Knowledge).expect("revised");
        let plan = Plan::new(&revised, route, &book);
        assert_eq!(plan.update().expect("revision").id, copy.id);
        let second = plan.copy().expect("intentional duplicate");
        book.items.push(second);
        let ambiguous = Plan::new(&revised, route, &book);
        assert!(ambiguous.ambiguous && ambiguous.update().is_none());
        Ok(())
    }
}
