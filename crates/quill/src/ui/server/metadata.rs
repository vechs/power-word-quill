//! Review a single metadata section against a fresh, authenticated server read.
use super::*;
use crate::server::Fault;
use crate::server::metadata::{Choice, Comparison, ReviewKey};
pub(super) struct Panel {
    item: Arc<Comparison>,
    checking: bool,
    selected: Option<Choice>,
    page: usize,
    rows: Vec<String>,
    generation: Arc<AtomicBool>,
}
fn differences(path: &str, a: &serde_json::Value, b: &serde_json::Value, out: &mut Vec<String>) {
    if a == b || out.len() >= 500 {
        return;
    }
    if let (Some(left), Some(right)) = (a.as_object(), b.as_object()) {
        for key in left
            .keys()
            .chain(right.keys().filter(|k| !left.contains_key(*k)))
        {
            differences(&format!("{path} / {key}"), &a[key], &b[key], out);
        }
    } else {
        let compact = |v: &serde_json::Value| {
            let text = v.to_string();
            let mut s = text.chars().take(220).collect::<String>();
            if s.len() < text.len() {
                s.push('…');
            }
            s
        };
        out.push(format!(
            "{}\n{} · {}\n{} · {}",
            path.trim_start_matches(" / "),
            tr("Desktop"),
            compact(a),
            tr("Server"),
            compact(b)
        ));
    }
}
impl Desktop {
    pub(super) fn metadata_review(
        &mut self,
        campaign: Uuid,
        target: Option<ReviewKey>,
        cx: &mut Context<Self>,
    ) {
        if self.active != Some(campaign)
            || self.server.login_changed
            || self.server.rejected()
            || self.server.draft.editing
            || self.server.metadata_read.is_some()
        {
            return;
        }
        if self.server.metadata.is_some() {
            if target.is_some() {
                return;
            }
            self.server.metadata = None;
            cx.notify();
            return;
        }
        let link = &self.server.current;
        let Some(p) = link.profile.clone().filter(|p| {
            p.campaign == campaign
                && p.root == self.settings.root
                && p.scope.has_private()
                && !p.scope.paused
        }) else {
            return;
        };
        let Some(api) = self.server.client_for(&p.url, &link.material_stop) else {
            return;
        };
        let generation = Arc::clone(&link.publication_stop);
        let names: std::collections::BTreeMap<_, _> = self
            .references
            .documents
            .iter()
            .filter(|d| {
                p.scope.pin_preferences && d.replaceable() && self.active == Some(p.campaign)
            })
            .map(|d| (d.id.to_string(), d.title.clone()))
            .collect();
        let request = Arc::new(());
        self.server.metadata_read = Some(Arc::clone(&request));
        cx.notify();
        let task = self.runtime.spawn_blocking(move || {
            let item = p.metadata_comparison(target).map_err(|_| Fault::Data)?;
            if let Some(i) = &item {
                i.verify(&p, &api)?;
            }
            Ok::<_, Fault>(item.map(|item| {
                let mut rows = vec![];
                if item.kind == "identities" {
                    for (source, body) in
                        [(tr("Desktop"), &item.local), (tr("Server"), &item.remote)]
                    {
                        let start = rows.len();
                        for speaker in body.as_object().into_iter().flat_map(|m| m.values()) {
                            let name = speaker["name"].as_str().unwrap_or_default();
                            for entry in speaker["bindings"].as_array().into_iter().flatten() {
                                let kind = if entry["kind"] == "discord_id" {
                                    tr("Discord ID")
                                } else {
                                    tr("Alias")
                                };
                                let value = entry["value"].as_str().unwrap_or_default();
                                rows.push(format!("{source} · {name} · {kind} · {value}"));
                            }
                        }
                        rows.insert(start, format!("{source} · {}", rows.len() - start));
                    }
                    rows.insert(0, format!("{} · {}", p.url, p.workspace.name));
                } else if item.kind == "pins" {
                    for (source, body) in
                        [(tr("Desktop"), &item.local), (tr("Server"), &item.remote)]
                    {
                        for (index, entry) in
                            body["order"].as_array().into_iter().flatten().enumerate()
                        {
                            let name = entry["id"]
                                .as_str()
                                .and_then(|id| names.get(id))
                                .map_or_else(|| tr("Unavailable"), String::as_str);
                            let status = if entry["active"].as_bool() == Some(true) {
                                tr("ACTIVE")
                            } else {
                                tr("INACTIVE")
                            };
                            rows.push(format!("{source} · {} · {name} · {status}", index + 1));
                        }
                    }
                } else if item.kind == "atlas" && item.remote.is_null() {
                    differences("", &item.local, &serde_json::json!({}), &mut rows);
                } else {
                    differences("", &item.local, &item.remote, &mut rows);
                }
                Panel {
                    item: Arc::new(item),
                    rows,
                    checking: false,
                    selected: None,
                    page: 0,
                    generation,
                }
            }))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |app, cx| {
                if !app
                    .server
                    .metadata_read
                    .as_ref()
                    .is_some_and(|read| Arc::ptr_eq(read, &request))
                {
                    return;
                }
                app.server.metadata_read = None;
                cx.notify();
                if app.active != Some(campaign)
                    || !matches!(
                        app.dialog,
                        Some(Dialog::Settings {
                            page: SettingsPage::Devices,
                            ..
                        })
                    )
                    || app.server.login_changed
                    || app.server.rejected()
                    || app.server.draft.editing
                    || !app.server.current.profile.as_ref().is_some_and(|p| {
                        p.campaign == campaign && p.root == app.settings.root && !p.scope.paused
                    })
                {
                    return;
                }
                if target.is_some() && !matches!(result, Ok(Ok(Some(_)))) {
                    app.server.current.outbox = None;
                }
                match result {
                    Ok(Ok(Some(panel)))
                        if Arc::ptr_eq(&panel.generation, &app.server.current.publication_stop)
                            && !panel.generation.load(Ordering::Acquire) =>
                    {
                        app.server.metadata = Some(panel)
                    }
                    Ok(Ok(None)) => app.inform(tr("No pending work found."), cx),
                    Ok(Ok(Some(_))) => return,
                    Ok(Err(issue)) => app.error = Some(tr(issue.status().0).into()),
                    _ => app.error = Some(tr("Could not check local changes.").into()),
                }
                cx.notify();
            });
        })
        .detach();
    }
    pub(super) fn metadata_panel(&self, group: Div, cx: &Context<Self>) -> Div {
        let Some(panel) = self.server.metadata.as_ref().filter(|s| {
            Arc::ptr_eq(&s.generation, &self.server.current.publication_stop)
                && !s.generation.load(Ordering::Acquire)
        }) else {
            return group;
        };
        let title = title(panel.item.kind);
        let mut group = group.child(heading(title));
        for line in panel.rows.iter().skip(panel.page * 4).take(4) {
            group = group.child(label(line.clone()).whitespace_normal());
        }
        let mut row = div().flex().flex_wrap().gap_2();
        if panel.page > 0 {
            row = row.child(button("meta-back", tr("Previous")).on_click(cx.listener(
                |s, _, _, cx| {
                    if let Some(p) = s.server.metadata.as_mut() {
                        p.page = p.page.saturating_sub(1);
                        cx.notify();
                    }
                },
            )));
        }
        if panel.rows.len() > (panel.page + 1) * 4 {
            row = row.child(button("meta-next", tr("Next")).on_click(cx.listener(
                |s, _, _, cx| {
                    if let Some(p) = s.server.metadata.as_mut() {
                        p.page += 1;
                        cx.notify();
                    }
                },
            )));
        }
        for (id, name, choice) in [
            (
                "meta-local",
                if matches!(panel.item.kind, "identities" | "atlas") {
                    tr("Send desktop copy")
                } else {
                    tr("Keep desktop version")
                },
                Choice::Desktop,
            ),
            ("meta-remote", tr("Server copy"), Choice::Server),
            ("meta-merge", tr("Merge"), Choice::Merge),
        ] {
            if (matches!(choice, Choice::Merge) && panel.item.merged.is_none())
                || (matches!(choice, Choice::Server) && panel.item.remote.is_null())
            {
                continue;
            }
            row = row.child(
                button(id, name)
                    .when(
                        panel.selected.is_some_and(|v| {
                            matches!(
                                (v, choice),
                                (Choice::Desktop, Choice::Desktop)
                                    | (Choice::Server, Choice::Server)
                                    | (Choice::Merge, Choice::Merge)
                            )
                        }),
                        |v| v.bg(color(ACCENT)).text_color(color(BACKGROUND)),
                    )
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(p) = s.server.metadata.as_mut()
                            && !p.checking
                        {
                            p.selected = Some(choice);
                            cx.notify();
                        }
                    })),
            );
        }
        if panel.selected.is_some() && !panel.checking && self.live.is_none() {
            row = row.child(
                button("meta-apply", tr("Apply choices"))
                    .on_click(cx.listener(|app, _, _, cx| app.apply_metadata(cx))),
            );
        }
        group.child(row)
    }
    fn apply_metadata(&mut self, cx: &Context<Self>) {
        let link = &self.server.current;
        let Some(profile) = link.profile.clone() else {
            return;
        };
        let Some(api) = self.server.client_for(&profile.url, &link.material_stop) else {
            return;
        };
        let Some(panel) = self.server.metadata.as_mut() else {
            return;
        };
        let Some(choice) = panel.selected else { return };
        if self.live.is_some() || panel.checking || !panel.item.current(&profile) {
            return;
        }
        panel.checking = true;
        let generation = Arc::clone(&panel.generation);
        let ticket = Arc::clone(&panel.item);
        let item = Arc::clone(&ticket);
        let task = self
            .runtime
            .spawn_blocking(move || item.verify(&profile, &api));
        cx.spawn(async move |this, cx| {
            let verified = task.await.unwrap_or(Err(Fault::Data));
            let _ = this.update(cx, |app, cx| {
                let current = &mut app.server.current;
                if !Arc::ptr_eq(&current.publication_stop, &generation)
                    || generation.load(Ordering::Acquire)
                {
                    return;
                }
                if !app
                    .server
                    .metadata
                    .as_ref()
                    .is_some_and(|p| Arc::ptr_eq(&p.item, &ticket))
                {
                    return;
                }
                let Some(panel) = app.server.metadata.take() else {
                    return;
                };
                current.outbox = None;
                if let Err(issue) = verified {
                    app.error = Some(tr(issue.status().0).into());
                } else if !panel.checking
                    || app.live.is_some()
                    || !current.profile.as_ref().is_some_and(|p| {
                        app.active == Some(p.campaign)
                            && p.root == app.settings.root
                            && panel.item.apply(p, choice, &mut app.settings).is_ok()
                    })
                {
                    app.error = Some(
                        tr("Review failed. Check access and compare the latest version.").into(),
                    );
                } else {
                    app.server
                        .current
                        .retry_requested
                        .get_or_insert(Retry::Reviewed(panel.item.kind));
                    app.server.current.next = Instant::now();
                    app.load_campaigns(cx);
                    if matches!(panel.item.kind, "views" | "atlas") {
                        app.refresh_portable_views(cx);
                    }
                    if let Some(Dialog::Settings { draft, .. }) = &mut app.dialog {
                        draft
                            .speaker_bindings
                            .clone_from(&app.settings.speaker_bindings);
                        draft.speaker_ids.clone_from(&app.settings.speaker_ids);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

pub(super) fn title(kind: &str) -> &'static str {
    match kind {
        "inventory" => tr("Sync private campaign data"),
        "actors" => tr("Actors"),
        "identities" => tr("Sync speaker identities"),
        "vocabulary" => tr("Approved spellings"),
        "attribution" => tr("Guests and speaker tracks"),
        "searches" => tr("Saved searches"),
        "views" => tr("Saved views"),
        "atlas" => tr("Private atlas"),
        "pins" => tr("Reference preferences"),
        "references" => tr("References"),
        "chapters" => tr("Chapters"),
        _ => tr("Campaign members"),
    }
}
