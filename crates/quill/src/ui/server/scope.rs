//! Publication boundaries belong to the campaign link, not the active session.
use super::*;
use crate::server::Scope;

const PAGE: usize = 6;

#[derive(Default)]
pub(super) struct Draft {
    pub policy: Scope,
    pub recordings: bool,
    pub editing: bool,
    page: usize,
}

fn summary(policy: &Scope) -> String {
    policy.sessions.as_ref().map_or_else(
        || tr("All current and future sessions").to_owned(),
        |ids| format!("{} · {}", tr("Selected sessions only"), ids.len()),
    )
}

impl Desktop {
    fn save_publication(&mut self, profile: Profile, cx: &mut Context<Self>) {
        if self.server.current.review.is_some()
            || !self.server.current.profile.as_ref().is_some_and(|p| {
                profile.root == p.root
                    && profile.campaign == p.campaign
                    && profile.workspace.id == p.workspace.id
            })
        {
            return;
        }
        if self
            .result(self.server.save_profiles(&profile), cx)
            .is_none()
        {
            return;
        }
        self.server.current.profile = Some(profile);
        self.server.draft = Draft::default();
        self.server.current.progress = None;
        self.server.current.next = Instant::now();
        self.poll_server(cx);
        cx.notify();
    }

    pub(super) fn publication_settings(
        &self,
        mut group: Div,
        profile: &Profile,
        cx: &Context<Self>,
    ) -> Div {
        let panel = &self.server;
        let campaign = profile.campaign;
        let paused = profile.scope.paused;
        group = group.child(label(summary(&profile.scope))).when_some(
            panel.current.progress.as_ref().filter(|_| !paused),
            |g, progress| g.child(label(progress.clone())),
        );
        if panel.current.review.is_some() || panel.client.is_none() {
            return group;
        }
        if panel.draft.editing && self.active == Some(campaign) {
            return self.scope_form(group,cx)
                .child(label(tr("Stopping a transfer leaves existing server copies in place. A request already in progress can finish.")).whitespace_normal())
                .child(div().flex().gap_2().flex_wrap()
                    .child(button("cancel-sync-scope",tr("Cancel")).on_click(cx.listener(|app,_,_,cx|{
                        app.server.draft=Draft::default();cx.notify();
                    })))
                    .child(button("save-sync-scope",tr("Save sharing choices")).text_color(color(ACCENT))
                        .on_click(cx.listener(move |app,_,_,cx|{
                            if let Some(mut p)=app.server.current.profile.clone().filter(|p|p.campaign==campaign)
                            && app.active==Some(campaign) && app.server.draft.editing {
                                p.scope=app.server.draft.policy.clone();
                                p.recordings=app.server.draft.recordings;
                                app.save_publication(p,cx);
                            }
                        }))));
        }
        let mut controls = div().flex().gap_2().flex_wrap().child(
            button(
                "pause-server-sync",
                if paused {
                    tr("Resume sync")
                } else {
                    tr("Pause sync")
                },
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                if let Some(mut p) = app
                    .server
                    .current
                    .profile
                    .clone()
                    .filter(|p| p.campaign == campaign)
                {
                    p.scope.paused = !paused;
                    app.save_publication(p, cx);
                }
            })),
        );
        if self.active == Some(campaign) {
            controls = controls.child(
                button("edit-publication-scope", tr("Sharing choices")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(p) = app
                            .server
                            .current
                            .profile
                            .as_ref()
                            .filter(|p| p.campaign == campaign)
                        {
                            app.server.draft = Draft {
                                editing: true,
                                policy: p.scope.clone(),
                                recordings: p.recordings,
                                page: 0,
                            };
                            cx.notify();
                        }
                    },
                )),
            );
        }
        if !paused && panel.current.engine.is_some() {
            controls = controls.child(button("push-now", tr("Sync now")).on_click(cx.listener(
                |app, _, _, cx| {
                    app.server.current.next = Instant::now();
                    app.poll_server(cx);
                    cx.notify();
                },
            )));
        }
        group.child(controls)
    }

    pub(super) fn scope_summary(&self) -> Div {
        let draft = &self.server.draft;
        let mut summary = label(summary(&draft.policy))
            .whitespace_normal()
            .text_color(color(ACCENT));
        if draft.recordings {
            for (key, title) in TRACKS {
                if draft.policy.track(key) {
                    summary = summary.child(format!(" · {}", tr(title)));
                }
            }
        }
        summary
    }

    pub(super) fn scope_form(&self, mut group: Div, cx: &Context<Self>) -> Div {
        let draft = &self.server.draft;
        let campaign = self.active;
        group = group.child(
            option_switch(
                "scope-all",
                tr("All current and future sessions"),
                draft.policy.sessions.is_none(),
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                if app.active != campaign {
                    return;
                }
                let d = &mut app.server.draft;
                d.policy.sessions = d.policy.sessions.is_none().then(Default::default);
                d.page = 0;
                cx.notify();
            })),
        );
        if let Some(ids) = &draft.policy.sessions {
            let sessions = self
                .transcript
                .as_ref()
                .map_or(&[][..], |t| t.sessions.as_slice());
            let pages = sessions.len().div_ceil(PAGE).max(1);
            let page = draft.page.min(pages - 1);
            let mut header = div()
                .flex()
                .items_center()
                .gap_1()
                .child(label(summary(&draft.policy)));
            if pages > 1 {
                header = header.child(label(format!("{} / {pages}", page + 1)));
                for (target, title) in [
                    (page.checked_sub(1), "Previous"),
                    ((page + 1 < pages).then_some(page + 1), "Next"),
                ] {
                    if let Some(target) = target {
                        header =
                            header.child(button(("sharing-page", target), tr(title)).on_click(
                                cx.listener(move |app, _, _, cx| {
                                    app.server.draft.page = target;
                                    cx.notify();
                                }),
                            ));
                    }
                }
            }
            group = group.child(header);
            for session in sessions.iter().skip(page * PAGE).take(PAGE) {
                let id = session.id;
                let selected = ids.contains(&id);
                group = group.child(
                    button(
                        SharedString::from(format!("sharing-session-{id}")),
                        session.label(),
                    )
                    .role(Role::Switch)
                    .aria_toggled(selected.into())
                    .when(selected, |b| {
                        b.bg(color(SELECTED)).text_color(color(ACCENT)).child(" ✓")
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.active == campaign
                            && let Some(ids) = &mut app.server.draft.policy.sessions
                        {
                            if !ids.remove(&id) {
                                ids.insert(id);
                            }
                            cx.notify();
                        }
                    })),
                );
            }
        }
        group = group.child(
            option_switch(
                "send-recordings",
                tr("Upload completed recordings"),
                draft.recordings,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.server.draft.recordings = !v.server.draft.recordings;
                cx.notify();
            })),
        );
        if draft.recordings {
            for (key, title) in TRACKS {
                group = group.child(
                    option_switch(key, tr(title), draft.policy.track(key)).on_click(cx.listener(
                        move |app, _, _, cx| {
                            let p = &mut app.server.draft.policy;
                            let omit = match key {
                                "microphone" => &mut p.omit_microphone,
                                "speaker" => &mut p.omit_speaker,
                                _ => &mut p.omit_mixed,
                            };
                            *omit = !*omit;
                            cx.notify();
                        },
                    )),
                );
            }
            group = group.child(
                label(tr(
                    "Recordings can include ignored voices. Confirm everyone agrees to sharing.",
                ))
                .whitespace_normal()
                .text_color(color(DANGER)),
            );
        }
        group
    }
}

const TRACKS: [(&str, &str); 3] = [
    ("microphone", "Microphone"),
    ("speaker", "Speaker audio"),
    ("mixed", "Legacy mixed audio"),
];
