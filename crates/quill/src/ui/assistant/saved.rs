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
    pub checking: bool,
    filter: Option<(Field, Subscription)>,
    items: Vec<Saved>,
    week: bool,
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
    Draft,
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
        if state.checking || self.assistant.busy {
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
        self.assistant.saved.checking = true;
        let job = self.runtime.spawn_blocking(move || {
            let ok = answer.check(&folder, &scope).is_ok();
            (folder, scope, answer, ok)
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.ok();
            let _ = this.update(cx, |app, cx| {
                if !app.assistant.saved.checking {
                    return;
                }
                let Some((folder, scope, answer, ok)) = result else {
                    app.assistant.saved.checking = false;
                    cx.notify();
                    return;
                };
                if Some(&folder) != app.assistant.folder.as_ref() {
                    return;
                }
                app.assistant.saved.checking = false;
                if !ok || scope != app.answer_scope() {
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
                            app.assistant.saved.current = Some(answer);
                            app.assistant.saved.open = false;
                            app.assistant.saved.follow = false;
                        }
                        Action::Draft => app.draft_answer(&answer, cx),
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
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
        if state.checking {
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
                body = body.child(row);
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
            .on_click(cx.listener(move |app, _, _, cx| app.use_bookmark(id, Action::Draft, cx))),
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
        Some(
            body.child(row)
                .child(label(current.question.clone()).whitespace_normal()),
        )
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
