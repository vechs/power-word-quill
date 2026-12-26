//! Opt-in local bookmarks. Do not include in sync or portable exports.
use super::*;
use quill_core::assistant::Answer;
use std::path::Path;

#[derive(Deserialize, serde::Serialize, Clone)]
struct Saved {
    exchange: Answer,
    saved: f64,
    days: u32,
}

#[derive(Default)]
pub(super) struct History {
    pub current: Option<Answer>,
    pub follow: bool,
    pub open: bool,
    pub checking: Option<Uuid>,
    filter: Option<(Field, Subscription)>,
    items: Vec<Saved>,
    week: bool,
    sources: Option<(Uuid, Option<u64>)>,
    references: Vec<Option<(String, bool)>>,
    materials: Vec<Option<String>>,
}

impl History {
    pub(super) fn clear_sources(&mut self) {
        self.sources = None;
        self.references.clear();
        self.materials.clear();
    }
}

fn update(
    folder: &Path,
    now: f64,
    remove: Option<Uuid>,
    add: Option<Saved>,
) -> StorageResult<Vec<Saved>> {
    let path = folder.join("assistant-answers.json");
    let mut items = store::read::<Vec<Saved>>(&path)?.unwrap_or_default();
    let old = items.len();
    items.retain(|s| {
        Some(s.exchange.id) != remove
            && matches!(s.days, 7 | 30)
            && s.saved <= now
            && now - s.saved < f64::from(s.days) * 86400.
    });
    let changed = items.len() != old || add.is_some();
    if let Some(item) = add {
        items.retain(|s| s.exchange.id != item.exchange.id);
        items.insert(0, item);
    }
    items.truncate(20);
    if changed {
        store::write(&path, &items)?;
    }
    Ok(items)
}

#[derive(Clone, Copy)]
enum Action {
    Store,
    Open,
    Note,
    Knowledge,
    ShowSources,
    ReadMaterial { index: usize, copy: bool },
    ReadReference { index: usize, copy: bool },
    Locate { index: usize, copy: bool },
}

impl Desktop {
    fn answer_scope(&self) -> Value {
        json!({"session":self.session,"provider":self.settings.assistant_provider,
            "model":self.settings.assistant_model,"localPort":self.settings.local_ports.get(&self.settings.assistant_provider),
            "history":self.settings.assistant_history,"references":self.settings.assistant_references})
    }

    fn edit_bookmarks(
        &mut self,
        remove: Option<Uuid>,
        save: Option<Answer>,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self.assistant.folder.as_ref() else {
            return;
        };
        let now = store::now();
        let add = save.map(|exchange| Saved {
            exchange,
            saved: now,
            days: if self.assistant.saved.week { 7 } else { 30 },
        });
        let result = update(folder, now, remove, add);
        if let Some(items) = self.result(result, cx) {
            let state = &mut self.assistant.saved;
            state.items = items;
            if remove.is_some() && state.current.as_ref().map(|a| a.id) == remove {
                state.clear_sources();
                state.current = None;
                state.follow = false;
                self.assistant.result = None;
            }
            if state.filter.is_none() {
                let query = field("", cx);
                let changes = cx.subscribe(&query, |_, _, _: &TextChanged, cx| cx.notify());
                state.filter = Some((query, changes));
            }
            state.follow = false;
            state.open = true;
        }
        cx.notify();
    }

    fn use_bookmark(&mut self, id: Uuid, action: Action, cx: &mut Context<Self>) {
        let Some(folder) = self.assistant.folder.clone() else {
            return;
        };
        let state = &self.assistant.saved;
        if state.checking.is_some() || self.assistant.busy {
            return;
        }
        let item = match action {
            Action::Open => state
                .items
                .iter()
                .find(|s| {
                    s.exchange.id == id && store::now() < s.saved + f64::from(s.days) * 86400.
                })
                .map(|s| &s.exchange),
            _ => state.current.as_ref().filter(|a| a.id == id),
        };
        let Some(answer) = item.cloned() else { return };
        let scope = self.answer_scope();
        let campaign = self.active;
        let request = Uuid::new_v4();
        self.assistant.saved.checking = Some(request);
        let job = self.runtime.spawn_blocking(move || {
            let ok = answer.check(&folder, &scope).is_ok();
            (folder, scope, answer, ok)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.ok();
            let _ = this.update(cx, |app, cx| {
                if app.assistant.saved.checking != Some(request) {
                    return;
                }
                let Some((folder, scope, answer, ok)) = result else {
                    app.assistant.saved.checking = None;
                    cx.notify();
                    return;
                };
                if Some(&folder) != app.assistant.folder.as_ref() {
                    return;
                }
                app.assistant.saved.checking = None;
                if !ok || scope != app.answer_scope() || campaign != app.active {
                    let message = tr(
                        "Check the original session, model, sharing settings and source access.",
                    );
                    app.error = Some(message.into());
                } else {
                    match action {
                        Action::Store => app.edit_bookmarks(None, Some(answer), cx),
                        Action::Open => {
                            app.assistant.result = Some(field(answer.answer.clone(), cx));
                            app.assistant.tools.clear();
                            app.assistant.saved.clear_sources();
                            app.assistant.saved.current = Some(answer);
                            app.assistant.saved.open = false;
                            app.assistant.saved.follow = false;
                        }
                        Action::Note | Action::Knowledge => {
                            app.draft_answer(&answer, matches!(action, Action::Knowledge), cx)
                        }
                        Action::ReadReference { index, copy } => {
                            if let Some(citation) = answer.reference(&app.references, index) {
                                if copy {
                                    app.copy_reference_link(&citation, cx);
                                } else {
                                    app.open_knowledge(cx);
                                    app.knowledge_references();
                                    app.show_reference(&citation, cx);
                                }
                            } else {
                                app.error = Some(tr("Source unavailable").into());
                            }
                        }
                        Action::ShowSources => app.show_answer_sources(&answer, cx),
                        Action::ReadMaterial { index, copy } => app.visit_answer_material(
                            answer.material_citations.get(index),
                            copy,
                            cx,
                        ),
                        Action::Locate { index, copy } => {
                            if let Some(&(session, line)) = answer.citations.get(index)
                                && app.answer_entry(session, line).is_some()
                            {
                                if copy {
                                    app.copy_answer_link(session, line, cx);
                                } else {
                                    app.jump_to_entry(line, cx);
                                }
                            } else {
                                app.error = Some(tr("Source unavailable").into());
                            }
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(in crate::ui) fn answer_entry(
        &self,
        session: Uuid,
        id: Uuid,
    ) -> Option<std::borrow::Cow<'_, Line>> {
        let data = self.transcript.as_ref()?;
        if data.binned.contains(&id) || !data.sessions.iter().any(|s| s.id == session) {
            return None;
        }
        self.line(id).filter(|r| r.session == session && r.id == id)
    }

    fn citation_label(&self, session: Uuid, id: Uuid) -> Option<String> {
        let data = self.transcript.as_ref()?;
        let row = data.header(*self.timeline.by_id.get(&id)?)?;
        if data.binned.contains(&id) || row.id != id || row.session != session {
            return None;
        }
        let name = data.sessions.iter().find(|s| s.id == session)?.label();
        Some(format!("{} · {name}", store::clock(row.time)))
    }

    fn show_answer_sources(&mut self, answer: &Answer, cx: &mut Context<Self>) {
        if self
            .assistant
            .saved
            .current
            .as_ref()
            .is_some_and(|a| a.id == answer.id)
        {
            // Resolve each section once on expansion, never on each frame.
            // Opening, copying or drafting still requires a full current check.
            let labels = (0..answer.reference_count())
                .map(|i| {
                    let citation = answer.reference(&self.references, i)?;
                    let (doc, section) = self.references.get(&citation)?;
                    Some((
                        format!("{} · {}", doc.title, section.heading),
                        self.reference_linkable(&citation),
                    ))
                })
                .collect();
            self.assistant.saved.references = labels;
            self.assistant.saved.materials =
                self.answer_material_titles(&answer.material_citations, cx);
            self.assistant.saved.sources = Some((answer.id, self.answer_book_generation()));
        }
    }

    pub(super) fn saved_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        tool_button("open-answers", "history.svg", tr("Saved answers")).on_click(cx.listener(
            |app, _, _, cx| {
                if app.assistant.saved.open {
                    app.assistant.saved.open = false;
                    cx.notify();
                } else {
                    app.edit_bookmarks(None, None, cx);
                }
            },
        ))
    }

    pub(super) fn saved_view(&self, cx: &Context<Self>) -> Option<Div> {
        let state = &self.assistant.saved;
        if state.checking.is_some() {
            return Some(label(tr("Working…")));
        }
        if self.assistant.busy {
            return None;
        }
        let mut body = div().flex_none().flex().flex_col().gap_1();
        if state.open {
            let field = &state.filter.as_ref()?.0;
            let query = field.read(cx).as_str().trim().to_lowercase();
            body = body
                .child(heading(tr("Saved answers")))
                .child(
                    label(tr(
                        "Private to this campaign. Keeps up to 20 answers on this device.",
                    ))
                    .whitespace_normal(),
                )
                .child(input("find-answers", field, "Search"));
            for (i, saved) in state.items.iter().enumerate() {
                let a = &saved.exchange;
                if !a.question.to_lowercase().contains(&query)
                    && !a.answer.to_lowercase().contains(&query)
                {
                    continue;
                }
                let id = a.id;
                let title = format!("{} · {}", store::day(saved.saved), a.question);
                let row = div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        button(("answer", i), title)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.use_bookmark(id, Action::Open, cx)
                            })),
                    )
                    .child(
                        tool_button(("remove-answer", i), "remove.svg", tr("Remove")).on_click(
                            cx.listener(move |app, _, _, cx| {
                                app.edit_bookmarks(Some(id), None, cx)
                            }),
                        ),
                    );
                let expires = store::day(saved.saved + f64::from(saved.days) * 86400.);
                body = body.child(row).child(label(crate::i18n::tr_format!(
                    "Expires {}",
                    [],
                    expires
                )));
            }
            return Some(body);
        }
        let current = state.current.as_ref()?;
        let id = current.id;
        let mut row = div().flex().items_center().gap_1().flex_wrap().child(
            tool_button(
                "draft-answer",
                "note.svg",
                tr("Save as a private note draft"),
            )
            .on_click(cx.listener(move |app, _, _, cx| app.use_bookmark(id, Action::Note, cx))),
        );
        row = row.child(
            tool_button(
                "draft-knowledge-answer",
                "knowledge.svg",
                tr("Save as an unverified Knowledge draft"),
            )
            .on_click(
                cx.listener(move |app, _, _, cx| app.use_bookmark(id, Action::Knowledge, cx)),
            ),
        );
        if !state.items.iter().any(|s| s.exchange.id == id) {
            row = row
                .child(button("save-answer", tr("Save answer")).on_click(
                    cx.listener(move |app, _, _, cx| app.use_bookmark(id, Action::Store, cx)),
                ))
                .child(
                    button(
                        "keep-answer",
                        if state.week {
                            tr("7 days")
                        } else {
                            tr("30 days")
                        },
                    )
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.assistant.saved.week = !app.assistant.saved.week;
                        cx.notify();
                    })),
                );
        }
        if state.follow || current.can_continue(&self.answer_scope()) {
            row = row.child(
                button(
                    "follow-answer",
                    if state.follow {
                        tr("New question")
                    } else {
                        tr("Follow up")
                    },
                )
                .on_click(cx.listener(|app, _, window, cx| {
                    app.assistant.saved.follow = !app.assistant.saved.follow;
                    if app.assistant.prompt.read(cx).as_str().trim()
                        == app
                            .assistant
                            .saved
                            .current
                            .as_ref()
                            .map_or("", |a| &a.question)
                    {
                        app.assistant
                            .prompt
                            .update(cx, |text, cx| text.emplace("", cx));
                    }
                    window.focus(&app.assistant.prompt.focus_handle(cx), cx);
                    cx.notify();
                })),
            );
        }
        body = body
            .child(row)
            .child(label(current.question.clone()).whitespace_normal());
        let count =
            current.citations.len() + current.material_citations.len() + current.reference_count();
        if count > 0 {
            let open = state.sources.is_some_and(|(answer, generation)| {
                answer == id
                    && (current.material_citations.is_empty()
                        || generation == self.answer_book_generation())
            });
            body = body.child(
                button(
                    "assistant-evidence",
                    format!("{} · {}", tr("Sources"), count),
                )
                .aria_expanded(open)
                .self_start()
                .on_click(cx.listener(move |app, _, _, cx| {
                    if open {
                        app.assistant.saved.clear_sources();
                        cx.notify();
                    } else {
                        app.use_bookmark(id, Action::ShowSources, cx);
                    }
                })),
            );
            if open {
                for (index, source) in state.references.iter().enumerate() {
                    let n = index + 1;
                    let Some((title, copyable)) = source else {
                        body = body.child(label(format!("[R{n}] {}", tr("Source unavailable"))));
                        continue;
                    };
                    let title = format!("[R{n}] {title}");
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                button(("answer-reference", index), title.clone())
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .aria_label(title)
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.use_bookmark(
                                            id,
                                            Action::ReadReference { index, copy: false },
                                            cx,
                                        )
                                    })),
                            )
                            .when(*copyable, |r| {
                                r.child(
                                    tool_button(
                                        ("reference-copy", index),
                                        "link.svg",
                                        tr("Copy link"),
                                    )
                                    .on_click(cx.listener(
                                        move |app, _, _, cx| {
                                            app.use_bookmark(
                                                id,
                                                Action::ReadReference { index, copy: true },
                                                cx,
                                            )
                                        },
                                    )),
                                )
                            }),
                    );
                }
                for index in 0..current.material_citations.len() {
                    let n = index + 1;
                    let Some(source) = state.materials.get(index).and_then(Option::as_ref) else {
                        body = body.child(label(format!("[M{n}] {}", tr("Source unavailable"))));
                        continue;
                    };
                    let title = format!("[M{n}] {source}");
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                button(("answer-material", index), title.clone())
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .aria_label(title)
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.use_bookmark(
                                            id,
                                            Action::ReadMaterial { index, copy: false },
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                tool_button(
                                    ("answer-material-copy", index),
                                    "link.svg",
                                    tr("Copy link"),
                                )
                                .on_click(cx.listener(
                                    move |app, _, _, cx| {
                                        app.use_bookmark(
                                            id,
                                            Action::ReadMaterial { index, copy: true },
                                            cx,
                                        )
                                    },
                                )),
                            ),
                    );
                }
                for (index, &(session, line)) in current.citations.iter().enumerate() {
                    let number = index + 1;
                    let Some(title) = self.citation_label(session, line) else {
                        body =
                            body.child(label(format!("[{number}] {}", tr("Source unavailable"))));
                        continue;
                    };
                    body = body.child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                button(("answer-jump", index), format!("[{number}] {title}"))
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.use_bookmark(
                                            id,
                                            Action::Locate { index, copy: false },
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                tool_button(("answer-copy", index), "link.svg", tr("Copy link"))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.use_bookmark(
                                            id,
                                            Action::Locate { index, copy: true },
                                            cx,
                                        )
                                    })),
                            ),
                    );
                }
            }
        }
        Some(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bookmarks_are_private_bounded_and_expire_on_read() -> StorageResult<()> {
        let local = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        let mut id = Uuid::nil();
        for i in 0..22 {
            id = Uuid::new_v4();
            let answer = serde_json::from_value(
                json!({"id":id,"question":"Q","answer":"A","provenance":[],"scope":{}}),
            )?;
            update(
                local.path(),
                10.,
                None,
                Some(Saved {
                    exchange: answer,
                    days: if i == 21 { 30 } else { 7 },
                    saved: 10.,
                }),
            )?;
        }
        assert!(update(other.path(), 10., None, None)?.is_empty());
        assert_eq!(update(local.path(), 10., None, None)?.len(), 20);
        let after = 10. + 86400. * 7.;
        let remaining = update(local.path(), after, None, None)?;
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].exchange.id, id);
        assert!(update(local.path(), after, Some(id), None)?.is_empty());
        assert!(update(local.path(), after, None, None)?.is_empty());
        Ok(())
    }
}
