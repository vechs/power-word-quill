//! A journal selection can point to a Notebook item without changing the
//! Notebook search, selection or draft.
use super::view::{row, stack};
use super::*;
use quill_design::journal as layout;

#[derive(Default)]
pub(super) struct Journal {
    pub(super) trail: map::Trail,
    pub(super) maps: map::Views,
    pub(super) sources: bool,
    pub(super) linked: Option<(Uuid, Uuid)>,
    pub(super) history: Option<(Uuid, usize)>,
    pub(super) pair: Option<(Uuid, Uuid)>,
    pub(super) notebook: bool,
    pub(super) expanded: bool,
}

impl Journal {
    pub(super) fn linked_revision(&self, key: Key) -> Option<Uuid> {
        let (material, revision) = self.linked?;
        (key == (false, material)).then_some(revision)
    }
}

fn section(title: &str) -> Div {
    label(title.to_uppercase())
        .text_size(ui_px(11.))
        .font_weight(gpui::FontWeight::BOLD)
        .px_2()
        .pb_2()
}

fn tab(id: &'static str, title: &'static str, active: bool) -> Stateful<Div> {
    button(id, title)
        .role(Role::Tab)
        .aria_selected(active)
        .text_color(color(if active { ACCENT } else { MUTED }))
        .bg(if active {
            color(ACCENT).alpha(0.1)
        } else {
            color(SIDEBAR)
        })
        .py(px(6.))
        .border_1()
        .border_color(color(ACCENT).alpha(if active { 0.24 } else { 0. }))
}

impl Desktop {
    pub(in crate::ui) fn journal_status_choices(&self) -> Vec<pickers::Choice> {
        std::iter::once(None)
            .chain(Status::ALL.into_iter().map(Some))
            .map(|status| {
                pickers::Choice::new(
                    status.map_or_else(|| tr("All"), Status::label),
                    move |v, _, cx| {
                        v.materials.filters[1].status = status;
                        v.materials.journal.notebook = false;
                        v.materials.confirm = None;
                        cx.notify();
                    },
                )
                .current(self.materials.filters[1].status == status)
            })
            .collect()
    }

    pub(super) fn knowledge_journal_page(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let query = self.campaign_query(cx);
        let m = &self.materials;
        let atlas = layout::ATLAS;
        let tools = atlas + 1;
        let pending = m
            .path
            .as_deref()
            .and_then(std::path::Path::parent)
            .map(quill_core::assistant::MaterialProposal::counts)
            .unwrap_or_default();
        let current = if m.filters[1].tools {
            Some(tools)
        } else if m.filters[1].atlas {
            Some(atlas)
        } else if m.journal.notebook {
            Some(CATEGORIES.len())
        } else {
            CATEGORIES
                .iter()
                .position(|&n| Some(n) == m.filters[1].category)
        };
        let mut counts = [0usize; layout::COLLECTIONS.len()];
        let mut maps = 0;
        let mut access = 0;
        let mut entries: Vec<_> = m
            .all()
            .filter(|v| {
                (!m.filters[1].unread || m.server().is_none() || v.unread > 0)
                    && v.matches(&query)
                    && m.filters[1]
                        .status
                        .is_none_or(|s| v.kind == Kind::Knowledge && v.status == s)
            })
            .filter(|v| {
                let i = board::collection_index(v);
                counts[i] += 1;
                let map = v.is_map() || v.shared_atlas_map();
                maps += usize::from(map);
                let granted = v.author.is_none()
                    && (m.book.tool_access.contains_key(&v.id) || pending.contains_key(&v.id));
                access += usize::from(granted);
                current.is_none_or(|c| {
                    if c == tools {
                        granted
                    } else if c == atlas {
                        map
                    } else {
                        c == i
                    }
                })
            })
            .map(Material::key)
            .collect();
        if current == Some(tools) {
            entries.sort_by_key(|(_, id)| !pending.contains_key(id));
        }
        let selected = layout::selection(&entries, m.selected[1]);
        let reading =
            !m.editing(true) && !m.share.as_ref().is_some_and(|v| v.kind == Kind::Knowledge);
        if reading
            && !m.journal.sources
            && let Some(key) = selected
        {
            self.prepare_journal_discussion(key, cx);
        }
        let m = &self.materials;
        let compact = self.knowledge_width < layout::INLINE_ASIDE;
        let mut left = stack().gap_0().child(
            row()
                .pb_2()
                .child(section(tr("Collections")).pb_0().flex_1())
                .child(self.picker(
                    Menu::KnowledgeStatus,
                    tool_button("journal-status", "checklist.svg", tr("Status")),
                    cx,
                )),
        );
        if let Some(status) = m.filters[1].status {
            left = left.child(
                button("clear-status", format!("{}  ×", status.label()))
                    .mb_1()
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.materials.filters[1].status = None;
                        cx.notify();
                    })),
            );
        }
        left = left.children(self.unread_toggle(1, cx));
        for i in 0usize..=tools + 1 {
            let filter = i.checked_sub(1usize);
            let (name, icon, n) = if filter == Some(tools) {
                if access == 0 && current != filter {
                    continue;
                }
                (tr("Tool access"), "spark.svg", access)
            } else if filter == Some(atlas) {
                if maps == 0 && current != filter {
                    continue;
                }
                (tr("Atlas"), "pin.svg", maps)
            } else {
                let row = layout::CollectionRow::new(filter, &counts);
                (tr(row.label), row.glyph.path(), row.count)
            };
            let active = filter == current;
            let tint = if active { ACCENT } else { TEXT };
            left = left.child(
                control(("journal-collection", i))
                    .flex()
                    .items_center()
                    .gap_3()
                    .w_full()
                    .h(px(layout::ROW_HEIGHT))
                    .mb(px(3.))
                    .px(px(10.))
                    .text_size(ui_px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .bg(if active {
                        color(ACCENT).alpha(0.1)
                    } else {
                        color(SIDEBAR)
                    })
                    .border_1()
                    .border_color(color(ACCENT).alpha(if active { 0.25 } else { 0. }))
                    .text_color(color(tint))
                    .child(glyph(icon, 16., tint))
                    .child(div().flex_1().min_w_0().truncate().child(name))
                    .child(label(n.to_string()))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let m = &mut app.materials;
                        m.journal.expanded = !active || !m.journal.expanded;
                        m.journal.notebook = filter == Some(CATEGORIES.len());
                        m.filters[1].atlas = filter == Some(atlas);
                        m.filters[1].tools = filter == Some(tools);
                        if !active && m.filters[1].tools {
                            m.selected[1] = None;
                        }
                        if m.journal.notebook {
                            m.filters[1].status = None;
                        }
                        m.filters[1].category = filter.and_then(|g| CATEGORIES.get(g).copied());
                        m.confirm = None;
                        cx.notify();
                    })),
            );
            if active && layout::show_entries(m.journal.expanded, &query, reading) {
                left = left.child(stack().gap_1().pl_3().pb_2().children(
                    entries.iter().copied().enumerate().filter_map(|(j, key)| {
                        let item = m.find(key)?;
                        Some(
                            control(("journal-entry", j))
                                .w_full()
                                .bg(color(if Some(key) == selected {
                                    SELECTED
                                } else {
                                    SIDEBAR
                                }))
                                .child(div().truncate().child(item.title.clone()))
                                .children(item.unread_label())
                                .child(
                                    label(if current == Some(tools) {
                                        let grants = m.book.tool_access.get(&key.1);
                                        let mut names = Vec::new();
                                        if let Some(n) = pending.get(&key.1) {
                                            names.push(format!("{} · {n}", tr("Review")));
                                        }
                                        if grants.is_some_and(|g| g.assistant.is_some()) {
                                            names.push(tr("Assistant").to_owned());
                                        }
                                        if grants.is_some_and(|g| g.mcp.is_some()) {
                                            names.push("MCP".to_owned());
                                        }
                                        names.join(" · ")
                                    } else if key.0 {
                                        self.audience_label(item)
                                    } else {
                                        entry_origin(item).to_owned()
                                    })
                                    .truncate(),
                                )
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.select_material(1, key, cx)
                                })),
                        )
                    }),
                ));
            }
        }
        if let Some(draft) = m.book.drafts[1].as_ref()
            && m.edit.is_none()
            && m.share.is_none()
        {
            let id = draft.id;
            left = left.child(
                button("journal-resume", tr("Resume draft")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(v) = app.materials.book.drafts[1].clone().filter(|v| v.id == id)
                        {
                            app.edit_material(v, cx)
                        }
                    },
                )),
            );
        }
        left = left
            .child(
                stack()
                    .gap_0()
                    .mt_5()
                    .pt_5()
                    .border_t_1()
                    .border_color(color(BORDER))
                    .child(section(tr("Session tools")))
                    .child(self.knowledge_tools(cx)),
            )
            .child(self.world_links("Knowledge", cx));
        if m.remote.is_some() || !self.server.material_options().is_empty() {
            left = left.child(self.material_connection(cx));
        }
        let mut right = None;
        let mut article =
            if let Some(share) = m.share.as_ref().filter(|v| v.kind == Kind::Knowledge) {
                self.share_review(share, cx)
            } else if let Some(edit) = m.edit.as_ref().filter(|e| e.item.kind == Kind::Knowledge) {
                self.material_editor(edit, cx)
            } else if let Some(item) = selected.and_then(|key| m.find(key)) {
                if m.journal.linked_revision(item.key()).is_some() {
                    // Never mix the current title, status or discussion with
                    // an earlier account. The entry remains read-only here.
                    self.claim_history(item, cx)
                        .unwrap_or_else(|| stack().child(label(tr("Source unavailable"))))
                } else {
                    right = Some(self.journal_aside(item, cx));
                    self.journal_article(item, cx)
                }
            } else {
                stack()
                    .child(
                        row()
                            .child(glyph(
                                if query.is_empty() {
                                    quill_design::Glyph::Book.path()
                                } else {
                                    quill_design::Glyph::Search.path()
                                },
                                18.,
                                ACCENT,
                            ))
                            .child(heading(tr("Campaign knowledge"))),
                    )
                    .child(label(if m.filters[1].tools {
                        tr("No matching tool permissions or proposals.")
                    } else if m.filters[1].atlas {
                        tr("No matching maps.")
                    } else if query.is_empty() {
                        tr("Create an entry or import Markdown. Sources are optional.")
                    } else {
                        tr("No matching materials.")
                    }))
            };
        if compact && let Some(panel) = right.take() {
            article = article.child(panel.bg(color(SIDEBAR)).p_4());
        }
        let jump = m
            .discussion
            .jump_handle(selected.and_then(|k| self.discussion_key(k)))
            .filter(|_| reading && !m.journal.sources);
        let scroll_id = if reading {
            let revision = selected.and_then(|k| m.journal.linked_revision(k));
            format!("reading-{selected:?}-{revision:?}")
        } else {
            "journal-edit".into()
        };
        div()
            .flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .bg(color(BACKGROUND))
            .child(
                div()
                    .id("journal-index")
                    .w(px(if compact {
                        layout::COMPACT_WIDTH
                    } else {
                        layout::INDEX_WIDTH
                    }))
                    .flex_none()
                    .h_full()
                    .overflow_y_scroll()
                    .border_r_1()
                    .border_color(color(BORDER))
                    .bg(color(SIDEBAR))
                    .child(left.px(px(if compact { 8. } else { 15. })).py_6()),
            )
            .child(
                div()
                    .id(SharedString::from(scroll_id))
                    .when_some(jump.filter(|_| compact), |d, scroll| d.track_scroll(scroll))
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .flex()
                            .w_full()
                            .justify_center()
                            .child(article.w_full().max_w(px(layout::ARTICLE_WIDTH)).p_6()),
                    ),
            )
            .when_some(right, |page, panel| {
                page.child(
                    div()
                        .id("journal-aside")
                        .when_some(jump, |d, scroll| d.track_scroll(scroll))
                        .w(px(layout::ASIDE_WIDTH))
                        .h_full()
                        .overflow_y_scroll()
                        .flex_none()
                        .bg(color(SIDEBAR))
                        .border_l_1()
                        .border_color(color(BORDER))
                        .child(panel.px_5().py_6()),
                )
            })
            .into_any_element()
    }

    fn journal_aside(&self, item: &Material, cx: &Context<Self>) -> Div {
        let sources = self.materials.journal.sources;
        let mut pane = stack().gap_5().child(
            row()
                .id("journal-tabs")
                .role(Role::TabList)
                .pb_5()
                .border_b_1()
                .border_color(color(BORDER))
                .child(
                    tab("journal-discussion", tr("Discussion"), !sources).on_click(cx.listener(
                        |app, _, _, cx| {
                            app.materials.journal.sources = false;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    tab("journal-sources", tr("Sources"), sources).on_click(cx.listener(
                        |app, _, _, cx| {
                            app.materials.journal.sources = true;
                            cx.notify();
                        },
                    )),
                ),
        );
        if !sources {
            return pane.child(self.discussion_panel(item, 0, cx));
        }
        pane = pane
            .child(heading(tr("Evidence")))
            .child(label(self.audience_label(item)));
        let citation = self.material_source(item, 1, cx);
        let links = self.material_links(item, 1, false, cx);
        if citation.is_none() && links.is_none() {
            pane = pane.child(label(tr("No matching materials.")));
        }
        pane.children(citation).children(links)
    }

    fn journal_article(&self, item: &Material, cx: &Context<Self>) -> Div {
        let m = &self.materials;
        let key = item.key();
        let knowledge = item.kind == Kind::Knowledge;
        let owned = !key.0 || m.server().is_some_and(|s| s.may_edit(item));
        let editable = owned
            && m.edit.is_none()
            && m.share.is_none()
            && m.book.drafts[usize::from(knowledge)].is_none();
        let mut bar = row()
            .child(label(entry_origin(item)))
            .child(label("→"))
            .child(label(collection_name(item)))
            .child(div().flex_1());
        if editable && knowledge {
            let version = item.version;
            bar = bar.child(
                named_tool("journal-edit-button", quill_design::tools::Tool::Edit)
                    .p(px(6.))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(v) = app
                            .materials
                            .find(key)
                            .filter(|v| v.version == version)
                            .cloned()
                        {
                            app.edit_material(v, cx);
                        }
                    })),
            );
        } else if !knowledge {
            bar = bar.child(
                button("journal-notebook", tr("Notebook"))
                    .on_click(cx.listener(move |app, _, _, cx| app.open_material_link(key, cx))),
            );
        }
        if owned {
            bar = bar.child(
                named_tool("journal-copy", quill_design::tools::Tool::Copy)
                    .p(px(6.))
                    .on_click(cx.listener(move |app, _, _, cx| app.knowledge_copy(key, cx))),
            );
        }
        let mut meta = row();
        if knowledge {
            let tint = match item.status {
                Status::Confirmed => rgb(collection(5).2),
                Status::Contradiction => color(DANGER),
                _ => color(ACCENT),
            };
            meta = meta.child(
                label(format!("●  {}", item.status.label()))
                    .text_color(tint)
                    .bg(color(PANEL))
                    .rounded_full()
                    .border_1()
                    .border_color(color(BORDER))
                    .px_2()
                    .py_1(),
            );
        }
        if let Some(progress) = item.tracked() {
            meta = meta.child(label(format!(
                "{} · {}",
                if item.category == "Quest" {
                    tr("Quest")
                } else {
                    tr("Investigation")
                },
                progress.label()
            )));
        }
        if let Some(date) = self.materials.book.story_range(item) {
            meta = meta.child(label(date));
        }
        if let Some(session) = self
            .transcript
            .as_ref()
            .and_then(|t| t.sessions.iter().find(|s| Some(s.id) == item.session))
        {
            meta = meta.child(label(session.label()));
        }
        let mut page = stack().gap_5().child(
            stack()
                .gap_2()
                .child(bar.mb_2())
                .children(self.map_trail(item, cx))
                .child(meta)
                .child(
                    heading(item.title.clone())
                        .text_size(ui_px(layout::TITLE_SIZE))
                        .line_height(ui_px(44.))
                        .font_weight(gpui::FontWeight::BOLD),
                ),
        );
        if !key.0
            && m.edit.is_none()
            && m.share.is_none()
            && m.book.drafts[usize::from(knowledge)].is_none()
        {
            page = page.children(self.publication_panel(item, 0, cx));
        }
        if m.filters[1].tools && !key.0 && m.edit.is_none() && m.share.is_none() {
            page = page.child(self.tool_access_card(item.id, 0, true, cx));
        }
        let mut prose = std::borrow::Cow::Borrowed(item.text.as_str());
        if item.has_image {
            let map = self.journal_map(item, None, cx);
            if map.is_some() {
                prose = layout::map_prose(&item.text);
            }
            page = page.child(
                map.map(|d| d.into_any_element())
                    .or_else(|| self.knowledge_cover(item, 156.))
                    .unwrap_or_else(|| self.material_image(item, cx)),
            );
        }
        page = page
            .children(item.record_details())
            .child(self.prose_body(item, &item.links, &prose, cx))
            .children(self.linked_files(item, None, cx))
            .when(!knowledge, |p| {
                p.child(self.notebook_extras(item, false, cx))
            })
            .children(self.material_source(item, 0, cx))
            .children(self.claim_history(item, cx));
        let mut heading_row = row()
            .child(heading(tr("Connections")))
            .child(div().flex_1())
            .when(!key.0, |bar| {
                bar.child(self.focus_timeline_button(item, cx))
            })
            .children(self.mentions_button(item, cx));
        if editable && knowledge && !key.0 {
            heading_row = heading_row.child(
                control("journal-attach")
                    .flex()
                    .items_center()
                    .gap_2()
                    .bg(color(BACKGROUND))
                    .text_color(color(ACCENT))
                    .child(glyph("link.svg", 16., ACCENT))
                    .child(tr("Link source"))
                    .on_click(cx.listener(move |app, _, _, cx| app.knowledge_link(key, cx))),
            );
        }
        page = page
            .child(heading_row.pt_5().border_t_1().border_color(color(BORDER)))
            .children(self.material_links(item, 0, false, cx))
            .children(self.mentions_panel(item, cx));
        if knowledge {
            let subject = item.subject();
            let names = item.subject_names();
            let mut siblings = stack().child(heading(tr("Evidence")));
            let mut count = 0;
            for (i, v) in m
                .all()
                .filter(|v| {
                    v.key() != key
                        && v.kind == Kind::Knowledge
                        && v.category == item.category
                        && if key.0 || v.author.is_some() {
                            v.subject() == subject
                        } else {
                            v.names().any(|s| names.contains(&s.trim().to_lowercase()))
                        }
                })
                .enumerate()
            {
                let other = v.key();
                siblings = siblings.child(
                    button(
                        ("journal-other", i),
                        format!("{} · {}", v.status.label(), v.text),
                    )
                    .truncate()
                    .on_click(cx.listener(move |app, _, _, cx| app.knowledge_read(other, cx))),
                );
                if !key.0 && v.author.is_none() {
                    siblings = siblings.child(self.compare_accounts(item, v, editable, cx));
                }
                count += 1;
            }
            if count > 0 {
                page = page.child(siblings);
            }
            page = page.child(row().child(self.journal_assistant(item.title.clone(), cx)));
        }
        if knowledge && !m.filters[1].tools {
            page = page.child(self.material_actions(item, 0, cx));
        }
        page
    }

    pub(super) fn journal_prose(&self, item: &Material, cx: &Context<Self>) -> Div {
        self.illustrated_prose(item, &item.links, cx)
    }

    pub(super) fn illustrated_prose(
        &self,
        item: &Material,
        linked: &[Uuid],
        cx: &Context<Self>,
    ) -> Div {
        self.prose_body(item, linked, &item.text, cx)
    }
    fn prose_body(
        &self,
        item: &Material,
        linked: &[Uuid],
        content: &str,
        cx: &Context<Self>,
    ) -> Div {
        let mut links: Vec<_> = linked
            .iter()
            .filter_map(|&id| self.materials.find((false, id)))
            .filter(|v| !v.title.is_empty())
            .flat_map(|v| v.names().map(move |name| (name, v.key())))
            .collect();
        links.sort_by_key(|v| std::cmp::Reverse(v.0.len()));
        let mut body = stack()
            .gap_3()
            .text_size(ui_px(16.))
            .line_height(ui_px(27.));
        let mut shown = BTreeSet::new();
        let mut lines = content.lines();
        let mut position = 0usize;
        while let Some(line) = lines.next() {
            let i = position;
            position += 1;
            if let Some(rows) = quill_design::composer::pipe_table(line, &mut lines) {
                let table =
                    stack()
                        .border_1()
                        .border_color(color(BORDER))
                        .rounded_md()
                        .children(rows.into_iter().enumerate().map(|(index, cells)| {
                            div()
                                .flex()
                                .w_full()
                                .when(index == 0, |v| {
                                    v.bg(color(ACCENT).alpha(0.1))
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                })
                                .when(index != 0, |v| v.border_t_1().border_color(color(BORDER)))
                                .children(cells.into_iter().map(|cell| {
                                    div().flex_1().min_w_0().p_2().child(cell.to_owned())
                                }))
                        }));
                body = body.child(table);
                continue;
            }
            if let Some(id) = gallery::marker(line)
                && let Some(image) = item.images.iter().find(|p| p.id == id)
            {
                if shown.insert(id) {
                    body = body.child(self.illustration(item, image, cx));
                }
                continue;
            }
            if line.trim().is_empty() {
                continue;
            }
            let (element, text) =
                if let Some(title) = line.strip_prefix("## ").or_else(|| line.strip_prefix("# ")) {
                    (
                        heading_style()
                            .mt_3()
                            .text_size(ui_px(24.))
                            .line_height(ui_px(30.)),
                        title,
                    )
                } else if let Some(title) = line.strip_prefix("### ") {
                    (heading_style().mt_2(), title)
                } else if let Some((marker, text)) = quill_design::composer::task_preview(line) {
                    (div().flex().gap_2().child(marker), text)
                } else if let Some(text) = line.strip_prefix("- ") {
                    (div().flex().gap_2().child("•"), text)
                } else if let Some(text) = line.strip_prefix("> ") {
                    (quote(), text)
                } else {
                    (div(), line)
                };
            let (raw, mut matches) = quill_sync::knowledge::inline_links(text, &links);
            let (plain, styles) = notebook::markup(&raw, &mut matches);
            if matches.is_empty() {
                body =
                    body.child(element.child(gpui::StyledText::new(plain).with_highlights(styles)));
                continue;
            }
            let styled = gpui::StyledText::new(plain).with_highlights(gpui::combine_highlights(
                styles,
                matches.iter().map(|(range, _)| {
                    (
                        range.clone(),
                        gpui::HighlightStyle {
                            color: Some(color(ACCENT).into()),
                            font_weight: Some(gpui::FontWeight::SEMIBOLD),
                            underline: Some(gpui::UnderlineStyle {
                                thickness: px(1.),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                    )
                }),
            ));
            body = body.child(element.child(
                gpui::InteractiveText::new(("journal-inline", i), styled).on_click(
                    matches.iter().map(|(r, _)| r.clone()).collect(),
                    cx.processor(move |app, index: usize, _, cx| {
                        app.knowledge_read(matches[index].1, cx)
                    }),
                ),
            ));
        }
        for image in &item.images {
            if shown.insert(image.id) {
                body = body.child(self.illustration(item, image, cx));
            }
        }
        body
    }
}

pub(super) fn quote() -> Div {
    heading_style()
        .text_size(ui_px(17.))
        .line_height(ui_px(24.))
        .italic()
        .font_weight(gpui::FontWeight::NORMAL)
        .border_l_2()
        .border_color(color(ACCENT))
        .bg(color(SIDEBAR))
        .px_5()
        .py_3()
}
