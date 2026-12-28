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
            let selected = review
                .rows
                .into_iter()
                .filter(|e| review.chosen.contains(&e.id))
                .collect();
            let job = Job {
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
            .child(div().whitespace_normal().child(tr(
                "Create Only Me server copies. Future title and text edits sync both ways.",
            )))
            .child(
                label(tr(
                    "Only new plain notes and Knowledge entries are eligible.",
                ))
                .whitespace_normal(),
            );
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
        let mut list = stack()
            .id(("batch-list", page))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for entry in review.page() {
            let id = entry.id;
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
