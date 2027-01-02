//! Render account pages in GPUI. Only text entry uses Android's input bridge.
use super::*;
use quill_design::plugins::{
    Component, Page as PluginPage, Section, account_pages, campaign_pages, offers::Summary,
    plan_page, workspace_pages,
};

pub(crate) mod device;
pub(super) struct Editor {
    id: uuid::Uuid,
    page: PluginPage,
    values: Vec<String>,
    pending: Option<(u64, usize)>,
    loading: Option<Receiver<io::Result<serde_json::Value>>>,
    usage: Option<Summary>,
    browser_only: bool,
    compare: bool,
    campaign: Option<String>,
}

impl Editor {
    fn open(page: PluginPage) -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            values: page.controls.iter().map(|c| c.initial.clone()).collect(),
            page,
            pending: None,
            loading: None,
            usage: None,
            browser_only: false,
            compare: false,
            campaign: None,
        }
    }

    pub(super) fn poll_usage(&mut self) -> bool {
        let Some(rx) = self.loading.as_ref() else {
            return false;
        };
        self.browser_only = false;
        self.usage = match rx.try_recv() {
            Err(TryRecvError::Empty) => return false,
            Ok(Ok(data)) => self.page.plan_summary(&data),
            Ok(Err(error)) if error.kind() == io::ErrorKind::PermissionDenied => {
                self.browser_only = self.page.sections.contains(&Section::Manage);
                None
            }
            _ => None,
        };
        self.loading = None;
        true
    }

    fn prompt(&mut self, index: usize) {
        #[cfg(target_os = "android")]
        if let Some(control) = self.page.controls.get(index)
            && control.kind == quill_design::plugins::Kind::Text
        {
            let token = uuid::Uuid::new_v4().as_u128() as u64;
            if android::edit(token, &control.label, &self.values[index], false) {
                self.pending = Some((token, index));
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = index;
    }
}

impl Reader {
    fn plugin_online(&self) -> bool {
        let a = &self.appearance;
        a.pending.is_none()
            && a.connected
            && !a.scope.is_empty()
            && self.account_client().is_some_and(|client| {
                let state = client.state();
                state.status == Status::Connected && state.account_id == a.scope
            })
    }

    fn plugin_workspace(&self) -> Option<&quill_sync::Workspace> {
        (self.remote
            && self.state.status == Status::Connected
            && self.state.account_id == self.appearance.scope
            && self
                .account_client()
                .is_some_and(|client| Arc::ptr_eq(&self.state, &client.state())))
        .then_some(self.state.workspace.as_ref())?
    }

    fn plugin_campaign(&self) -> Option<(&str, &str)> {
        let id = self.campaign.as_deref()?;
        if self.state.campaign_paused(id) {
            return None;
        }
        Some((id, self.campaign_name()?))
    }

    fn authorised_pages(&self) -> Vec<PluginPage> {
        if self.page != Page::Settings {
            return Vec::new();
        }
        let Some(base) = &self.appearance.base else {
            return Vec::new();
        };
        let mut pages = self.online_account_pages();
        if self.plugin_online() && self.plugin_workspace().is_some() && self.state.catalog.is_some()
        {
            pages.extend(workspace_pages(base.plugins()));
            if self.plugin_campaign().is_some() {
                pages.extend(campaign_pages(base.plugins()));
            }
        }
        pages
    }

    fn online_account_pages(&self) -> Vec<PluginPage> {
        let Some(base) = &self.appearance.base else {
            return Vec::new();
        };
        if !self.plugin_online() {
            return Vec::new();
        }
        plan_page(
            base.plugins(),
            base.plan_url(&self.appearance.scope).is_some(),
        )
        .into_iter()
        .chain(
            account_pages(base.plugins())
                .into_iter()
                .filter(|page| !page.is_plan()),
        )
        .collect()
    }

    fn plugin_scope_panel(&self, editor: &Editor, cx: &Context<Self>) -> Option<Div> {
        let catalog = self.state.catalog.as_ref()?;
        let workspace = self.plugin_workspace()?;
        let ids = catalog
            .sessions
            .iter()
            .map(|s| &s.campaign_id)
            .chain(catalog.references.iter().map(|r| &r.campaign_id))
            .filter(|id| !self.state.campaign_paused(id))
            .collect::<std::collections::HashSet<_>>();
        let campaign = self.plugin_campaign().map(|(id, name)| {
            (
                name,
                catalog
                    .sessions
                    .iter()
                    .filter(|s| s.campaign_id == id)
                    .count(),
            )
        });
        let id = editor.id;
        let activate = cx.listener(move |r, section: &Section, _, cx| {
            if let Some(open) = &r.appearance.plugin
                && open.id == id
                && open.page.sections.contains(section)
                && r.plugin_campaign()
                    .is_some_and(|(key, _)| open.campaign.as_deref() == Some(key))
                && r.authorised_pages().contains(&open.page)
            {
                r.close_plugin();
                match section {
                    Section::Sessions => r.resume_sessions(),
                    Section::Notebook => r.library_tab(true),
                    _ => return,
                }
                cx.notify();
            }
        });
        Some(Controls::new(colours(), 1.25).plugin_dashboard(
            &editor.page,
            (&workspace.name, ids.len()),
            campaign,
            move |section, w, cx| activate(&section, w, cx),
            tr,
        ))
    }

    fn load_usage(&mut self) {
        if let Some(editor) = &self.appearance.plugin
            && editor.page.is_plan()
            && editor.loading.is_none()
            && self.authorised_pages().contains(&editor.page)
            && let Some(client) = self.account_client()
        {
            let rx = client.account_usage(&self.appearance.scope);
            if let Some(editor) = &mut self.appearance.plugin {
                editor.usage = None;
                editor.browser_only = false;
                editor.compare = false;
                editor.loading = Some(rx);
            }
        }
    }

    pub(super) fn plugin_links(&self, cx: &Context<Self>) -> Vec<gpui::Stateful<Div>> {
        let controls = Controls::new(colours(), 1.25);
        self.authorised_pages()
            .into_iter()
            .enumerate()
            .map(|(index, page)| {
                let scope = self.appearance.scope.clone();
                controls
                    .plugin_page(index, &page)
                    .on_click(cx.listener(move |r, _, _, cx| {
                        if r.appearance.scope == scope
                            && r.appearance.plugin.is_none()
                            && r.authorised_pages().contains(&page)
                        {
                            r.activate_server_page(&page);
                            cx.notify();
                        }
                    }))
            })
            .collect()
    }

    fn activate_server_page(&mut self, page: &PluginPage) {
        let mut editor = Editor::open(page.clone());
        if self
            .appearance
            .base
            .as_ref()
            .is_some_and(|b| campaign_pages(b.plugins()).contains(page))
        {
            editor.campaign = self.campaign.clone();
        }
        self.appearance.plugin = Some(editor);
        if page.is_plan() {
            self.load_usage();
        }
    }

    pub(super) fn open_server_shortcut(&mut self, slot: quill_design::plugins::Slot, path: &str) {
        if self.page == Page::Settings
            && let Some(page) = self
                .online_account_pages()
                .into_iter()
                .find(|p| p.path() == path && p.contributes(slot))
        {
            self.activate_server_page(&page);
        }
    }

    pub(crate) fn server_presentation(&self) -> Option<quill_design::plugins::Presentation> {
        let page = &self.appearance.plugin.as_ref()?.page;
        self.authorised_pages()
            .contains(page)
            .then_some(page.presentation)
    }

    pub(crate) fn close_plugin(&mut self) -> bool {
        self.appearance.shortcut = None;
        self.appearance.plugin.take().is_some()
    }

    pub(crate) fn accept_plugin_input(&mut self, token: u64, value: Option<&str>) -> bool {
        let Some(editor) = self
            .device_plugins
            .editor
            .as_mut()
            .or(self.appearance.plugin.as_mut())
        else {
            return false;
        };
        let Some((expected, index)) = editor.pending else {
            return false;
        };
        if expected != token {
            return false;
        }
        editor.pending = None;
        if let Some(value) = value {
            editor.values[index] = value.to_owned();
        }
        true
    }

    fn save_plugin(&mut self) {
        if self.plugin_online()
            && let Some(client) = self.account_client()
            && let Some(editor) = &self.appearance.plugin
            && editor.pending.is_none()
            && self.authorised_pages().contains(&editor.page)
            && let Some(body) = editor.page.submission(&editor.values)
        {
            self.appearance.pending =
                Some(client.save_plugin_page(&self.appearance.scope, editor.page.path(), body));
            self.close_plugin();
        }
    }

    pub(crate) fn plugin_form(&self, cx: &Context<Self>) -> Option<Div> {
        let editor = self.appearance.plugin.as_ref()?;
        if !self.authorised_pages().contains(&editor.page)
            || editor.campaign.is_some() && editor.campaign != self.campaign
        {
            return None;
        }
        let controls = Controls::new(colours(), 1.25);
        let id = editor.id;
        let mut panel = card().child(label(editor.page.publisher.clone())).child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .child(editor.page.title.clone()),
        );
        if !editor.page.text.is_empty() {
            panel = panel.child(label(editor.page.text.clone()).whitespace_normal());
        }
        if editor.page.component == Component::Dashboard {
            panel = panel.child(self.plugin_scope_panel(editor, cx)?);
        }
        if editor.page.is_plan() {
            if editor.loading.is_some() {
                panel = panel.child(label(tr("Loading…")));
            } else {
                panel = panel.child(Self::refresh_button("usage-refresh", cx, Self::load_usage));
                if editor.usage.is_some() || editor.browser_only {
                    let action = cx.listener(move |r, action: &Section, _, cx| {
                        if let Some(open) = &r.appearance.plugin
                            && open.id == id
                            && (open.usage.is_some()
                                || (open.browser_only && *action == Section::Manage))
                            && open.page.sections.contains(action)
                            && r.authorised_pages().contains(&open.page)
                        {
                            match action {
                                Section::Compare => {
                                    if let Some(editor) = &mut r.appearance.plugin {
                                        editor.compare = !editor.compare;
                                        cx.notify();
                                    }
                                }
                                #[cfg(target_os = "android")]
                                Section::Manage => {
                                    if let Some(link) = r
                                        .appearance
                                        .base
                                        .as_ref()
                                        .and_then(|base| base.plan_url(&r.appearance.scope))
                                    {
                                        android::open_browser(link);
                                    }
                                }
                                _ => {}
                            }
                        }
                    });
                    panel = panel.child(controls.plugin_usage(
                        &editor.page,
                        editor.usage.as_ref(),
                        editor.compare,
                        move |section, window, cx| action(&section, window, cx),
                        tr,
                    ));
                } else {
                    panel = panel.child(label(tr("Usage unavailable")));
                }
            }
        }
        panel = Self::plugin_fields(panel, editor, cx);
        if editor.page.component == Component::Form {
            panel = if editor.page.submission(&editor.values).is_some() {
                panel.child(Self::button(
                    "plugin-save",
                    tr("Save"),
                    true,
                    cx,
                    Self::save_plugin,
                ))
            } else {
                panel.child(label(tr("Text is too long.")))
            };
        }
        Some(
            panel.child(Self::button("plugin-back", tr("Back"), false, cx, |r| {
                r.close_plugin();
            })),
        )
    }
    fn plugin_fields(mut panel: Div, editor: &Editor, cx: &Context<Self>) -> Div {
        let controls = Controls::new(colours(), 1.25);
        let id = editor.id;
        for (i, control) in editor.page.controls.iter().enumerate() {
            let change = cx.listener(move |r, value: &String, _, cx| {
                if let Some(editor) = r
                    .device_plugins
                    .editor
                    .as_mut()
                    .or(r.appearance.plugin.as_mut())
                    && id == editor.id
                {
                    editor.values[i].clone_from(value);
                    cx.notify();
                }
            });
            let value = &editor.values[i];
            panel = panel.child(controls.plugin_control(
                i,
                control,
                value,
                move |v, w, cx| change(&v, w, cx),
                || {
                    controls
                        .button(
                            ("plugin-text", i),
                            if value.is_empty() {
                                tr("Text").to_owned()
                            } else {
                                value.clone()
                            },
                        )
                        .min_h(px(metrics::TOUCH))
                        .aria_label(control.label.clone())
                        .whitespace_normal()
                        .on_click(cx.listener(move |r, _, _, _| {
                            if let Some(editor) = r
                                .device_plugins
                                .editor
                                .as_mut()
                                .or(r.appearance.plugin.as_mut())
                                && id == editor.id
                            {
                                editor.prompt(i);
                            }
                        }))
                        .into_any_element()
                },
            ));
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sync_only_credentials_can_only_handoff_when_manage_is_declared() {
        for (section, expected) in [
            (
                json!({"component":"action","action":"billing.manage"}),
                true,
            ),
            (
                json!({"component":"summary-card","source":"account.subscription"}),
                false,
            ),
        ] {
            let plugins = json!([{"id":"cloud","version":"2","name":"Cloud","pages":[
                {"id":"usage","title":"Usage","location":"account","component":"dashboard","sections":[section]}
            ]}]);
            let mut editor = Editor::open(plan_page(&plugins, true).expect("plan"));
            for (fault, can_manage) in [
                (io::ErrorKind::PermissionDenied, expected),
                (io::ErrorKind::InvalidData, false),
            ] {
                let (tx, rx) = std::sync::mpsc::channel();
                editor.loading = Some(rx);
                tx.send(Err(fault.into())).expect("receiver");
                assert!(editor.poll_usage());
                assert_eq!(editor.browser_only, can_manage);
                assert!(editor.usage.is_none());
            }
        }
    }

    #[test]
    fn usage_reply_is_bound_to_the_current_authorised_declaration() {
        let plugins = json!([{"id":"cloud","version":"2","name":"Cloud","pages":[
            {"id":"usage","title":"My usage","location":"account","component":"dashboard","sections":[
                {"component":"usage-meter","source":"account.campaigns","format":"count"}
            ]}
        ]}]);
        let mut editor = Editor::open(plan_page(&plugins, true).expect("declared panel"));
        let mut data = json!({"version":1,"deployment":"managed","capabilities":{"billing":true},
            "tier":"Free","plugins":plugins,"campaigns":{"owned":3,"limit":10}});
        let (tx, rx) = std::sync::mpsc::channel();
        editor.loading = Some(rx);
        assert!(!editor.poll_usage());
        tx.send(Ok(data.clone())).expect("deliver");
        assert!(editor.poll_usage());
        let summary = editor.usage.as_ref().expect("matching panel");
        assert_eq!(summary.usage.metrics.len(), 1);
        assert_eq!(summary.usage.metrics[0].1.percent, Some(30));
        data["plugins"] = json!([]);
        let (tx, rx) = std::sync::mpsc::channel();
        editor.loading = Some(rx);
        tx.send(Ok(data)).expect("deliver revocation");
        assert!(editor.poll_usage());
        assert!(editor.usage.is_none());
    }

    #[test]
    fn plugin_keyboard_reply_stays_in_the_open_editor() {
        let page=account_pages(&json!([{"id":"compass","version":"1.0","name":"Compass","pages":[
            {"id":"options","title":"Options","location":"account","component":"form","revision":4,
             "controls":[{"key":"town","type":"text","label":"Town"},{"key":"pin","type":"toggle","label":"Pin"}]}
        ]}])).pop().expect("page");
        let mut r = Reader::new(Preferences::default());
        r.page = Page::Settings;
        let mut editor = Editor::open(page);
        editor.pending = Some((10, 0));
        r.appearance.plugin = Some(editor);
        assert!(!r.accept_plugin_input(11, Some("old")));
        assert!(r.accept_plugin_input(10, Some("Beacon")));
        assert!(!r.accept_plugin_input(10, Some("duplicate")));
        let editor = r.appearance.plugin.as_ref().expect("editor");
        assert_eq!(
            editor.page.submission(&editor.values),
            Some(json!({"version":"1.0","revision":4,"values":{"town":"Beacon","pin":false}}))
        );
        assert!(r.back());
        assert!(r.appearance.plugin.is_none());
        assert!(!r.accept_plugin_input(10, Some("late")));
    }
}
