//! A foreground-only view. The server owns resumable work. No result goes
//! to the phone's transcript cache, clipboard or private journal.
use super::*;
use crate::knowledge::{action, row};
use quill_sync::intelligence::{Command, Decision, History, Review, TAGS};
use std::sync::mpsc::{Receiver, TryRecvError};

#[derive(Default)]
pub(super) struct Panel {
    review: Review,
    question: String,
    input: Option<u64>,
    editing: Option<(uuid::Uuid, usize, bool)>,
    invalid: bool,
    waiting: Option<Receiver<History>>,
    progress: Option<Receiver<History>>,
}

impl Reader {
    pub(super) fn open_intelligence(&mut self) {
        if self.remote && self.page == Page::Review && self.state.intelligence_version().is_some() {
            self.intelligence = Some(Panel::default());
            self.request_intelligence(Command::refresh());
        }
    }
    fn request_intelligence(&mut self, command: Command) {
        let (Some(session), Some(version), Some(client), Some(panel)) = (
            self.state.session.as_ref(),
            self.state.intelligence_version(),
            &self.client,
            &mut self.intelligence,
        ) else {
            return;
        };
        if panel.waiting.is_none() && self.remote && self.page == Page::Review {
            panel.progress = None;
            panel.input = None;
            panel.editing = None;
            panel.invalid = false;
            panel.waiting = Some(client.intelligence(
                self.state.account_id.clone(),
                session.clone(),
                version,
                command,
            ));
        }
    }
    fn submit_intelligence(&mut self) {
        let Some(panel) = &mut self.intelligence else {
            return;
        };
        if let Some(command) = panel
            .review
            .history
            .as_ref()
            .and_then(|h| h.start(&panel.review.options, &panel.question))
        {
            panel.review.select(None);
            self.request_intelligence(command);
        }
    }
    fn ask_intelligence(&mut self) {
        #[cfg(target_os = "android")]
        if let Some(panel) = &mut self.intelligence {
            let token = uuid::Uuid::new_v4().as_u128() as u64;
            if android::edit(token, tr("Ask a question"), &panel.question, true) {
                panel.input = Some(token)
            }
        }
    }
    fn edit_proposal(&mut self, id: uuid::Uuid, index: usize, title: bool) {
        #[cfg(target_os = "android")]
        if let Some(panel) = &mut self.intelligence
            && let Some(draft) = panel
                .review
                .run()
                .filter(|r| r.id == id)
                .and_then(|r| r.drafts.get(index))
        {
            let token = uuid::Uuid::new_v4().as_u128() as u64;
            let (hint, value) = if title {
                (tr("Title"), &draft.title)
            } else {
                (tr("Text"), &draft.text)
            };
            if android::edit(token, hint, value, !title) {
                panel.input = Some(token);
                panel.editing = Some((id, index, title));
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = (id, index, title);
    }
    pub(super) fn accept_question(&mut self, token: u64, text: Option<&str>) -> bool {
        let Some(panel) = self
            .intelligence
            .as_mut()
            .filter(|p| p.input == Some(token))
        else {
            return false;
        };
        panel.input = None;
        panel.invalid = false;
        if let Some((id, i, title)) = panel.editing.take() {
            if panel.review.selected == Some(id)
                && panel.review.index == i
                && let Some(text) = text
            {
                panel.invalid = !panel.review.history.as_mut().is_some_and(|history| {
                    history.edit(id, i, title.then_some(text), (!title).then_some(text))
                });
            }
            return true;
        }
        if let Some(text) = text {
            panel.question = text.trim().to_owned();
        }
        true
    }
    pub(super) fn poll_intelligence(&mut self) -> bool {
        let Some(panel) = &mut self.intelligence else {
            return false;
        };
        // A manual action drops the background receiver. Never repaint a
        // loading screen or replace edits while a progress check is running.
        if panel.waiting.is_none() {
            if panel.input.is_some()
                || panel.editing.is_some()
                || !self.remote
                || self.page != Page::Review
                || !panel.review.progress_due(std::time::Instant::now())
            {
                panel.progress = None;
                return false;
            }
            if panel.progress.is_none() {
                if let (Some(session), Some(version), Some(client)) = (
                    self.state.session.as_ref(),
                    self.state.intelligence_version(),
                    &self.client,
                ) {
                    panel.progress = Some(client.intelligence(
                        self.state.account_id.clone(),
                        session.clone(),
                        version,
                        Command::refresh(),
                    ));
                }
                return false;
            }
        }
        let Some(wait) = panel.waiting.as_ref().or(panel.progress.as_ref()) else {
            return false;
        };
        let changed = match wait.try_recv() {
            Ok(history) if Some(history.version) == self.state.intelligence_version() => {
                if panel.progress.is_some() {
                    panel.review.progress_changed(history)
                } else {
                    panel.review.received(history);
                    true
                }
            }
            Err(TryRecvError::Empty) => return false,
            _ => {
                panel.review.history = None;
                true
            }
        };
        panel.waiting = None;
        panel.progress = None;
        changed
    }
    fn configure_review(&mut self, change: impl FnOnce(&mut Review)) {
        if let Some(p) = &mut self.intelligence
            && p.waiting.is_none()
        {
            change(&mut p.review)
        }
    }
    pub(super) fn intelligence_view(&self, cx: &Context<Self>) -> Option<Div> {
        let panel = self.intelligence.as_ref()?;
        let review = &panel.review;
        let view = div().flex().flex_col().flex_1().min_h_0().child(
            row()
                .px_3()
                .py_1()
                .child(label(tr("Campaign intelligence")).flex_1())
                .child(Self::refresh_button("reload-runs", cx, |r| {
                    r.request_intelligence(Command::refresh())
                }))
                .child(
                    action("close-runs", "×", false, cx, |r| r.intelligence = None)
                        .aria_label(tr("Close")),
                ),
        );
        if panel.waiting.is_some() {
            return Some(view.child(label(tr("Loading…")).px_3()));
        }
        let Some(history) = &review.history else {
            return Some(
                view.child(label(tr("Review unavailable. Refresh before trying again.")).px_3()),
            );
        };
        let scroll = div()
            .id("server-runs")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .pb_3();
        let mut body = div().flex().flex_col().gap_2().flex_none();
        let mut destinations = row();
        for (i, (location, remaining)) in history.destinations().enumerate() {
            let name = tr(location.label());
            let title = remaining.map_or_else(|| name.to_owned(), |n| format!("{name} · {n} B"));
            let selected = review.options.location == location;
            destinations = destinations.child(
                action(("review-location", i), title, selected, cx, move |r| {
                    r.configure_review(|v| v.options.location = location)
                })
                .aria_selected(selected),
            );
        }
        let mut filters = row();
        for (i, (_, name)) in TAGS.iter().enumerate() {
            let selected = review.options.included[i];
            filters = filters.child(
                action(("run-tag", i), tr(name), selected, cx, move |r| {
                    r.configure_review(|v| v.options.included[i] = !selected)
                })
                .aria_selected(selected),
            )
        }
        body = body
            .child(destinations)
            .child(label(tr("Classification")))
            .child(filters);
        let asking = !panel.question.is_empty();
        body = body.child(
            row()
                .child(action(
                    "review-question",
                    tr("Ask a question"),
                    false,
                    cx,
                    Self::ask_intelligence,
                ))
                .when(asking, |b| {
                    b.child(
                        action("clear-question", "×", false, cx, |r| {
                            if let Some(p) = &mut r.intelligence {
                                p.question.clear();
                                p.review.options.previous = false
                            }
                        })
                        .aria_label(tr("Clear")),
                    )
                }),
        );
        if asking {
            let previous = review.options.previous;
            body = body.child(label(panel.question.clone())).child(
                action(
                    "other-sessions",
                    tr("Include other sessions"),
                    previous,
                    cx,
                    move |r| r.configure_review(|v| v.options.previous = !previous),
                )
                .aria_selected(previous),
            )
        }
        body = body.child(label(tr(
            "Send selected server dialogue to the chosen worker. No local files or audio.",
        )));
        if review.options.included.contains(&true) {
            body = body.child(action(
                "start-review",
                if asking {
                    tr("Send question")
                } else {
                    tr("Review session")
                },
                true,
                cx,
                Self::submit_intelligence,
            ));
        }
        for (index, run) in history.runs.iter().enumerate() {
            let id = run.id;
            let title = if run.question.is_empty() {
                tr("Session recap")
            } else {
                &run.question
            };
            let name = format!(
                "{} · {}/{} · {}",
                tr(run.label()),
                run.completed,
                run.total,
                title
            );
            body = body.child(action(
                ("review-run", index),
                name,
                review.selected == Some(id),
                cx,
                move |r| r.configure_review(|v| v.select(Some(id))),
            ));
        }
        if let Some(run) = review.run() {
            let id = run.id;
            let decision = |key: &'static str, icon: &'static str, title: &'static str, choice| {
                history.decide(id, choice).map(|_| {
                    action(key, icon, false, cx, move |r| {
                        if let Some(command) = r
                            .intelligence
                            .as_ref()
                            .and_then(|p| p.review.history.as_ref()?.decide(id, choice))
                        {
                            r.request_intelligence(command);
                        }
                    })
                    .aria_label(title)
                })
            };
            body = body.child(
                row()
                    .child(label(tr(run.location.label())).flex_1())
                    .children(decision(
                        "cancel-review",
                        "■",
                        tr("Cancel"),
                        Decision::Cancel,
                    ))
                    .children(decision("retry-review", "↻", tr("Retry"), Decision::Retry)),
            );
            let i = review.index;
            if let Some(draft) = run.drafts.get(i) {
                let count = run.drafts.len();
                let mut nav = row()
                    .child(label(format!("{} / {count} · {}", i + 1, tr(draft.label()))).flex_1());
                for (key, glyph, name, to) in [
                    ("prev-draft", "‹", tr("Previous"), i.checked_sub(1)),
                    (
                        "next-draft",
                        "›",
                        tr("Next"),
                        (i + 1 < count).then_some(i + 1),
                    ),
                ] {
                    if let Some(to) = to {
                        nav = nav.child(
                            action(key, glyph, false, cx, move |r| {
                                r.configure_review(|v| v.index = to)
                            })
                            .aria_label(name),
                        );
                    }
                }
                body = body
                    .child(nav)
                    .child(label(draft.details(tr)))
                    .child(label(draft.title.clone()).text_color(rgb(colours().accent)))
                    .child(div().child(draft.text.clone()));
                if draft.reviewable() {
                    body = body.child(
                        row()
                            .child(action(
                                "edit-title",
                                format!("✎ {}", tr("Title")),
                                false,
                                cx,
                                move |r| r.edit_proposal(id, i, true),
                            ))
                            .child(action(
                                "edit-body",
                                format!("✎ {}", tr("Text")),
                                false,
                                cx,
                                move |r| r.edit_proposal(id, i, false),
                            )),
                    );
                    if panel.invalid {
                        body = body.child(label(tr("Check the title and text size.")))
                    }
                }
                let mut sources = row();
                for (n, source) in draft.sources.iter().enumerate() {
                    if let Some(excerpt) = run.prior_excerpts.get(source) {
                        body = body.child(
                            label(format!("{} · {excerpt}", tr("Other session")))
                                .whitespace_normal(),
                        );
                        continue;
                    }
                    let source = source.to_string();
                    if let Some(entry) = self.state.lines.iter().find(|entry| entry.id == source) {
                        sources = sources.child(action(
                            ("review-source", n),
                            entry.time.clone(),
                            false,
                            cx,
                            move |r| {
                                if let Some(index) =
                                    r.state.lines.iter().position(|entry| entry.id == source)
                                {
                                    r.reveal(index)
                                }
                            },
                        ));
                    } else {
                        sources = sources.child(label(tr("Unavailable")))
                    }
                }
                body = body.child(label(tr("Source transcript"))).child(sources);
                if let Some(approve) =
                    decision("approve-draft", "✓", tr("Approve"), Decision::Approve(i))
                {
                    body = body.child(
                        row()
                            .child(label(tr(draft.save_label())).whitespace_normal().flex_1())
                            .child(approve)
                            .children(decision(
                                "reject-draft",
                                "×",
                                tr("Reject"),
                                Decision::Reject(i),
                            )),
                    );
                }
            }
        }
        Some(view.child(scroll.child(body)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_session_cannot_run_inference_or_receive_late_questions() {
        let mut r = crate::tests::live();
        r.goto(Page::Review);
        r.open_intelligence();
        assert!(r.intelligence.is_none());
        r.intelligence = Some(Panel {
            input: Some(23),
            ..Default::default()
        });
        assert!(!r.accept_question(24, Some("Stale")));
        assert!(r.back());
        assert!(!r.accept_question(23, Some("Discarded")));
        assert_eq!(r.page, Page::Review);
    }
}
