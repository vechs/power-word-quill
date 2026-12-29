//! An explicit, one-campaign grant review. The dialog never contains a key.
use super::*;
use crate::server::developer::{Audience, Features, Grant, Operation, Read, Scope};

pub(in crate::ui) struct Developer {
    pub(in crate::ui) parent: Option<Box<Dialog>>,
    scope: Scope,
    origin: String,
    campaign: String,
    link: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
    features: Features,
    grants: Vec<Grant>,
    audience: Audience,
    scopes: Vec<Read>,
    review: Option<Operation>,
    busy: bool,
    notice: &'static str,
    page: usize,
}

impl Drop for Developer {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
    }
}

impl Developer {
    fn new(
        scope: Scope,
        origin: String,
        campaign: String,
        link: Arc<AtomicBool>,
        features: Features,
    ) -> Self {
        Self {
            parent: None,
            scope,
            origin,
            campaign,
            link,
            closed: Arc::default(),
            features,
            grants: vec![],
            audience: if features.developer_api {
                Audience::Api
            } else {
                Audience::Mcp
            },
            scopes: vec![],
            review: None,
            busy: false,
            notice: "",
            page: 0,
        }
    }
    fn current(&self, app: &Desktop) -> bool {
        #[cfg(pwq_knowledge_capture)]
        if self.scope.account.is_nil() && app.settings.demo {
            return true;
        }
        app.document_profile().is_some_and(|p| {
            p.campaign == self.scope.campaign
                && p.workspace.id == self.scope.workspace
                && p.workspace.user_id == Some(self.scope.account)
                && self.origin == p.url
                && Arc::ptr_eq(&self.link, &app.server.current.material_stop)
                && !self.link.load(Ordering::Acquire)
        })
    }
}

fn audience(value: Audience) -> &'static str {
    match value {
        Audience::Api => "API",
        Audience::Mcp => tr("Hosted MCP"),
    }
}

fn permission(scope: Read) -> &'static str {
    match scope {
        Read::Sessions => tr("Session titles"),
        Read::Knowledge => tr("Knowledge excerpts"),
        Read::Notes => tr("Notes and handouts"),
    }
}

fn summary(kind: Audience, scopes: &[Read]) -> String {
    format!(
        "{}  ·  {}",
        audience(kind),
        scopes
            .iter()
            .copied()
            .map(permission)
            .collect::<Vec<_>>()
            .join("  ·  ")
    )
}

impl Desktop {
    pub(in crate::ui) fn discover_developer(&mut self, cx: &Context<Self>) {
        self.server.developer = None;
        let Some(profile) = self.document_profile() else {
            return;
        };
        let link = Arc::clone(&self.server.current.material_stop);
        let Some(api) = self.server.client_for(&profile.url, &link) else {
            return;
        };
        let task = self
            .runtime
            .spawn_blocking(move || api.developer_features());
        cx.spawn(async move |this, cx| {
            let Some(features) = task.await.ok().flatten() else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if app.showing_devices()
                    && Arc::ptr_eq(&link, &app.server.current.material_stop)
                    && !link.load(Ordering::Acquire)
                    && app.document_profile().is_some()
                {
                    app.server.developer = Some((link, features));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn developer_button(&self, group: Div, cx: &Context<Self>) -> Div {
        let Some((link, features)) = &self.server.developer else {
            return group;
        };
        if !self.showing_devices()
            || self.document_profile().is_none()
            || !Arc::ptr_eq(link, &self.server.current.material_stop)
            || link.load(Ordering::Acquire)
        {
            return group;
        }
        let link = Arc::clone(link);
        let features = *features;
        group.child(
            button("developer-portal", tr("Developer portal")).on_click(cx.listener(
                move |v, _, _, cx| {
                    let Some(p) = v.document_profile() else {
                        return;
                    };
                    let Some(account) = p.workspace.user_id else {
                        return;
                    };
                    if !v.showing_devices() || !Arc::ptr_eq(&link, &v.server.current.material_stop)
                    {
                        return;
                    }
                    let Some(campaign) = v.campaigns.iter().find(|c| c.id == p.campaign) else {
                        return;
                    };
                    let scope = Scope {
                        account,
                        workspace: p.workspace.id,
                        campaign: p.campaign,
                    };
                    let mut panel = Developer::new(
                        scope,
                        p.url.clone(),
                        format!("{}  ·  {}", p.workspace.name, campaign.name),
                        Arc::clone(&link),
                        features,
                    );
                    panel.parent = v.dialog.take().map(Box::new);
                    v.dialog = Some(Dialog::Developer(Box::new(panel)));
                    v.developer_action(Operation::List, cx);
                },
            )),
        )
    }

    fn developer_action(&mut self, op: Operation, cx: &mut Context<Self>) {
        let Some(Dialog::Developer(d)) = &self.dialog else {
            return;
        };
        if d.busy || !d.current(self) || (op != Operation::List && d.review.as_ref() != Some(&op)) {
            return;
        }
        let Some(api) = self.server.client_for(&d.origin, &d.link) else {
            return;
        };
        if !self.server.still_saved(&d.origin) {
            return;
        }
        let scope = d.scope;
        let closed = Arc::clone(&d.closed);
        let check = Arc::clone(&closed);
        let Some(Dialog::Developer(d)) = &mut self.dialog else {
            return;
        };
        d.review = None;
        d.busy = true;
        d.notice = "";
        cx.notify();
        let task = self
            .runtime
            .spawn_blocking(move || api.developer(scope, &op, &check));
        cx.spawn(async move |this, cx| {
            let result = task.await.ok().flatten();
            let _ = this.update(cx, |app, cx| {
                let Some(Dialog::Developer(d)) = &app.dialog else {
                    return;
                };
                if !Arc::ptr_eq(&closed, &d.closed)
                    || !d.current(app)
                    || !app.server.still_saved(&d.origin)
                {
                    return;
                }
                let Some(Dialog::Developer(d)) = &mut app.dialog else {
                    return;
                };
                d.busy = false;
                d.page = 0;
                d.scopes.clear();
                if let Some(result) = result {
                    d.grants = result.grants;
                    d.features = result.features;
                    if !d.features.allows(d.audience) {
                        d.audience = if d.features.developer_api {
                            Audience::Api
                        } else {
                            Audience::Mcp
                        };
                    }
                    if let Some(key) = result.issued {
                        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                            key.as_str().to_owned(),
                        ));
                        d.notice = "Key copied. Clear the clipboard after pasting.";
                    }
                } else {
                    d.grants.clear();
                    d.notice = "Could not verify access. Refresh before trying again.";
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(in crate::ui) fn developer_form(
        &self,
        d: &Developer,
        cx: &Context<Self>,
    ) -> (String, Div, Option<Stateful<Div>>) {
        let title = tr("Developer portal").to_owned();
        if !d.current(self) {
            return (
                title,
                div().child(label(tr(LOGIN_CHANGED)).whitespace_normal()),
                None,
            );
        }
        let mut form = div().flex().flex_col().gap_3().child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(heading(d.campaign.clone()))
                        .child(label(d.origin.clone())),
                )
                .child(
                    label(tr("Read only"))
                        .text_color(color(ACCENT))
                        .bg(color(SELECTED))
                        .px_2()
                        .py_1()
                        .rounded_md(),
                ),
        );
        if d.busy {
            return (title, form.child(label(tr("Connecting…"))), None);
        }
        if !d.notice.is_empty() {
            form = form.child(
                label(tr(d.notice))
                    .text_color(color(ACCENT))
                    .whitespace_normal(),
            );
        }
        if d.notice == "Could not verify access. Refresh before trying again." {
            return (
                title,
                form.child(
                    button("grant-retry", tr("Refresh")).on_click(
                        cx.listener(|v, _, _, cx| v.developer_action(Operation::List, cx)),
                    ),
                ),
                None,
            );
        }
        if let Some(op) = d.review.clone() {
            let (action, description, warning) = match &op {
                Operation::Issue(a, s) => (
                    tr("Issue and copy key"),
                    summary(*a, s),
                    tr(
                        "Anyone with this key can read the selected data until expiry or revocation. The clipboard may sync across devices.",
                    ),
                ),
                Operation::Revoke(g) => (
                    tr("Revoke"),
                    format!(
                        "{}  ·  {}",
                        &g.id.to_string()[..8],
                        summary(g.audience, &g.scopes)
                    ),
                    tr("Revoking access stops future updates. Saved copies stay on the device."),
                ),
                Operation::List => unreachable!(),
            };
            form = form
                .child(heading(description))
                .child(label(warning).whitespace_normal())
                .child(
                    button("grant-back", tr("Back")).on_click(cx.listener(|v, _, _, cx| {
                        if let Some(Dialog::Developer(d)) = &mut v.dialog {
                            d.review = None;
                            cx.notify();
                        }
                    })),
                );
            return (
                title,
                form,
                Some(
                    button("grant-confirm", action).on_click(
                        cx.listener(move |v, _, _, cx| v.developer_action(op.clone(), cx)),
                    ),
                ),
            );
        }
        let mut kinds = div().flex().items_center().flex_wrap().gap_2();
        for (i, a) in [Audience::Api, Audience::Mcp].into_iter().enumerate() {
            if !d.features.allows(a) {
                continue;
            }
            kinds = kinds.child(
                library::choice(("grant-type", i), audience(a), d.audience == a).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if let Some(Dialog::Developer(d)) = &mut v.dialog
                            && !d.busy
                        {
                            d.audience = a;
                            d.scopes.clear();
                            cx.notify();
                        }
                    }),
                ),
            );
        }
        let mut editor = setting_group(tr("New key")).child(kinds);
        for (i, s) in [Read::Sessions, Read::Knowledge, Read::Notes]
            .into_iter()
            .enumerate()
        {
            editor = editor.child(
                option_switch(
                    ["grant-sessions", "grant-knowledge", "grant-notes"][i],
                    permission(s),
                    d.scopes.contains(&s),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(Dialog::Developer(d)) = &mut v.dialog
                        && !d.busy
                    {
                        if d.scopes.contains(&s) {
                            d.scopes.retain(|item| *item != s);
                        } else {
                            d.scopes.push(s);
                        }
                        cx.notify();
                    }
                })),
            );
        }
        let mut active = setting_group(tr("Active keys"));
        if d.grants.is_empty() && d.notice.is_empty() {
            active = active.child(label(tr("No active keys")));
        }
        for (i, g) in d.grants.iter().enumerate().skip(d.page * 4).take(4) {
            let grant = g.clone();
            let expiry = g
                .expiry()
                .map(|time| time.strftime("%Y-%m-%d %H:%M UTC").to_string())
                .unwrap_or_default();
            active = active.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().child(summary(g.audience, &g.scopes)))
                            .child(label(format!(
                                "{}  ·  {} {expiry}",
                                &g.id.to_string()[..8],
                                tr("Expires")
                            ))),
                    )
                    .child(
                        button(("grant-revoke", i), tr("Revoke")).on_click(cx.listener(
                            move |v, _, _, cx| {
                                if let Some(Dialog::Developer(d)) = &mut v.dialog
                                    && !d.busy
                                    && d.grants.contains(&grant)
                                {
                                    d.review = Some(Operation::Revoke(grant.clone()));
                                    cx.notify();
                                }
                            },
                        )),
                    ),
            );
        }
        let mut nav = div().flex().gap_2().child(
            button("grant-refresh", tr("Refresh"))
                .on_click(cx.listener(|v, _, _, cx| v.developer_action(Operation::List, cx))),
        );
        for (id, name, page) in [
            ("grant-prev", tr("Previous"), d.page.checked_sub(1)),
            (
                "grant-next",
                tr("Next"),
                ((d.page + 1) * 4 < d.grants.len()).then_some(d.page + 1),
            ),
        ] {
            if let Some(page) = page {
                nav = nav.child(button(id, name).on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(Dialog::Developer(d)) = &mut v.dialog {
                        d.page = page;
                        cx.notify();
                    }
                })));
            }
        }
        form = form.child(editor).child(active.child(nav));
        let action = (!d.scopes.is_empty()).then(|| {
            button("grant-review", tr("Review")).on_click(cx.listener(|v, _, _, cx| {
                if let Some(Dialog::Developer(d)) = &mut v.dialog
                    && !d.busy
                    && !d.scopes.is_empty()
                {
                    d.review = Some(Operation::Issue(d.audience, d.scopes.clone()));
                    cx.notify();
                }
            }))
        });
        (title, form, action)
    }

    #[cfg(pwq_knowledge_capture)]
    pub(in crate::ui) fn capture_developer(&mut self, cx: &mut Context<Self>) {
        let scope = Scope {
            account: Uuid::nil(),
            workspace: Uuid::from_u128(1),
            campaign: Uuid::from_u128(2),
        };
        let mut panel = Developer::new(
            scope,
            "https://quill.example.org".into(),
            "Lantern Coast  ·  The Hollow Beacon".into(),
            Arc::default(),
            Features {
                developer_api: true,
                hosted_mcp: true,
            },
        );
        panel.scopes = vec![Read::Knowledge, Read::Notes];
        panel.grants.push(Grant {
            id: Uuid::from_u128(0x68cd2e00000000000000000000000000),
            workspace: scope.workspace,
            campaign: scope.campaign,
            audience: Audience::Mcp,
            scopes: vec![Read::Sessions],
            expires: "2030-04-17T18:00:00Z".into(),
        });
        self.dialog = Some(Dialog::Developer(Box::new(panel)));
        cx.notify();
    }
}
