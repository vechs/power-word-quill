//! Reusable, explicitly chosen private snapshots. Source books are only
//! opened on request. A receiving campaign owns its edits and permissions.
use super::*;
use quill_design::timeline::FantasyCalendar;
use serde::{Deserialize, Serialize};
use view::{row, stack};

#[derive(Default, Serialize, Deserialize, Clone, PartialEq)]
pub(super) struct World {
    entries: BTreeMap<Uuid, Entry>,
    calendar: Option<FantasyCalendar>,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
struct Entry {
    title: String,
    category: String,
    text: String,
    tags: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Origin {
    pub(super) world: Uuid,
    pub(super) entry: Uuid,
    baseline: String,
}

pub(super) struct Preview {
    campaign: Uuid,
    generation: u64,
    world: World,
}

impl World {
    // Restore only a link to an independently available, explicitly saved
    // template. Never trust the server to supply a replacement baseline.
    pub(super) fn match_origin(
        source: &Book,
        world: Uuid,
        entry: Uuid,
        child: &Material,
    ) -> Option<Origin> {
        private(source, entry)?;
        let approved = source.world.entries.get(&entry)?;
        (child.kind == Kind::Knowledge && approved == &Entry::capture(child)).then(|| Origin {
            world,
            entry,
            baseline: approved.fingerprint(),
        })
    }

    pub(super) fn empty(&self) -> bool {
        self.entries.is_empty() && self.calendar.is_none()
    }

    pub(super) fn forget(&mut self, id: Uuid) {
        self.entries.remove(&id);
    }
}

fn private(book: &Book, id: Uuid) -> Option<&Material> {
    let mut items = book.items.iter().filter(|m| m.id == id);
    let local = items.next()?;
    (!id.is_nil()
        && items.next().is_none()
        && local.author.is_none()
        && local.visibility == Audience::Private
        && local.kind == Kind::Knowledge)
        .then_some(local)
}

impl Entry {
    fn capture(item: &Material) -> Self {
        Self {
            title: item.title.clone(),
            category: item.category.clone(),
            text: item.transfer_body().into_owned(),
            tags: item.tags.clone(),
        }
    }

    fn fingerprint(&self) -> String {
        let payload = json!([self.title, self.category, self.text, self.tags]);
        quill_sync::digest(payload.to_string().as_bytes())
    }

    fn prepare(&self, target: Option<&Material>) -> Option<Material> {
        // Never re-use a source identity, attachment or permission. Update
        // only template fields in a draft of the existing campaign copy.
        let mut draft = match target {
            Some(existing) if !existing.images.is_empty() => return None,
            Some(existing) => existing.clone(),
            None => Material::new(Kind::Knowledge, String::new(), String::new()),
        };
        draft.title.clone_from(&self.title);
        draft.text.clone_from(&self.text);
        draft.category.clone_from(&self.category);
        draft.tags.clone_from(&self.tags);
        draft.status = Status::Unverified;
        (draft.valid() && self.text.len() <= 1_048_576 && draft.transfer_body() == self.text)
            .then_some(draft)
    }
}

impl Book {
    fn inherited(&self, campaign: Uuid, entry: Uuid) -> Option<Option<(&Material, &Origin)>> {
        let mut copies = self
            .inherited_entries
            .iter()
            .filter(|(_, link)| link.world == campaign && link.entry == entry);
        let Some((id, origin)) = copies.next() else {
            return Some(None);
        };
        if copies.next().is_some() {
            return None;
        }
        Some(Some((private(self, *id)?, origin)))
    }

    pub(super) fn commit_origin(&mut self, id: Uuid) {
        if let Some((draft, origin)) = self.pending_origin.take()
            && draft == id
        {
            self.inherited_entries.insert(id, origin);
        }
    }

    fn stage_inheritance(
        &mut self,
        path: &std::path::Path,
        preview: &Preview,
        entry: Uuid,
    ) -> StorageResult<Material> {
        let template = preview
            .world
            .entries
            .get(&entry)
            .ok_or_else(|| io::Error::other("World entry unavailable"))?;
        let existing = self
            .inherited(preview.campaign, entry)
            .ok_or_else(|| io::Error::other("World entry unavailable"))?;
        let draft = template
            .prepare(existing.map(|(target, _)| target))
            .ok_or_else(|| io::Error::other("World entry unavailable"))?;
        if self.drafts[1].is_some() {
            return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
        }
        let origin = Origin {
            world: preview.campaign,
            entry,
            baseline: template.fingerprint(),
        };
        self.change(path, |book| {
            book.pending_origin = Some((draft.id, origin));
            book.drafts[1] = Some(draft.clone());
        })?;
        Ok(draft)
    }
}

impl Desktop {
    fn read_world(&self, id: Uuid) -> Option<Preview> {
        let mut candidates = self.campaigns.iter().filter(|c| c.id == id);
        let campaign = candidates.next()?;
        if id.is_nil() || Some(id) == self.active || candidates.next().is_some() {
            return None;
        }
        let path = self
            .settings
            .root
            .join(&campaign.name)
            .join(".callnotes")
            .join("Notebook.json");
        let book = Book::read(&path).ok()?;
        Some(Preview {
            campaign: id,
            generation: book.generation(),
            world: book.world,
        })
    }

    fn apply_world(&mut self, source: Uuid, entry: Option<Uuid>, cx: &mut Context<Self>) {
        let Some(preview) = self.read_world(source).filter(|current| {
            self.materials.world_preview.as_ref().is_some_and(|old| {
                old.campaign == source
                    && old.generation == current.generation
                    && old.world == current.world
            })
        }) else {
            self.materials.world_preview = None;
            self.inform(tr("Source unavailable"), cx);
            return;
        };
        let m = &mut self.materials;
        let Some(path) = m.path.as_deref() else {
            return;
        };
        if m.edit.is_some() || m.share.is_some() || m.book.drafts.iter().any(Option::is_some) {
            self.inform(
                tr("Finish the current notebook or knowledge draft first."),
                cx,
            );
            return;
        }
        if let Some(id) = entry {
            let result = m.book.stage_inheritance(path, &preview, id);
            if let Some(draft) = self.result(result, cx) {
                self.knowledge_journal();
                self.open_knowledge(cx);
                self.edit_material(draft, cx);
            }
        } else if let Some(calendar) = preview.world.calendar.filter(FantasyCalendar::valid) {
            let result = m.book.change(path, |b| b.story_calendar = Some(calendar));
            if self.result(result, cx).is_some() {
                self.materials.calendar_setup = None;
                self.materials
                    .explore
                    .story_clock(quill_design::timeline::Clock::Story);
            }
        }
    }

    pub(super) fn world_templates(
        &self,
        query: &str,
        item: Option<&Material>,
        cx: &Context<Self>,
    ) -> Div {
        let m = &self.materials;
        let campaign = m.campaign;
        let generation = m.book.generation();
        let current = move |app: &Desktop| {
            campaign.is_some()
                && campaign == app.active
                && campaign == app.materials.campaign
                && app.materials.book.generation() == generation
                && app.materials.world_open
        };
        let mut panel = stack().child(row().child(
            choice("world-templates", tr("World templates"), m.world_open).on_click(cx.listener(
                |app, _, _, cx| {
                    let m = &mut app.materials;
                    m.world_open = !m.world_open;
                    m.world_preview = None;
                    cx.notify();
                },
            )),
        ));
        if !m.world_open {
            return panel;
        }
        panel = panel.child(label(tr("Only title, body, collection and tags. New entries are private and unverified. No access is copied.")).whitespace_normal());
        let mut source = row().child(heading(tr("This campaign")));
        let modify = |key: Option<Uuid>, remove: bool| {
            cx.listener(move |app, _: &ClickEvent, _, cx| {
                if !current(app) {
                    return;
                }
                let m = &mut app.materials;
                let Some(path) = m.path.as_deref() else {
                    return;
                };
                let result = m.book.change(path, |book| match key {
                    Some(id) if remove => book.world.forget(id),
                    Some(id) => {
                        if let Some(local) =
                            private(book, id).filter(|m| m.valid() && m.text.len() <= 1_048_576)
                        {
                            book.world.entries.insert(id, Entry::capture(local));
                        }
                    }
                    None => {
                        book.world.calendar = if remove {
                            None
                        } else {
                            book.fantasy().cloned()
                        }
                    }
                });
                app.result(result, cx);
            })
        };
        if let Some(local) = item
            .filter(|i| {
                i.author.is_none()
                    && i.kind == Kind::Knowledge
                    && i.valid()
                    && i.text.len() <= 1_048_576
            })
            .and_then(|i| private(&m.book, i.id))
        {
            source = source
                .child(
                    button("template-include", tr("Save entry to world"))
                        .on_click(modify(Some(local.id), false)),
                )
                .child(label(local.title.clone()));
        }
        if let Some(c) = m.book.fantasy() {
            source = source
                .child(
                    button("template-add-calendar", tr("Save calendar"))
                        .on_click(modify(None, false)),
                )
                .child(label(c.name().to_owned()));
        }
        panel = panel.child(source);
        if let Some(c) = &m.book.world.calendar {
            panel = panel.child(
                row().child(view::chip(c.name().to_owned())).child(
                    button("remove-template-calendar", tr("Remove from world"))
                        .on_click(modify(None, true)),
                ),
            );
        }
        for (index, (id, saved)) in m.book.world.entries.iter().enumerate() {
            panel = panel.child(
                row().child(view::chip(saved.title.clone())).child(
                    button(("remove-world-entry", index), tr("Remove from world"))
                        .on_click(modify(Some(*id), true)),
                ),
            );
        }
        let mut worlds = row().child(heading(tr("Other campaigns")));
        for (i, other) in self
            .campaigns
            .iter()
            .enumerate()
            .filter(|(_, c)| Some(c.id) != campaign)
        {
            let id = other.id;
            worlds = worlds.child(
                choice(
                    ("template-source", i),
                    other.name.clone(),
                    m.world_preview.as_ref().is_some_and(|p| p.campaign == id),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    if !current(app) {
                        return;
                    }
                    app.materials.world_preview = app.read_world(id);
                    if app.materials.world_preview.is_none() {
                        app.inform(tr("Source unavailable"), cx);
                    }
                    cx.notify();
                })),
            );
        }
        panel = panel.child(worlds);
        let Some(preview) = &m.world_preview else {
            return panel;
        };
        let source = preview.campaign;
        let apply = |entry| {
            cx.listener(move |app, _: &ClickEvent, _, cx| {
                if current(app) {
                    app.apply_world(source, entry, cx);
                }
            })
        };
        if preview.world.empty() {
            return panel.child(label(tr("No matches")));
        }
        if let Some(c) = &preview.world.calendar {
            panel = panel.child(
                row()
                    .child(view::chip(c.name().to_owned()))
                    .child(label(c.month_spec()))
                    .child(label(c.weekdays().join(", ")))
                    .when(m.book.fantasy() != Some(c), |r| {
                        r.child(
                            button("inherit-calendar", tr("Use calendar")).on_click(apply(None)),
                        )
                    }),
            );
        }
        for (index, (id, entry)) in preview.world.entries.iter().enumerate() {
            if !entry.title.to_lowercase().contains(query)
                && !entry.text.to_lowercase().contains(query)
            {
                continue;
            }
            let Some(copy) = m.book.inherited(source, *id) else {
                continue;
            };
            let mut line = row()
                .child(heading(entry.title.clone()))
                .child(view::chip(entry.category.clone()));
            let mut action = tr("Inherit entry");
            let mut changed = true;
            if let Some((target, origin)) = copy {
                let local = Entry::capture(target);
                changed = local != *entry;
                let overridden = local.fingerprint() != origin.baseline;
                line = line.child(label(if overridden {
                    tr("Campaign override")
                } else {
                    tr("Inherited")
                }));
                action = tr("Review world version");
            }
            if changed && copy.is_none_or(|(local, _)| local.images.is_empty()) {
                line =
                    line.child(button(("inherit-entry", index), action).on_click(apply(Some(*id))));
            }
            panel = panel.child(line).child(
                label(quill_sync::knowledge::preview_text(&entry.text, 220)).whitespace_normal(),
            );
        }
        panel
    }
}

#[cfg(pwq_knowledge_capture)]
impl Desktop {
    pub(in crate::ui) fn capture_world(&mut self, name: &str, cx: &mut Context<Self>) {
        use quill_design::navigation::KnowledgePage;
        let calendar = FantasyCalendar::parse(
            "Lantern year",
            "Dawn=32, Ember=40, Frost=30",
            "Sun, Moon, Star, Tide, Sky",
        )
        .expect("synthetic calendar");
        if name == "Calendar" {
            self.capture_tab(KnowledgePage::Timeline, cx);
            self.materials.book.story_calendar = Some(calendar);
            self.materials.explore.capture_month();
        } else {
            self.capture_tab(KnowledgePage::Transfer, cx);
            self.materials.world_open = true;
            self.materials.book.world.calendar = Some(calendar);
            if let Some(item) = self
                .materials
                .book
                .items
                .iter()
                .find(|item| item.kind == Kind::Knowledge)
            {
                self.materials.transfer.select(item.key());
                self.materials
                    .book
                    .world
                    .entries
                    .insert(item.id, Entry::capture(item));
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inherited_templates_keep_local_overrides_until_a_reviewed_save() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("Notebook.json");
        let mut source = Material::new(Kind::Knowledge, "Cove".into(), "A harbour".into());
        source.status = Status::Confirmed;
        source.event_date = Some("1200-01-01".into());
        source.tags.push("Tide".into());
        source.links.push(Uuid::new_v4());
        source.secrets.push(SecretBlock {
            id: Uuid::new_v4(),
            text: "Hidden".into(),
            revealed: false,
        });
        let mut world = Preview {
            campaign: Uuid::new_v4(),
            generation: 1,
            world: World {
                entries: BTreeMap::from([(source.id, Entry::capture(&source))]),
                calendar: None,
            },
        };
        let mut local = Book::default();
        let mut copy = local.stage_inheritance(&path, &world, source.id)?;
        assert_ne!(copy.id, source.id);
        assert!(copy.visibility == Audience::Private && copy.status == Status::Unverified);
        assert!(copy.links.is_empty() && copy.event_date.is_none() && copy.secrets.is_empty());
        assert_eq!(copy.tags, source.tags);
        assert!(local.stage_inheritance(&path, &world, source.id).is_err());
        let id = copy.id;
        copy.text = "A ruined harbour".into();
        copy.event_date = Some("1200-02-01".into());
        local.save(&path, copy, 1)?;
        let mut reopened = Book::read(&path)?;
        let (target, origin) = reopened
            .inherited(world.campaign, source.id)
            .flatten()
            .expect("valid synthetic fixture");
        assert_ne!(Entry::capture(target).fingerprint(), origin.baseline);
        source.text = "A hidden harbour".into();
        world
            .world
            .entries
            .insert(source.id, Entry::capture(&source));
        let draft = reopened.stage_inheritance(&path, &world, source.id)?;
        assert_eq!(draft.id, id);
        assert_eq!(draft.event_date.as_deref(), Some("1200-02-01"));
        assert_eq!(draft.text, source.text);
        assert_eq!(reopened.items[0].text, "A ruined harbour");
        assert!(local.stage_inheritance(&path, &world, source.id).is_err());
        reopened.save(&path, draft, 1)?;
        let (target, origin) = reopened
            .inherited(world.campaign, source.id)
            .flatten()
            .expect("valid synthetic fixture");
        assert_eq!(Entry::capture(target).fingerprint(), origin.baseline);
        assert!(
            reopened
                .inherited(Uuid::new_v4(), source.id)
                .expect("valid synthetic fixture")
                .is_none()
        );
        reopened.items.push(reopened.items[0].clone());
        assert!(reopened.inherited(world.campaign, source.id).is_none());
        Ok(())
    }
}
