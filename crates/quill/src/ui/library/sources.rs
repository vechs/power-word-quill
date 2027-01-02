//! Private campaign links. Public material requests use an explicit field allowlist.
mod mentions;
use super::view::{choice, row, stack};
use super::*;
pub(super) use mentions::Mentions;
use std::{
    io::{Read, Write},
    path::Path,
};

/// Review one local link at a time. Keep only a short passage, even for long wiki labels.
pub(super) struct LinkReview {
    matches: Vec<(Uuid, String)>,
    cursor: usize,
}

impl LinkReview {
    fn scan(body: &str, entries: &[(&str, Uuid)], current: Uuid, linked: &[Uuid]) -> Self {
        let matches = quill_sync::knowledge::mention_excerpts(body, entries, current, linked);
        Self { matches, cursor: 0 }
    }

    fn resolve(&mut self, id: Uuid) -> bool {
        if self
            .matches
            .get(self.cursor)
            .is_none_or(|(key, _)| *key != id)
        {
            return false;
        }
        self.matches.remove(self.cursor);
        self.cursor = self.cursor.min(self.matches.len().saturating_sub(1));
        true
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Tab {
    #[default]
    Transcript,
    Knowledge,
    Notebook,
    Highlights,
    References,
}

impl Tab {
    const ALL: [(Self, &'static str); 5] = [
        (Self::Transcript, "Transcript"),
        (Self::Knowledge, "Knowledge"),
        (Self::Notebook, "Notebook"),
        (Self::Highlights, "Highlights"),
        (Self::References, "References"),
    ];
}

impl Material {
    fn private_backlink_to(&self, target: &Self) -> bool {
        self.author.is_none()
            && target.author.is_none()
            && self.id != target.id
            && (self.links.contains(&target.id) || self.related.contains(&target.id))
    }

    fn copy_text(&self, kind: Kind) -> Material {
        let mut copy = Material::new(kind, self.title.clone(), self.text.clone());
        copy.event_date.clone_from(&self.event_date);
        copy.event_end.clone_from(&self.event_end);
        copy.line = self.line;
        copy.session = self.session;
        copy.time.clone_from(&self.time);
        copy.digest.clone_from(&self.digest);
        copy.source_version = self.source_version;
        if self.author.is_none() {
            copy.links.push(self.id);
            copy.sources.clone_from(&self.sources);
        }
        copy
    }
}

impl Desktop {
    pub(super) fn open_material_link(&mut self, key: Key, cx: &mut Context<Self>) {
        let Some(item) = self.materials.find(key) else {
            self.error = Some(tr("Source unavailable").into());
            cx.notify();
            return;
        };
        let knowledge = item.kind == Kind::Knowledge;
        let slot = usize::from(knowledge);
        if self.materials.edit.is_none() && self.materials.share.is_none() {
            self.materials.filters[slot] = Filter::default();
            if knowledge {
                self.knowledge_read(key, cx);
                self.open_knowledge(cx);
                return;
            } else {
                self.open_notebook(cx);
            }
        }
        self.select_material(slot, key, cx);
    }

    pub(super) fn source_controls(&self, edit: &Editor, start: usize, cx: &Context<Self>) -> Div {
        let mut pane = stack().child(row().children(Tab::ALL.into_iter().enumerate().map(
            |(i, (tab, title))| {
                choice(("source-type", i), tr(title), edit.source_tab == tab).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(e) = &mut app.materials.edit {
                            e.source_tab = tab;
                            e.source_page = Some(0);
                            e.search.update(cx, |s, cx| s.emplace("", cx));
                            cx.notify();
                        }
                    },
                ))
            },
        )));
        if edit.source_tab == Tab::Transcript {
            return pane.child(self.source_picker(start, cx));
        }
        pane = pane.child(input("source-filter", &edit.search, tr("Search sources")));
        let query = edit.search.read(cx).as_str().trim().to_lowercase();
        let item = &edit.item;
        let matches = |s: &str| query.is_empty() || s.to_lowercase().contains(&query);
        const COUNT: usize = 8;
        let options: Box<dyn Iterator<Item = (String, Option<Uuid>, Option<Source>)> + '_> =
            match edit.source_tab {
                Tab::Knowledge | Tab::Notebook => Box::new(
                    self.materials
                        .book
                        .items
                        .iter()
                        .filter(|m| {
                            m.id != item.id
                                && (m.kind == Kind::Knowledge)
                                    == (edit.source_tab == Tab::Knowledge)
                                && m.matches(&query)
                        })
                        .map(|m| {
                            (
                                format!(
                                    "{} · {}",
                                    if m.kind == Kind::Knowledge {
                                        tr(&m.category)
                                    } else {
                                        m.kind.label()
                                    },
                                    m.title
                                ),
                                Some(m.id),
                                None,
                            )
                        }),
                ),
                Tab::Highlights => Box::new(
                    self.transcript
                        .iter()
                        .flat_map(|data| {
                            data.highlights
                                .iter()
                                .filter(|(_, h)| !data.binned.contains(&h.line))
                                .map(|(session, h)| {
                                    let label = h
                                        .quote
                                        .as_deref()
                                        .filter(|s| !s.is_empty())
                                        .or(h.shared_note.as_deref())
                                        .unwrap_or_else(|| tr("Highlight"));
                                    let name = data
                                        .sessions
                                        .iter()
                                        .find(|s| s.id == *session)
                                        .map(store::Session::label)
                                        .unwrap_or_default();
                                    (
                                        format!("{name} · {label}"),
                                        None,
                                        Some(Source {
                                            label: label.chars().take(140).collect(),
                                            target: SourceTarget::Highlight {
                                                session: *session,
                                                id: h.id,
                                            },
                                        }),
                                    )
                                })
                        })
                        .filter(|(s, _, _)| matches(s)),
                ),
                Tab::References => Box::new(
                    self.references
                        .documents
                        .iter()
                        .flat_map(|doc| {
                            doc.sections.iter().enumerate().map(move |(section, s)| {
                                let label = format!("{} · {}", doc.title, s.heading);
                                (
                                    label.clone(),
                                    None,
                                    Some(Source {
                                        label,
                                        target: SourceTarget::Reference {
                                            document: doc.id,
                                            section,
                                            heading: s.heading.clone(),
                                            digest: None,
                                        },
                                    }),
                                )
                            })
                        })
                        .filter(|(s, _, _)| matches(s)),
                ),
                Tab::Transcript => return pane,
            };
        let entries: Vec<_> = options.skip(start).take(COUNT + 1).collect();
        let more = entries.len() > COUNT;
        if entries.is_empty() {
            pane = pane.child(label(tr("No matches")));
        }
        for (i, (caption, link, source)) in entries.into_iter().take(COUNT).enumerate() {
            let active = link.is_some_and(|id| item.links.contains(&id))
                || source.as_ref().is_some_and(|s| item.sources.contains(s));
            let excerpt = source.clone();
            pane = pane.child(
                row()
                    .flex_nowrap()
                    .child(
                        choice(("pick-source", i), caption, active)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(e) = &mut app.materials.edit {
                                    if let Some(id) = link {
                                        if e.item.links.contains(&id) {
                                            e.item.unlink(id);
                                        } else {
                                            e.item.links.push(id);
                                        }
                                    }
                                    if let Some(source) = source.clone() {
                                        toggle(&mut e.item.sources, source);
                                    }
                                    app.material_changed(cx);
                                }
                            })),
                    )
                    .child(
                        tool_button(("source-excerpt", i), "import.svg", tr("Insert excerpt"))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.insert_excerpt(link, excerpt.as_ref(), cx);
                            })),
                    ),
            );
        }
        pane.child(
            row().children(
                [
                    (start > 0, start.saturating_sub(COUNT), tr("Previous")),
                    (more, start + COUNT, tr("Next")),
                ]
                .into_iter()
                .filter(|(show, _, _)| *show)
                .map(|(_, page, title)| {
                    button(("sources-page", page), title).on_click(cx.listener(
                        move |app, _, _, cx| {
                            if let Some(e) = &mut app.materials.edit {
                                e.source_page = Some(page);
                                cx.notify();
                            }
                        },
                    ))
                }),
            ),
        )
    }

    fn insert_excerpt(
        &mut self,
        link: Option<Uuid>,
        source: Option<&Source>,
        cx: &mut Context<Self>,
    ) {
        let text = match source.map(|s| &s.target) {
            Some(SourceTarget::Reference {
                document,
                section,
                heading,
                digest,
            }) => self
                .references
                .get(&Citation {
                    document: *document,
                    section: *section,
                })
                .filter(|(_, s)| {
                    &s.heading == heading
                        && digest
                            .as_ref()
                            .is_none_or(|v| v == &quill_sync::digest(s.body.as_bytes()))
                })
                .map(|(_, s)| s.body.clone()),
            Some(SourceTarget::Highlight { session, id }) => self
                .transcript
                .as_ref()
                .and_then(|data| {
                    data.highlights.iter().find(|(sid, h)| {
                        sid == session && h.id == *id && !data.binned.contains(&h.line)
                    })
                })
                .and_then(|(_, h)| {
                    self.line(h.line)
                        .filter(|l| l.session == *session)
                        .and_then(|l| h.excerpt(&l))
                }),
            None => link
                .and_then(|id| self.materials.find((false, id)))
                .map(|m| m.text.clone()),
            _ => None,
        };
        let Some(text) = text.filter(|s| !s.trim().is_empty()) else {
            self.error = Some(tr("Source unavailable").into());
            cx.notify();
            return;
        };
        if let Some(e) = &mut self.materials.edit {
            let body = e.body.read(cx).as_str();
            let value = if body.is_empty() {
                text
            } else {
                format!("{body}\n\n{text}")
            };
            e.body.update(cx, |s, cx| s.emplace(&value, cx));
            if let Some(id) = link
                && !e.item.links.contains(&id)
            {
                e.item.links.push(id);
            }
            if let Some(s) = source
                && !e.item.sources.contains(s)
            {
                e.item.sources.push(s.clone());
            }
            self.material_changed(cx);
        }
    }

    fn scan_material_links(&mut self, cx: &mut Context<Self>) {
        let Some(edit) = &mut self.materials.edit else {
            return;
        };
        if edit.item.author.is_some() {
            return;
        }
        let id = edit.item.id;
        let field = edit.body.entity_id();
        let body = edit.body.read(cx).as_str().to_owned();
        let links = edit.item.links.clone();
        let titles: Vec<_> = self
            .materials
            .book
            .items
            .iter()
            .filter(|m| m.author.is_none())
            .flat_map(|m| m.names().map(move |name| (name.to_owned(), m.id)))
            .collect();
        edit.suggestions = None;
        edit.link_scan = Some(cx.spawn(async move |this, cx| {
            let (body, mut suggestions) = cx
                .background_executor()
                .spawn(async move {
                    let entries: Vec<_> =
                        titles.iter().map(|(s, key)| (s.as_str(), *key)).collect();
                    let results = LinkReview::scan(&body, &entries, id, &links);
                    (body, results)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(current) = &mut app.materials.edit
                    && current.item.id == id
                    && current.item.author.is_none()
                    && current.body.entity_id() == field
                {
                    current.link_scan = None;
                    if current.body.read(cx).as_str() == body {
                        suggestions
                            .matches
                            .retain(|(key, _)| !current.item.links.contains(key));
                        current.suggestions = Some(suggestions);
                    }
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }

    pub(super) fn find_links_button(&self, edit: &Editor, cx: &Context<Self>) -> Div {
        row()
            .child(
                tool_button("find-private-links", "link.svg", tr("Find links"))
                    .on_click(cx.listener(|app, _, _, cx| app.scan_material_links(cx))),
            )
            .when(edit.link_scan.is_some(), |r| {
                r.child(label(tr("Searching…")))
            })
    }

    pub(super) fn suggested_material_links(
        &self,
        edit: &Editor,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let review = edit.suggestions.as_ref()?;
        let Some(&(id, ref context)) = review.matches.get(review.cursor) else {
            return Some(label(tr("No new links found")));
        };
        let field = edit.body.entity_id();
        let mut controls = row();
        if let Some(entry) = self.materials.find((false, id)) {
            let tint = rgb(collection_color(entry));
            controls = controls
                .child(glyph(collection_icon(entry), 16., TEXT).text_color(tint))
                .child(label(collection_name(entry)).text_color(tint))
                .child(
                    label(entry.title.clone())
                        .text_color(color(TEXT))
                        .truncate(),
                );
        } else {
            controls = controls.child(label(tr("Source unavailable")));
        }
        controls = controls.child(div().flex_1());
        if review.matches.len() > 1 {
            controls = controls.child(label(format!(
                "{} / {}",
                review.cursor + 1,
                review.matches.len()
            )));
            for (step, icon, tip) in [
                (false, "previous.svg", "Previous match"),
                (true, "next.svg", "Next match"),
            ] {
                controls = controls.child(
                    tool_button(("scan-mention", usize::from(step)), icon, tr(tip)).on_click(
                        cx.listener(move |app, _, _, cx| {
                            if let Some(e) = &mut app.materials.edit
                                && e.body.entity_id() == field
                                && let Some(r) = &mut e.suggestions
                                && !r.matches.is_empty()
                            {
                                let n = r.matches.len();
                                r.cursor = (r.cursor + if step { 1 } else { n - 1 }) % n;
                                cx.notify();
                            }
                        }),
                    ),
                );
            }
        }
        for (accept, icon, tip) in [
            (true, "add.svg", "Add link to draft"),
            (false, "close.svg", "Dismiss"),
        ] {
            if accept
                && (edit.item.links.contains(&id) || self.materials.find((false, id)).is_none())
            {
                continue;
            }
            controls = controls.child(
                tool_button(("review-mention", usize::from(accept)), icon, tr(tip)).on_click(
                    cx.listener(move |app, _, _, cx| {
                        let available = app.materials.find((false, id)).is_some();
                        if let Some(e) = &mut app.materials.edit
                            && e.item.author.is_none()
                            && e.body.entity_id() == field
                            && e.suggestions.as_mut().is_some_and(|r| r.resolve(id))
                        {
                            if accept && available && e.item.id != id && !e.item.links.contains(&id)
                            {
                                e.item.links.push(id);
                                app.material_changed(cx);
                            }
                            cx.notify();
                        }
                    }),
                ),
            );
        }
        Some(
            stack()
                .p_2()
                .gap_1()
                .rounded_md()
                .bg(color(PANEL))
                .child(controls)
                .child(label(context.clone())),
        )
    }

    // The regular editor and the compact graph and timeline inspectors must use
    // identical source resolution and freshness checks.
    pub(super) fn source_buttons<'a>(
        &self,
        material: Uuid,
        index: usize,
        editing: bool,
        sources: impl IntoIterator<Item = &'a Source>,
        cx: &Context<Self>,
    ) -> Div {
        let campaign = self.materials.campaign;
        let mut links = row().min_w_0();
        for (i, s) in sources.into_iter().enumerate() {
            let kind = match &s.target {
                SourceTarget::Foundry => "Foundry VTT",
                SourceTarget::Markdown => "Markdown",
                SourceTarget::Highlight { .. } => "Highlight",
                SourceTarget::Passage { .. } => "Transcript",
                SourceTarget::Reference { .. } => "Reference",
            };
            let caption = format!(
                "{}{} · {}",
                if editing { "× " } else { "" },
                tr(kind),
                s.label
            );
            if !editing && matches!(s.target, SourceTarget::Foundry | SourceTarget::Markdown) {
                if matches!(s.target, SourceTarget::Foundry)
                    && self.foundry_copy_source(material).is_some()
                {
                    links = links.child(
                        button(
                            SharedString::from(format!("journal-source-{index}-{i}")),
                            if self.foundry_copy_changed(material) {
                                format!("↗ {} · {caption}", tr("Changes"))
                            } else {
                                format!("↗ {caption}")
                            },
                        )
                        .min_w_0()
                        .max_w_full()
                        .truncate()
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if campaign.is_some()
                                && campaign == app.active
                                && campaign == app.materials.campaign
                            {
                                app.open_foundry_copy_source(material, cx);
                            }
                        })),
                    );
                } else {
                    links = links.child(label(caption).min_w_0().max_w_full().truncate());
                }
                continue;
            }
            let source = s.clone();
            links = links.child(
                button(
                    SharedString::from(format!("journal-source-{index}-{i}")),
                    caption,
                )
                .min_w_0()
                .max_w_full()
                .truncate()
                .on_click(cx.listener(move |app, _, window, cx| {
                    if campaign.is_none()
                        || campaign != app.active
                        || campaign != app.materials.campaign
                    {
                        app.inform(tr("Source unavailable"), cx);
                        return;
                    }
                    if editing {
                        if let Some(e) = &mut app.materials.edit
                            && e.item.id == material
                        {
                            e.item.sources.retain(|s| s != &source);
                            app.material_changed(cx);
                        }
                        return;
                    }
                    match &source.target {
                        SourceTarget::Passage {
                            session,
                            line,
                            digest,
                        } => {
                            if app
                                .transcript
                                .as_ref()
                                .is_some_and(|data| !data.binned.contains(line))
                                && let Some(current) =
                                    app.line(*line).filter(|l| l.session == *session)
                            {
                                let changed = digest.as_ref().is_some_and(|saved| {
                                    *saved
                                        != source_digest(
                                            &current.speaker,
                                            &current.text,
                                            current.actor.as_deref(),
                                            &current.tag,
                                        )
                                });
                                app.jump_to_entry(*line, cx);
                                if changed {
                                    app.inform(tr("The cited line has changed."), cx);
                                    cx.notify();
                                }
                                return;
                            }
                        }
                        SourceTarget::Reference {
                            document,
                            section,
                            heading,
                            digest,
                        } => {
                            let cite = Citation {
                                document: *document,
                                section: *section,
                            };
                            if app.references.get(&cite).is_some_and(|(_, s)| {
                                &s.heading == heading
                                    && digest
                                        .as_ref()
                                        .is_none_or(|v| v == &quill_sync::digest(s.body.as_bytes()))
                            }) {
                                app.open_knowledge(cx);
                                app.knowledge_references();
                                app.open_reference(&cite, window, cx);
                                return;
                            }
                        }
                        SourceTarget::Highlight { session, id } => {
                            if let Some(data) = &app.transcript
                                && let Some((_, h)) = data.highlights.iter().find(|(sid, h)| {
                                    sid == session && h.id == *id && !data.binned.contains(&h.line)
                                })
                                && app.line(h.line).is_some_and(|l| l.session == *session)
                            {
                                app.jump_to_entry(h.line, cx);
                                return;
                            }
                        }
                        _ => {}
                    }
                    app.error = Some(tr("Source unavailable").into());
                    cx.notify();
                })),
            );
        }
        links
    }

    pub(super) fn material_links(
        &self,
        item: &Material,
        index: usize,
        editing: bool,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if item.author.is_some() {
            return None;
        }
        let mut links = row();
        let mut any = false;
        if let Some(date) = self.materials.book.story_range(item)
            && !editing
        {
            links = links.child(label(date));
            any = true;
        }
        for (i, id) in item.links.iter().copied().enumerate() {
            any = true;
            let title = self
                .materials
                .find((false, id))
                .map_or_else(|| tr("Source unavailable"), |m| &m.title);
            let mut entry = row().gap_1();
            if editing {
                entry = entry.child(self.private_relation_picker(item, id, cx));
            } else if item.relation(id) != Relation::Link {
                entry = entry.child(label(item.relation(id).label()));
            }
            links = links.child(
                entry.child(
                    button(
                        SharedString::from(format!("journal-link-{index}-{i}")),
                        format!("{} {title}", if editing { "×" } else { "↗" }),
                    )
                    .truncate()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if editing {
                            if let Some(e) = &mut app.materials.edit {
                                e.item.unlink(id);
                                app.material_changed(cx);
                            }
                        } else {
                            app.open_material_link((false, id), cx);
                        }
                    })),
                ),
            );
        }
        if !item.sources.is_empty() {
            links = links.child(self.source_buttons(item.id, index, editing, &item.sources, cx));
            any = true;
        }
        if editing {
            return any.then_some(links);
        }
        let mut incoming = row();
        let mut has_incoming = false;
        for other in self
            .materials
            .book
            .items
            .iter()
            .filter(|other| other.private_backlink_to(item))
        {
            has_incoming = true;
            let key = other.key();
            let title = match other.relation(item.id) {
                Relation::Link => format!("↙ {}", other.title),
                relation => format!("↙ {} · {}", other.title, relation.label()),
            };
            incoming = incoming.child(
                button(
                    SharedString::from(format!("backlink-{index}-{}", other.id)),
                    title,
                )
                .truncate()
                .on_click(cx.listener(move |app, _, _, cx| app.open_material_link(key, cx))),
            );
        }
        if has_incoming {
            Some(
                stack()
                    .children(any.then_some(links))
                    .child(heading(tr("Backlinks")))
                    .child(incoming),
            )
        } else {
            any.then_some(links)
        }
    }

    pub(super) fn copy_material(
        &mut self,
        key: Key,
        version: u64,
        kind: Kind,
        cx: &mut Context<Self>,
    ) {
        if let Some(item) = self.materials.find(key).filter(|m| m.version == version) {
            let copy = item.copy_text(kind);
            self.new_material(copy, cx);
        }
    }

    pub(super) fn import_markdown(&self, kind: Kind, cx: &Context<Self>) {
        self.pick_document(kind, None, cx);
    }

    pub(super) fn pick_document(
        &self,
        kind: Kind,
        preview: Option<(Uuid, transfer::Endpoint)>,
        cx: &Context<Self>,
    ) {
        let format = preview.map_or(transfer::Endpoint::Obsidian, |(_, from)| from);
        let campaign = self.active;
        let path = self.materials.path.clone();
        let runtime = self.runtime.clone();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(format.file_prompt().into()),
        });
        cx.spawn(async move |this, cx| {
            let Some(file) = prompt
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|files| files.into_iter().next())
            else {
                if let Some((token, _)) = preview {
                    let _ = this.update(cx, |app, cx| {
                        if app.materials.transfer.pending == Some(token) {
                            app.materials.transfer.pending = None;
                            cx.notify();
                        }
                    });
                }
                return;
            };
            let result = runtime
                .spawn_blocking(move || format.read_file(&file, kind))
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                if app.active != campaign || app.materials.path != path {
                    return;
                }
                if let Some((token, _)) = preview {
                    let transfer = &mut app.materials.transfer;
                    if transfer.pending != Some(token) {
                        return;
                    }
                    transfer.pending = None;
                }
                if let Some(item) = result {
                    if preview.is_some() {
                        app.materials.transfer.imported = Some(item);
                        cx.notify();
                    } else {
                        app.new_material(item, cx);
                    }
                } else {
                    app.error = Some(format.file_error().into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn export_markdown(&self, key: Key, cx: &Context<Self>) {
        self.export_text_file(key, true, cx);
    }

    pub(super) fn export_text_file(&self, key: Key, suggest_vault: bool, cx: &Context<Self>) {
        self.export_private_file(key, suggest_vault, "md", |m| Some(markdown(m)), cx);
    }

    pub(super) fn export_private_file(
        &self,
        key: Key,
        suggest_vault: bool,
        extension: &'static str,
        render: impl Fn(&Material) -> Option<String> + 'static,
        cx: &Context<Self>,
    ) {
        let Some(item) = self.materials.find(key).filter(|m| m.author.is_none()) else {
            return;
        };
        let campaign = self.active;
        let path = self.materials.path.clone();
        let folder = campaign
            .filter(|_| suggest_vault)
            .and_then(|id| self.settings.whisper_vaults.get(&id))
            .unwrap_or(&self.settings.root);
        let Some(text) = render(item) else { return };
        let name = if extension == "ics" {
            "PWQ-session.ics".to_owned()
        } else {
            format!("PWQ-{}.md", item.id)
        };
        let prompt = cx.prompt_for_new_path(folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(file))) = prompt.await else {
                return;
            };
            let Ok(Some(runtime)) = this.update(cx, |app, _| {
                (campaign == app.active
                    && path == app.materials.path
                    && app
                        .materials
                        .find(key)
                        .is_some_and(|m| m.author.is_none() && render(m).as_ref() == Some(&text)))
                .then(|| app.runtime.clone())
            }) else {
                return;
            };
            let ok = runtime
                .spawn_blocking(move || write_new_export(&file, &text, extension))
                .await
                .is_ok_and(|r| r.is_ok());
            let _ = this.update(cx, |app, cx| {
                if app.active != campaign || app.materials.path != path {
                    return;
                }
                if ok {
                    app.inform(tr("Export finished"), cx);
                } else {
                    app.error = Some(
                        if extension == "ics" {
                            tr("Choose a new .ics file. Existing files are never overwritten.")
                        } else {
                            tr("Choose a new .md file. Existing files are never overwritten.")
                        }
                        .into(),
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn toggle<T: PartialEq>(items: &mut Vec<T>, value: T) {
    if items.contains(&value) {
        items.retain(|x| x != &value);
    } else {
        items.push(value);
    }
}

pub(super) fn markdown(item: &Material) -> String {
    format!("# {}\n\n{}\n", item.title, item.transfer_body())
}

pub(super) fn read_markdown(path: &Path, kind: Kind) -> Option<Material> {
    if !path.extension()?.eq_ignore_ascii_case("md") || !path.symlink_metadata().ok()?.is_file() {
        return None;
    }
    parse_markdown(
        &path.canonicalize().ok()?,
        std::fs::File::open(path).ok()?,
        kind,
    )
}

// Only consume an initial, nonempty level-one heading when there is also
// body text. Preserve code indentation, front matter and subsequent headings.
fn markdown_heading(body: &str) -> Option<(&str, &str)> {
    let mut rest = body;
    let (first, tail) = loop {
        let (line, next) = rest.split_once('\n')?;
        if !line.trim().is_empty() {
            break (line.trim_end_matches('\r'), next);
        }
        rest = next;
    };
    let unindent = |s: &str| {
        s.len() - s.trim_start_matches(' ').len() <= 3
            && !s.trim_start_matches(' ').starts_with('\t')
    };
    if !unindent(first) {
        return None;
    }
    let (title, tail) = if let Some(title) = first.trim_start_matches(' ').strip_prefix('#') {
        (title.strip_prefix([' ', '\t'])?.trim(), tail)
    } else {
        let (line, tail) = tail.split_once('\n')?;
        let underline = line.trim();
        if !unindent(line) || underline.is_empty() || !underline.bytes().all(|b| b == b'=') {
            return None;
        }
        (first.trim(), tail)
    };
    let text = tail.trim_start_matches(['\r', '\n']);
    (!title.is_empty() && !text.trim().is_empty()).then_some((title, text))
}

// Same identity for a single file and a folder review. Only callers with a
// canonical, selected path may compute this. Never trust frontmatter IDs.
pub(super) fn markdown_identity(path: &Path) -> Option<String> {
    path.to_str()
        .map(|name| quill_sync::digest(name.as_bytes()))
}

pub(super) fn parse_markdown(path: &Path, file: std::fs::File, kind: Kind) -> Option<Material> {
    const LIMIT: u64 = 1024 * 1024;
    let mut raw = String::new();
    file.take(LIMIT + 1).read_to_string(&mut raw).ok()?;
    let body = raw.strip_prefix('\u{feff}').unwrap_or(&raw);
    if raw.len() > LIMIT as usize || body.trim().is_empty() || body.contains('\0') {
        return None;
    }
    let name = path.file_stem()?.to_str()?;
    let (title, text) = markdown_heading(body).unwrap_or((name, body));
    if title.len() > 240 || title.contains(char::is_control) || title.trim().is_empty() {
        return None;
    }
    let mut item = Material::new(kind, title.into(), text.trim_end().into());
    item.transfer_origin = markdown_identity(path).map(TransferOrigin::Markdown);
    // Recognise Curate folders without retaining a path or scanning the vault.
    if kind == Kind::Knowledge
        && let Some(folder) = path
            .parent()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
        && let Some(category) = quill_core::obsidian::SECTIONS
            .iter()
            .zip(CATEGORIES)
            .find_map(|(section, category)| {
                section.eq_ignore_ascii_case(folder).then_some(category)
            })
    {
        item.category = category.to_owned();
    }
    item.sources.push(Source {
        label: name.into(),
        target: SourceTarget::Markdown,
    });
    Some(item)
}

fn write_new_export(path: &Path, text: &str, extension: &str) -> io::Result<()> {
    if !path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(extension))
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut output = std::fs::File::create_new(path)?;
    output.write_all(text.as_bytes())?;
    output.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incoming_links_have_one_origin_and_do_not_cross_to_a_server_copy() {
        let mut note = Material::new(Kind::Note, "A".into(), String::new());
        let mut target = Material::new(Kind::Handout, "B".into(), String::new());
        note.related.push(target.id);
        assert!(note.private_backlink_to(&target));
        note.links.push(target.id);
        note.links.push(note.id);
        assert!(!note.private_backlink_to(&note));
        let mut shared = note.clone();
        shared.author = Some(Uuid::new_v4());
        assert_eq!(
            [&note, &shared, &target]
                .into_iter()
                .filter(|v| v.private_backlink_to(&target))
                .count(),
            1
        );
        target.author = shared.author;
        assert!(!note.private_backlink_to(&target));
    }

    #[test]
    fn page_titles_tolerate_boms_and_wraps_but_never_absorb_code_or_front_matter()
    -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("Export.md");
        for source in [
            "\u{feff}\r\n   #\tPier\r\n\r\n    Keep indent",
            " \nPier\r\n===\r\n\r\n    Keep indent",
            "# Pier\n\n    Keep indent",
        ] {
            std::fs::write(&file, source)?;
            let item = read_markdown(&file, Kind::Knowledge).expect("page");
            assert_eq!(item.title, "Pier");
            assert_eq!(item.text, "    Keep indent");
        }
        for source in [
            "    # Code\nBody",
            "\t# Code\nBody",
            "---\ntitle: metadata\n---\n# Page\nBody",
            "## Section\nBody",
            "No body\n====\n",
            "# Lone title\n",
        ] {
            std::fs::write(&file, source)?;
            let item = read_markdown(&file, Kind::Knowledge).expect("page");
            assert_eq!(item.title, "Export");
            assert_eq!(item.text, source.trim_end());
        }
        std::fs::write(&file, "\u{feff}\n")?;
        assert!(read_markdown(&file, Kind::Knowledge).is_none());
        Ok(())
    }

    #[test]
    fn private_links_show_alias_context_and_ignore_stale_decisions() {
        let pier = Uuid::new_v4();
        let lighthouse = Uuid::new_v4();
        let mut review = LinkReview::scan(
            "Stop at [[灯台|Beacon]], then Pier.",
            &[("灯台", lighthouse), ("Pier", pier)],
            Uuid::new_v4(),
            &[],
        );
        assert_eq!(review.matches[0].1, "Stop at “Beacon”, then Pier.");
        assert!(!review.resolve(pier));
        assert!(review.resolve(lighthouse));
        assert!(!review.resolve(lighthouse));
        assert_eq!(review.matches[0].1, "Stop at Beacon, then “Pier”.");
        assert!(review.resolve(pier));
        assert!(review.matches.is_empty());
    }

    #[test]
    fn markdown_preview_recognises_a_collection_without_recording_the_folder() -> StorageResult<()>
    {
        let temp = tempfile::tempdir()?;
        let folder = temp.path().join("Locations");
        std::fs::create_dir(&folder)?;
        let file = folder.join("Beacon.md");
        std::fs::write(&file, "# Beacon\n\nA signal.")?;
        let item = read_markdown(&file, Kind::Knowledge).expect("preview");
        assert_eq!(item.category, "Location");
        assert_eq!(item.sources[0].label, "Beacon");
        assert_eq!(item.text, "A signal.");
        Ok(())
    }

    #[test]
    fn markdown_round_trip_preserves_private_links_only_locally() -> StorageResult<()> {
        let d = tempfile::tempdir()?;
        let p = d.path().join("chapter.md");
        let note = Material::new(Kind::Note, "Ferry".into(), "Investigate the tide.".into());
        let claim = note.copy_text(Kind::Knowledge);
        assert_ne!(claim.id, note.id);
        assert_eq!(claim.links, [note.id]);
        assert!(claim.valid());
        write_new_export(&p, &markdown(&claim), "md")?;
        assert!(write_new_export(&p, "overwrite", "md").is_err());
        let calendar = p.with_extension("ics");
        write_new_export(&calendar, "calendar", "ics")?;
        assert!(write_new_export(&calendar, "overwrite", "ics").is_err());
        assert_eq!(std::fs::read_to_string(&calendar)?, "calendar");
        assert!(write_new_export(&p.with_extension("txt"), "calendar", "ics").is_err());
        assert!(write_new_export(&p.with_extension("js"), "text", "md").is_err());
        let imported = read_markdown(&p, Kind::Knowledge).expect("import");
        assert_eq!(imported.title, note.title);
        assert_eq!(imported.text, note.text);
        assert!(imported.links.is_empty());
        assert!(!markdown(&claim).contains(&note.id.to_string()));
        Ok(())
    }
}
