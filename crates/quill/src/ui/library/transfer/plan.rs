//! The preview and draft use the same allowlist. Only private, same-campaign
//! sources may carry private metadata. Sharing always has its own review.
use super::*;
use std::borrow::Cow;

// Keep transfers and duplicate checks stable across UI language changes.
const OMITTED_IMAGE: &str = "[Image omitted]";

impl Material {
    // Illustration markers are local capabilities in the reader. Do not carry
    // their IDs to a new document or let foreign text place a local image.
    pub(in super::super) fn transfer_body(&self) -> Cow<'_, str> {
        if !self.text.contains("![[image:") {
            return Cow::Borrowed(&self.text);
        }
        let mut body = String::with_capacity(self.text.len());
        for line in self.text.split_inclusive('\n') {
            if gallery::marker(line).is_some() {
                body.push_str(OMITTED_IMAGE);
                if line.ends_with('\n') {
                    body.push('\n');
                }
            } else {
                body.push_str(line);
            }
        }
        Cow::Owned(body)
    }
}

// This is a warning only. A title never establishes the source identity
// required to update or link an earlier copy.
pub(super) fn matching_titles(first: &str, second: &str) -> bool {
    let first = first.trim();
    let second = second.trim();
    first.eq_ignore_ascii_case(second)
        || ((!first.is_ascii() || !second.is_ascii())
            && first.to_lowercase() == second.to_lowercase())
}

pub(super) struct Plan<'a> {
    item: &'a Material,
    kind: Option<Kind>,
    origin: Option<TransferOrigin>,
    links: BTreeSet<Uuid>,
    tool_access: bool,
    comments: usize,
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
        let requested: BTreeSet<_> = if matches!(origin, Some(TransferOrigin::Local(_))) {
            item.links.iter().copied().collect()
        } else {
            BTreeSet::new()
        };
        let mut links = BTreeSet::new();
        let mut duplicated = BTreeSet::new();
        for entry in &book.items {
            if entry.author.is_some() || entry.id == item.id {
                continue;
            }
            if requested.contains(&entry.id) && !links.insert(entry.id) {
                duplicated.insert(entry.id);
            }
            if Some(entry.kind) == kind {
                same_title |= matching_titles(&entry.title, &item.title);
                if origin.is_some() && entry.transfer_origin == origin {
                    ambiguous |= previous.replace(entry).is_some();
                }
            }
        }
        links.retain(|id| !duplicated.contains(id));
        if let Some(target) = previous {
            ambiguous |= book.items.iter().filter(|e| e.id == target.id).count() != 1;
        }
        let local = item.author.is_none() && matches!(route.from, Journal | Notebook);
        Self {
            item,
            comments: if local {
                book.discussions
                    .get(&item.id)
                    .map_or(0, |thread| thread.total)
            } else {
                0
            },
            tool_access: local && book.tool_access.contains_key(&item.id),
            kind,
            origin,
            links,
            same_title,
            ambiguous,
            previous: previous.filter(|_| !ambiguous),
        }
    }

    // File and server pages without a supported category enter Lore.
    // Keep the destination preview in sync with the private copy.
    pub(super) fn category(&self) -> &str {
        if self.kind == Some(Kind::Knowledge)
            && matches!(
                self.origin,
                Some(TransferOrigin::Local(_) | TransferOrigin::Markdown(_))
            )
        {
            &self.item.category
        } else {
            CATEGORIES[3]
        }
    }

    pub(super) fn link_titles<'b>(&self, book: &'b Book) -> Vec<&'b str> {
        if self.links.is_empty() {
            return Vec::new();
        }
        let names: BTreeMap<_, _> = book
            .items
            .iter()
            .filter(|m| m.author.is_none() && self.links.contains(&m.id))
            .map(|m| (m.id, m.title.as_str()))
            .collect();
        let mut seen = BTreeSet::new();
        self.item
            .links
            .iter()
            .filter_map(|id| {
                if seen.insert(*id) {
                    names.get(id).copied()
                } else {
                    None
                }
            })
            .collect()
    }

    pub(super) fn summary(&self) -> String {
        let item = self.item;
        let private = matches!(self.origin, Some(TransferOrigin::Local(_)));
        let markdown = matches!(self.origin, Some(TransferOrigin::Markdown(_)));
        let dates = usize::from(item.event_date.is_some()) + usize::from(item.event_end.is_some());
        let citations = item.sources.len() + usize::from(item.session.is_some());
        let cover = usize::from(item.png.is_some() || item.has_image);
        let category = usize::from(item.kind == Kind::Knowledge);
        let keep = |n| if private { n } else { 0 };
        let counts = [
            (tr("Links"), self.links.len(), item.links.len()),
            (
                tr("Citations"),
                if markdown {
                    item.sources.len()
                } else {
                    keep(citations)
                },
                citations,
            ),
            (tr("Cover"), 0, cover),
            (tr("Inline images"), 0, item.images.len()),
            (tr("Linked files"), 0, item.local_files.len()),
            (tr("Map pins"), 0, item.pins.len()),
            (
                tr("Category"),
                if (private || markdown) && self.kind == Some(Kind::Knowledge) {
                    category
                } else {
                    0
                },
                category,
            ),
            (tr("Private details"), 0, usize::from(!item.profile.empty())),
            (tr("Progress"), 0, usize::from(item.progress.is_some())),
            (tr("Tool access"), 0, usize::from(self.tool_access)),
            (tr("Discussion"), 0, self.comments),
            (
                tr("Secret block"),
                0,
                if item.author.is_none() {
                    item.secrets.len()
                } else {
                    0
                },
            ),
            (
                tr("Status"),
                0,
                usize::from(item.status != Status::Unverified),
            ),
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
        let mut copy = Material::new(kind, item.title.clone(), item.transfer_body().into_owned());
        copy.transfer_origin.clone_from(&self.origin);
        if matches!(
            self.origin,
            Some(TransferOrigin::Local(_) | TransferOrigin::Markdown(_))
        ) {
            if kind == Kind::Knowledge {
                copy.category = self.category().to_owned();
            }
            copy.sources.clone_from(&item.sources);
        }
        if matches!(self.origin, Some(TransferOrigin::Local(_))) {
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
            copy.session = item.session;
            copy.line = item.line;
            copy.source_version = item.source_version;
            copy.time.clone_from(&item.time);
            copy.digest.clone_from(&item.digest);
        }
        Some(copy)
    }

    pub(super) fn differences(&self) -> [bool; 2] {
        self.previous.map_or([false; 2], |p| {
            [
                p.title != self.item.title,
                p.transfer_body() != self.item.transfer_body(),
            ]
        })
    }

    pub(super) fn changed(&self) -> bool {
        self.differences().contains(&true)
    }

    pub(super) fn update(&self, take: [bool; 2]) -> Option<Material> {
        let [title, body] = self.differences();
        let mut target = self.previous?.clone();
        if !(take[0] && title || take[1] && body) {
            return None;
        }
        if take[0] && title {
            target.title.clone_from(&self.item.title);
        }
        if take[1] && body {
            target.text = self.item.transfer_body().into_owned();
        }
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
        assert!(
            Plan::new(&from, Route::default(), &book)
                .update([true; 2])
                .is_none()
        );
        from.text = "Last crossing".into();
        let update = Plan::new(&from, Route::default(), &book)
            .update([true; 2])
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
        assert_eq!(plan.update([true; 2]).expect("revision").id, copy.id);
        let second = plan.copy().expect("intentional duplicate");
        book.items.push(second);
        let ambiguous = Plan::new(&revised, route, &book);
        assert!(ambiguous.ambiguous && ambiguous.update([true; 2]).is_none());
        Ok(())
    }

    #[test]
    fn inline_markers_do_not_escape_or_reposition_a_destinations_images() {
        let mut source = Material::new(Kind::Note, "Clue".into(), "Ferry".into());
        let id = Uuid::new_v4();
        let picture = gallery::Illustration {
            id,
            alt: "private description".into(),
            png: Some("private bytes".into()),
        };
        source.images.push(picture.clone());
        source.text = format!("Ferry\r\n  ![[image:{id}]]\r\n![[Beacon.png]]");
        let expected = format!("Ferry\r\n{OMITTED_IMAGE}\n![[Beacon.png]]");
        let route = Route {
            from: Notebook,
            to: Notebook,
        };
        let mut book = Book::default();
        let plan = Plan::new(&source, route, &book);
        let mut copy = plan.copy().expect("private");
        assert_eq!(copy.text, expected);
        assert!(copy.images.is_empty());
        assert!(
            plan.summary()
                .contains(&format!("{} 0/1", tr("Inline images")))
        );
        assert!(!plan.summary().contains("private description"));
        assert_eq!(
            sources::markdown(&source),
            format!("# Clue\n\n{expected}\n")
        );
        copy.images.push(picture);
        book.items.push(copy);
        assert!(!Plan::new(&source, route, &book).changed());
        source.text.push_str("\nEdited");
        let update = Plan::new(&source, route, &book)
            .update([true; 2])
            .expect("revision");
        assert_eq!(update.images.len(), 1);
        assert_eq!(update.text, format!("{expected}\nEdited"));
        assert!(
            update
                .text
                .lines()
                .all(|line| gallery::marker(line).is_none())
        );
    }

    #[test]
    fn destination_preview_shows_only_mapped_private_titles_and_omitted_counts() {
        let mut from = note("Map");
        from.category = "Location".into();
        from.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Hidden".into(),
            revealed: true,
        });
        let mut book = Book::default();
        let first = note("Pier");
        let second = note("Ferry");
        let mut foreign = note("Hidden");
        foreign.author = Some(Uuid::new_v4());
        from.links = vec![second.id, first.id, foreign.id, second.id, Uuid::new_v4()];
        book.items.extend([first, second, foreign]);
        book.discussions.entry(from.id).or_default().total = 3;
        let route = Route {
            from: Journal,
            to: Journal,
        };
        let plan = Plan::new(&from, route, &book);
        assert_eq!(plan.link_titles(&book), ["Ferry", "Pier"]);
        assert_eq!(plan.category(), plan.copy().expect("copy").category);
        let summary = plan.summary();
        assert!(summary.contains(&format!("{} 0/3", tr("Discussion"))));
        assert!(summary.contains(&format!("{} 0/1", tr("Secret block"))));
        assert!(!summary.contains("Hidden"));
        let export = Plan::new(
            &from,
            Route {
                from: Journal,
                to: LegendKeeper,
            },
            &book,
        );
        assert!(export.link_titles(&book).is_empty());
        from.author = Some(Uuid::new_v4());
        let server = Plan::new(&from, route, &book);
        assert_eq!(server.category(), "Lore");
        assert_eq!(server.category(), server.copy().expect("private").category);
        assert!(server.link_titles(&book).is_empty());
        assert!(!server.summary().contains(tr("Discussion")));
        assert!(!server.summary().contains(tr("Secret block")));
    }

    #[test]
    fn matching_unicode_titles_warn_without_selecting_any_update() {
        let mut book = Book::default();
        book.items.push(note("  Côte du Phare "));
        let incoming = Material::new(Kind::Note, "CÔTE DU PHARE".into(), "New text".into());
        let plan = Plan::new(
            &incoming,
            Route {
                from: Notebook,
                to: Journal,
            },
            &book,
        );
        assert!(plan.same_title);
        assert!(plan.previous.is_none() && plan.update([true; 2]).is_none());
        assert!(!matching_titles("Côte", "Cote"));
        assert!(matching_titles(" ΣΤΟΑ ", "στοα"));
    }

    #[test]
    fn duplicate_destination_ids_cannot_be_linked_or_updated() {
        let mut source = note("Source");
        let mut book = Book::default();
        let first = Plan::new(&source, Route::default(), &book)
            .copy()
            .expect("copy");
        source.links.push(first.id);
        let mut second = note("Unrelated");
        second.id = first.id;
        book.items.extend([first, second]);
        source.text.push_str(" edited");
        let plan = Plan::new(&source, Route::default(), &book);
        assert!(plan.ambiguous && plan.update([true; 2]).is_none());
        assert!(plan.copy().expect("copy").links.is_empty());
    }

    #[test]
    fn linked_files_are_omitted_from_copies_and_kept_on_reviewed_updates() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let mut from = note("Lamp");
        let path = dir.path().join("Signal.md");
        std::fs::write(&path, "Inert")?;
        let link = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "description": "Excluded", "path": path,
            "digest": quill_sync::digest(b"Inert"),
        }))?;
        from.local_files.push(link);
        let mut book = Book::default();
        let plan = Plan::new(&from, Route::default(), &book);
        let mut copy = plan.copy().expect("new");
        assert!(copy.local_files.is_empty());
        assert!(
            plan.summary()
                .contains(&format!("{} 0/1", tr("Linked files")))
        );
        assert!(!plan.summary().contains("Signal.md"));
        copy.local_files = from.local_files.clone();
        book.items.push(copy);
        from.text = "Changed".into();
        let update = Plan::new(&from, Route::default(), &book)
            .update([true; 2])
            .expect("update");
        assert_eq!(update.local_files.len(), 1);
        Ok(())
    }
}
