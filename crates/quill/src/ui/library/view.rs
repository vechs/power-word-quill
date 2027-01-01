use super::*;

pub(super) fn row() -> Div {
    div().flex().items_center().gap_2().flex_wrap()
}
pub(super) fn stack() -> Div {
    div().flex().flex_col().gap_3().min_w_0()
}
fn primary(id: &'static str, title: &'static str) -> Stateful<Div> {
    button(id, title)
        .bg(color(ACCENT))
        .text_color(color(BACKGROUND))
}
pub(super) fn chip(title: impl Into<SharedString>) -> Div {
    label(title)
        .bg(color(SELECTED))
        .text_color(color(TEXT))
        .px_2()
        .py_1()
        .rounded_md()
}
pub(in crate::ui) fn choice(
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    active: bool,
) -> Stateful<Div> {
    button(id, name).when(active, |b| {
        b.bg(color(SELECTED))
            .text_color(color(ACCENT))
            .border_1()
            .border_color(color(ACCENT))
    })
}

impl Desktop {
    pub(super) fn materials_unavailable(&self, knowledge: bool, cx: &Context<Self>) -> AnyElement {
        let message = if self.active.is_none() {
            tr("Choose a campaign to open its notebook.")
        } else {
            tr("Could not open the notebook. Check the campaign folder before retrying.")
        };
        stack()
            .p_5()
            .child(heading(if knowledge {
                tr("Knowledge")
            } else {
                tr("Notebook")
            }))
            .child(message)
            .when(self.materials.failed, |v| {
                v.child(
                    button("retry-book", tr("Retry")).on_click(cx.listener(|app, _, _, cx| {
                        app.materials = Materials::default();
                        cx.notify();
                    })),
                )
            })
            .into_any_element()
    }

    #[cfg(pwq_knowledge_capture)]
    pub(in crate::ui) fn capture_empty_notebook(&mut self, cx: &mut Context<Self>) {
        assert!(self.settings.demo && self.prepare_local_book(cx));
        self.open_notebook(cx);
        // Replace only the hidden preview's in-memory notebook, never the fixture file.
        self.materials.book = Book::default();
        cx.notify();
    }

    pub(in crate::ui) fn notebook_workspace(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.prepare_materials(cx) {
            return self.materials_unavailable(false, cx);
        }
        if let Some(review) = self.private_upload_review(cx) {
            return review;
        }
        let slot = 0;
        self.materials.filters[slot].query.get_or_insert_with(|| {
            let query = field("", cx);
            let sub = cx.subscribe(&query, move |app, _, _: &TextChanged, cx| {
                app.materials.public_link = None;
                app.materials.selected[slot] = None;
                app.materials.confirm = None;
                cx.notify();
            });
            (query, sub)
        });
        let links = self.world_links("Notebook", cx);
        let m = &self.materials;
        let visible = m.notebook_entries(cx);
        let item = m.selected[slot]
            .and_then(|key| visible.iter().copied().find(|v| v.key() == key))
            .or_else(|| visible.first().copied());
        let empty = visible.is_empty() && !m.all().any(|entry| entry.kind != Kind::Knowledge);
        let left = self.material_index(&visible, item, links, empty, cx);
        let mut pane = stack().w_full().max_w(px(880.)).p_5();
        if let Some(share) = &m.share
            && share.kind != Kind::Knowledge
        {
            pane = pane.child(self.share_review(share, cx));
        } else if m.editing(false)
            && let Some(edit) = &m.edit
        {
            pane = pane.child(self.material_editor(edit, cx));
        } else if let Some(selected) = item {
            pane = pane.child(self.material_detail(selected, 0, cx));
        } else {
            use quill_design::journal::LibraryNotice;
            let notice = if empty {
                LibraryNotice::Empty
            } else {
                LibraryNotice::Filtered
            };
            let (message, icon) = notice.presentation();
            pane = pane.child(heading(tr("Notebook"))).child(
                row()
                    .child(glyph(icon.path(), 18., ACCENT))
                    .child(label(tr(message))),
            );
            if !empty {
                pane = pane.child(row().child(
                    button("notebook-clear", tr("Clear filters")).on_click(cx.listener(
                        |app, _, _, cx| {
                            app.materials.filters[0] = Filter::default();
                            app.materials.confirm = None;
                            app.materials.public_link = None;
                            cx.notify();
                        },
                    )),
                ));
            } else if m.edit.is_none() && m.share.is_none() && m.book.drafts[slot].is_none() {
                pane = pane.child(
                    row()
                        .child(self.create_notebook_button(Kind::Note, tr("New note"), cx))
                        .child(self.create_notebook_button(Kind::Handout, tr("New handout"), cx)),
                );
            }
        }
        div()
            .flex()
            .size_full()
            .min_h_0()
            .bg(color(BACKGROUND))
            .child(left)
            .child(
                div()
                    .id(("material-reading", slot))
                    .when_some(
                        m.discussion
                            .jump_handle(item.and_then(|v| self.discussion_key(v.key()))),
                        |d, scroll| d.track_scroll(scroll),
                    )
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(div().w_full().flex().justify_center().child(pane)),
            )
            .into_any_element()
    }

    pub(super) fn journal_assistant(&self, title: String, cx: &Context<Self>) -> Stateful<Div> {
        button("knowledge-assist", tr("Ask Assistant")).on_click(
                                cx.listener(move |app, _, window, cx| {
                                    let prompt = &app.assistant.prompt;
                                    if prompt.read(cx).as_str().is_empty() {
                                        let question = tr("Compare what was said about {subject}. Cite the transcript and flag conflicting accounts.").replace("{subject}", &title);
                                        prompt.update(cx, |text, cx| text.emplace(&question, cx));
                                    }
                                    if app.assistant.open {
                                        window.focus(&prompt.focus_handle(cx), cx);
                                    } else {
                                        app.toggle_assistant(window, cx);
                                    }
                                }),
                            )
    }
    pub(super) fn select_material(&mut self, slot: usize, key: Key, cx: &mut Context<Self>) {
        if self.materials.edit.is_some() || self.materials.share.is_some() {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
        } else {
            self.materials.file_preview = None;
            if slot == 1 {
                self.materials.journal.linked = None;
            }
            self.materials.public_link = None;
            self.materials.selected[slot] = Some(key);
            self.materials.confirm = None;
            self.materials.image = None;
        }
        cx.notify();
    }

    fn create_notebook_button(
        &self,
        kind: Kind,
        title: &'static str,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = if kind == Kind::Handout {
            "material-new-handout"
        } else {
            "material-new"
        };
        primary(id, title).on_click(cx.listener(move |app, _, _, cx| {
            app.new_material(Material::new(kind, String::new(), String::new()), cx);
        }))
    }

    fn material_index(
        &self,
        visible: &[&Material],
        selected: Option<&Material>,
        links: AnyElement,
        empty: bool,
        cx: &Context<Self>,
    ) -> Div {
        let slot = 0;
        let m = &self.materials;
        let f = &m.filters[slot];
        let mut top = stack().p_3().child(
            row()
                .child(heading(tr("Notebook")))
                .child(div().flex_1())
                .children(self.private_upload_button(cx))
                .when(
                    m.edit.is_none() && m.share.is_none() && m.book.drafts[slot].is_none(),
                    |r| {
                        let kind = Kind::Note;
                        r.child(
                            tool_button("material-import", "import.svg", tr("Import Markdown"))
                                .on_click(
                                    cx.listener(move |app, _, _, cx| app.import_markdown(kind, cx)),
                                ),
                        )
                        .when(!empty, |row| {
                            row.child(self.create_notebook_button(
                                f.kind.unwrap_or(Kind::Note),
                                tr("New"),
                                cx,
                            ))
                        })
                    },
                ),
        );
        if let Some((query, _)) = &f.query {
            top = top.child(input("material-query", query, tr("Search this notebook")));
        }
        top = top.child(
            row()
                .gap_1()
                .children(Kind::NOTEBOOK_FILTERS.into_iter().enumerate().map(
                    |(i, (kind, name))| {
                        choice(("filter-kind", i), tr(name), f.kind == kind).on_click(cx.listener(
                            move |app, _, _, cx| {
                                app.materials.filters[0].kind = kind;
                                app.materials.confirm = None;
                                cx.notify();
                            },
                        ))
                    },
                )),
        );
        top = top.children(self.unread_toggle(slot, cx));
        if let Some(draft) = m.book.drafts[slot].as_ref()
            && m.edit.is_none()
        {
            let id = draft.id;
            top = top.child(
                primary("recover-note", tr("Resume draft")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(item) = app.materials.book.drafts[slot]
                            .clone()
                            .filter(|v| v.id == id)
                        {
                            app.edit_material(item, cx);
                        }
                    },
                )),
            );
        }
        let list = div()
            .id(("notebook-list", slot))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .child(links)
            .children(visible.iter().copied().enumerate().map(|(i, v)| {
                let key = v.key();
                let active = selected.is_some_and(|s| s.key() == key);
                let caption = self.audience_label(v);
                div()
                    .id(("material", i))
                    .role(Role::Button)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .border_l_2()
                    .border_color(color(if active { ACCENT } else { SIDEBAR }))
                    .px_3()
                    .py_2()
                    .when(active, |d| d.bg(color(SELECTED)))
                    .hover(|s| s.bg(color(PANEL)))
                    .focus_visible(|s| s.bg(color(BORDER)))
                    .child(label(v.kind.label()))
                    .child(
                        div()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .truncate()
                            .child(v.title.clone()),
                    )
                    .child(label(caption).truncate())
                    .children(v.unread_label())
                    .on_click(cx.listener(move |app, _, _, cx| app.select_material(slot, key, cx)))
            }));
        stack()
            .gap_0()
            .h_full()
            .w(px(quill_design::composer::INDEX_WIDTH))
            .flex_none()
            .bg(color(SIDEBAR))
            .border_r_1()
            .border_color(color(BORDER))
            .child(top)
            .child(list)
            .child(self.material_connection(cx))
    }

    pub(super) fn material_connection(&self, cx: &Context<Self>) -> Div {
        let m = &self.materials;
        let mut bottom = stack().p_3().bg(color(BACKGROUND));
        if let Some(remote) = &m.remote {
            let status = if remote.busy {
                tr("Connecting…")
            } else if remote.data.is_none() {
                tr("Unable to load shared materials.")
            } else {
                tr("PWQ Server")
            };
            bottom = bottom
                .child(label(format!("{} · {status}", remote.target.name)))
                .child(row().when(!remote.busy, |d| {
                    d.child(refresh_button("materials-refresh").on_click(cx.listener(
                        |app, _, _, cx| {
                            app.request_materials(Action::Load, cx);
                            cx.notify();
                        },
                    )))
                }));
        }
        if m.remote.is_none() && !self.server.material_options().is_empty()
            || self.server.material_options().len() > 1
        {
            bottom = bottom
                .child(label(tr("Connect materials for this campaign")))
                .children(
                    self.server
                        .material_options()
                        .iter()
                        .filter(|w| {
                            self.active
                                .is_none_or(|id| !w.departed_campaigns.contains(&id))
                        })
                        .enumerate()
                        .map(|(i, w)| {
                            let id = w.id;
                            button(("material-target", i), w.name.clone()).on_click(cx.listener(
                                move |app, _, _, cx| {
                                    app.materials.selection = Some(id);
                                    cx.notify();
                                },
                            ))
                        }),
                );
        } else if m.remote.is_none() {
            bottom = bottom.child(label(tr("Private on this device")));
        }
        bottom
    }

    pub(super) fn audience_label(&self, item: &Material) -> String {
        if item.author.is_none() {
            return tr("Private on this device").into();
        }
        self.materials.server().map_or_else(
            || tr("PWQ Server").to_owned(),
            |d| format!("{} · {}", tr("PWQ Server"), d.audience(item)),
        )
    }

    pub(super) fn tool_access_card(
        &self,
        id: Uuid,
        index: usize,
        overview: bool,
        cx: &Context<Self>,
    ) -> Div {
        let grants = self.materials.book.tool_access.get(&id);
        let mut controls = row();
        for mcp in [false, true] {
            let active = grants.is_some_and(|g| {
                if mcp {
                    g.mcp.is_some()
                } else {
                    g.assistant.is_some()
                }
            });
            if overview && !active {
                continue;
            }
            let (button_id, title) = match (mcp, active) {
                (true, true) => ("disable-mcp", tr("Revoke MCP")),
                (true, false) => ("allow-mcp", tr("Allow MCP")),
                (false, true) => ("disable-assistant", tr("Revoke Assistant")),
                (false, false) => ("allow-assistant", tr("Allow Assistant")),
            };
            controls = controls.child(choice((button_id, index), title, active).on_click(
                cx.listener(move |app, _, _, cx| {
                    let m = &mut app.materials;
                    if m.campaign != app.active
                        || (if overview {
                            !m.filters[1].tools
                        } else {
                            m.tool_access_panel != Some(id)
                        })
                    {
                        return;
                    }
                    if let Some(path) = &m.path
                        && m.book.set_tool_access(path, id, mcp, !active).is_err()
                    {
                        app.error =
                            Some(tr("Could not save the draft. Check the campaign folder.").into());
                    }
                    cx.notify();
                }),
            ));
        }
        stack().p_2().rounded_md().bg(color(SIDEBAR)).child(label(tr("Allow the selected Assistant provider or connected MCP clients to read this saved title, body, category and status. Includes pasted excerpts. Saving edits revokes access.")).whitespace_normal()).child(controls).children(self.tool_review(id,overview,cx))
    }

    pub(super) fn material_actions(
        &self,
        item: &Material,
        index: usize,
        cx: &Context<Self>,
    ) -> Div {
        let m = &self.materials;
        let key = item.key();
        let version = item.version;
        let knowledge = item.kind == Kind::Knowledge;
        let server = m.server();
        let owned = item.author.is_none() || server.is_some_and(|s| s.may_edit(item));
        let author = item
            .author
            .and_then(|id| server.map(|s| s.name(id).to_owned()))
            .unwrap_or_else(|| tr("You").into());
        let mut actions = row()
            .child(chip(if knowledge {
                item.status.label()
            } else {
                item.kind.label()
            }))
            .child(label(format!("{} · {}", author, self.audience_label(item))))
            .child(div().flex_1());
        if !key.0 {
            actions = actions.child(
                named_tool(
                    ("copy-material-link", index),
                    quill_design::tools::Tool::CopyLink,
                )
                .on_click(cx.listener(move |app, _, _, cx| app.copy_material_link(key.1, cx))),
            );
        }
        if !owned {
            actions = actions.child(label(tr("Read only")));
        } else if m.edit.is_none()
            && m.share.is_none()
            && m.book.drafts[usize::from(knowledge)].is_none()
        {
            if self.can_publish_foundry() {
                actions = actions.child(
                    button(("material-foundry", index), tr("Publish to Foundry")).on_click(
                        cx.listener(move |app, _, _, cx| {
                            app.review_material_in_foundry(key, version, cx);
                        }),
                    ),
                );
            }
            let target = if knowledge {
                Kind::Note
            } else {
                Kind::Knowledge
            };
            actions = actions.child(
                tool_button(
                    ("material-copy", index),
                    if knowledge {
                        "book.svg"
                    } else {
                        "knowledge.svg"
                    },
                    if knowledge {
                        tr("Copy to Notebook")
                    } else {
                        tr("Copy to Knowledge")
                    },
                )
                .on_click(
                    cx.listener(move |app, _, _, cx| app.copy_material(key, version, target, cx)),
                ),
            );
            if !key.0 {
                actions = actions.child(
                    tool_button(
                        ("material-template", index),
                        "template.svg",
                        tr("Use as template"),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(draft) = app
                            .materials
                            .find(key)
                            .filter(|v| v.version == version)
                            .and_then(Material::template_draft)
                        {
                            app.new_material(draft, cx);
                        }
                    })),
                );
                actions = actions.child(
                    tool_button(
                        ("material-markdown", index),
                        "export.svg",
                        tr("Export to Markdown"),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| app.export_markdown(key, cx))),
                );
            }
            if !knowledge {
                actions = actions.child(
                    named_tool(("material-edit", index), quill_design::tools::Tool::Edit).on_click(
                        cx.listener(move |app, _, _, cx| {
                            if let Some(v) = app
                                .materials
                                .find(key)
                                .filter(|v| v.version == version)
                                .cloned()
                            {
                                app.edit_material(v, cx);
                            }
                        }),
                    ),
                );
            }
            let existing = !key.0 && m.find((true, key.1)).is_some();
            if existing {
                actions = actions.child(
                    tool_button(("server-copy", index), "cloud.svg", tr("View server copy"))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            app.select_material(usize::from(knowledge), (true, key.1), cx);
                        })),
                );
            }
            if !existing && !m.busy() && server.is_some_and(|s| s.may_edit(item)) {
                actions = actions.child(
                    button(("material-share", index), tr("Share"))
                        .bg(color(ACCENT))
                        .text_color(color(BACKGROUND))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(v) = app
                                .materials
                                .find(key)
                                .filter(|v| v.version == version)
                                .cloned()
                            {
                                app.materials.begin_share(v);
                                app.materials.confirm = None;
                                cx.notify();
                            }
                        })),
                );
                if key.0 && item.visibility != Audience::Private {
                    actions = actions.child(
                        button(("material-revoke", index), tr("Stop sharing")).on_click(
                            cx.listener(move |app, _, _, cx| {
                                app.materials.confirm = Some((key, version, true));
                                cx.notify();
                            }),
                        ),
                    );
                }
            }
            if !key.0 || !m.busy() {
                actions = actions.child(
                    named_tool(
                        ("material-delete", index),
                        quill_design::tools::Tool::Remove,
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.materials.confirm = Some((key, version, false));
                        cx.notify();
                    })),
                );
            }
        }
        let mut detail = stack();
        if !key.0 && m.edit.is_none() && m.share.is_none() {
            let id = key.1;
            let open = m.tool_access_panel == Some(id);
            let grants = m.book.tool_access.get(&id);
            actions = actions.child(
                tool_button(("material-tools", index), "spark.svg", tr("Tool access"))
                    .when(open || grants.is_some(), |b| b.bg(color(SELECTED)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.materials.tool_access_panel = (!open).then_some(id);
                        cx.notify();
                    })),
            );
            if let Some(grants) = grants {
                if grants.assistant.is_some() {
                    actions = actions.child(chip(tr("Assistant")));
                }
                if grants.mcp.is_some() {
                    actions = actions.child(chip("MCP"));
                }
            }
            if open {
                detail = detail
                    .child(actions)
                    .child(self.tool_access_card(id, index, false, cx));
            } else {
                detail = detail.child(actions);
            }
        } else {
            detail = detail.child(actions);
        }
        if !key.0
            && m.edit.is_none()
            && m.share.is_none()
            && m.book.drafts[usize::from(knowledge)].is_none()
        {
            detail = detail.children(self.publication_panel(item, index, cx));
        }
        detail = detail.children(self.peer_review(item, index, cx));
        if let Some((_, _, unshare)) = m.confirm.filter(|(k, v, _)| *k == key && *v == version) {
            detail = detail.child(
                row()
                    .child(
                        label(if unshare {
                            format!(
                                "{} {}",
                                tr("Make this private again?"),
                                tr("Changing the audience removes all comments and reactions.")
                            )
                        } else {
                            tr("Remove this entry, its comments and reactions permanently?")
                                .to_owned()
                        })
                        .whitespace_normal(),
                    )
                    .child(
                        button(("cancel-material", index), tr("Cancel")).on_click(cx.listener(
                            |app, _, _, cx| {
                                app.materials.confirm = None;
                                cx.notify();
                            },
                        )),
                    )
                    .when(!m.busy(), |r| {
                        r.child(
                            button(("confirm-material", index), tr("Confirm"))
                                .text_color(color(DANGER))
                                .on_click(cx.listener(|app, _, _, cx| app.material_confirm(cx))),
                        )
                    }),
            );
        }
        detail
    }

    fn material_detail(&self, item: &Material, index: usize, cx: &Context<Self>) -> Stateful<Div> {
        let knowledge = item.kind == Kind::Knowledge;
        let mut detail = stack()
            .id(("material-body", index))
            .when(knowledge, |v| {
                v.bg(color(PANEL))
                    .border_1()
                    .border_color(color(BORDER))
                    .rounded_lg()
                    .p_4()
            })
            .child(self.material_actions(item, index, cx));
        if !knowledge {
            detail = detail.child(
                heading(item.title.clone())
                    .text_size(ui_px(25.))
                    .line_height(ui_px(32.)),
            );
        }
        if item.has_image {
            detail = detail.child(self.material_image(item, cx));
        }
        detail
            .children(self.public_link_panel(item, cx))
            .child(self.journal_prose(item, cx))
            .children(self.linked_files(item, None, cx))
            .child(self.notebook_extras(item, false, cx))
            .when_some(self.material_source(item, index, cx), |v, source| {
                v.child(source)
            })
            .when_some(self.material_links(item, index, false, cx), |v, links| {
                v.child(links)
            })
            .child(self.discussion_panel(item, index, cx))
    }
    pub(super) fn material_source(
        &self,
        item: &Material,
        index: usize,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let (id, sid) = (item.line?, item.session?);
        let campaign = self.materials.campaign;
        let mut source = stack()
            .gap_1()
            .p_3()
            .bg(color(SIDEBAR))
            .border_l_2()
            .border_color(color(ACCENT));
        let Some(data) = self.transcript.as_ref().filter(|t| !t.binned.contains(&id)) else {
            return Some(source.child(tr("Source unavailable")));
        };
        let Some(session) = data.sessions.iter().find(|s| s.id == sid) else {
            return Some(source.child(tr("Source unavailable")));
        };
        if let Some(line) = self
            .timeline
            .by_id
            .get(&id)
            .and_then(|&i| data.cached(i))
            .filter(|v| v.id == id && v.session == sid)
        {
            source = source
                .child(label(line.speaker.clone()))
                .child(div().truncate().child(line.text.clone()));
            if item.digest.as_ref().is_some_and(|d| {
                *d != source_digest(&line.speaker, &line.text, line.actor.as_deref(), &line.tag)
            }) {
                source = source
                    .child(label(tr("The cited line has changed.")).text_color(color(DANGER)));
            }
        }
        Some(
            source.child(
                row()
                    .child(label(format!(
                        "{} · {}",
                        session.label(),
                        item.time.as_deref().unwrap_or_default()
                    )))
                    .child(
                        button(("material-cite", index), tr("View in transcript")).on_click(
                            cx.listener(move |app, _, _, cx| {
                                if campaign.is_some()
                                    && campaign == app.active
                                    && campaign == app.materials.campaign
                                    && app.line(id).is_some_and(|v| v.session == sid)
                                {
                                    app.jump_to_entry(id, cx);
                                } else {
                                    app.error = Some(tr("Source unavailable").into());
                                    cx.notify();
                                }
                            }),
                        ),
                    ),
            ),
        )
    }

    pub(super) fn material_image(&self, item: &Material, cx: &Context<Self>) -> AnyElement {
        let key = item.key();
        let version = item.version;
        if let Some((_, _, image)) = self
            .materials
            .image
            .as_ref()
            .filter(|(k, v, _)| *k == key && *v == version)
        {
            return gpui::img(Arc::clone(image))
                .object_fit(gpui::ObjectFit::Contain)
                .w_full()
                .h(px(330.))
                .into_any_element();
        }
        button("view-material-image", tr("View image"))
            .on_click(cx.listener(move |app, _, _, cx| {
                let local = app
                    .materials
                    .edit
                    .as_ref()
                    .map(|e| &e.item)
                    .filter(|v| v.key() == key)
                    .or_else(|| app.materials.find(key));
                if let Some(bytes) = local.and_then(|v| v.png.as_deref()) {
                    app.materials.image = decode_image(bytes).map(|image| (key, version, image));
                    if app.materials.image.is_none() {
                        app.error = Some(tr("Could not open this image.").into());
                    }
                } else if key.0 {
                    app.request_materials(Action::Image(key.1, version, None), cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    pub(super) fn material_editor(&self, edit: &Editor, cx: &Context<Self>) -> Div {
        let item = &edit.item;
        let knowledge = item.kind == Kind::Knowledge;
        let online = edit.online();
        let direct = edit.destination.is_some();
        let server = self.materials.server();
        let mut page = stack().child(
            row()
                .child(heading(item.kind.label()))
                .child(div().flex_1())
                .when(direct, |r| {
                    r.child(self.picker(
                        Menu::NewNoteAudience,
                        picker_button("new-note-audience", tr(item.visibility.label_key())),
                        cx,
                    ))
                })
                .map(|r| {
                    if direct
                        || (!online
                            && !self.materials.book.items.iter().any(|v| v.id == item.id)
                            && server.is_some_and(|s| s.may_edit(item)))
                    {
                        let destination = quill_design::composer::Destination::new(!direct, false);
                        let (icon, title) =
                            (destination.glyph().path(), tr(destination.label_key()));
                        r.child(
                            tool_button("note-destination", icon, title)
                                .on_click(cx.listener(|v, _, _, cx| v.toggle_note_destination(cx))),
                        )
                    } else {
                        r.child(label(if online {
                            tr("Review before sharing")
                        } else {
                            tr("Private on this device")
                        }))
                    }
                }),
        );
        if direct
            && item.visibility == Audience::Selected
            && let Some(data) = server
        {
            page = page.child(
                row().flex_wrap().children(
                    data.members
                        .iter()
                        .filter(|u| u.user_id != data.user)
                        .enumerate()
                        .map(|(i, u)| {
                            let id = u.user_id;
                            choice(
                                ("new-recipient", i),
                                u.name.clone(),
                                item.recipients.contains(&id),
                            )
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    if let Some(e) = &mut app.materials.edit {
                                        if e.item.recipients.contains(&id) {
                                            e.item.recipients.retain(|v| *v != id)
                                        } else {
                                            e.item.recipients.push(id)
                                        }
                                        cx.notify();
                                    }
                                },
                            ))
                        }),
                ),
            );
        }
        if !knowledge && (!online || direct && server.is_some_and(Snapshot::editor)) {
            page = page.child(
                row().children([Kind::Note, Kind::Handout].into_iter().enumerate().map(
                    |(i, kind)| {
                        choice(("change-kind", i), kind.label(), kind == item.kind).on_click(
                            cx.listener(move |app, _, _, cx| {
                                if let Some(e) = &mut app.materials.edit {
                                    e.item.kind = kind;
                                    app.material_changed(cx);
                                }
                            }),
                        )
                    },
                )),
            );
        }
        page = page.child(input(
            "material-title",
            &edit.title,
            if knowledge {
                tr("Subject")
            } else {
                tr("Title")
            },
        ));
        if knowledge {
            page = page
                .child(
                    row().children(CATEGORIES.iter().enumerate().map(|(i, &name)| {
                        choice(("category", i), tr(name), item.category == name).on_click(
                            cx.listener(move |app, _, _, cx| {
                                if let Some(e) = &mut app.materials.edit {
                                    e.item.category = name.to_owned();
                                    app.material_changed(cx);
                                }
                            }),
                        )
                    })),
                )
                .child(
                    row().children(
                        Status::ALL
                            .into_iter()
                            .filter(|&s| {
                                s != Status::Confirmed
                                    || !online
                                    || server.is_some_and(Snapshot::editor)
                            })
                            .enumerate()
                            .map(|(i, status)| {
                                choice(("status-claim", i), status.label(), status == item.status)
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if let Some(e) = &mut app.materials.edit {
                                            e.item.status = status;
                                            app.material_changed(cx);
                                        }
                                    }))
                            }),
                    ),
                );
        }
        page = page.child(self.notebook_tools(edit, cx));
        if edit.preview {
            if let Some(draft) = self.materials.current(cx) {
                page = page.child(self.journal_prose(&draft, cx));
            }
        } else {
            page = page.child(card().p_3().min_h(px(120.)).child(field_view(
                &edit.body,
                if knowledge { tr("Claim") } else { tr("Text") },
                true,
                false,
            )));
        }
        if knowledge && !online {
            page = page
                .child(edit.task_controls(cx))
                .child(edit.record_editor(cx));
        } else if !knowledge {
            page = page
                .child(self.notebook_fields(edit, cx))
                .child(self.illustration_editor(edit, cx));
        }
        if !online {
            page = page.children(self.linked_files(item, Some(edit), cx));
        }
        if !knowledge || !online {
            page =
                page.child(
                    row()
                        .child(
                            button(
                                "attach-image",
                                if knowledge {
                                    tr("Choose a PNG cover")
                                } else {
                                    tr("Choose a PNG handout")
                                },
                            )
                            .on_click(cx.listener(|app, _, _, cx| app.attach_handout(false, cx))),
                        )
                        .when(item.has_image, |r| {
                            r.child(button("detach-image", tr("Remove image")).on_click(
                                cx.listener(|app, _, _, cx| {
                                    if let Some(e) = &mut app.materials.edit {
                                        e.item.png = Some(String::new());
                                        e.item.has_image = false;
                                        e.change_cover(None);
                                        app.materials.image = None;
                                        app.material_changed(cx);
                                    }
                                }),
                            ))
                        })
                        .child(label("2048 × 2048 · 512 KiB")),
                );
            if item.has_image {
                page = page.child(
                    self.journal_map(item, Some(edit), cx)
                        .map(|d| d.into_any_element())
                        .unwrap_or_else(|| self.material_image(item, cx)),
                );
            }
        }
        if !online {
            page = page
                .when_some(self.materials.book.fantasy(), |v, cal| {
                    v.child(label(format!(
                        "{} · @YYYY-MM-DD · {}",
                        cal.name(),
                        cal.month_spec()
                    )))
                })
                .child(
                    row()
                        .child(
                            input(
                                "event-date",
                                &edit.date,
                                tr("Event date (YYYY-MM-DD, optional)"),
                            )
                            .flex_1()
                            .min_w(px(156.)),
                        )
                        .child(
                            input(
                                "event-end",
                                &edit.end,
                                tr("End date (YYYY-MM-DD, optional)"),
                            )
                            .flex_1()
                            .min_w(px(156.)),
                        ),
                )
                .when_some(self.material_links(item, 0, true, cx), |v, links| {
                    v.child(links)
                });
        }
        page =
            page.when_some(self.material_source(item, 0, cx), |p, s| p.child(s))
                .child(
                    row()
                        .child(
                            button(
                                "pick-cite",
                                if edit.source_page.is_some() {
                                    tr("Done")
                                } else if online {
                                    tr("Source transcript")
                                } else {
                                    tr("Link sources")
                                },
                            )
                            .on_click(cx.listener(|app, _, _, cx| {
                                if let Some(e) = &mut app.materials.edit {
                                    e.source_page = e.source_page.is_none().then_some(0);
                                    cx.notify();
                                }
                            })),
                        )
                        .when(!online, |r| r.child(self.find_links_button(edit, cx)))
                        .when(item.line.is_some(), |r| {
                            r.child(button("remove-cite", tr("Remove source")).on_click(
                                cx.listener(|app, _, _, cx| {
                                    if let Some(e) = &mut app.materials.edit {
                                        e.item.line = None;
                                        e.item.session = None;
                                        e.item.time = None;
                                        e.item.source_version = None;
                                        e.item.digest = None;
                                        app.material_changed(cx);
                                    }
                                }),
                            ))
                        }),
                );
        if !online && let Some(links) = self.suggested_material_links(edit, cx) {
            page = page.child(links);
        }
        if let Some(start) = edit.source_page {
            page = page.child(if online {
                self.source_picker(start, cx)
            } else {
                self.source_controls(edit, start, cx)
            });
        }
        let mut footer = row().child(
            button("cancel-edit-material", tr("Discard draft"))
                .on_click(cx.listener(|app, _, _, cx| app.finish_material(false, cx))),
        );
        if !online {
            footer = footer.child(button("material-later", tr("Keep draft")).on_click(
                cx.listener(|app, _, _, cx| {
                    if app.flush_material_draft(cx) {
                        app.materials.edit = None;
                        app.materials.file_preview = None;
                        app.materials.image = None;
                        cx.notify();
                    }
                }),
            ));
        }
        let save = if online {
            tr("Save private copy")
        } else {
            tr("Save")
        };
        footer = footer.child(div().flex_1()).when(!direct, |row| {
            row.child(
                primary("material-save", save)
                    .on_click(cx.listener(|app, _, _, cx| app.finish_material(true, cx))),
            )
        });
        if online
            && !self.materials.busy()
            && server
                .is_some_and(|s| s.may_edit(item) && edit.destination.is_none_or(|id| id == s.user))
        {
            footer = footer.child(
                primary(
                    "material-review",
                    if direct {
                        tr("Review before sharing")
                    } else {
                        tr("Review update")
                    },
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    if let Some(item) = app.materials.current(cx).filter(Material::valid) {
                        app.materials.begin_share(item);
                    } else {
                        app.error = Some(
                            tr("Enter a short title and text. Use YYYY-MM-DD for an optional date.")
                                .into(),
                        );
                    }
                    cx.notify();
                })),
            );
        }
        page.child(footer)
    }

    pub(super) fn source_picker(&self, start: usize, cx: &Context<Self>) -> Div {
        let Some(data) = &self.transcript else {
            return label(tr("Source unavailable"));
        };
        const N: usize = 10;
        let mut list = stack().gap_1();
        let rows: Vec<_> = data
            .display_indices(self.session)
            .filter_map(|i| data.header(i).map(|h| (i, h)))
            .filter(|(_, h)| !data.binned.contains(&h.id))
            .skip(start)
            .take(N + 1)
            .collect();
        if rows.is_empty() {
            return label(tr("Source unavailable"));
        }
        for (i, h) in rows.iter().take(N) {
            let id = h.id;
            let summary = data
                .cached(*i)
                .map(|line| format!("{} · {}", line.speaker, line.text))
                .unwrap_or_else(|| {
                    data.sessions
                        .iter()
                        .find(|s| s.id == h.session)
                        .map(store::Session::label)
                        .unwrap_or_default()
                });
            list = list.child(
                button(
                    ("cite-row", *i),
                    format!("{} · {summary}", store::clock(h.time)),
                )
                .truncate()
                .on_click(cx.listener(move |app, _, _, cx| {
                    if let Some(line) = app.line(id).map(|l| l.into_owned())
                        && let Some(e) = &mut app.materials.edit
                    {
                        e.item.cite(&line);
                        e.source_page = None;
                        app.material_changed(cx);
                    }
                })),
            );
        }
        list.child(
            row().children(
                [
                    (start > 0, start.saturating_sub(N), tr("Previous")),
                    (rows.len() > N, start + N, tr("Next")),
                ]
                .into_iter()
                .filter(|(visible, _, _)| *visible)
                .map(|(_, page, name)| {
                    button(("citations", page), name).on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(e) = &mut app.materials.edit {
                            e.source_page = Some(page);
                            cx.notify();
                        }
                    }))
                }),
            ),
        )
    }

    pub(super) fn share_review(&self, item: &Material, cx: &Context<Self>) -> Div {
        if let Some(reader) = self.materials.preview_recipient {
            return self.reader_preview(item, reader, cx);
        }
        let mut page = stack()
            .children(
                self.materials
                    .server()
                    .and_then(|data| self.before_publication(item, data, cx)),
            )
            .child(heading(tr("Review before sharing")))
            .child(chip(item.kind.label()))
            .child(
                div()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(item.title.clone()),
            )
            .child(self.illustrated_prose(item, &[], cx))
            .when(!item.images.is_empty(), |p| {
                p.child(label(tr("All readers can see every attached image.")).whitespace_normal())
            })
            .when(item.kind == Kind::Knowledge, |v| {
                v.child(chip(tr(&item.category).to_owned()))
                    .child(chip(item.status.label()))
            })
            .when_some(self.material_source(item, 0, cx), |p, s| p.child(s));
        if self
            .materials
            .find((false, item.id))
            .is_some_and(|local| !local.local_files.is_empty())
        {
            page = page.child(label(tr("Linked files stay on this device.")).whitespace_normal());
        }
        if !item.profile.empty() || item.progress.is_some() {
            page = page.child(label(tr("Private details stay on this device.")));
        }
        if !item.sources.is_empty() || !item.links.is_empty() || item.event_date.is_some() {
            page = page.child(
                label(tr(
                    "Private links, dates and local discussions stay on this device.",
                ))
                .whitespace_normal(),
            );
        }
        if item.has_image && item.kind == Kind::Knowledge {
            page = page.child(label(tr("Cover images stay on this device.")));
        } else if item.has_image {
            page = page.child(self.material_image(item, cx));
        }
        let cancel = button("cancel-sharing", tr("Back")).on_click(cx.listener(|app, _, _, cx| {
            app.materials.share = None;
            cx.notify();
        }));
        let Some(remote) = &self.materials.remote else {
            return page.child(cancel);
        };
        page = page.child(label(format!(
            "{} · {}",
            remote.target.name, remote.target.url
        )));
        if remote.writing {
            return page.child(label(tr("Saving…")));
        }
        if item.author.is_none() && self.materials.find((false, item.id)).is_some() {
            page = page.child(label(tr(
                "This creates a separate server copy. Your original stays private.",
            )));
        }
        let Some(data) = &remote.data else {
            return page
                .child(label(tr("Unable to load shared materials.")))
                .child(cancel);
        };
        if item.kind != Kind::Knowledge {
            page = page
                .child(self.notebook_extras(item, true, cx))
                .child(self.relation_picker(item, cx));
            if !data.gm() && !item.secrets.is_empty() {
                return page
                    .child(label(tr("Only a GM can share secret blocks.")))
                    .child(cancel);
            }
        }
        if !data.may_edit(item) {
            return page.child(label(tr("Read only"))).child(cancel);
        }
        let superseded = item.author.is_some()
            && data
                .items
                .iter()
                .find(|x| x.id == item.id)
                .is_none_or(|v| v.version != item.version);
        if superseded {
            return page.child(label(tr("The server copy changed. Save your draft privately and compare before sharing."))).child(cancel);
        }
        let audience = item.visibility;
        let mut controls = row();
        for (i, a) in [
            Audience::Private,
            Audience::Campaign,
            Audience::Selected,
            Audience::Gm,
        ]
        .into_iter()
        .enumerate()
        {
            if a == Audience::Gm && !data.gm() {
                continue;
            }
            controls = controls.child(
                choice(("material-audience", i), tr(a.label_key()), a == audience).on_click(
                    cx.listener(move |app, _, _, cx| {
                        if let Some(share) = &mut app.materials.share {
                            share.set_audience(a);
                            app.materials.audience_confirmation = None;
                            cx.notify();
                        }
                    }),
                ),
            );
        }
        page = page.child(controls);
        if audience == Audience::Selected {
            page = page.child(
                row().children(
                    data.members
                        .iter()
                        .filter(|u| u.user_id != data.user)
                        .enumerate()
                        .map(|(i, u)| {
                            let id = u.user_id;
                            choice(
                                ("recipient", i),
                                u.name.clone(),
                                item.recipients.contains(&id),
                            )
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    if let Some(share) = &mut app.materials.share {
                                        app.materials.audience_confirmation = None;
                                        if share.recipients.contains(&id) {
                                            share.recipients.retain(|&v| v != id);
                                        } else {
                                            share.recipients.push(id);
                                        }
                                        cx.notify();
                                    }
                                },
                            ))
                        }),
                ),
            );
        }
        page = page.children(self.reader_choices(item, data, cx));
        if item.visibility != Audience::Private {
            page = page.child(
                label(tr(
                    "Readers may keep copies even after you hide or withdraw content.",
                ))
                .whitespace_normal(),
            );
        }
        let change = item.audience_change(data);
        let confirming = change.is_some() && change == self.materials.audience_confirmation;
        if let Some(review) = &change {
            for (heading, names) in review.impact() {
                page = page.child(
                    row()
                        .child(label(tr(heading)).text_color(color(ACCENT)))
                        .child(label(names).whitespace_normal().min_w_0()),
                );
            }
            page = page.child(
                label(tr(
                    "Changing the audience removes all comments and reactions.",
                ))
                .whitespace_normal()
                .text_color(color(DANGER)),
            );
        }
        if let Some(expected) = change.clone()
            && item.can_separate(data)
            && self.materials.edit.is_none()
            && !remote.busy
        {
            page = page
                .child(label(tr("Keep the original readers and discussion by starting a private draft with just the title and text.")).whitespace_normal())
                .child(button("separate-draft", tr("Start a separate draft")).on_click(cx.listener(move |app, _, _, cx| {
                    let m = &app.materials;
                    if m.edit.is_some() || m.busy() { return; }
                    if let Some(draft) = m.share.as_ref().zip(m.server())
                        .and_then(|(item, data)| item.separate_draft(data, &expected))
                    {
                        app.edit_material(draft, cx);
                    }
                })));
        }
        let save = if confirming {
            tr("Confirm and clear discussion")
        } else {
            tr("Save to server")
        };
        let eligible = audience != Audience::Selected || !item.recipients.is_empty();
        page.child(label(data.audience(item)))
            .child(row().child(cancel).when(eligible && !remote.busy, |r| {
                r.child(
                    primary(
                        if confirming {
                            "publish-clear-discussion"
                        } else {
                            "publish-material"
                        },
                        save,
                    )
                    .when(confirming, |b| b.bg(color(DANGER)))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(item) = app.materials.share.clone() {
                            let Some(snapshot) = app.materials.server() else {
                                return;
                            };
                            if !snapshot.may_edit(&item)
                                || app
                                    .materials
                                    .edit
                                    .as_ref()
                                    .and_then(|e| e.destination)
                                    .is_some_and(|id| id != snapshot.user)
                                || item.author.is_some()
                                    && !snapshot.items.iter().any(|v| {
                                        v.id == item.id
                                            && v.version == item.version
                                            && v.author == item.author
                                    })
                            {
                                return;
                            }
                            let current = item.audience_change(snapshot);
                            if current != change {
                                return;
                            }
                            if current.is_some()
                                && (!confirming || current != app.materials.audience_confirmation)
                            {
                                app.materials.audience_confirmation = current;
                                cx.notify();
                                return;
                            }
                            app.materials.audience_confirmation = None;
                            // Stable IDs and base zero make a lost delivery acknowledgement safe to retry.
                            let gm = app.materials.server().is_some_and(Snapshot::gm);
                            app.request_materials(Action::Save(Box::new(item), gm), cx);
                            cx.notify();
                        }
                    })),
                )
            }))
    }
}
