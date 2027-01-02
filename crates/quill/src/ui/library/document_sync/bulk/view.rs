use super::*;
use crate::ui::library::view::{row, stack};

const PAGE: usize = 8;
impl Review {
    fn page(&self) -> &[Entry] {
        let start = self.page * PAGE;
        &self.rows[start..(start + PAGE).min(self.rows.len())]
    }

    fn publishable(&self, app: &Desktop) -> bool {
        let m = &app.materials;
        !self.chosen.is_empty()
            && !m.busy()
            && self.pin.valid(app)
            && m.edit.is_none()
            && m.share.is_none()
            && m.review.is_none()
            && m.confirm.is_none()
            && app.live.is_none()
            && !app.importing_zip
            && app.archive_load.is_none()
            && m.server().is_some_and(|data| {
                if self.mode != Mode::Text {
                    return self.chosen.len() == 1
                        && self.page().iter().any(|entry| {
                            self.chosen.contains(&entry.id)
                                && self.expanded == Some(entry.id)
                                && data
                                    .items
                                    .iter()
                                    .find(|m| m.id == entry.id)
                                    .map_or(0, |m| m.version)
                                    == entry.base
                        });
                }
                self.rows
                    .iter()
                    .filter(|row| self.chosen.contains(&row.id))
                    .all(|row| {
                        row.current(&m.book).is_some_and(|item| data.may_edit(item))
                            && !data.items.iter().any(|item| item.id == row.id)
                    })
            })
    }
}

impl Desktop {
    pub(in crate::ui::library) fn private_upload_button(
        &self,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let m = &self.materials;
        let p = self.document_profile()?;
        let remote = m.remote.as_ref()?;
        let target = Target::open(self)?;
        let user = p.workspace.user_id?;
        if !target.same(&remote.target)
            || remote.data.as_ref()?.user != user
            || m.edit.is_some()
            || m.share.is_some()
            || m.review.is_some()
            || m.confirm.is_some()
        {
            return None;
        }
        Some(
            tool_button(
                "private-upload",
                "cloud-upload.svg",
                tr("Sync notes and Knowledge"),
            )
            .when(m.busy(), |b| b.aria_disabled(true))
            .on_click(cx.listener(move |app, _, _, cx| {
                let Some(profile) = app.document_profile().cloned() else {
                    return;
                };
                if app.materials.busy()
                    || !app.server.still_saved(&profile.url)
                    || Some(user) != profile.workspace.user_id
                    || !Target::open(app).is_some_and(|t| t.same(&target))
                {
                    return;
                }
                let m = &mut app.materials;
                let Some(path) = m.path.clone() else { return };
                let Some(remote) = m.remote.as_mut().filter(|r| r.target.same(&target)) else {
                    return;
                };
                let Some(data) = &remote.data else { return };
                let rows = candidates(&m.book, data, &profile);
                let pin = Pin {
                    profile,
                    target: target.clone(),
                    path,
                    generation: m.book.generation(),
                };
                remote.batch = Some(Review {
                    token: Uuid::new_v4(),
                    pin,
                    rows,
                    mode: Mode::Text,
                    keep: BTreeSet::new(),
                    chosen: BTreeSet::new(),
                    expanded: None,
                    page: 0,
                });
                cx.notify();
            })),
        )
    }

    fn update_upload_review(
        &mut self,
        token: Uuid,
        change: impl FnOnce(&mut Review),
        cx: &mut Context<Self>,
    ) {
        if let Some(review) = self
            .materials
            .remote
            .as_mut()
            .and_then(|r| r.batch.as_mut())
            .filter(|r| r.token == token)
        {
            change(review);
            cx.notify();
        }
    }

    fn switch_transfer(&mut self, token: Uuid, mode: Mode, cx: &mut Context<Self>) {
        let Some(review) = self
            .materials
            .remote
            .as_ref()
            .and_then(|r| r.batch.as_ref())
        else {
            return;
        };
        if review.token != token || !review.pin.valid(self) || review.mode == mode {
            return;
        }
        let Some(data) = self.materials.server() else {
            return;
        };
        let rows = rich::rows(&self.materials.book, data, &review.pin.profile, mode);
        self.update_upload_review(
            token,
            |review| {
                review.mode = mode;
                review.rows = rows;
                review.page = 0;
                review.keep.clear();
                review.chosen.clear();
                review.expanded = None;
                review.token = Uuid::new_v4();
            },
            cx,
        );
    }

    fn confirm_uploads(&mut self, token: Uuid, cx: &mut Context<Self>) {
        let Some(review) = self
            .materials
            .remote
            .as_ref()
            .and_then(|r| r.batch.as_ref())
        else {
            return;
        };
        if review.token != token
            || !review.publishable(self)
            || !self.server.still_saved(&review.pin.profile.url)
        {
            self.error = Some(tr("Review unavailable. Refresh before trying again.").into());
            cx.notify();
            return;
        }
        if let Some(review) = self.materials.remote.as_mut().and_then(|r| r.batch.take()) {
            let mut selected: Vec<_> = review
                .rows
                .into_iter()
                .filter(|e| review.chosen.contains(&e.id))
                .collect();
            if review.mode != Mode::Text {
                let [entry] = &mut selected[..] else { return };
                let Some(data) = self.materials.server() else {
                    return;
                };
                if !entry.pinned(&self.materials.book, data, &review.pin.profile, review.mode) {
                    self.error =
                        Some(tr("Review unavailable. Refresh before trying again.").into());
                    cx.notify();
                    return;
                }
                let Ok(digest) = entry.fingerprint(&self.materials.book) else {
                    return;
                };
                entry.revision = digest;
            }
            let job = Job {
                mode: review.mode,
                keep: review.keep,
                downloaded: None,
                pin: review.pin,
                selected,
                accepted: BTreeSet::new(),
            };
            self.request_materials(Action::CreatePrivate(Box::new(job)), cx);
            cx.notify();
        }
    }

    pub(in crate::ui::library) fn private_upload_review(
        &self,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let review = self.materials.remote.as_ref()?.batch.as_ref()?;
        let token = review.token;
        let cancel =
            button("cancel-private", tr("Cancel")).on_click(cx.listener(move |app, _, _, cx| {
                if let Some(remote) = &mut app.materials.remote
                    && remote.batch.as_ref().is_some_and(|r| r.token == token)
                {
                    remote.batch = None;
                    cx.notify();
                }
            }));
        let mut top = row()
            .child(heading(tr("Sync notes and Knowledge")))
            .child(div().flex_1())
            .child(cancel);
        if !review.pin.valid(self) {
            return Some(
                stack()
                    .p_5()
                    .child(top)
                    .child(tr("Review unavailable. Refresh before trying again."))
                    .into_any_element(),
            );
        }
        let p = &review.pin.profile;
        let ready = review.publishable(self);
        let selected = review.chosen.len();
        top = top.child(
            button("publish-private", format!("{} · {selected}", tr("Confirm")))
                .aria_disabled(!ready)
                .when(ready, |b| b.bg(color(ACCENT)).text_color(color(BACKGROUND)))
                .when(!ready, |b| b.opacity(0.55))
                .on_click(cx.listener(move |app, _, _, cx| {
                    if ready {
                        app.confirm_uploads(token, cx)
                    }
                })),
        );
        let mut tabs = row();
        for (mode, id, icon, title) in [
            (
                Mode::Text,
                "text-link",
                "cloud-exchange.svg",
                tr("Sync title and text both ways · Only Me"),
            ),
            (
                Mode::Upload,
                "send-fields",
                "cloud-upload.svg",
                tr("Copy to server"),
            ),
            (
                Mode::Download,
                "receive-fields",
                "cloud-download.svg",
                tr("Copy to desktop"),
            ),
        ] {
            tabs = tabs.child(
                choice(id, title, mode == review.mode)
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(glyph(
                        icon,
                        16.,
                        if mode == review.mode { ACCENT } else { TEXT },
                    ))
                    .aria_selected(mode == review.mode)
                    .on_click(
                        cx.listener(move |app, _, _, cx| app.switch_transfer(token, mode, cx)),
                    ),
            );
        }
        let body = stack()
            .p_5()
            .size_full()
            .bg(color(BACKGROUND))
            .child(top)
            .child(
                label(format!(
                    "{} · {} · {} · {}",
                    p.url,
                    p.workspace.name,
                    p.workspace.username,
                    self.current_campaign()?.name
                ))
                .whitespace_normal(),
            )
            .child(tabs)
            .child(div().whitespace_normal().child(if review.mode==Mode::Text {
                tr("Create Only Me server copies. Future title and text edits sync both ways.")
            } else {
                tr("Compare one private document. Confirm replaces the destination, including tags, links, dates and images. No automatic sync.")
            }))
            .when(review.mode==Mode::Text,|body|body.child(
                label(tr("Only new plain notes and Knowledge entries are eligible.")).whitespace_normal()));
        if review.rows.is_empty() {
            return Some(body.child(tr("No eligible entries.")).into_any_element());
        }
        let mut pages = row().child(label(format!(
            "{}–{} / {}",
            review.page * PAGE + 1,
            review.page * PAGE + review.page().len(),
            review.rows.len()
        )));
        for (visible, next, icon, key) in [
            (
                review.page > 0,
                review.page.saturating_sub(1),
                "previous.svg",
                "Previous",
            ),
            (
                (review.page + 1) * PAGE < review.rows.len(),
                review.page + 1,
                "next.svg",
                "Next",
            ),
        ] {
            if visible {
                pages = pages.child(tool_button(("batch-page", next), icon, tr(key)).on_click(
                    cx.listener(move |app, _, _, cx| {
                        app.update_upload_review(
                            token,
                            |review| {
                                if review.mode != Mode::Text {
                                    review.keep.clear();
                                    review.chosen.clear();
                                }
                                review.page = next;
                                review.expanded = None;
                            },
                            cx,
                        )
                    }),
                ));
            }
        }
        let all = review.page().iter().all(|e| review.chosen.contains(&e.id));
        let page = review.page;
        if review.mode == Mode::Text {
            pages = pages.child(
                button(
                    "toggle-page",
                    tr(if all {
                        "Clear this page"
                    } else {
                        "Select this page"
                    }),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.update_upload_review(
                        token,
                        |review| {
                            if page == review.page {
                                for i in page * PAGE..(page * PAGE + PAGE).min(review.rows.len()) {
                                    let id = review.rows[i].id;
                                    if all {
                                        review.chosen.remove(&id);
                                    } else {
                                        review.chosen.insert(id);
                                    }
                                }
                            }
                        },
                        cx,
                    )
                })),
            );
        }
        let mut list = stack()
            .id(("batch-list", page))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for (index, entry) in review.page().iter().enumerate() {
            let id = entry.id;
            if review.mode != Mode::Text {
                let data = self.materials.server()?;
                let local = self
                    .materials
                    .book
                    .items
                    .get(entry.position)
                    .filter(|m| m.id == id);
                let server = data.items.iter().find(|m| m.id == id);
                let Some(source) = (if review.mode == Mode::Upload {
                    local
                } else {
                    server
                }) else {
                    continue;
                };
                let active = review.chosen.contains(&id);
                let mut panel = card().p_3().child(
                    row()
                        .child(
                            choice(
                                ("compare-sync", index),
                                tr(if active {
                                    "Cancel"
                                } else {
                                    "Compare and update"
                                }),
                                active,
                            )
                            .aria_selected(active)
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    app.update_upload_review(
                                        token,
                                        |r| {
                                            r.keep.clear();
                                            r.chosen.clear();
                                            r.expanded = (!active).then_some(id);
                                            if !active {
                                                r.chosen.insert(id);
                                            }
                                        },
                                        cx,
                                    );
                                },
                            )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .whitespace_normal()
                                .child(source.title.clone()),
                        )
                        .child(label(source.kind.label())),
                );
                if active {
                    if review.mode == Mode::Download
                        && let (Some(here), Some(there)) = (local, server)
                    {
                        panel = panel.child(label(tr("Keep selected fields on this device. Other fields use the server copy.")).whitespace_normal());
                        for (slot, field) in merge::Section::ALL.into_iter().enumerate() {
                            if !field.differs(here, there) {
                                continue;
                            }
                            let kept = review.keep.contains(&field);
                            panel = panel.child(
                                choice(("retain-section", slot), tr(field.label()), kept)
                                    .aria_selected(kept)
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.update_upload_review(
                                            token,
                                            |r| {
                                                if r.expanded == Some(id)
                                                    && r.mode == Mode::Download
                                                {
                                                    if !r.keep.remove(&field) {
                                                        r.keep.insert(field);
                                                    }
                                                    r.token = Uuid::new_v4();
                                                }
                                            },
                                            cx,
                                        );
                                    })),
                            );
                        }
                    }
                    for (label_key, item, peers) in [
                        ("Private on this device", local, &self.materials.book.items),
                        ("Server copy", server, &data.items),
                    ] {
                        panel = panel.child(comparison(tr(label_key), item, peers));
                    }
                }
                list = list.child(panel);
                continue;
            }
            let item = self.materials.book.items.get(entry.position)?;
            let active = review.chosen.contains(&id);
            let expanded = review.expanded == Some(id);
            let caption = if item.kind == Kind::Knowledge {
                format!("{} · {}", tr(&item.category), item.status.label())
            } else {
                item.kind.label().to_string()
            };
            let head = row()
                .child(
                    choice(
                        ("include-doc", entry.position),
                        if active { "☑" } else { "☐" },
                        active,
                    )
                    .aria_label(format!("{} · {}", tr("Sync now"), item.title))
                    .aria_selected(active)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.update_upload_review(
                            token,
                            |review| {
                                if !review.chosen.remove(&id) {
                                    review.chosen.insert(id);
                                }
                            },
                            cx,
                        )
                    })),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .whitespace_normal()
                        .child(item.title.clone()),
                )
                .child(label(caption))
                .child(
                    button(
                        ("show-doc", entry.position),
                        tr(if expanded { "Hide" } else { "Show more" }),
                    )
                    .aria_expanded(expanded)
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.update_upload_review(
                            token,
                            |review| {
                                review.expanded = (!expanded).then_some(id);
                            },
                            cx,
                        )
                    })),
                );
            list = list.child(card().p_3().child(head).child(
                div().mt_2().whitespace_normal().child(if expanded {
                    item.text.clone()
                } else {
                    item.preview_text(190)
                }),
            ));
        }
        Some(body.child(pages).child(list).into_any_element())
    }
}

fn comparison(place: &'static str, item: Option<&Material>, peers: &[Material]) -> Div {
    let mut block = stack()
        .gap_1()
        .mt_2()
        .child(label(place).text_color(color(ACCENT)));
    let Some(item) = item else {
        return block.child(label(tr("New entry")));
    };
    let mut fields = vec![item.title.clone()];
    if item.version > 0 {
        fields.push(format!("v{}", item.version));
    }
    if item.kind == Kind::Knowledge {
        fields.push(tr(&item.category).into());
        fields.push(item.status.label().into());
        fields.extend(item.date_range());
        if let Some(progress) = item.progress {
            fields.push(progress.label().into());
        }
    }
    fields.extend(item.tags.iter().map(|tag| format!("#{tag}")));
    if item.has_image {
        fields.push(tr("Cover").into());
    }
    fields.extend(item.images.iter().map(|i| i.alt.clone()));
    for id in item.links.iter().chain(&item.related) {
        if let Some(peer) = peers.iter().find(|m| m.id == *id) {
            fields.push(format!("{} ↗ {}", item.relation(*id).label(), peer.title));
        }
    }
    block = block.child(label(fields.join(" · ")).whitespace_normal());
    block.child(div().whitespace_normal().child(item.text.clone()))
}
