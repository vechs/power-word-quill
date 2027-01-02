//! Use the server's existing transcript. Do not consult local entries to build
//! a prompt. Even citations are offered only for matching visible rows.
use super::*;
use quill_sync::intelligence::{Command, Decision, Review, TAGS};
use std::sync::atomic::AtomicBool;

#[derive(Clone)]
struct Target {
    workspace: Uuid,
    campaign: Uuid,
    session: Uuid,
    stop: Arc<AtomicBool>,
}
impl Target {
    fn matches(&self, other: &Self) -> bool {
        self.workspace == other.workspace
            && self.campaign == other.campaign
            && self.session == other.session
            && Arc::ptr_eq(&self.stop, &other.stop)
    }
}
pub(super) struct Panel {
    target: Target,
    question: Field,
    edit: Option<(Uuid, usize, Field, Field)>,
    _changes: gpui::Subscription,
    review: Review,
    waiting: Option<Uuid>,
    progress: Option<Uuid>,
}
#[derive(Clone, Copy)]
enum Intent {
    Refresh,
    Poll,
    Start,
    Decide(Uuid, Decision),
}
impl Chapters {
    pub(in crate::ui) fn writing_online(&self, cx: &Context<Desktop>) -> bool {
        self.intelligence.as_ref().is_some_and(|p| {
            p.edit.is_some()
                || p.waiting.is_some()
                || !p.question.read(cx).as_str().trim().is_empty()
        })
    }
}

impl Desktop {
    fn intelligence_target(&self) -> Option<(Target, crate::server::Api, String)> {
        let campaign = self.active?;
        let session = self.session?;
        if self.live.as_ref().is_some_and(|live| live.id == session) {
            return None;
        }
        let (url, w, stop) =
            self.server
                .material_link(&self.settings.root, campaign, self.materials.selection)?;
        let api = self.server.client_for(url, &stop)?;
        Some((
            Target {
                workspace: w.id,
                campaign,
                session,
                stop,
            },
            api,
            w.name.clone(),
        ))
    }

    pub(in crate::ui) fn poll_intelligence(&mut self, cx: &mut Context<Self>) {
        let Some(panel) = &self.chapters.intelligence else {
            return;
        };
        if panel.waiting.is_some()
            || panel.progress.is_some()
            || panel.edit.is_some()
            || self.dialog.is_some()
            || self.searching_campaign()
            || !(self.knowledge_tool(Page::Curate)
                || self.workspace == Workspace::Sessions
                    && self.review_queue.is_none()
                    && self.nav.tools
                    && !self.assistant.open
                    && self.inspector == Page::Curate)
            || !panel.review.progress_due(Instant::now())
        {
            return;
        }
        self.request_intelligence(Intent::Poll, cx);
    }

    fn request_intelligence(&mut self, intent: Intent, cx: &mut Context<Self>) {
        let Some((target, api, _)) = self.intelligence_target() else {
            return;
        };
        if self
            .chapters
            .intelligence
            .as_ref()
            .is_none_or(|p| !p.target.matches(&target))
        {
            if !matches!(intent, Intent::Refresh) {
                return;
            }
            let question = field("", cx);
            let changes = cx.subscribe(&question, |_, _, _: &TextChanged, cx| cx.notify());
            self.chapters.intelligence = Some(Panel {
                target: target.clone(),
                question,
                edit: None,
                _changes: changes,
                review: Review::default(),
                waiting: None,
                progress: None,
            });
        }
        let Some(panel) = &mut self.chapters.intelligence else {
            return;
        };
        if panel.waiting.is_some() {
            return;
        }
        if let Intent::Decide(id, Decision::Approve(i)) = intent
            && let Some((_, _, title, text)) = panel
                .edit
                .as_ref()
                .filter(|(run, index, _, _)| *run == id && *index == i)
            && !panel.review.history.as_mut().is_some_and(|history| {
                history.edit(
                    id,
                    i,
                    Some(title.read(cx).as_str()),
                    Some(text.read(cx).as_str()),
                )
            })
        {
            self.error = Some(tr("Check the title and text size.").into());
            cx.notify();
            return;
        }
        let command = match intent {
            Intent::Refresh | Intent::Poll => Some(Command::refresh()),
            Intent::Start => {
                panel.review.select(None);
                panel.review.history.as_ref().and_then(|history| {
                    history.start(&panel.review.options, panel.question.read(cx).as_str())
                })
            }
            Intent::Decide(id, decision) => panel
                .review
                .history
                .as_ref()
                .and_then(|history| history.decide(id, decision)),
        };
        let Some(command) = command else { return };
        let request = Uuid::new_v4();
        let passive = matches!(intent, Intent::Poll);
        // Keep the visible review interactive. A manual action supersedes this read.
        if passive {
            panel.progress = Some(request);
        } else {
            panel.progress = None;
            panel.edit = None;
            panel.waiting = Some(request);
            cx.notify();
        }
        let task = self.runtime.spawn_blocking(move || {
            api.intelligence(target.workspace, target.campaign, target.session, &command)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await.ok().and_then(Result::ok);
            let _ = this.update(cx, |app, cx| {
                let same = app
                    .intelligence_target()
                    .is_some_and(|(now, _, _)| now.matches(&target));
                let Some(panel) = app
                    .chapters
                    .intelligence
                    .as_mut()
                    .filter(|p| p.waiting == Some(request) || p.progress == Some(request))
                else {
                    return;
                };
                if !same {
                    app.chapters.intelligence = None;
                    return;
                }
                panel.waiting = None;
                panel.progress = None;
                if passive && result.is_some() && panel.edit.is_some() {
                    return;
                }
                if let Some(history) = result {
                    if passive {
                        if !panel.review.progress_changed(history) {
                            return;
                        }
                    } else {
                        panel.review.received(history);
                    }
                } else {
                    panel.review.history = None;
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn server_intelligence(&self, cx: &Context<Self>) -> Option<Div> {
        let (target, _, name) = self.intelligence_target()?;
        let state = self
            .chapters
            .intelligence
            .as_ref()
            .filter(|p| p.target.matches(&target));
        let mut body = div().flex().flex_col().flex_none().gap_2();
        let Some(panel) = state else {
            return Some(body.child(
                button("open-intelligence", tr("Campaign intelligence")).on_click(
                    cx.listener(|app, _, _, cx| app.request_intelligence(Intent::Refresh, cx)),
                ),
            ));
        };
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    label(format!("{} · {name}", tr("Server copy")))
                        .flex_1()
                        .whitespace_normal(),
                )
                .child(refresh_button("refresh-intelligence").on_click(
                    cx.listener(|app, _, _, cx| app.request_intelligence(Intent::Refresh, cx)),
                ))
                .child(
                    named_tool("close-intelligence", quill_design::tools::Tool::Close).on_click(
                        cx.listener(|app, _, _, cx| {
                            app.chapters.intelligence = None;
                            cx.notify()
                        }),
                    ),
                ),
        );
        if panel.waiting.is_some() {
            return Some(body.child(label(tr("Loading…"))));
        }
        let review = &panel.review;
        let Some(history) = &review.history else {
            return Some(body.child(
                label(tr("Review unavailable. Refresh before trying again.")).whitespace_normal(),
            ));
        };
        let mut destinations = div().flex().flex_wrap().gap_1();
        for (i, (location, remaining)) in history.destinations().enumerate() {
            let name = tr(location.label());
            let title = remaining.map_or_else(|| name.to_owned(), |n| format!("{name} · {n} B"));
            destinations = destinations.child(
                library::choice(
                    ("intelligence-location", i),
                    title,
                    location == review.options.location,
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    if let Some(panel) = &mut app.chapters.intelligence {
                        panel.review.options.location = location;
                        cx.notify()
                    }
                })),
            );
        }
        let mut tags = div().flex().flex_wrap().gap_1();
        for (i, (_, title)) in TAGS.iter().enumerate() {
            let selected = review.options.included[i];
            tags = tags.child(
                library::choice(("intelligence-tag", i), tr(title), selected)
                    .aria_toggled(selected.into())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(panel) = &mut app.chapters.intelligence {
                            panel.review.options.included[i] = !selected;
                            cx.notify()
                        }
                    })),
            );
        }
        let asking = !panel.question.read(cx).as_str().trim().is_empty();
        let previous = review.options.previous;
        body = body
            .child(destinations)
            .child(label(tr("Classification")))
            .child(tags)
            .child(fields::input(
                "review-question",
                &panel.question,
                tr("Ask a question or leave blank for a recap"),
            ))
            .when(asking, |b| {
                b.child(
                    library::choice(
                        "intelligence-previous",
                        tr("Include other sessions"),
                        previous,
                    )
                    .aria_toggled(previous.into())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(panel) = &mut app.chapters.intelligence {
                            panel.review.options.previous = !previous;
                            cx.notify()
                        }
                    })),
                )
            })
            .child(
                label(tr(
                    "Send selected server dialogue to the chosen worker. No local files or audio.",
                ))
                .whitespace_normal(),
            )
            .when(review.options.included.contains(&true), |b| {
                b.child(
                    button(
                        "start-intelligence",
                        if asking {
                            tr("Send question")
                        } else {
                            tr("Review session")
                        },
                    )
                    .bg(color(ACCENT))
                    .text_color(color(BACKGROUND))
                    .on_click(
                        cx.listener(|app, _, _, cx| app.request_intelligence(Intent::Start, cx)),
                    ),
                )
            });
        for (i, run) in history.runs.iter().enumerate() {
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
            body = body.child(
                library::choice(("intelligence-run", i), name, Some(id) == review.selected)
                    .truncate()
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(panel) = &mut app.chapters.intelligence {
                            panel.review.select(Some(id));
                            cx.notify()
                        }
                    })),
            );
        }
        let Some(run) = review.run() else {
            return Some(body);
        };
        let id = run.id;
        let decision = |key, icon, title, choice| {
            history.decide(id, choice).map(|_| {
                tool_button(key, icon, title).on_click(cx.listener(move |app, _, _, cx| {
                    app.request_intelligence(Intent::Decide(id, choice), cx)
                }))
            })
        };
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(label(tr(run.location.label())).flex_1())
                .children(decision(
                    "cancel-review",
                    "close.svg",
                    tr("Cancel"),
                    Decision::Cancel,
                ))
                .children(decision(
                    "retry-review",
                    "refresh.svg",
                    tr("Retry"),
                    Decision::Retry,
                )),
        );
        let i = review.index;
        let Some(draft) = run.drafts.get(i) else {
            return Some(body);
        };
        let count = run.drafts.len();
        let mut nav = div()
            .flex()
            .items_center()
            .gap_1()
            .child(label(format!("{} / {count} · {}", i + 1, tr(draft.label()))).flex_1());
        for (key, icon, name, to) in [
            (
                "prev-proposal",
                "previous.svg",
                tr("Previous"),
                i.checked_sub(1),
            ),
            (
                "next-proposal",
                "next.svg",
                tr("Next"),
                (i + 1 < count).then_some(i + 1),
            ),
        ] {
            if let Some(to) = to {
                nav = nav.child(tool_button(key, icon, name).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(panel) = &mut app.chapters.intelligence {
                            panel.review.index = to;
                            cx.notify()
                        }
                    },
                )));
            }
        }
        let editing = panel
            .edit
            .as_ref()
            .filter(|(run, index, _, _)| *run == id && *index == i);
        if draft.reviewable() && editing.is_none() {
            nav = nav.child(
                tool_button("edit-proposal", "edit.svg", tr("Edit suggestion")).on_click(
                    cx.listener(move |app, _, _, cx| {
                        if let Some(panel) = &mut app.chapters.intelligence
                            && let Some(draft) = panel
                                .review
                                .run()
                                .filter(|r| r.id == id)
                                .and_then(|r| r.drafts.get(i))
                        {
                            panel.edit = Some((
                                id,
                                i,
                                field(draft.title.clone(), cx),
                                field(draft.text.clone(), cx),
                            ));
                            cx.notify()
                        }
                    }),
                ),
            );
        }
        body = body
            .child(nav)
            .child(label(draft.details(|key| tr(key))).whitespace_normal());
        if let Some((_, _, title, text)) = editing {
            body = body
                .child(fields::input("draft-title", title, tr("Title")))
                .child(fields::field_view(text, tr("Text"), true, false))
                .child(
                    button("cancel-proposal-edit", tr("Cancel")).on_click(cx.listener(
                        |app, _, _, cx| {
                            if let Some(panel) = &mut app.chapters.intelligence {
                                panel.edit = None;
                                cx.notify()
                            }
                        },
                    )),
                );
        } else {
            body = body
                .child(
                    label(draft.title.clone())
                        .whitespace_normal()
                        .text_color(color(ACCENT)),
                )
                .child(div().whitespace_normal().child(draft.text.clone()));
        }
        let mut sources = div().flex().flex_wrap().gap_1();
        for (n, source) in draft.sources.iter().enumerate() {
            if let Some(excerpt) = run.prior_excerpts.get(source) {
                body = body.child(
                    label(format!("{} · {excerpt}", tr("Other session"))).whitespace_normal(),
                );
                continue;
            }
            if self
                .transcript
                .as_ref()
                .is_some_and(|t| !t.binned.contains(source))
                && self
                    .timeline
                    .by_id
                    .get(source)
                    .and_then(|idx| self.transcript.as_ref()?.header(*idx))
                    .is_some_and(|row| row.session == target.session)
            {
                sources =
                    sources.child(self.source_button(format!("proposal-source-{n}"), *source, cx));
            } else {
                sources = sources.child(label(tr("Unavailable")).whitespace_normal())
            }
        }
        body = body.child(label(tr("Source transcript"))).child(sources);
        if let Some(approve) = decision(
            "approve-review",
            "check.svg",
            tr("Approve"),
            Decision::Approve(i),
        ) {
            body = body.child(
                div()
                    .flex()
                    .gap_1()
                    .items_center()
                    .child(label(tr(draft.save_label())).whitespace_normal().flex_1())
                    .child(approve)
                    .children(decision(
                        "reject-review",
                        "close.svg",
                        tr("Reject"),
                        Decision::Reject(i),
                    )),
            );
        }
        Some(body)
    }
}
