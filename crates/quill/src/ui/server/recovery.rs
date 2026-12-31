//! Download a separate local archive without enabling reciprocal publication.
use super::*;
use crate::server::recovery::{Plan, Progress};
use crate::ui::storage::size;

#[derive(Default)]
pub(super) struct Recovery {
    plans: Vec<Plan>,
    audio: bool,
    loading: bool,
    transfer: Option<Arc<Progress>>,
    page: usize,
    selected: Option<usize>,
}

pub(super) fn inventory(plan: &Plan, audio: Option<bool>) -> String {
    let mut lines = Vec::new();
    for (title, count, enabled) in [
        (tr("Sessions"), Some(plan.sessions.len()), true),
        (
            tr("Audio tracks"),
            Some(plan.track_count(false)),
            audio.unwrap_or(true),
        ),
        (tr("Room tracks"), Some(plan.track_count(true)), plan.rooms),
        (tr("Documents"), Some(plan.document_count()), plan.documents),
        (
            tr("Images"),
            plan.image_count(),
            plan.documents && plan.attachments,
        ),
    ] {
        let line = match count {
            None | Some(0) => format!("{title} · {}", tr("Unavailable")),
            Some(n) if audio.is_some() && !enabled => format!("{title} · {n} · {}", tr("Excluded")),
            Some(n) => format!("{title} · {n} · {}", tr("Confirmed")),
        };
        lines.push(line);
    }
    if plan.document_count() > 0
        && let Some(counts) = plan.document_breakdown()
    {
        lines.push(
            counts
                .into_iter()
                .filter(|(_, n)| *n > 0)
                .map(|(title, n)| format!("{} · {n}", tr(title)))
                .collect::<Vec<_>>()
                .join("   "),
        );
    }
    lines.join("\n")
}

pub(super) fn backup_notice() -> Div {
    label(tr(
        "For a full backup, close PWQ and copy the entire transcript folder.",
    ))
    .whitespace_normal()
}

impl Desktop {
    pub(super) fn recovery_form(&self, mut group: Div, cx: &Context<Self>) -> Div {
        let panel = &self.server;
        let state = &panel.recovery;
        if let Some(progress) = &state.transfer {
            let Some(plan) = state.selected.and_then(|index| state.plans.get(index)) else {
                return group;
            };
            let (done, bytes) = progress.completed();
            let total = plan.recording_bytes(state.audio);
            let mut row = div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_2()
                .child(label(format!(
                    "{} · {done} / {}",
                    tr("Sessions"),
                    plan.sessions.len()
                )));
            if plan.documents {
                row = row.child(label(format!(
                    "{} · {} / {}",
                    tr("Documents"),
                    progress.documents_done(),
                    plan.document_count()
                )));
            }
            if total > 0 {
                row = row.child(label(format!(
                    "{} · {} / {}",
                    tr("Recording download"),
                    size(bytes),
                    size(total)
                )));
            }
            if progress.cancelled() {
                row = row.child(label(tr("Cancelling…")));
            } else {
                let transfer = Arc::clone(progress);
                row = row.child(
                    button("cancel-recovery", tr("Cancel")).on_click(cx.listener(
                        move |_, _, _, cx| {
                            transfer.cancel();
                            cx.notify();
                        },
                    )),
                );
            }
            return group.child(row);
        }
        if state.loading {
            return group.child(label(tr("Loading shared sessions…")));
        }
        if panel.client.is_none() || self.live.is_some() || panel.busy {
            return group;
        }
        if state.plans.is_empty() {
            let options = panel.choices.as_ref().map_or_else(
                || {
                    panel
                        .current
                        .profile
                        .as_ref()
                        .map_or(&[][..], |p| std::slice::from_ref(&p.workspace))
                },
                |c| c.workspaces.as_slice(),
            );
            for (index, workspace) in options.iter().enumerate() {
                let wid = workspace.id;
                group = group.child(
                    button(
                        ("restore-workspace", index),
                        format!("{} · {}", tr("Recover from server"), workspace.name),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| app.load_recovery(wid, cx))),
                );
            }
            return group;
        }
        let mut body = div().flex().flex_col().gap_1();
        if let Some(plan) = state.selected.and_then(|i| state.plans.get(i)) {
            let id = plan.id;
            let summary = tr(
                "Creates a private local copy. Live sessions, local-only notes, history, roster and reference files are unavailable. Older sessions may use the recovery date.",
            );
            let download = option_switch(
                "restore-recordings",
                tr("Download available recordings"),
                state.audio,
            )
            .on_click(cx.listener(|app, _, _, cx| {
                app.server.recovery.audio = !app.server.recovery.audio;
                cx.notify();
            }));
            body = body
                .child(heading(tr("Recover from server")))
                .child(label(plan.name.clone()).whitespace_normal())
                .children(self.recovery_presets(plan, cx))
                .children(
                    inventory(plan, Some(state.audio))
                        .lines()
                        .map(|line| label(line.to_owned()).whitespace_normal()),
                )
                .child(label(summary).whitespace_normal())
                .child(backup_notice());
            if plan.document_count() > 0 {
                let toggle = option_switch(
                    "restore-documents",
                    tr("Copy permitted notes, handouts and Knowledge"),
                    plan.documents,
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    if let Some(current) = app.server.recovery.plans.iter_mut().find(|p| p.id == id)
                    {
                        current.documents = !current.documents;
                        current.attachments = false;
                        cx.notify();
                    }
                }));
                body = body.child(div().flex().items_center().gap_2().flex_wrap()
                    .child(toggle))
                    .child(label(tr("Includes text and links between copied documents. Secret blocks and discussions stay on the server.")).whitespace_normal());
                if plan.documents && plan.image_count() != Some(0) {
                    body = body.child(
                        option_switch(
                            "restore-attachments",
                            tr("Include PNG covers and inline images"),
                            plan.attachments,
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(current) = app
                                .server
                                .recovery
                                .plans
                                .iter_mut()
                                .find(|p| p.id == id && p.documents)
                            {
                                current.attachments = !current.attachments;
                                cx.notify();
                            }
                        })),
                    );
                }
            }
            if plan.track_count(false) > 0 {
                body = body.child(download);
            }
            if plan.has_rooms() {
                body = body.child(
                    option_switch(
                        "restore-rooms",
                        tr("Recover microphone rooms as separate audio sessions"),
                        plan.rooms,
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if let Some(current) =
                            app.server.recovery.plans.iter_mut().find(|p| p.id == id)
                        {
                            current.rooms = !current.rooms;
                            cx.notify();
                        }
                    })),
                );
            }
            if state.audio || plan.rooms {
                body = body.child(label(format!(
                    "{} · {}",
                    tr("Recording download"),
                    size(plan.recording_bytes(state.audio))
                )));
            }
            for session in plan.sessions.iter().skip(state.page * 6).take(6) {
                let name = session.revision.parse::<u64>().map_or_else(
                    |_| session.name.clone(),
                    |rev| format!("{} · v{rev}", session.name),
                );
                body = body.child(label(name).whitespace_normal());
                for description in plan.room_labels(session) {
                    body = body.child(label(description).whitespace_normal());
                }
            }
            body = body
                .child(self.recovery_pages(plan.sessions.len(), cx))
                .when(plan.can_recover(), |body| {
                    body.child(
                        button("restore-confirm", tr("Recover campaign"))
                            .text_color(color(ACCENT))
                            .on_click(
                                cx.listener(move |app, _, _, cx| app.recover_campaign(id, cx)),
                            ),
                    )
                });
        } else {
            for (index, plan) in state.plans.iter().enumerate().skip(state.page * 6).take(6) {
                body = body.child(
                    button(
                        ("recovery-plan", index),
                        format!(
                            "{} · {} {} · {} {}",
                            plan.name,
                            tr("Sessions"),
                            plan.sessions.len(),
                            tr("Documents"),
                            plan.document_count()
                        ),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.server.recovery.selected = Some(index);
                        app.server.recovery.page = 0;
                        cx.notify();
                    })),
                );
            }
            body = body.child(self.recovery_pages(state.plans.len(), cx));
        }
        group.child(
            body.child(button("close-recovery", tr("Cancel")).on_click(cx.listener(
                |app, _, _, cx| {
                    app.server.recovery = Recovery::default();
                    cx.notify();
                },
            ))),
        )
    }

    fn recovery_presets(&self, plan: &Plan, cx: &Context<Self>) -> Option<Div> {
        use quill_design::sync::{RecoveryChoice, recovery_choices};
        let choices = recovery_choices(
            plan.sessions.len(),
            plan.document_count(),
            plan.image_count(),
            plan.track_count(false),
        );
        if choices.len() < 2 {
            return None;
        }
        let id = plan.id;
        let selected = RecoveryChoice {
            documents: plan.documents,
            images: plan.attachments,
            audio: self.server.recovery.audio,
        };
        let mut row = div().flex().items_center().flex_wrap().gap_2();
        let mut labels = Vec::new();
        for (index, (label, choice)) in choices.into_iter().enumerate() {
            labels.push(tr(label));
            row = row.child(
                button(("recovery-preset", index), labels.join(" + "))
                    .when(choice == selected, |b| {
                        b.bg(color(SELECTED)).text_color(color(ACCENT)).child(" ✓")
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let state = &mut app.server.recovery;
                        if !state.loading
                            && state.transfer.is_none()
                            && let Some(current) = state
                                .selected
                                .and_then(|i| state.plans.get_mut(i))
                                .filter(|p| p.id == id)
                        {
                            current.documents = choice.documents;
                            current.attachments = choice.images;
                            state.audio = choice.audio;
                            cx.notify();
                        }
                    })),
            );
        }
        Some(row)
    }

    fn recovery_pages(&self, len: usize, cx: &Context<Self>) -> Div {
        let page = self.server.recovery.page;
        let pages = len.div_ceil(6);
        let mut row = div().flex().items_center().gap_2();
        if pages > 1 {
            row = row.child(label(format!("{} / {pages}", page + 1)));
            for (target, title) in [
                (page.checked_sub(1), "Previous"),
                ((page + 1 < pages).then_some(page + 1), "Next"),
            ] {
                if let Some(target) = target {
                    row = row.child(button(("restore-page", target), tr(title)).on_click(
                        cx.listener(move |app, _, _, cx| {
                            app.server.recovery.page = target;
                            cx.notify();
                        }),
                    ));
                }
            }
        }
        row
    }

    fn load_recovery(&mut self, workspace: Uuid, cx: &mut Context<Self>) {
        let Some(api) = self.server.client.clone() else {
            return;
        };
        if self.server.recovery.loading {
            return;
        }
        self.server.recovery.loading = true;
        let stop = Arc::clone(&self.server.stop);
        let task = self
            .runtime
            .spawn_blocking(move || api.recovery_options(workspace).ok());
        cx.spawn(async move |this, cx| {
            let result = task.await.ok().flatten();
            let _ = this.update(cx, |app, cx| {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                app.server.recovery = Recovery::default();
                if let Some(mut plans) = result {
                    plans.retain(|p| !app.campaigns.iter().any(|c| c.id == p.id));
                    if plans.is_empty() {
                        app.inform(tr("No new campaigns available."), cx);
                    }
                    app.server.recovery.plans = plans;
                } else {
                    app.error = Some(tr("Could not load shared sessions.").into());
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn recover_campaign(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if self.importing_zip
            || self.live.is_some()
            || !self.feeds_idle()
            || self.merging
            || self.rewhispering.is_some()
            || self.importing_references
            || self.assistant.busy
            || self.chapters.busy()
            || self.campaigns.iter().any(|c| c.id == id)
        {
            self.error = Some(tr("Finish pending tasks before recovering a campaign.").into());
            cx.notify();
            return;
        }
        let Some(api) = self.server.client.clone() else {
            return;
        };
        let state = &mut self.server.recovery;
        let Some(plan) = state
            .selected
            .and_then(|i| state.plans.get(i))
            .filter(|p| p.id == id && p.can_recover())
            .cloned()
        else {
            return;
        };
        let audio = state.audio;
        let progress = Arc::new(Progress::default());
        state.transfer = Some(Arc::clone(&progress));
        let worker = Arc::clone(&progress);
        state.loading = true;
        self.importing_zip = true;
        let root = self.settings.root.clone();
        let target = root.clone();
        let stop = Arc::clone(&self.server.stop);
        let task = self
            .runtime
            .spawn_blocking(move || plan.stage_with_progress(&api, &target, audio, &worker).ok());
        cx.spawn(async move |this, cx| {
            let mut last = ((0, 0), 0);
            while !task.is_finished() {
                cx.background_executor().timer(Duration::from_millis(350)).await;
                let completed = (progress.completed(), progress.documents_done());
                if completed != last {
                    last = completed;
                    let _ = this.update(cx, |app, cx| {
                        if app.showing_devices() { cx.notify(); }
                    });
                }
            }
            let staged = task.await.ok().flatten();
            let _ = this.update(cx, |app, cx| {
                app.importing_zip = false;
                if !app.server.recovery.transfer.as_ref().is_some_and(|t| Arc::ptr_eq(t, &progress)) {
                    cx.notify();
                    return;
                }
                if stop.load(Ordering::Acquire) || app.server.rejected() {
                    app.server.recovery = Recovery::default();
                    cx.notify();
                    return;
                }
                // Cancel can arrive after the last network read. Never install
                // staged data after cancellation or a change of login.
                if progress.cancelled() {
                    app.server.recovery.transfer = None;
                    app.server.recovery.loading = false;
                    cx.notify();
                    return;
                }
                app.server.recovery = Recovery::default();
                let lost_date = staged.as_ref().is_some_and(|s| s.missing_clock);
                if let Some(campaign) = staged
                    .filter(|_| app.settings.root == root && app.live.is_none())
                    .and_then(|s| s.install(&root).ok())
                {
                    app.campaigns.push(campaign);
                    app.campaigns.sort_by_cached_key(|c| c.name.to_lowercase());
                    let message = if lost_date {
                        tr("Campaign recovered. Some sessions use the recovery date.")
                    } else {
                        tr("Campaign recovered. Choose it from Campaigns.")
                    };
                    app.inform(message, cx);
                } else {
                    let error = tr("Could not recover the campaign. Check access, storage and session versions.");
                    app.error = Some(error.into());
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}
