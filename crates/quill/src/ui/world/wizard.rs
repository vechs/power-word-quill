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
pub(super) const TITLE: &str = "Campaign wizard";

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
            return true;
        }
        let s = &self.scope;
        !s.stop.load(Ordering::Acquire)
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
    fn render(&mut self, n: Node, grid: bool, cx: &mut Context<Desktop>) -> AnyElement {
        match n.kind.as_str() {
            "h2" => heading(n.text).into_any_element(),
            "h3" => div()
                .mt_2()
                .font_weight(gpui::FontWeight::BOLD)
                .text_lg()
                .child(n.text)
                .into_any_element(),
            "strong" => div()
                .text_color(color(ACCENT))
                .child(n.text)
                .into_any_element(),
            "button" => {
                let a = n.action;
                let icon = match a.as_str() {
                    "a:wizard-refresh" => None,
                    "a:wizard-new:item" => Some("sword.svg"),
                    "a:wizard-new:monster" => Some("group-add.svg"),
                    "a:wizard-new:encounter" => Some("pin.svg"),
                    "a:wizard-templates" => Some("book.svg"),
                    "a:wizard-edit" => Some("edit.svg"),
                    "a:wizard-add" => Some("group-add.svg"),
                    "a:wizard-resume" => Some(quill_design::Glyph::Back.path()),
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
                let mut b = if a == "a:wizard-refresh" {
                    refresh_button(id)
                } else {
                    button(id, n.text)
                };
                if let Some(asset) = icon {
                    b = b
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap_2()
                        .child(glyph(asset, 15., ACCENT))
                        .border_1()
                        .border_color(color(BORDER));
                }
                if a.starts_with("a:wizard-view:") || a.starts_with("a:wizard-adjust:") {
                    b = b
                        .w_full()
                        .justify_start()
                        .bg(color(BACKGROUND))
                        .px_3()
                        .py_2();
                }
                if a == "a:wizard-save" || n.class.contains("primary") {
                    b = b.bg(color(ACCENT)).text_color(color(BACKGROUND));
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
                let cells = n.class == "wizard-grid";
                let mut group = div().flex().gap_3();
                if n.class == "wizard-panel" {
                    group = group.gap_2();
                }
                if cells || n.class == "row" {
                    group = group.flex_row().flex_wrap().items_center();
                } else {
                    group = group.flex_col();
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
                for child in n.children {
                    group = group.child(self.render(child, cells, cx));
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
    pub(in crate::ui) fn begin_wizard(&mut self, cx: &mut Context<Self>) {
        if self.wizard_browser().is_none() || self.world.draft.is_some() {
            return;
        }
        let Some(c) = self.current_campaign() else {
            return;
        };
        let Some((url, w, stop)) =
            self.server
                .material_link(&self.settings.root, c.id, self.wizard_selection(c.id))
        else {
            return;
        };
        let Some(model) = NativeWizard::open(
            &w.id.to_string(),
            &c.id.to_string(),
            &c.name,
            w.campaign_roles.get(&c.id).unwrap_or(&w.role),
        ) else {
            return;
        };
        let login = Login {
            user: field(w.username.clone(), cx),
            password: fields::password_field(cx),
            factor: fields::password_field(cx),
        };
        self.world.wizard = Some(Editor {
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
        let request = self.runtime.spawn_blocking(move || {
            let path = req["path"].as_str()?;
            let method = req["method"].as_str()?;
            if stop.load(Ordering::Acquire)
                || !quill_sync::WizardSession::permits(method, path.strip_prefix(&prefix)?)
            {
                return None;
            }
            grant
                .0
                .wizard(path.strip_prefix('/')?, method, &req["body"])
                .ok()
        });
        cx.spawn(async move |this, cx| {
            let result = request.await.ok().flatten();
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
    pub(super) fn wizard_workspace(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if !self.world.wizard.as_ref().is_some_and(|e| e.valid(self)) {
            self.world.wizard = None;
            return label("Campaign access changed. Reopen the wizard.").into_any_element();
        }
        self.refresh_wizard_components();
        let mut bar = view::row()
            .gap_3()
            .child(label("Foundry  /  GM tools"))
            .child(div().flex_1());
        if let Some(url) = self.wizard_browser() {
            bar = bar.child(
                action_button("wizard-web", "export.svg", tr("Campaign wizard in browser"))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app.wizard_browser().as_ref() == Some(&url) {
                            cx.open_url(&url);
                        }
                    })),
            );
        }
        bar = bar.child(
            button("wizard-close", "Close").on_click(cx.listener(|app, _, _, cx| {
                app.world.wizard = None;
                cx.notify();
            })),
        );
        let Some(e) = &mut self.world.wizard else {
            return div().into_any_element();
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .max_w(px(830.))
            .p_6()
            .bg(color(PANEL))
            .rounded_lg()
            .border_1()
            .border_color(color(BORDER))
            .child(bar);
        if let Some(l) = &e.login {
            panel=panel.child(heading(TITLE)).child(label("Confirm your account for 15 minutes of GM editing. Publication needs separate approval."))
            .child(input("gm-user",&l.user,"Username")).child(input("gm-pass",&l.password,"Password"))
            .child(input("gm-code",&l.factor,"Two-factor code (if enabled)"))
            .child(button("gm-confirm","Confirm account").on_click(cx.listener(|app,_,_,cx|app.wizard_login(false,cx))))
            .child(button("gm-browser",tr("Sign in with browser")).on_click(cx.listener(|app,_,_,cx|app.wizard_login(true,cx))));
        } else if e.error {
            panel=panel.child(label("Unable to confirm access or save changes. Check the saved drafts before retrying.")).child(button("wizard-reopen","Reopen wizard").on_click(cx.listener(|app,_,_,cx|app.begin_wizard(cx))));
        } else if e.busy {
            panel = panel.child(label("Checking campaign…"));
        } else {
            panel = panel.child(e.render(e.model.view(), false, cx));
        }
        div()
            .id("wizard-area")
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
            .w_full()
            .child(div().flex().justify_center().p_6().child(panel))
            .into_any_element()
    }
}

#[cfg(pwq_knowledge_capture)]
impl Desktop {
    pub(in crate::ui) fn capture_wizard(&mut self, name: &str, cx: &mut Context<Self>) {
        self.dialog = None;
        self.workspace = Workspace::Foundry;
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
        model.reply(req["tag"].as_str().expect("request tag"),json!({"revision":3,"system":"pf2e","review_provider":"foundry","drafts":[
            {"id":Uuid::new_v4(),"status":"saved","collection":"Coast/Relics","draft":{"system":"pf2e","name":"The Tide Key","kind":"item","description":"Opens the old sea gate."}},
            {"id":Uuid::new_v4(),"status":"saved","collection":"Coast/Guardians","draft":{"system":"pf2e","name":"Tidewatch Sentinel","kind":"monster","description":"",
            "adjustment":"elite","level":3,"hp":48,"ac":19,"fortitude":10,"reflex":8,"will":7,"perception":9,"speed":25,
            "strike":"Claw","attack":12,"damage":"1d8+5","damage_type":"slashing",
            "actions":[{"name":"Sound the bell","cost":1,"description":"Alert the harbour patrol."}],
            "passives":[{"name":"Shell armour","description":"","rules":[{"key":"FlatModifier","selector":"ac","type":"status","value":1}]}]}},
            {"id":Uuid::new_v4(),"status":"draft","origin":"mcp","draft":{"system":"pf2e","name":"Glass Harbour at dusk","kind":"encounter"}},
            {"id":Uuid::new_v4(),"status":"saved","draft":{"system":"pf2e","name":"Beacon keeper","kind":"monster"}}]}));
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
