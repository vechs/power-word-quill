//! Publication boundaries belong to the campaign link, not the active session.
use super::*;
use crate::server::{Scope, metadata::ReviewKey};

use quill_design::sync::State as SyncState;

const PAGE: usize = 6;

struct Check {
    name: &'static str,
    state: SyncState,
    revision: Option<u64>,
    target: Option<ReviewKey>,
}

#[derive(Default)]
pub(super) struct Snapshot {
    sessions: Vec<String>,
    checks: Vec<Check>,
    recovery: String,
}

impl Snapshot {
    fn view(&self, campaign: Uuid, allow_review: bool, cx: &Context<Desktop>) -> Div {
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_2()
            .rounded_md()
            .bg(color(PANEL))
            .children(
                self.sessions
                    .iter()
                    .map(|s| label(s.clone()).whitespace_normal()),
            )
            .children(self.checks.iter().enumerate().map(|(index, check)| {
                let &Check {
                    name,
                    state,
                    revision,
                    target,
                } = check;
                let (icon, status) = state.presentation();
                let tint = if matches!(state, SyncState::Review | SyncState::Pending) {
                    DIE
                } else {
                    MUTED
                };
                let text = revision.map_or_else(
                    || tr(status).to_owned(),
                    |v| format!("{} · v{v}", tr(status)),
                );
                let symbol = if let Some(key) =
                    target.filter(|_| allow_review && state == SyncState::Review)
                {
                    tool_button(
                        ("review-section", index),
                        icon.path(),
                        tr("Review campaign data"),
                    )
                    .aria_label(format!("{} · {name}", tr("Review campaign data")))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.metadata_review(campaign, Some(key), cx)
                    }))
                    .into_any_element()
                } else {
                    glyph(icon.path(), 15., tint).into_any_element()
                };
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(symbol)
                    .child(label(name).flex_1().min_w_0().whitespace_normal())
                    .child(label(text).text_color(color(tint)))
            }))
            .when(!self.recovery.is_empty(), |panel| {
                panel
                    .child(label(tr("Recover from server")).text_color(color(DIE)))
                    .child(label(self.recovery.clone()).whitespace_normal())
            })
    }
}

#[derive(Default)]
pub(super) struct Draft {
    pub policy: Scope,
    pub recordings: bool,
    pub editing: bool,
    page: usize,
}

impl Draft {
    fn toggle_recordings(&mut self) {
        self.recordings = !self.recordings;
        if self.recordings && self.policy.selected_recordings.is_none() {
            self.policy.selected_recordings = Some(Default::default());
        }
    }

    fn toggle_session(&mut self, id: Uuid) {
        if let Some(ids) = &mut self.policy.sessions {
            if ids.remove(&id) {
                if let Some(audio) = &mut self.policy.selected_recordings {
                    audio.remove(&id);
                }
            } else {
                ids.insert(id);
            }
        }
    }

    /// Snapshot only the listed transcripts. A blanket recording grant must
    /// never silently extend to new sessions via a bulk transcript action.
    fn select_current(&mut self, listed: &[Uuid]) {
        let Some(ids) = &mut self.policy.sessions else {
            return;
        };
        if !listed.iter().any(|id| !ids.contains(id)) {
            return;
        }
        if let Some(audio) = &mut self.policy.selected_recordings {
            audio.retain(|id| ids.contains(id));
        } else if self.recordings {
            self.policy.selected_recordings = Some(ids.clone());
        }
        ids.extend(listed.iter().copied());
    }

    fn clear_selection(&mut self) {
        if let Some(ids) = &mut self.policy.sessions {
            ids.clear();
            if self.recordings || self.policy.selected_recordings.is_some() {
                self.policy.selected_recordings = Some(Default::default());
            }
        }
    }

    fn toggle_track(&mut self, key: &str) {
        let omit = match key {
            "microphone" => &mut self.policy.omit_microphone,
            "speaker" => &mut self.policy.omit_speaker,
            "mixed" => &mut self.policy.omit_mixed,
            _ => return,
        };
        *omit = !*omit;
        // Never keep a fallback containing a track just turned off. The user
        // can still explicitly re-enable a mix as a separate choice.
        if key != "mixed" && *omit {
            self.policy.omit_mixed = true;
        }
    }

    fn toggle_audio(&mut self, id: Uuid) {
        if self.recordings
            && self.policy.includes(id)
            && let Some(ids) = &mut self.policy.selected_recordings
            && !ids.remove(&id)
        {
            ids.insert(id);
        }
    }
}

fn mixed_warning(group: Div, policy: &Scope) -> Div {
    group.when(
        policy.track("mixed") && (policy.omit_speaker || policy.omit_microphone),
        |g| {
            g.child(
                label(tr(
                    "A legacy mix can include both sources even when a source is off.",
                ))
                .text_color(color(DANGER))
                .whitespace_normal(),
            )
        },
    )
}

fn audio_summary(policy: &Scope) -> String {
    policy.selected_recordings.as_ref().map_or_else(
        || tr("Audio for every shared session").to_owned(),
        |ids| {
            format!(
                "{} · {}",
                tr("Selected recordings only"),
                ids.iter().filter(|&&id| policy.includes(id)).count()
            )
        },
    )
}

fn private_sections(policy: &Scope) -> [(&'static str, &'static str, &'static str, bool); 7] {
    [
        (
            "identities",
            tr("Sync speaker identities"),
            tr(
                "Review aliases and Discord IDs before sending them. The server operator can read them.",
            ),
            policy.identities,
        ),
        (
            "vocabulary",
            tr("Approved spellings"),
            tr("Sync manual spellings and pauses without edit history."),
            policy.vocabulary,
        ),
        (
            "attribution",
            tr("Guests and speaker tracks"),
            tr("Sync guest names and track assignments for selected sessions."),
            policy.attribution,
        ),
        (
            "searches",
            tr("Saved searches"),
            tr("Sync saved queries. The server operator can read their contents."),
            policy.searches,
        ),
        (
            "views",
            tr("Saved views"),
            tr("Sync saved Knowledge views for this campaign."),
            policy.views,
        ),
        (
            "atlas",
            tr("Private atlas"),
            tr(
                "Sync map pins, relation labels and world origins between matching private entries.",
            ),
            policy.atlas,
        ),
        (
            "pins",
            tr("Reference preferences"),
            tr("Sync order and active status by edition ID. No reference text is included."),
            policy.pin_preferences,
        ),
    ]
}

fn summary(policy: &Scope) -> String {
    policy.sessions.as_ref().map_or_else(
        || tr("All current and future sessions").to_owned(),
        |ids| format!("{} · {}", tr("Selected sessions only"), ids.len()),
    )
}

impl Desktop {
    pub(in crate::ui) fn document_profile(&self) -> Option<&Profile> {
        let panel = &self.server;
        let p = panel.current.profile.as_ref()?;
        (Some(p.campaign) == self.active
            && p.root == self.settings.root
            && !p.scope.paused
            && p.workspace.user_id.is_some_and(|id| !id.is_nil())
            && !panel.draft.editing
            && !panel.busy
            && !panel.login_changed
            && panel.client.is_some()
            && !panel.rejected()
            && !panel.stop.load(Ordering::Acquire))
        .then_some(p)
    }

    pub(in crate::ui) fn marker_destination(
        &self,
        session: Uuid,
    ) -> Option<(&Profile, Api, Arc<AtomicBool>)> {
        let profile = self.document_profile()?;
        let link = &self.server.current;
        if !profile.scope.includes(session) || link.review.is_some() || self.settings.demo {
            return None;
        }
        let api = self
            .server
            .client_for(&profile.url, &link.material_stop)?
            .campaign_client(&link.publication_stop)?;
        Some((profile, api, Arc::clone(&link.publication_stop)))
    }

    pub(in crate::ui) fn save_document_profile(
        &mut self,
        profile: Profile,
        cx: &mut Context<Self>,
    ) {
        if self.document_profile().is_some_and(|p| {
            p.campaign == profile.campaign
                && p.workspace.id == profile.workspace.id
                && p.workspace.user_id == profile.workspace.user_id
                && p.url == profile.url
                && p.root == profile.root
        }) && self.server.still_saved(&profile.url)
            && self
                .result(self.server.save_profiles(&profile), cx)
                .is_some()
        {
            self.server.current.profile = Some(profile);
            cx.notify();
        }
    }

    fn preview_outbox(&mut self, campaign: Uuid, cx: &mut Context<Self>) {
        let link = &self.server.current;
        let Some(profile) = link
            .profile
            .as_ref()
            .filter(|p| p.campaign == campaign && p.root == self.settings.root && !link.scanning)
            .cloned()
        else {
            return;
        };
        let generation = Arc::clone(&link.publication_stop);
        let client = if profile.scope.paused || self.server.rejected() {
            None
        } else {
            self.server.client_for(&profile.url, &link.material_stop)
        };
        let live = self
            .live
            .as_ref()
            .filter(|l| l.started)
            .and_then(|l| self.active.map(|id| (id, l.id)));
        let folder = self
            .campaigns
            .iter()
            .find(|c| c.id == campaign)
            .map(|c| profile.root.join(&c.name).join(".callnotes"));
        self.server.current.scanning = true;
        self.server.current.outbox = None;
        cx.notify();
        let task = self.runtime.spawn_blocking(move || {
            let changes = profile.pending_sessions(live).ok();
            let checkpoints = profile.checkpoints().ok();
            let plan = client.and_then(|api| {
                let account = profile.workspace.user_id?;
                api.recovery_options(profile.workspace.id)
                    .ok()?
                    .into_iter()
                    .find(|plan| plan.id == campaign && plan.account() == Some(account))
            });
            let documents =
                folder.and_then(|path| crate::ui::library::coverage(&path, &profile.scope).ok());
            (profile, changes, checkpoints, plan, documents)
        });
        cx.spawn(async move |this, cx| {
            let result = task.await.ok();
            let _ = this.update(cx, |app, cx| {
                let rejected = app.server.rejected();
                if let Some(link) = app.server.publication_mut(campaign)
                    && Arc::ptr_eq(&generation, &link.publication_stop)
                {
                    link.scanning = false;
                    cx.notify();
                    let Some((profile, changes, checkpoints, plan, documents)) = result else {
                        link.outbox = Some(Snapshot {
                            sessions: vec![tr("Could not check local changes.").to_owned()],
                            ..Snapshot::default()
                        });
                        return;
                    };
                    if !link.profile.as_ref().is_some_and(|p| {
                        p.root == profile.root
                            && p.url == profile.url
                            && p.workspace.id == profile.workspace.id
                            && p.workspace.user_id == profile.workspace.user_id
                            && p.scope == profile.scope
                            && p.recordings == profile.recordings
                    }) {
                        return;
                    }
                    let mut rows = Vec::new();
                    if let Some(counts) = changes {
                        let included = counts.confirmed + counts.new + counts.changed;
                        rows.push(format!(
                            "{} · {} {} / {included} · {} {}",
                            tr("Sessions"),
                            tr("Confirmed"),
                            counts.confirmed,
                            tr("Excluded"),
                            counts.excluded
                        ));
                        rows.push(format!(
                            "{} {} · {} {} · {} {}",
                            tr("New sessions"),
                            counts.new,
                            tr("To compare"),
                            counts.changed,
                            tr("Withdrawals"),
                            counts.withdrawals
                        ));
                        rows.push(format!(
                            "{} · {} {} / {included}",
                            tr("Audio"),
                            tr("Selected"),
                            counts.selected_audio
                        ));
                    } else {
                        rows.push(tr("Could not check local changes.").to_owned());
                    }
                    if let Some(documents) = documents {
                        rows.extend(documents);
                    } else {
                        rows.push(
                            tr("Notebook coverage unavailable. Check local storage.").to_owned(),
                        );
                    }
                    if link.review.is_some() {
                        rows.push(format!(
                            "{} · {}",
                            tr("Sessions"),
                            tr("Review server edits")
                        ));
                    }
                    let mut checks = Vec::new();
                    let authorised = !rejected && profile.workspace.owns(campaign);
                    if let Some(checkpoints) = checkpoints {
                        for c in checkpoints {
                            let (state, version) = SyncState::checkpoint(
                                c.enabled,
                                authorised,
                                c.review.is_some(),
                                c.pending,
                                c.version,
                            );
                            checks.push(Check {
                                name: metadata::title(c.kind),
                                state,
                                revision: version,
                                target: c.review,
                            });
                        }
                    } else {
                        checks.push(Check {
                            name: tr("Review campaign data"),
                            state: SyncState::Unavailable,
                            revision: None,
                            target: None,
                        });
                    }
                    checks.push(Check {
                        name: tr("History"),
                        state: SyncState::Local,
                        revision: None,
                        target: None,
                    });
                    let recovery = plan.filter(|_| !rejected).map_or_else(
                        || tr("Unavailable").to_owned(),
                        |plan| recovery::inventory(&plan, None),
                    );
                    link.outbox = Some(Snapshot {
                        sessions: rows,
                        checks,
                        recovery,
                    });
                }
            });
        })
        .detach();
    }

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
        let offline_changed = self
            .server
            .current
            .profile
            .as_ref()
            .is_some_and(|p| p.scope.paused != profile.scope.paused);
        if offline_changed
            && profile.scope.paused
            && self.active == Some(profile.campaign)
            && (self.materials.writing_online(cx) || self.chapters.writing_online(cx))
        {
            self.error =
                Some(tr("Finish your server draft or review before working offline.").into());
            cx.notify();
            return;
        }
        if self
            .result(self.server.save_profiles(&profile), cx)
            .is_none()
        {
            return;
        }
        // Invalidate the worker's snapshot before exposing the saved choices.
        // A fresh token distinguishes this scope even after a pause and resume.
        let stop = std::mem::take(&mut self.server.current.publication_stop);
        stop.store(true, Ordering::Release);
        if offline_changed {
            std::mem::take(&mut self.server.current.material_stop).store(true, Ordering::Release);
            if profile.scope.paused && self.active == Some(profile.campaign) {
                self.materials.sign_out();
                self.chapters.close_intelligence();
            }
        }
        self.server.metadata_read = None;
        self.server.metadata = None;
        self.server.current.profile = Some(profile);
        self.server.draft = Draft::default();
        self.server.current.progress = None;
        self.server.current.scanning = false;
        self.server.current.outbox = None;
        self.server.current.blocked.clear();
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
        if !paused {
            for &(kind, issue) in &panel.current.blocked {
                group = group.child(
                    label(format!(
                        "{} · {}",
                        metadata::title(kind),
                        tr(issue.status().0)
                    ))
                    .text_color(color(DANGER))
                    .whitespace_normal(),
                );
            }
        }
        if !profile.scope.documents.is_empty() && !panel.draft.editing {
            let mut lines = vec![tr("Linked private documents").to_owned()];
            for kind in quill_design::composer::Kind::choices(true) {
                let count = profile
                    .scope
                    .documents
                    .values()
                    .filter(|d| d.kind == kind)
                    .count();
                if count > 0 {
                    lines.push(format!("{} {count}", tr(kind.label_key())));
                }
            }
            group = group.child(label(lines.join(" · ")).whitespace_normal());
        }
        if profile.scope.receive_sessions && !panel.draft.editing {
            group = group.child(label(tr("Download new completed sessions")));
        }
        let can_review = profile.scope.has_private()
            && self.active == Some(campaign)
            && !panel.draft.editing
            && !paused
            && !panel.rejected()
            && panel.client.is_some()
            && !panel.login_changed;
        if can_review {
            group = if panel.metadata_read.is_some() {
                group.child(label(tr("Checking…")))
            } else {
                let label = if panel.metadata.is_some() {
                    tr("Close")
                } else {
                    tr("Review campaign data")
                };
                group.child(button("review-campaign-data", label).on_click(
                    cx.listener(move |app, _, _, cx| app.metadata_review(campaign, None, cx)),
                ))
            };
            group = self.metadata_panel(group, cx);
        }
        if profile.audio_enabled() {
            group = group.child(label(audio_summary(&profile.scope)).whitespace_normal());
            if !panel.draft.editing {
                group = mixed_warning(group, &profile.scope);
            }
        }
        if !panel.draft.editing {
            group = group.child(recovery::backup_notice()).child(
                div()
                    .flex()
                    .gap_2()
                    .flex_wrap()
                    .items_center()
                    .child(
                        button(
                            "inspect-outbox",
                            if panel.current.scanning {
                                tr("Checking…")
                            } else if paused {
                                tr("Check local changes")
                            } else {
                                tr("Check sync and recovery")
                            },
                        )
                        .when(panel.current.scanning, |b| b.aria_disabled(true))
                        .on_click(
                            cx.listener(move |app, _, _, cx| app.preview_outbox(campaign, cx)),
                        ),
                    )
                    .when_some(panel.current.outbox.as_ref(), |row, result| {
                        row.child(result.view(
                            campaign,
                            can_review && panel.metadata.is_none() && panel.metadata_read.is_none(),
                            cx,
                        ))
                    }),
            );
        }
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
                                p.apply_choices(&app.server.draft.policy, app.server.draft.recordings);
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
                    tr("Work offline")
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
                                recordings: p.audio_enabled(),
                                page: 0,
                            };
                            cx.notify();
                        }
                    },
                )),
            );
        }
        if !paused && !panel.syncing && panel.current.review.is_none() {
            controls = controls.child(button("push-now", tr("Sync now")).on_click(cx.listener(
                move |app, _, _, cx| {
                    if app.server.syncing
                        || app.server.login_changed
                        || app.server.current.review.is_some()
                    {
                        return;
                    }
                    let Some(profile) = app.server.current.profile.as_ref().filter(|p| {
                        p.campaign == campaign && !p.scope.paused && p.root == app.settings.root
                    }) else {
                        return;
                    };
                    // A failed worker or an unavailable checkpoint during
                    // startup may have left this link without an engine.
                    if app.server.current.engine.is_none() {
                        let Some(api) = app.server.client_for(&profile.url, &app.server.stop)
                        else {
                            return;
                        };
                        match Engine::new(profile.clone(), api) {
                            Ok(engine) => app.server.current.engine = Some(engine),
                            Err(issue) => {
                                app.server.current.status = issue.status();
                                cx.notify();
                                return;
                            }
                        }
                    }
                    app.server.current.retry_requested = Some(Retry::All);
                    app.server.current.next = Instant::now();
                    app.poll_server(cx);
                    cx.notify();
                },
            )));
        }
        group.child(controls).when(paused, |g| g.child(label(tr(
            "This campaign is offline. Shared documents and cloud review return when you resume. An active request may still finish."
        )).whitespace_normal()))
    }

    pub(super) fn scope_summary(&self) -> Div {
        let draft = &self.server.draft;
        let mut summary = label(summary(&draft.policy))
            .whitespace_normal()
            .text_color(color(ACCENT));
        if !draft.policy.documents.is_empty() {
            summary = summary.child(format!(
                " · {} · {}",
                tr("Linked private documents"),
                draft.policy.documents.len()
            ));
        }
        if draft.policy.metadata {
            summary = summary.child(format!(" · {}", tr("Sync private campaign data")));
        }
        for (_, name, _, enabled) in private_sections(&draft.policy) {
            if enabled {
                summary = summary.child(format!(" · {name}"));
            }
        }
        if draft.policy.receive_sessions {
            summary = summary.child(format!(" · {}", tr("Download new completed sessions")));
        }
        if draft.recordings {
            summary = summary.child(format!(" · {}", audio_summary(&draft.policy)));
            for (key, title) in TRACKS {
                if draft.policy.track(key) {
                    summary = summary.child(format!(" · {}", tr(title)));
                }
            }
        }
        if draft.recordings {
            mixed_warning(summary, &draft.policy)
        } else {
            summary
        }
    }

    pub(super) fn scope_form(&self, mut group: Div, cx: &Context<Self>) -> Div {
        let draft = &self.server.draft;
        let campaign = self.active;
        if !draft.policy.documents.is_empty() {
            group = group.child(
                button("stop-document-sync", tr("Stop syncing all document text")).on_click(
                    cx.listener(move |app, _, _, cx| {
                        if app.active == campaign && app.server.draft.editing {
                            app.server.draft.policy.documents.clear();
                            cx.notify();
                        }
                    }),
                ),
            );
        }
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
                if d.policy.sessions.is_some()
                    && let Some(ids) = &mut d.policy.selected_recordings
                {
                    ids.clear();
                }
                d.page = 0;
                cx.notify();
            })),
        );
        group = group.child(
            option_switch("receive-sessions",tr("Download new completed sessions"),draft.policy.receive_sessions)
               .on_click(cx.listener(move |app, _, _, cx| {
                   if app.active==campaign {
                       let policy=&mut app.server.draft.policy;
                       policy.receive_sessions = !policy.receive_sessions;
                       cx.notify();
                   }
               })),
        ).when(draft.policy.receive_sessions,|g| g.child(label(tr("Save selected server transcripts on this device. Downloaded copies remain after access is removed.")).whitespace_normal()));
        group = group.child(
            option_switch("private-campaign-data",tr("Sync private campaign data"),draft.policy.metadata)
               .on_click(cx.listener(move |app, _, _, cx| {
                   if app.active==campaign {
                       let policy=&mut app.server.draft.policy;
                       policy.metadata = !policy.metadata;
                       cx.notify();
                   }
               })),
        ).when(draft.policy.metadata,|g| g.child(label(tr("Upload the roster, actor catalogue, groups, chapters and complete reference documents to your private server account.")).whitespace_normal()));
        for (id, title, hint, enabled) in private_sections(&draft.policy) {
            group = group
                .child(option_switch(id, title, enabled).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if app.active == campaign {
                            let policy = &mut app.server.draft.policy;
                            let setting = match id {
                                "identities" => &mut policy.identities,
                                "vocabulary" => &mut policy.vocabulary,
                                "attribution" => &mut policy.attribution,
                                "searches" => &mut policy.searches,
                                "views" => &mut policy.views,
                                "atlas" => &mut policy.atlas,
                                "pins" => &mut policy.pin_preferences,
                                _ => return,
                            };
                            *setting = !*setting;
                            cx.notify();
                        }
                    },
                )))
                .when(enabled, |g| g.child(label(hint).whitespace_normal()));
        }
        group = group.child(
            option_switch(
                "send-recordings",
                tr("Upload completed recordings"),
                draft.recordings,
            )
            .on_click(cx.listener(move |v, _, _, cx| {
                if v.active == campaign {
                    v.server.draft.toggle_recordings();
                    cx.notify();
                }
            })),
        );
        if draft.recordings {
            group = group
                .child(
                    option_switch(
                        "share-all-audio",
                        tr("Audio for every shared session"),
                        draft.policy.selected_recordings.is_none(),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.active == campaign && app.server.draft.recordings {
                            let d = &mut app.server.draft;
                            d.policy.selected_recordings = d
                                .policy
                                .selected_recordings
                                .is_none()
                                .then(Default::default);
                            d.page = 0;
                            cx.notify();
                        }
                    })),
                )
                .child(
                    label(audio_summary(&draft.policy))
                        .whitespace_normal()
                        .text_color(color(ACCENT)),
                );
        }
        let choose_audio = draft.recordings && draft.policy.selected_recordings.is_some();
        if draft.policy.sessions.is_some() || choose_audio {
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
                .flex_wrap()
                .child(label(summary(&draft.policy)));
            if let Some(selected) = &draft.policy.sessions {
                let editing = draft.editing;
                let can_add = sessions.iter().any(|s| !selected.contains(&s.id));
                let mut add = tool_button(
                    "sharing-current",
                    "check.svg",
                    tr("Select all listed sessions across pages"),
                )
                .when(!can_add, |b| b.aria_disabled(true).opacity(0.5));
                if can_add {
                    let listed: Vec<_> = sessions.iter().map(|s| s.id).collect();
                    add = add.on_click(cx.listener(move |app, _, _, cx| {
                        if campaign.is_some()
                            && app.active == campaign
                            && app.server.draft.editing == editing
                        {
                            app.server.draft.select_current(&listed);
                            cx.notify();
                        }
                    }));
                }
                let clear =
                    tool_button("sharing-clear", "close.svg", tr("Clear session selection"))
                        .when(selected.is_empty(), |b| b.aria_disabled(true).opacity(0.5))
                        .when(!selected.is_empty(), |b| {
                            b.on_click(cx.listener(move |app, _, _, cx| {
                                if campaign.is_some()
                                    && app.active == campaign
                                    && app.server.draft.editing == editing
                                {
                                    app.server.draft.clear_selection();
                                    cx.notify();
                                }
                            }))
                        });
                header = header.child(add).child(clear);
            }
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
                let selected = draft.policy.includes(id);
                let mut row = div().flex().gap_2().items_center();
                row = if draft.policy.sessions.is_some() {
                    row.child(
                        button(
                            SharedString::from(format!("sharing-session-{id}")),
                            session.label(),
                        )
                        .min_w_0()
                        .flex_1()
                        .role(Role::Switch)
                        .aria_toggled(selected.into())
                        .when(selected, |b| {
                            b.bg(color(SELECTED)).text_color(color(ACCENT)).child(" ✓")
                        })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if app.active == campaign {
                                app.server.draft.toggle_session(id);
                                cx.notify();
                            }
                        })),
                    )
                } else {
                    row.child(label(session.label()).min_w_0().flex_1())
                };
                if choose_audio && selected {
                    let enabled = draft
                        .policy
                        .selected_recordings
                        .as_ref()
                        .is_some_and(|ids| ids.contains(&id));
                    row = row.child(
                        button(
                            SharedString::from(format!("sharing-recording-{id}")),
                            tr("Audio"),
                        )
                        .role(Role::Switch)
                        .aria_label(format!("{} · {}", tr("Audio"), session.label()))
                        .aria_toggled(enabled.into())
                        .when(enabled, |b| {
                            b.bg(color(SELECTED)).text_color(color(ACCENT)).child(" ✓")
                        })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if app.active == campaign {
                                app.server.draft.toggle_audio(id);
                                cx.notify();
                            }
                        })),
                    );
                }
                group = group.child(row);
            }
        }
        if draft.recordings {
            for (key, title) in TRACKS {
                group = group.child(
                    option_switch(key, tr(title), draft.policy.track(key)).on_click(cx.listener(
                        move |app, _, _, cx| {
                            if app.active == campaign && app.server.draft.recordings {
                                app.server.draft.toggle_track(key);
                                cx.notify();
                            }
                        },
                    )),
                );
            }
            group = mixed_warning(group, &draft.policy).child(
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

impl Desktop {
    pub(in crate::ui) fn connection_control(&self, cx: &Context<Self>) -> impl IntoElement {
        use quill_design::navigation::cloud_status;
        let active = self.active;
        let panel = &self.server;
        let link = active.and_then(|id| panel.publication(id));
        let profile = link
            .and_then(|l| l.profile.as_ref())
            .filter(|p| p.root == self.settings.root);
        let paused = profile.is_some_and(|p| p.scope.paused);
        let linked = profile.is_some()
            && panel.client.is_some()
            && !panel.rejected()
            && !panel.login_changed;
        let action = if panel.account_name().is_none() {
            tr("Sign in")
        } else if !linked {
            tr("Connected Devices")
        } else if paused {
            tr("Check local changes")
        } else {
            tr("Check sync and recovery")
        };
        let retrying = linked && !paused && link.is_some_and(|l| l.status == "Offline · retrying");
        let offline = !linked || paused || retrying;
        let (icon, status) = cloud_status(
            !offline,
            linked && paused,
            link.map_or((false, false), |l| l.direction),
        );
        let status = if retrying {
            tr("Offline · retrying")
        } else {
            tr(status)
        };
        let hint = format!("{} · {status} · {action}", tr("PWQ Server"));
        control("campaign-connection")
            .flex_none()
            .rounded_none()
            .w(px(29.))
            .h(ui_px(28.))
            .p_0()
            .flex()
            .items_center()
            .justify_center()
            .aria_label(hint.clone())
            .child(glyph(icon.path(), 18., if offline { MUTED } else { DIE }))
            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(hint.clone())).into())
            .on_click(cx.listener(move |app, _, _, cx| {
                if active != app.active || app.dialog.is_some() {
                    return;
                }
                app.menu = None;
                if app.server.account_name().is_none() {
                    app.open_sign_in(cx);
                    return;
                }
                app.server.focus_publication(active);
                app.settings_at(SettingsPage::Devices, cx);
                if linked
                    && app.server.client.is_some()
                    && !app.server.rejected()
                    && !app.server.login_changed
                    && let Some(campaign) = active
                {
                    app.preview_outbox(campaign, cx);
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn personal_choices_are_independent_of_general_metadata() {
        let mut policy = Scope {
            metadata: true,
            ..Scope::default()
        };
        for expected in [
            vec![],
            vec!["searches"],
            vec!["views"],
            vec!["atlas"],
            vec!["pins"],
        ] {
            policy.searches = expected.contains(&"searches");
            policy.views = expected.contains(&"views");
            policy.atlas = expected.contains(&"atlas");
            policy.pin_preferences = expected.contains(&"pins");
            let enabled = private_sections(&policy)
                .into_iter()
                .filter(|row| row.3)
                .map(|row| row.0)
                .collect::<Vec<_>>();
            assert_eq!(enabled, expected);
        }
    }

    #[test]
    fn excluding_a_voice_disables_fallback_mixes_until_explicitly_enabled() {
        for excluded in ["microphone", "speaker"] {
            let mut draft = Draft::default();
            draft.toggle_track(excluded);
            assert!(!draft.policy.track(excluded));
            assert!(!draft.policy.track("mixed"));
            draft.toggle_track(excluded);
            assert!(draft.policy.track(excluded));
            assert!(!draft.policy.track("mixed"));
            draft.toggle_track("speaker");
            draft.toggle_track("microphone");
            assert!(!draft.policy.has_audio());
            draft.toggle_track("mixed");
            assert!(draft.policy.track("mixed"));
            assert!(!draft.policy.track("microphone"));
            assert!(!draft.policy.track("speaker"));
        }
    }

    #[test]
    fn current_session_selection_survives_restart_without_future_sessions_or_extra_audio()
    -> serde_json::Result<()> {
        let listed: Vec<_> = (0..PAGE * 3).map(|_| Uuid::new_v4()).collect();
        let hidden = Uuid::new_v4();
        for legacy_audio in [false, true] {
            let mut draft = Draft {
                recordings: true,
                policy: Scope {
                    paused: true,
                    sessions: Some([hidden, listed[0]].into()),
                    selected_recordings: (!legacy_audio).then(|| [listed[0], listed[2]].into()),
                    ..Scope::default()
                },
                ..Draft::default()
            };
            draft.select_current(&listed);
            let saved: Scope = serde_json::from_slice(&serde_json::to_vec(&draft.policy)?)?;
            assert!(saved.paused && saved.includes(hidden));
            assert!(listed.iter().all(|&id| saved.includes(id)));
            assert!(!saved.includes(Uuid::new_v4()));
            let mut expected = std::collections::BTreeSet::from([listed[0]]);
            if legacy_audio {
                expected.insert(hidden);
            }
            assert_eq!(saved.selected_recordings, Some(expected));
            draft.clear_selection();
            assert_eq!(draft.policy.sessions, Some(Default::default()));
            draft.select_current(&listed);
            assert_eq!(draft.policy.selected_recordings, Some(Default::default()));
        }
        Ok(())
    }

    #[test]
    fn stale_bulk_actions_leave_all_sessions_mode_untouched() {
        let mut draft = Draft::default();
        draft.select_current(&[Uuid::new_v4()]);
        draft.clear_selection();
        assert!(draft.policy.sessions.is_none());
        assert!(draft.policy.selected_recordings.is_none());
    }

    #[test]
    fn toggling_a_transcript_never_reselects_its_recording() {
        let mut draft = Draft::default();
        let id = Uuid::new_v4();
        draft.policy.sessions = Some(Default::default());
        draft.toggle_recordings();
        let allowed = |draft: &Draft| {
            draft
                .policy
                .selected_recordings
                .as_ref()
                .is_some_and(|ids| ids.contains(&id))
        };
        draft.toggle_audio(id);
        assert!(!allowed(&draft));
        draft.toggle_session(id);
        assert!(!allowed(&draft));
        draft.toggle_audio(id);
        assert!(allowed(&draft));
        draft.toggle_session(id);
        draft.toggle_session(id);
        assert!(!allowed(&draft));
        draft.toggle_recordings();
        draft.toggle_audio(id);
        assert!(!allowed(&draft));
    }
}

// A local diagnostic snapshot for the manual. No client, credentials or server I/O.
#[cfg(pwq_knowledge_capture)]
impl Desktop {
    pub(in crate::ui) fn capture_sync_status(&mut self, cx: &mut Context<Self>) {
        let campaign = self.active.expect("demo campaign");
        let link = &mut self.server.current;
        link.profile = Some(Profile {
            url: "https://table.example.org/game".into(),
            workspace: Workspace {
                id: Uuid::new_v4(),
                name: "Lantern Coast".into(),
                role: "owner".into(),
                user_id: None,
                username: "robin".into(),
                campaign_id: Some(campaign),
                owned_campaigns: vec![campaign],
                departed_campaigns: vec![],
                campaign_roles: Default::default(),
            },
            campaign,
            root: self.settings.root.clone(),
            recordings: false,
            scope: Scope {
                metadata: true,
                ..Scope::default()
            },
        });
        link.outbox = Some(Snapshot {
            sessions: vec!["The Silent Beacon · 1 / 1".into()],
            checks: [
                ("Campaign members", SyncState::Confirmed),
                ("Actors", SyncState::Review),
                ("Chapters", SyncState::Pending),
            ]
            .into_iter()
            .map(|(name, state)| Check {
                name,
                state,
                revision: None,
                target: None,
            })
            .collect(),
            recovery: String::new(),
        });
        self.open_settings_form(SettingsPage::Devices, cx);
    }
}
