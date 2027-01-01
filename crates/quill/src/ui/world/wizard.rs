//! Native host for the same decision tree as Campaign Home. Credentials never enter that tree.
use super::*;
use crate::server::Api;
use quill_portal::{NativeWizard, Node};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

struct Grant(Api);
impl Drop for Grant {
    fn drop(&mut self) {
        let api = self.0.clone();
        let _ = std::thread::Builder::new()
            .name("wizard-close".into())
            .spawn(move || {
                let _ = api.remove_material("native/wizard");
            });
    }
}
struct Login {
    user: Field,
    password: Field,
    factor: Field,
}
struct Scope {
    url: String,
    workspace: Uuid,
    campaign: Uuid,
    user: Option<Uuid>,
    stop: Arc<AtomicBool>,
}
pub(super) struct Editor {
    id: Uuid,
    scope: Scope,
    cancel: Arc<AtomicBool>,
    login: Option<Login>,
    grant: Option<Arc<Grant>>,
    deadline: Option<Instant>,
    model: NativeWizard,
    artwork: Option<Arc<gpui::Image>>,
    values: BTreeMap<String, Field>,
    menu: Option<String>,
    busy: bool,
    error: bool,
}
impl Drop for Editor {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Editor {
    fn valid(&self, app: &Desktop) -> bool {
        #[cfg(pwq_knowledge_capture)]
        if self.scope.url.is_empty() {
            return app.workspace == Workspace::Wizard;
        }
        let s = &self.scope;
        app.workspace == Workspace::Wizard
            && !s.stop.load(Ordering::Acquire)
            && self.deadline.is_none_or(|d| Instant::now() < d)
            && app.wizard_browser().is_some()
            && app.active == Some(s.campaign)
            && app
                .server
                .material_link(
                    &app.settings.root,
                    s.campaign,
                    app.wizard_selection(s.campaign),
                )
                .is_some_and(|(url, w, stop)| {
                    url == s.url
                        && w.id == s.workspace
                        && w.user_id == s.user
                        && Arc::ptr_eq(&stop, &s.stop)
                })
    }
    fn render(&mut self, mut n: Node, grid: bool, cx: &mut Context<Desktop>) -> AnyElement {
        // Only fixed labels have message keys. Never translate a creature
        // name, collection, or other user-authored content.
        if let Some(key) = n.message {
            n.text = tr(key).to_owned();
        }
        match n.kind.as_str() {
            "img" if n.has("wizard-art-preview") => {
                if self.artwork.is_none() {
                    use base64::{Engine, engine::general_purpose::STANDARD};
                    let Some(bytes) = n
                        .value
                        .strip_prefix("data:image/png;base64,")
                        .and_then(|raw| STANDARD.decode(raw).ok())
                    else {
                        return div().into_any_element();
                    };
                    self.artwork = Some(Arc::new(gpui::Image::from_bytes(
                        gpui::ImageFormat::PNG,
                        bytes,
                    )));
                }
                let Some(image) = &self.artwork else {
                    return div().into_any_element();
                };
                gpui::img(Arc::clone(image))
                    .object_fit(gpui::ObjectFit::Contain)
                    .w_full()
                    .h(px(280.))
                    .into_any_element()
            }
            "h2" => heading(n.text).into_any_element(),
            "h3" => div()
                .mt_2()
                .font_weight(gpui::FontWeight::BOLD)
                .text_lg()
                .child(n.text)
                .into_any_element(),
            "strong" if n.action_pips.is_some() => view::row()
                .id(SharedString::from(n.key))
                .role(Role::Label)
                .aria_label(n.hint)
                .gap_2()
                .text_color(color(ACCENT))
                .child(n.text)
                .when_some(n.action_pips, |row, cost| {
                    row.child(controls().action_pips(cost))
                        .tooltip(move |_, cx| {
                            cx.new(|_| ReferenceTooltip(cost.display().2.into())).into()
                        })
                })
                .into_any_element(),
            "strong" => div()
                .text_color(color(ACCENT))
                .child(n.text)
                .into_any_element(),
            "button" => {
                let entry = n.has("foundry-entry");
                let component = n.has("template-component");
                let compact = n.has("tool-icon");
                let primary = n.has("primary");
                let a = n.action;
                let icon = match a.as_str() {
                    "a:wizard-refresh" => None,
                    "a:wizard-edit" => Some("edit.svg"),
                    "a:wizard-add" => Some("group-add.svg"),
                    "a:wizard-resume" | "a:wizard-back" => Some(quill_design::Glyph::Back.path()),
                    "a:wizard-balance" => Some(quill_design::Glyph::Die.path()),
                    "a:wizard-destinations" => Some(quill_design::Glyph::Transfer.path()),
                    key if key.starts_with("a:wizard-adjust:") => {
                        Some(quill_design::Glyph::Next.path())
                    }
                    _ => quill_design::Glyph::ALL
                        .iter()
                        .find(|g| g.path() == n.glyph)
                        .map(|g| g.path()),
                };
                let id = SharedString::from(a.clone());
                let selected = n.disabled && a.starts_with("a:wizard-filter:");
                let mut b = if a == "a:wizard-refresh" {
                    refresh_button(id)
                } else if let Some(asset) = icon.filter(|_| compact) {
                    tool_button(id, asset, n.text)
                        .border_1()
                        .border_color(gpui::transparent_black())
                } else {
                    control(id)
                        .aria_label(n.text.clone())
                        .flex()
                        .items_center()
                        .gap_2()
                        .when_some(icon, |row, asset| {
                            row.child(glyph(asset, 16., if primary { BACKGROUND } else { ACCENT }))
                        })
                        .child(div().min_w_0().child(n.text))
                        .border_1()
                        .border_color(color(BORDER))
                        .px_3()
                        .py_2()
                };
                if entry || a.starts_with("a:wizard-adjust:") {
                    b = b
                        .w_full()
                        .justify_start()
                        .child(div().flex_1())
                        .child(glyph("chevron-right.svg", 14., MUTED));
                }
                if component {
                    b = b.role(Role::CheckBox).aria_toggled(n.checked.into());
                    if n.checked {
                        b = b
                            .border_color(color(ACCENT))
                            .text_color(color(ACCENT))
                            .bg(color(SELECTED));
                    }
                }
                if primary || a == "a:wizard-save" {
                    b = b.bg(color(ACCENT)).text_color(color(BACKGROUND));
                } else if selected {
                    return b
                        .border_color(color(ACCENT))
                        .text_color(color(ACCENT))
                        .bg(color(SELECTED))
                        .cursor_default()
                        .aria_selected(true)
                        .into_any_element();
                }
                if n.disabled || self.busy {
                    b.opacity(0.5).into_any_element()
                } else {
                    b.on_click(cx.listener(move |app, _, _, cx| app.wizard_action(&a, cx)))
                        .into_any_element()
                }
            }
            "textinput" | "number" | "textarea" => {
                let f = self
                    .values
                    .entry(n.key.clone())
                    .or_insert_with(|| field(n.value, cx));
                if n.kind == "textarea" {
                    div()
                        .border_1()
                        .border_color(color(BORDER))
                        .rounded_md()
                        .bg(color(BACKGROUND))
                        .p_2()
                        .child(fields::field_view(f, "", true, false))
                        .into_any_element()
                } else {
                    input(SharedString::from(n.key), f, "").into_any_element()
                }
            }
            "select" => {
                let mut list = view::row().flex_wrap().gap_1();
                if n.options.len() > 4 || n.key == "wizard-component-choice" {
                    let selected = n
                        .options
                        .iter()
                        .find(|opt| opt.selected)
                        .or_else(|| n.options.first());
                    let key = n.key.clone();
                    let expanded = self.menu.as_ref() == Some(&key);
                    let title = selected.map(|opt| opt.label.clone()).unwrap_or_default();
                    list = list.flex_col().items_start().child(
                        button(
                            SharedString::from(format!("pick-{key}")),
                            format!("{title}  ▾"),
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(e) = app.world.wizard.as_mut() {
                                e.menu = (!expanded).then(|| key.clone());
                                cx.notify();
                            }
                        })),
                    );
                    if !expanded {
                        return list.into_any_element();
                    }
                }
                for (i, opt) in n.options.into_iter().enumerate() {
                    let key = n.key.clone();
                    let mut b = button(SharedString::from(format!("{key}-{i}")), opt.label);
                    if opt.selected {
                        b = b
                            .text_color(color(ACCENT))
                            .border_1()
                            .border_color(color(ACCENT));
                    }
                    if !opt.disabled {
                        b = b.on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(e) = app.world.wizard.as_mut() {
                                e.menu = None;
                                e.model.edit(&key, &opt.value);
                                cx.notify();
                            }
                        }));
                    }
                    list = list.child(b);
                }
                if self.menu.as_ref() == Some(&n.key) {
                    div()
                        .id(SharedString::from(format!("choices-{}", n.key)))
                        .max_h(px(250.))
                        .overflow_y_scroll()
                        .child(list)
                        .into_any_element()
                } else {
                    list.into_any_element()
                }
            }
            "div" | "label" | "dialog" => {
                let cells = n.has("wizard-grid");
                let mut group = div().flex().gap_3();
                if n.has("wizard-panel") || n.has("wizard-creation") {
                    group = group.gap_2();
                }
                if cells || n.has("card") {
                    group = group.bg(color(SIDEBAR)).rounded_md().p_3();
                }
                if cells || n.has("row") {
                    group = group.flex_row().flex_wrap().items_center();
                } else {
                    group = group.flex_col();
                }
                if n.has("wizard-filter-head") {
                    group = group.w_full().justify_between();
                }
                if n.has("wizard-monster-filters") {
                    group = group.w_full().max_w(px(590.));
                }
                if grid {
                    group = if n.class == "wizard-stat" {
                        group.w(px(136.)).gap_1()
                    } else {
                        group.w(px(190.))
                    };
                }
                if n.kind == "label" {
                    group = group.gap_1();
                }
                let mut children = n.children.into_iter().peekable();
                while let Some(child) = children.next() {
                    if child.has("foundry-body") && child.text.is_empty() {
                        continue;
                    }
                    // Keep related AI suggestions together on wide sheets.
                    if child.action.starts_with("a:wizard-rules-open:") {
                        let mut actions = view::row().child(self.render(child, cells, cx));
                        while let Some(next) =
                            children.next_if(|n| n.action.starts_with("a:wizard-rules-open:"))
                        {
                            actions = actions.child(self.render(next, cells, cx));
                        }
                        group = group.child(actions);
                    } else if child.action == "a:wizard-use-template" {
                        group = group.child(view::row().child(self.render(child, cells, cx)));
                    } else {
                        group = group.child(self.render(child, cells, cx));
                    }
                }
                group.into_any_element()
            }
            _ => div()
                .text_sm()
                .text_color(color(if n.kind == "p" { TEXT } else { MUTED }))
                .child(n.text)
                .into_any_element(),
        }
    }
}
impl Desktop {
    pub(in crate::ui) fn leave_wizard(&mut self) {
        // Dropping the editor also cancels any pending browser sign-in and
        // releases the short-lived native editing grant.
        self.world.wizard = None;
    }

    pub(in crate::ui) fn wizard_escape(&mut self, cx: &mut Context<Self>) -> bool {
        // Escape closes a field picker. It must never discard a whole draft.
        if self
            .world
            .wizard
            .as_mut()
            .is_some_and(|e| e.menu.take().is_some())
        {
            cx.notify();
            return true;
        }
        if let Some(action) = self
            .world
            .wizard
            .as_ref()
            .and_then(|e| e.model.back_action())
        {
            self.wizard_action(action, cx);
            return true;
        }
        false
    }

    pub(in crate::ui) fn wizard_navigation_guarded(&self) -> bool {
        self.world.wizard.as_ref().is_some_and(|e| {
            // A cancellable sign-in owns no edits, even though the portable
            // editor already has a pending initial library read.
            e.grant.is_some() && e.valid(self) && e.model.navigation_guarded()
        })
    }

    pub(super) fn recheck_wizard(&mut self, cx: &mut Context<Self>) {
        if self
            .world
            .wizard
            .as_mut()
            .is_some_and(|e| e.model.expire_catalogue())
        {
            cx.notify();
        }
        if self.world.wizard.as_ref().is_some_and(|e| !e.valid(self)) {
            self.leave_wizard();
            if self.workspace == Workspace::Wizard && !self.wizard_available() {
                self.go_to(Workspace::Sessions, cx);
            }
            cx.notify();
        }
    }

    pub(in crate::ui) fn wizard_available(&self) -> bool {
        self.world.draft.is_none() && self.wizard_browser().is_some()
    }

    pub(in crate::ui) fn start_wizard(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.wizard_available() {
            return false;
        }
        let Some(c) = self.current_campaign() else {
            return false;
        };
        let Some((url, w, stop)) =
            self.server
                .material_link(&self.settings.root, c.id, self.wizard_selection(c.id))
        else {
            return false;
        };
        let Some(mut model) = NativeWizard::open(
            &w.id.to_string(),
            &c.id.to_string(),
            &c.name,
            w.campaign_roles.get(&c.id).map_or("", String::as_str),
        ) else {
            return false;
        };
        model.enable_artwork();
        let login = Login {
            user: field(w.username.clone(), cx),
            password: fields::password_field(cx),
            factor: fields::password_field(cx),
        };
        self.world.wizard = Some(Editor {
            artwork: None,
            id: Uuid::new_v4(),
            cancel: Arc::default(),
            scope: Scope {
                url: url.to_owned(),
                workspace: w.id,
                campaign: c.id,
                user: w.user_id,
                stop,
            },
            model,
            login: Some(login),
            grant: None,
            deadline: None,
            values: BTreeMap::new(),
            menu: None,
            busy: false,
            error: false,
        });
        cx.notify();
        true
    }
    fn wizard_current(&self, id: Uuid) -> bool {
        self.world
            .wizard
            .as_ref()
            .is_some_and(|e| e.id == id && e.valid(self))
    }
    fn wizard_login(&mut self, provider: bool, cx: &mut Context<Self>) {
        let Some(e) = self
            .world
            .wizard
            .as_ref()
            .filter(|e| !e.busy && e.valid(self))
        else {
            return;
        };
        let Some(api) = self.server.client_for(&e.scope.url, &e.scope.stop) else {
            return;
        };
        let Some(l) = &e.login else { return };
        let cancel = Arc::clone(&e.cancel);
        let browser = if provider {
            let Ok((listener, link)) = quill_sync::signin::WizardBrowser::new(&e.scope.url) else {
                self.error = Some(tr("Could not open the sign-in callback.").into());
                cx.notify();
                return;
            };
            cx.open_url(&link);
            Some(listener)
        } else {
            None
        };
        let body = (!provider).then(||json!({"username":l.user.read(cx).as_str(),"password":l.password.read(cx).as_str(),"factor":l.factor.read(cx).as_str()}));
        let url = e.scope.url.clone();
        let id = e.id;

        if let Some(edit) = &mut self.world.wizard {
            edit.busy = true;
            edit.login = None;
        }
        cx.notify();
        let request = self.runtime.spawn_blocking(move || {
            let post = |path: &str, data: &Value| {
                if cancel.load(Ordering::Acquire) {
                    return None;
                }
                let start = Instant::now();
                Some((start, api.post_json::<Value>(path, data).ok()?))
            };
            let (start, mut result) = if let Some(listener) = browser {
                listener
                    .wait(&cancel, |proof| post("native/wizard/exchange", proof))
                    .ok()?
            } else {
                post("native/wizard", &body?)?
            };
            let Value::String(token) = result["token"].take() else {
                return None;
            };
            let ttl = result["expires_in"].as_u64()?.min(900);
            let grant = Arc::new(Grant(Api::new(&url, token, Arc::default())?));
            Some((start + std::time::Duration::from_secs(ttl), grant))
        });
        cx.spawn(async move |this, cx| {
            let (deadline, grant) = request
                .await
                .ok()
                .flatten()
                .map_or((None, None), |(d, g)| (Some(d), Some(g)));
            let _ = this.update(cx, |app, cx| {
                if !app.wizard_current(id) {
                    return;
                }
                if let Some(edit) = &mut app.world.wizard {
                    edit.busy = false;
                    edit.deadline = deadline;
                    edit.error = grant.is_none();
                    edit.grant = grant;
                }
                app.wizard_request(cx);
            });
            let Some(deadline) = deadline else { return };
            cx.background_executor()
                .timer(deadline.saturating_duration_since(Instant::now()))
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.world.wizard.as_ref().is_some_and(|e| e.id == id) {
                    app.world.wizard = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }
    fn refresh_wizard_components(&mut self) {
        let w = &mut self.world;
        let Some(editor) = &mut w.wizard else {
            return;
        };
        let entries = w
            .catalog
            .iter()
            .filter(|c| {
                c.gm && !c.offline
                    && w.client.is_some()
                    && w.campaign == Some(editor.scope.campaign)
            })
            .flat_map(|c| {
                c.docs
                    .iter()
                    .chain(c.index.iter().flat_map(|p| p.docs.iter()))
            })
            .filter_map(|d| {
                (d.tab() == Kind::Item).then_some((d.pf2e_kind.as_deref()?, d.name.as_str()))
            });
        editor.model.live_components(entries);
    }
    fn wizard_action(&mut self, action: &str, cx: &mut Context<Self>) {
        if !self
            .world
            .wizard
            .as_ref()
            .is_some_and(|e| !e.busy && e.valid(self))
        {
            return;
        }
        self.refresh_wizard_components();
        if let Some(e) = &mut self.world.wizard {
            e.menu = None;
            for (k, f) in std::mem::take(&mut e.values) {
                e.model.edit(&k, f.read(cx).as_str());
            }
            e.artwork = None;
            e.model.activate(action);
        }
        self.wizard_request(cx);
    }
    fn wizard_request(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(e) = &mut self.world.wizard else {
            return;
        };
        let Some(grant) = e.grant.as_ref().map(Arc::clone) else {
            return;
        };
        let Some(req) = e.model.request() else { return };
        let id = e.id;
        let prefix = format!(
            "/workspaces/{}/campaigns/{}/wizard",
            e.scope.workspace, e.scope.campaign
        );
        let tag = req["tag"].as_str().unwrap_or_default().to_owned();
        let stop = Arc::clone(&e.scope.stop);
        e.busy = true;
        let picker = (tag == "a:wizard-art-pick").then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: Some(tr("Choose image").into()),
            })
        });
        let runtime = self.runtime.clone();
        let cancel = Arc::clone(&e.cancel);
        cx.spawn(async move |this, cx| {
            let png = if let Some(prompt) = picker {
                let path = prompt
                    .await
                    .ok()
                    .and_then(Result::ok)
                    .flatten()
                    .and_then(|mut list| list.pop());
                let invalid = path.is_some();
                let limit = req["body"]["limit"].as_u64().unwrap_or(0);
                let chosen = runtime
                    .spawn_blocking(move || {
                        use std::io::Read;
                        let path = path?;
                        if !path.is_file() {
                            return None;
                        }
                        let file = std::fs::File::open(path).ok()?;
                        if file.metadata().ok()?.len() > limit {
                            return None;
                        }
                        let mut bytes = Vec::new();
                        file.take(limit.saturating_add(1))
                            .read_to_end(&mut bytes)
                            .ok()?;
                        (bytes.len() as u64 <= limit && bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
                            .then_some(bytes)
                    })
                    .await
                    .ok()
                    .flatten();
                if !this
                    .update(cx, |app, _| app.wizard_current(id))
                    .unwrap_or(false)
                {
                    return;
                }
                if chosen.is_none() {
                    let _ = this.update(cx, |app, cx| {
                        if let Some(e) = &mut app.world.wizard {
                            e.busy = false;
                            e.model.cancel_artwork(invalid);
                            cx.notify();
                        }
                    });
                    return;
                }
                chosen
            } else {
                None
            };
            let result = runtime
                .spawn_blocking(move || {
                    let path = req["path"].as_str()?;
                    let method = req["method"].as_str()?;
                    if stop.load(Ordering::Acquire)
                        || cancel.load(Ordering::Acquire)
                        || !quill_sync::WizardSession::permits(method, path.strip_prefix(&prefix)?)
                    {
                        return None;
                    }
                    if let Some(bytes) = png {
                        return grant.0.wizard_artwork(path.strip_prefix('/')?, &bytes).ok();
                    }
                    grant
                        .0
                        .wizard(path.strip_prefix('/')?, method, &req["body"])
                        .ok()
                })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                if !app.wizard_current(id) {
                    return;
                }
                if let Some(e) = &mut app.world.wizard {
                    e.busy = false;
                    if let Some(data) = result {
                        e.model.reply(&tag, data);
                    } else {
                        e.model.failed(&tag);
                        e.grant = None;
                        e.error = true;
                    }
                }
                app.wizard_request(cx);
            });
        })
        .detach();
    }
    pub(in crate::ui) fn wizard_workspace(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.world.wizard.as_ref().is_some_and(|e| e.valid(self)) {
            self.leave_wizard();
            let available = self.wizard_available();
            return div()
                .p_5()
                .flex()
                .flex_col()
                .gap_3()
                .items_start()
                .child(heading(tr("Campaign wizard")))
                .child(label(tr("Campaign access changed. Reopen the wizard.")))
                .when(available, |panel| {
                    panel.child(
                        button("wizard-reopen", tr("Reopen wizard")).on_click(cx.listener(
                            |app, _, _, cx| {
                                app.start_wizard(cx);
                            },
                        )),
                    )
                })
                .into_any_element();
        }
        self.refresh_wizard_components();
        let mut bar = view::row()
            .px_4()
            .py_3()
            .bg(color(SIDEBAR))
            .flex_none()
            .gap_3()
            .border_b_1()
            .border_color(color(BORDER))
            .child(glyph(Workspace::Wizard.icon().path(), 18., ACCENT))
            .child(heading(tr(Workspace::Wizard.title())))
            .when_some(self.current_campaign(), |bar, c| {
                bar.child(label(c.name.clone()).min_w_0().truncate())
            });
        let browser = self.wizard_browser();
        let Some(e) = &mut self.world.wizard else {
            return div().into_any_element();
        };
        let mut panel = div().flex().flex_col().gap_3().w_full().px_5().py_3();
        let mut back = None;
        if let Some(l) = &e.login {
            let explanation = tr(
                "Confirm your account for 15 minutes of GM editing. Publication needs separate approval.",
            );
            let confirm = button("gm-confirm", tr("Confirm account"))
                .bg(color(ACCENT))
                .text_color(color(BACKGROUND))
                .on_click(cx.listener(|app, _, _, cx| app.wizard_login(false, cx)));
            let provider = button("gm-browser", tr("Sign in with browser"))
                .on_click(cx.listener(|app, _, _, cx| app.wizard_login(true, cx)));
            panel = panel.items_start().child(
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .w_full()
                    .max_w(px(520.))
                    .child(label(explanation))
                    .child(input("gm-user", &l.user, tr("Username")))
                    .child(input("gm-pass", &l.password, tr("Password")))
                    .child(input(
                        "gm-code",
                        &l.factor,
                        tr("Two-factor code (if enabled)"),
                    ))
                    .child(view::row().child(confirm).child(provider)),
            );
        } else if e.error {
            let problem = tr(
                "Unable to confirm access or save changes. Check the saved drafts before retrying.",
            );
            panel = panel.items_start().child(label(problem)).child(
                button("wizard-reopen", tr("Reopen wizard")).on_click(cx.listener(
                    |app, _, _, cx| {
                        app.start_wizard(cx);
                    },
                )),
            );
        } else if e.busy {
            panel = panel.child(label(tr("Checking campaign…")));
        } else {
            let mut page = e.model.view();
            // The dedicated workspace owns the sticky heading, including
            // campaign and system. Preserve notices and the actual form.
            page.children
                .retain(|n| !n.children.iter().any(|child| child.kind == "h2"));
            for group in &mut page.children {
                if let Some(action) = e.model.back_action()
                    && let Some(index) = group.children.iter().position(|n| n.action == action)
                {
                    back = Some(e.render(group.children.remove(index), false, cx));
                }
                if let Some(index) = group.children.iter().position(|n| n.has("wizard-system")) {
                    let system = group.children.remove(index);
                    bar = bar.child(
                        label(system.text)
                            .text_color(color(ACCENT))
                            .bg(color(PANEL))
                            .px_2()
                            .py_1()
                            .rounded_md(),
                    );
                }
            }
            panel = panel.child(e.render(page, false, cx));
        }
        bar = bar
            .child(div().flex_1())
            .children(back)
            .when_some(browser, |bar, url| {
                bar.child(
                    tool_button("wizard-web", "export.svg", tr("Campaign wizard in browser"))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if app.wizard_browser().as_ref() == Some(&url) {
                                cx.open_url(&url);
                            }
                        })),
                )
            });
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .child(bar)
            .child(
                div()
                    .id("wizard-area")
                    .overflow_y_scroll()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(panel),
            )
            .into_any_element()
    }
}

#[cfg(pwq_knowledge_capture)]
impl Desktop {
    pub(in crate::ui) fn capture_wizard(&mut self, name: &str, cx: &mut Context<Self>) {
        self.dialog = None;
        self.workspace = Workspace::Wizard;
        let workspace = Uuid::new_v4();
        let campaign = Uuid::new_v4();
        let mut model = NativeWizard::open(
            &workspace.to_string(),
            &campaign.to_string(),
            "The Lantern Coast",
            "gm",
        )
        .expect("synthetic GM");
        let req = model.request().expect("load wizard");
        let monster = json!({"system":"pf2e","name":"Tidewatch Sentinel","kind":"monster","description":"",
            "adjustment":"elite","level":3,"hp":48,"ac":19,"fortitude":10,"reflex":8,"will":7,"perception":9,"speed":25,
            "strike":"Claw","attack":12,"damage":"1d8+5","damage_type":"slashing","attack_traits":["agile","magical"],
            "extra_damage":[{"damage":"1d4","damage_type":"bleed","category":"persistent"}],
            "attacks":[{"name":"Beacon ray","attack":7,"damage":"2d6","damage_type":"spirit","damage_condition":"In fog"}],
            "spellcasting":[{"name":"Tide magic","mode":"prepared","tradition":"primal","dc":16,"attack":6,"slots":[0,2,1],"spells":[{"name":"Sea light","rank":1,"uses":2}]}],
            "actions":[{"name":"Catch the line","cost":"reaction","trigger":"A sailor falls overboard","description":"When a sailor falls, pull them back aboard."},
                {"name":"Signal the crew","cost":0,"description":"Raise the lantern."},
                {"name":"Sound the bell","cost":1,"description":"Alert the harbour patrol."},
                {"name":"Shield the pier","cost":2,"description":"Raise the harbour barricade."},
                {"name":"Summon the tide","cost":3,"description":"Flood the lower quay."}],
            "passives":[{"name":"Shell armour","description":"","rules":[{"key":"FlatModifier","selector":"ac","type":"status","value":"@actor.level","predicate":["self:in-water"]}]}]});
        model.reply(req["tag"].as_str().expect("request tag"),json!({"revision":3,"system":"pf2e","review_provider":"foundry","drafts":[
            {"id":Uuid::new_v4(),"status":"saved","collection":"Coast/Relics","draft":{"system":"pf2e","name":"The Tide Key","kind":"item","description":"Opens the old sea gate."}},
            {"id":Uuid::new_v4(),"status":"saved","collection":"Coast/Guardians","draft":monster},
            {"id":Uuid::new_v4(),"status":"draft","origin":"mcp","draft":{"system":"pf2e","name":"Glass Harbour at dusk","kind":"encounter"}},
            {"id":Uuid::new_v4(),"status":"saved","draft":{"system":"pf2e","name":"Beacon keeper","kind":"monster"}}]}));
        if name == "Bestiary" {
            model.activate("a:wizard-new:encounter");
            model.activate("a:wizard-monster:browse");
            let request = model.request().expect("synthetic encounter search");
            model.reply(request["tag"].as_str().expect("roster tag"),json!({"page":0,"more":false,"monsters":[
                {"scope":"personal","name":"Moonlit Diver","level":1,"collection":"Seafarers"},
                {"scope":"workspace","name":"Coral Drake","level":3,"collection":"Reef"},
                {"scope":"campaign","name":"Tidewatch Sentinel","level":4,"adjustment":"elite","collection":"Coast/Guardians"},
                {"scope":"index","name":"Windwatch Guardian","level":3,"publication":"Coastal Creatures","remaster":true}
            ]}));
            model.activate("a:wizard-monster:filters");
        }
        if name == "Template" {
            model.activate("a:wizard-templates");
            model.activate("a:wizard-remaster");
            let request = model.request().expect("synthetic pack search");
            model.reply(
                request["tag"].as_str().expect("pack search tag"),
                json!({"templates":[{"title":"Windwatch Guardian","pack":"pf2e.coast","publication":"Coastal Creatures","remaster":true,"draft":{
                    "name":"Windwatch Guardian","kind":"monster","system":"pf2e",
                    "traits":["elemental"],"languages":["common"],"skills":[{"name":"stealth","modifier":8}],
                    "actions":[{"name":"Harbour cry","cost":1,"description":""},{"name":"Gale","cost":2,"description":""}],
                    "passives":[{"name":"Wind sense","description":""}]
                }}]}),
            );
            model.activate("a:wizard-template:0");
            model.activate("a:wizard-keep:actions:1");
        }
        if name == "Monster" {
            model.activate("a:wizard-folder:0");
            model.activate("a:wizard-folder:0");
            model.activate("a:wizard-view:1");
        }
        if matches!(name, "Encounter" | "Balance") {
            model.activate("a:wizard-new:encounter");
            model.activate("a:wizard-add");
            for (k, v) in [
                ("wizard-name", "Ambush on Beacon Hill"),
                ("wizard-0-name", "Lantern Warden"),
                ("wizard-1-name", "Tide crab"),
                ("wizard-1-count", "2"),
                ("wizard-1-level", "0"),
                (
                    "wizard-description",
                    "The beacon flares. Two crabs surface at the foot of the harbour steps.",
                ),
            ] {
                model.edit(k, v);
            }
            if name == "Balance" {
                model.activate("a:wizard-balance");
            }
        }
        self.world.wizard = Some(Editor {
            artwork: None,
            id: Uuid::new_v4(),
            cancel: Arc::default(),
            scope: Scope {
                url: String::new(),
                workspace,
                campaign,
                user: None,
                stop: Arc::default(),
            },
            login: None,
            grant: None,
            deadline: None,
            model,
            values: BTreeMap::new(),
            menu: None,
            busy: false,
            error: false,
        });
        cx.notify();
    }
}
