//! Desktop account preferences. Credential changes require browser sign-in.
use super::*;
use library::Audience;
mod plugins;
pub(in crate::ui) use plugins::{Editor as DeviceEditor, device::DevicePlugins};
mod profile;
mod usage;
pub(super) use profile::Appearance;

fn browser_url(origin_url: &str) -> Option<String> {
    (origin(origin_url).as_deref() == Some(origin_url)).then(|| format!("{origin_url}/#account"))
}

#[derive(serde::Deserialize)]
struct Preferences {
    username: String,
    #[serde(default)]
    managed_billing: bool,
    #[serde(
        default,
        deserialize_with = "quill_sync::AccountPreferences::plugin_inventory"
    )]
    plugins: serde_json::Value,
    display_name: String,
    default_visibility: Audience,
    version: u64,
    #[serde(default)]
    preferences: serde_json::Value,
}

pub(in crate::ui) enum AccountPage {
    Profile,
    Preferences,
}

pub(in crate::ui) struct Personal {
    page: AccountPage,
    profile: Preferences,
    name: Field,
    saving: bool,
    scope: Arc<AtomicBool>,
    usage: Option<usage::Usage>,
    plugin: Option<plugins::Editor>,
    dashboard: Option<plugins::scope::Snapshot>,
    id: Uuid,
}

impl Preferences {
    fn plan_page(&self) -> Option<quill_design::plugins::Page> {
        quill_design::plugins::plan_page(&self.plugins, self.managed_billing)
    }
}

impl Panel {
    pub(in crate::ui) fn can_manage(&self) -> bool {
        self.account
            .as_ref()
            .zip(self.client.as_ref())
            .is_some_and(|(url, api)| api.active_for(url, &self.stop))
    }
}

impl Desktop {
    pub(in crate::ui) fn security_settings(&self, cx: &Context<Self>) {
        if let Some(url) = self.server.account.as_deref().and_then(browser_url) {
            cx.open_url(&url);
        }
    }

    pub(super) fn session_controls(&self, group: Div) -> Div {
        if !self.server.can_manage() {
            return group;
        }
        let Some(url) = self.server.account.as_deref().and_then(browser_url) else {
            return group;
        };
        group.child(
            button("manage-account", tr("Manage account in browser"))
                .on_click(move |_, _, cx| cx.open_url(&url)),
        )
    }

    // Reuse the device credential. A 401 invalidates the shared Api. Network
    // failures, old servers and workspace access errors do not end the login.
    pub(in crate::ui) fn load_personal(&mut self, page: Option<AccountPage>, cx: &Context<Self>) {
        self.load_plugin_settings(page, None, cx);
    }

    // Always re-fetch the authorised page before following a navigation link.
    fn load_plugin_settings(
        &mut self,
        page: Option<AccountPage>,
        target: Option<(quill_design::plugins::Slot, String)>,
        cx: &Context<Self>,
    ) {
        let selection = if matches!(page, Some(AccountPage::Preferences)) {
            plugins::scope::Selection::current(self)
        } else {
            None
        };
        let panel = &mut self.server;
        let Some(api) = panel
            .account
            .as_ref()
            .and_then(|url| panel.client_for(url, &panel.stop))
        else {
            return;
        };
        let stop = Arc::clone(&panel.stop);
        panel.next_check = std::time::Instant::now() + Duration::from_secs(300);
        let check = panel.next_check;
        let req = self.runtime.spawn_blocking(move || {
            let profile = api.get::<Preferences>("account/settings").ok()?;
            let dashboard = selection.and_then(|s| s.snapshot(&api, &profile.plugins));
            Some((profile, dashboard))
        });
        cx.spawn(async move |this, cx| {
            let result = req.await.ok().flatten();
            let _ = this.update(cx, |v, cx| {
                if !Arc::ptr_eq(&v.server.stop, &stop)
                    || stop.load(Ordering::Acquire)
                    || check != v.server.next_check
                {
                    return;
                }
                if v.server.rejected() {
                    v.poll_server(cx);
                    return;
                }
                if let Some((profile, dashboard)) = result {
                    v.remember_plugin_links(&profile);
                    v.receive_appearance(&profile, cx);

                    v.server.display_name.clone_from(&profile.display_name);
                    v.update_default_visibility(profile.default_visibility);
                    if let Some(page) = page
                        && v.dialog.is_none()
                        && v.menu.is_none()
                    {
                        let name = field(profile.display_name.clone(), cx);
                        v.dialog = Some(Dialog::Personal(Box::new(Personal {
                            page,
                            profile,
                            name,
                            saving: false,
                            scope: Arc::clone(&stop),
                            usage: None,
                            plugin: None,
                            dashboard,
                            id: Uuid::new_v4(),
                        })));
                        if let Some((slot, path)) = target
                            && let Some(Dialog::Personal(f)) = &v.dialog
                        {
                            if let Some(item) =
                                quill_design::plugins::account_pages(&f.profile.plugins)
                                    .into_iter()
                                    .find(|p| p.path() == path && p.contributes(slot))
                                && v.plugin_pages(f).contains(&item)
                            {
                                v.activate_account_plugin(f.id, &item, cx);
                            } else {
                                v.dialog = None;
                                v.error = Some(tr("This plugin is no longer available.").into());
                            }
                        }
                    }
                    cx.notify();
                } else if page.is_some() {
                    v.error = Some(
                        tr("Could not load the editor. Check the server and try again.").into(),
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(in crate::ui) fn personal_form(
        &self,
        form: &Personal,
        cx: &Context<Self>,
    ) -> (String, Div, Option<Stateful<Div>>) {
        #[cfg(pwq_knowledge_capture)]
        if self.settings.demo
            && form.id.is_nil()
            && let Some(editor) = &form.plugin
        {
            return editor.render(false, None, cx);
        }
        #[cfg(pwq_knowledge_capture)]
        if self.settings.demo
            && form.id.is_nil()
            && let Some(usage) = &form.usage
            && let Some(plan) = form.profile.plan_page()
        {
            return (
                plan.title.clone(),
                self.usage_form(usage, form.id, &plan, cx),
                None,
            );
        }
        if !Arc::ptr_eq(&form.scope, &self.server.stop) || !self.server.can_manage() {
            return (
                tr("Preferences").into(),
                div().child(label(tr(LOGIN_CHANGED)).whitespace_normal()),
                None,
            );
        }
        if let Some(usage) = &form.usage
            && let Some(plan) = form.profile.plan_page()
            && self
                .server
                .account
                .as_deref()
                .and_then(signin::plan_url)
                .is_some()
        {
            return (
                tr(&plan.title).to_owned(),
                self.usage_form(usage, form.id, &plan, cx),
                None,
            );
        }
        if let Some(editor) = &form.plugin {
            if !self.plugin_pages(form).contains(&editor.page) {
                return (
                    tr("Preferences").into(),
                    div().child(label(tr(LOGIN_CHANGED))),
                    None,
                );
            }
            return editor.render(form.saving, self.current_dashboard(form), cx);
        }
        let mut view = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(label(format!("@{}", form.profile.username)));
        let heading = if matches!(form.page, AccountPage::Preferences) {
            view = view.child(label(tr("Default sharing")));
            for (i, a) in Audience::ALL.into_iter().enumerate() {
                view = view.child(
                    library::choice(
                        ("default-sharing", i),
                        tr(a.label_key()),
                        a == form.profile.default_visibility,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(Dialog::Personal(f)) = &mut v.dialog
                            && !f.saving
                        {
                            f.profile.default_visibility = a;
                            cx.notify();
                        }
                    })),
                );
            }
            view = view.child(
                label(tr(
                    "GM only falls back to Only me outside your GM campaigns.",
                ))
                .whitespace_normal(),
            );
            view = view.children(self.plugin_buttons(form, cx));
            tr("Preferences")
        } else {
            view = view.child(label(tr("Display name"))).child(input(
                "display-name",
                &form.name,
                tr("Display name"),
            ));
            tr("Profile")
        };
        (
            heading.into(),
            view,
            (!form.saving).then(|| {
                button("save-personal", tr("Save"))
                    .on_click(cx.listener(|v, _, _, cx| v.save_personal(cx)))
            }),
        )
    }

    fn save_personal(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Personal(f)) = &mut self.dialog else {
            return;
        };
        let Some(api) = self
            .server
            .account
            .as_ref()
            .and_then(|url| self.server.client_for(url, &self.server.stop))
        else {
            return;
        };
        if f.saving
            || f.plugin.is_some()
            || f.usage.is_some()
            || !Arc::ptr_eq(&f.scope, &self.server.stop)
        {
            return;
        }
        f.saving = true;
        let id = f.id;
        let stop = Arc::clone(&self.server.stop);
        let name = f.name.read(cx).as_str().trim().to_owned();
        let audience = f.profile.default_visibility;
        let payload = serde_json::json!({"display_name":name,"default_visibility":audience,"base":f.profile.version});
        let req = self
            .runtime
            .spawn_blocking(move || api.put("account/settings", &payload).ok());
        cx.spawn(async move |this, cx| {
            let saved = req.await.ok().flatten();
            let _ = this.update(cx, |v, cx| {
                if stop.load(Ordering::Acquire) || !Arc::ptr_eq(&stop, &v.server.stop) {
                    return;
                }
                if let Some(version) = saved {
                    if let Some(appearance) = &mut v.server.appearance {
                        appearance.identity_saved(version, &name, audience);
                    }
                    v.server.display_name = name;
                    v.update_default_visibility(audience);
                }
                if let Some(Dialog::Personal(f)) = &mut v.dialog
                    && f.id == id
                {
                    if saved.is_some() {
                        v.dismiss_dialog();
                    } else {
                        f.saving = false;
                        v.error = Some(
                            tr("Reopen account settings to review the latest changes.").into(),
                        );
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opens_only_the_configured_origin_and_never_passes_a_credential() {
        assert_eq!(
            browser_url("https://pwq.example:9443").as_deref(),
            Some("https://pwq.example:9443/#account")
        );
        for input in [
            "http://pwq.example",
            "https://pwq.example/#bad",
            "https://pwq.example/?bad",
            "https://user@pwq.example",
            "file:///tmp",
        ] {
            assert!(browser_url(input).is_none());
        }
    }
}
