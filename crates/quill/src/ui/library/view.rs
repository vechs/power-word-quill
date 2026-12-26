use super::*;

fn row() -> Div {
    div().flex().items_center().gap_2().flex_wrap()
}
fn stack() -> Div {
    div().flex().flex_col().gap_3().min_w_0()
}
fn primary(id: &'static str, title: &'static str) -> Stateful<Div> {
    button(id, title)
        .bg(color(ACCENT))
        .text_color(color(BACKGROUND))
}
fn chip(title: impl Into<SharedString>) -> Div {
    label(title)
        .bg(color(SELECTED))
        .text_color(color(TEXT))
        .px_2()
        .py_1()
        .rounded_md()
}
fn choice(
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
    pub(super) fn material_workspace(
        &mut self,
        knowledge: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !self.prepare_materials(cx) {
            let message = if self.active.is_none() {
                tr("Choose a campaign to open its notebook.")
            } else {
                tr("Could not open the notebook. Check the campaign folder before retrying.")
            };
            return stack()
                .p_5()
                .child(heading(if knowledge {
                    tr("Knowledge")
                } else {
                    tr("Notebook")
                }))
                .child(message)
                .when(self.materials.failed, |v| {
                    v.child(button("retry-book", tr("Retry")).on_click(cx.listener(
                        |app, _, _, cx| {
                            app.materials = Materials::default();
                            cx.notify();
                        },
                    )))
                })
                .into_any_element();
        }
        let slot = usize::from(knowledge);
        self.materials.filters[slot].query.get_or_insert_with(|| {
            let query = field("", cx);
            let sub = cx.subscribe(&query, move |app, _, _: &TextChanged, cx| {
                app.materials.selected[slot] = None;
                app.materials.confirm = None;
                cx.notify();
            });
            (query, sub)
        });
        let links = self.world_links(if knowledge { "Knowledge" } else { "Notebook" }, cx);
        let m = &self.materials;
        let visible = m.viewable(knowledge, cx);
        let item = m.selected[slot]
            .and_then(|key| visible.iter().copied().find(|v| v.key() == key))
            .or_else(|| visible.first().copied());
        let left = self.material_index(knowledge, &visible, item, links, cx);
        let mut pane = stack().w_full().max_w(px(880.)).p_5();
        if let Some(share) = &m.share
            && (share.kind == Kind::Knowledge) == knowledge
        {
            pane = pane.child(self.share_review(share, cx));
        } else if m.editing(knowledge)
            && let Some(edit) = &m.edit
        {
            pane = pane.child(self.material_editor(edit, cx));
        } else if let Some(selected) = item {
            if knowledge {
                let subject = selected.subject();
                let title = selected.title.clone();
                let claims = m.all().filter(|v| {
                    v.kind == Kind::Knowledge
                        && v.subject() == subject
                        && m.filters[slot].status.is_none_or(|s| v.status == s)
                });
                pane = pane
                    .child(
                        row()
                            .child(chip(tr(&selected.category).to_owned()))
                            .child(div().flex_1())
                            .child(button("knowledge-assist", tr("Ask Assistant")).on_click(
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
                            )),
                    )
                    .child(
                        heading(selected.title.clone())
                            .text_size(px(25.))
                            .line_height(px(32.)),
                    )
                    .child(label(tr("Evidence")))
                    .children(
                        claims
                            .enumerate()
                            .map(|(i, claim)| self.material_detail(claim, i, cx)),
                    );
                let related: BTreeSet<_> = m
                    .all()
                    .filter(|v| {
                        v.kind == Kind::Knowledge
                            && v.subject() != subject
                            && (v.text.to_lowercase().contains(&subject.1)
                                || selected
                                    .text
                                    .to_lowercase()
                                    .contains(&v.title.to_lowercase()))
                    })
                    .map(|v| (&v.title, v.key()))
                    .collect();
                if !related.is_empty() {
                    pane = pane.child(label(tr("Related"))).child(
                        row().children(related.into_iter().take(8).enumerate().map(
                            |(i, (title, key))| {
                                button(("related-subject", i), title.clone()).on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        app.materials.filters[1] = Filter::default();
                                        app.select_material(1, key, cx);
                                    },
                                ))
                            },
                        )),
                    );
                }
            } else {
                pane = pane.child(self.material_detail(selected, 0, cx));
            }
        } else {
            pane = pane
                .child(heading(if knowledge {
                    tr("Campaign knowledge")
                } else {
                    tr("Notebook")
                }))
                .child(label(if knowledge {
                    tr("Add a claim from a transcript entry, then compare the evidence here.")
                } else {
                    tr("Create a private note or a handout, or change the search above.")
                }));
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
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .overflow_y_scroll()
                    .child(div().w_full().flex().justify_center().child(pane)),
            )
            .into_any_element()
    }

    fn select_material(&mut self, slot: usize, key: Key, cx: &mut Context<Self>) {
        if self.materials.edit.is_some() || self.materials.share.is_some() {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
        } else {
            self.materials.selected[slot] = Some(key);
            self.materials.confirm = None;
            self.materials.image = None;
        }
        cx.notify();
    }

    fn material_index(
        &self,
        knowledge: bool,
        visible: &[&Material],
        selected: Option<&Material>,
        links: AnyElement,
        cx: &Context<Self>,
    ) -> Div {
        let slot = usize::from(knowledge);
        let m = &self.materials;
        let f = &m.filters[slot];
        let mut top = stack().p_3().child(
            row()
                .child(heading(if knowledge {
                    tr("Knowledge")
                } else {
                    tr("Notebook")
                }))
                .child(div().flex_1())
                .when(
                    m.edit.is_none() && m.share.is_none() && m.book.drafts[slot].is_none(),
                    |r| {
                        r.child(primary("material-new", tr("New")).on_click(cx.listener(
                            move |app, _, _, cx| {
                                let kind = if knowledge {
                                    Kind::Knowledge
                                } else {
                                    Kind::Note
                                };
                                if app.new_material(
                                    Material::new(kind, String::new(), String::new()),
                                    cx,
                                ) && knowledge
                                    && let Some(e) = &mut app.materials.edit
                                {
                                    e.source_page = Some(0);
                                }
                            },
                        )))
                    },
                ),
        );
        if let Some((query, _)) = &f.query {
            top = top.child(input(
                "material-query",
                query,
                if knowledge {
                    tr("Search subjects or claims")
                } else {
                    tr("Search this notebook")
                },
            ));
        }
        if knowledge {
            top = top
                .child(
                    row().gap_1().children(
                        std::iter::once(None)
                            .chain(Status::ALL.into_iter().map(Some))
                            .enumerate()
                            .map(|(i, status)| {
                                choice(
                                    ("filter-status", i),
                                    status.map_or_else(|| tr("All"), Status::label),
                                    f.status == status,
                                )
                                .on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        app.materials.filters[1].status = status;
                                        app.materials.confirm = None;
                                        cx.notify();
                                    },
                                ))
                            }),
                    ),
                )
                .child(label(tr("Campaign subjects")));
        } else {
            top = top.child(
                row().gap_1().children(
                    [
                        (None, tr("All")),
                        (Some(Kind::Note), tr("Notes")),
                        (Some(Kind::Handout), tr("Handouts")),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (kind, name))| {
                        choice(("filter-kind", i), name, f.kind == kind).on_click(cx.listener(
                            move |app, _, _, cx| {
                                app.materials.filters[0].kind = kind;
                                app.materials.confirm = None;
                                cx.notify();
                            },
                        ))
                    }),
                ),
            );
        }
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
        let mut seen = BTreeSet::new();
        let mut counts = BTreeMap::new();
        if knowledge {
            for v in visible {
                *counts.entry(v.subject()).or_insert(0usize) += 1;
            }
        }
        let list =
            div()
                .id(("notebook-list", slot))
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(links)
                .children(
                    visible
                        .iter()
                        .copied()
                        .filter(|v| !knowledge || seen.insert(v.subject()))
                        .enumerate()
                        .map(|(i, v)| {
                            let key = v.key();
                            let active = selected.is_some_and(|s| {
                                if knowledge {
                                    s.subject() == v.subject()
                                } else {
                                    s.key() == key
                                }
                            });
                            let caption = if knowledge {
                                format!("{} · {}", tr("Evidence"), counts[&v.subject()])
                            } else {
                                self.audience_label(v)
                            };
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
                                .child(label(if knowledge {
                                    tr(&v.category).to_owned()
                                } else {
                                    v.kind.label().to_owned()
                                }))
                                .child(
                                    div()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .truncate()
                                        .child(v.title.clone()),
                                )
                                .child(label(caption).truncate())
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.select_material(slot, key, cx)
                                }))
                        }),
                )
                .when(visible.is_empty(), |d| {
                    d.child(label(tr("No matching materials.")).p_3())
                });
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
                .child(
                    row()
                        .when(!remote.busy, |d| {
                            d.child(button("materials-refresh", tr("Refresh")).on_click(
                                cx.listener(|app, _, _, cx| {
                                    app.request_materials(Action::Load, cx);
                                    cx.notify();
                                }),
                            ))
                        })
                        .when(m.selection.is_some() && !remote.busy, |d| {
                            d.child(button("materials-disconnect", tr("Disconnect")).on_click(
                                cx.listener(|app, _, _, cx| {
                                    app.materials.selection = None;
                                    cx.notify();
                                }),
                            ))
                        }),
                );
        } else if !self.server.material_options().is_empty() {
            bottom = bottom
                .child(label(tr("Connect materials for this campaign")))
                .children(
                    self.server
                        .material_options()
                        .iter()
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
        } else {
            bottom = bottom.child(label(tr("Private on this device")));
        }
        stack()
            .gap_0()
            .h_full()
            .w(px(286.))
            .flex_none()
            .bg(color(SIDEBAR))
            .border_r_1()
            .border_color(color(BORDER))
            .child(top)
            .child(list)
            .child(bottom)
    }

    fn audience_label(&self, item: &Material) -> String {
        if item.author.is_none() {
            return tr("Private on this device").into();
        }
        self.materials.server().map_or_else(
            || tr("PWQ Server").to_owned(),
            |d| format!("{} · {}", tr("PWQ Server"), d.audience(item)),
        )
    }

    fn material_detail(&self, item: &Material, index: usize, cx: &Context<Self>) -> Stateful<Div> {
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
        if !owned {
            actions = actions.child(label(tr("Read only")));
        } else if m.edit.is_none()
            && m.share.is_none()
            && m.book.drafts[usize::from(knowledge)].is_none()
        {
            if !knowledge && self.can_publish_foundry() {
                actions = actions.child(
                    button(("material-foundry", index), tr("Publish to Foundry")).on_click(
                        cx.listener(move |app, _, _, cx| {
                            if let Some(v) = app.materials.find(key)
                                && v.version == version
                                && app.can_publish_foundry()
                            {
                                app.publish_foundry(
                                    v.title.clone(),
                                    v.text.clone(),
                                    v.id.to_string(),
                                    cx,
                                );
                            }
                        }),
                    ),
                );
            }
            actions = actions.child(button(("material-edit", index), tr("Edit")).on_click(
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
            ));
            let existing = !key.0 && m.find((true, key.1)).is_some();
            if existing {
                actions = actions.child(
                    button(("server-copy", index), tr("View server copy")).on_click(cx.listener(
                        move |app, _, _, cx| {
                            app.select_material(usize::from(knowledge), (true, key.1), cx);
                        },
                    )),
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
                                app.materials.share = Some(v);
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
                    tool_button(("material-delete", index), "remove.svg", tr("Remove")).on_click(
                        cx.listener(move |app, _, _, cx| {
                            app.materials.confirm = Some((key, version, false));
                            cx.notify();
                        }),
                    ),
                );
            }
        }
        let mut detail = stack()
            .id(("material-body", index))
            .when(knowledge, |v| {
                v.bg(color(PANEL))
                    .border_1()
                    .border_color(color(BORDER))
                    .rounded_lg()
                    .p_4()
            })
            .child(actions);
        if let Some((_, _, unshare)) = m.confirm.filter(|(k, v, _)| *k == key && *v == version) {
            detail = detail.child(
                row()
                    .child(label(if unshare {
                        tr("Make this private again?")
                    } else {
                        tr("Permanently remove this material?")
                    }))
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
        if !knowledge {
            detail = detail.child(
                heading(item.title.clone())
                    .text_size(px(25.))
                    .line_height(px(32.)),
            );
        }
        if item.has_image {
            detail = detail.child(self.material_image(item, cx));
        }
        detail
            .child(
                div()
                    .text_size(px(16.))
                    .line_height(px(25.))
                    .child(item.text.clone()),
            )
            .when_some(self.material_source(item, index, cx), |v, source| {
                v.child(source)
            })
    }
    fn material_source(&self, item: &Material, index: usize, cx: &Context<Self>) -> Option<Div> {
        let (id, sid) = (item.line?, item.session?);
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
                                if app.line(id).is_some_and(|v| v.session == sid) {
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

    fn material_image(&self, item: &Material, cx: &Context<Self>) -> AnyElement {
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
                    app.request_materials(Action::Image(key.1, version), cx);
                }
                cx.notify();
            }))
            .into_any_element()
    }

    fn material_editor(&self, edit: &Editor, cx: &Context<Self>) -> Div {
        let item = &edit.item;
        let knowledge = item.kind == Kind::Knowledge;
        let online = item.author.is_some();
        let server = self.materials.server();
        let mut page = stack().child(
            row()
                .child(heading(item.kind.label()))
                .child(div().flex_1())
                .child(label(if online {
                    tr("Review before sharing")
                } else {
                    tr("Private on this device")
                })),
        );
        if !knowledge && !online {
            page = page.child(
                row().children([Kind::Note, Kind::Handout].into_iter().enumerate().map(
                    |(i, kind)| {
                        choice(("change-kind", i), kind.label(), kind == item.kind).on_click(
                            cx.listener(move |app, _, _, cx| {
                                if let Some(e) = &mut app.materials.edit {
                                    e.item.kind = kind;
                                    if kind != Kind::Handout {
                                        e.item.png = None;
                                        e.item.has_image = false;
                                        app.materials.image = None;
                                    }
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
        page = page.child(card().p_3().min_h(px(120.)).child(field_view(
            &edit.body,
            if knowledge { tr("Claim") } else { tr("Text") },
            true,
            false,
        )));
        if item.kind == Kind::Handout {
            page =
                page.child(
                    row()
                        .child(
                            button("attach-image", tr("Choose a PNG handout"))
                                .on_click(cx.listener(|app, _, _, cx| app.attach_handout(cx))),
                        )
                        .when(item.has_image, |r| {
                            r.child(button("detach-image", tr("Remove image")).on_click(
                                cx.listener(|app, _, _, cx| {
                                    if let Some(e) = &mut app.materials.edit {
                                        e.item.png = Some(String::new());
                                        e.item.has_image = false;
                                        app.materials.image = None;
                                        app.material_changed(cx);
                                    }
                                }),
                            ))
                        })
                        .child(label("2048 × 2048 · 512 KiB")),
                );
            if item.has_image {
                page = page.child(self.material_image(item, cx));
            }
        }
        page =
            page.when_some(self.material_source(item, 0, cx), |p, s| p.child(s))
                .child(
                    row()
                        .child(
                            button("pick-cite", tr("Source transcript")).on_click(cx.listener(
                                |app, _, _, cx| {
                                    if let Some(e) = &mut app.materials.edit {
                                        e.source_page = if e.source_page.is_some() {
                                            None
                                        } else {
                                            Some(0)
                                        };
                                        cx.notify();
                                    }
                                },
                            )),
                        )
                        .when(!knowledge && item.line.is_some(), |r| {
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
        if let Some(start) = edit.source_page {
            page = page.child(self.source_picker(start, cx));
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
        footer = footer.child(div().flex_1()).child(
            primary("material-save", save)
                .on_click(cx.listener(|app, _, _, cx| app.finish_material(true, cx))),
        );
        if online && !self.materials.busy() && server.is_some_and(|s| s.may_edit(item)) {
            footer = footer.child(primary("material-review", tr("Review update")).on_click(
                cx.listener(|app, _, _, cx| {
                    if let Some(item) = app.materials.current(cx).filter(Material::valid) {
                        app.materials.share = Some(item);
                    } else {
                        app.error = Some(
                            tr("Enter a short title and text. Claims also need a source line.")
                                .into(),
                        );
                    }
                    cx.notify();
                }),
            ));
        }
        page.child(footer)
    }

    fn source_picker(&self, start: usize, cx: &Context<Self>) -> Div {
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

    fn share_review(&self, item: &Material, cx: &Context<Self>) -> Div {
        let mut page = stack()
            .child(heading(tr("Review before sharing")))
            .child(chip(item.kind.label()))
            .child(
                div()
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(item.title.clone()),
            )
            .child(item.text.clone())
            .when(item.kind == Kind::Knowledge, |v| {
                v.child(chip(item.status.label()))
            })
            .when_some(self.material_source(item, 0, cx), |p, s| p.child(s));
        if item.has_image {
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
        if item.author.is_none() {
            page = page.child(label(tr(
                "This creates a separate server copy. Your original stays private.",
            )));
        }
        let Some(data) = &remote.data else {
            return page
                .child(label(tr("Unable to load shared materials.")))
                .child(cancel);
        };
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
                choice(("material-audience", i), a.label(), a == audience).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(share) = &mut app.materials.share {
                            share.set_audience(a);
                            cx.notify();
                        }
                    },
                )),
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
        let eligible = audience != Audience::Selected || !item.recipients.is_empty();
        page.child(label(data.audience(item)))
            .child(row().child(cancel).when(eligible && !remote.busy, |r| {
                r.child(
                    primary("publish-material", tr("Save to server")).on_click(cx.listener(
                        |app, _, _, cx| {
                            if let Some(item) = app.materials.share.clone() {
                                // Stable IDs and base zero make a lost delivery acknowledgement safe to retry.
                                app.request_materials(Action::Save(Box::new(item)), cx);
                                cx.notify();
                            }
                        },
                    )),
                )
            }))
    }
}
