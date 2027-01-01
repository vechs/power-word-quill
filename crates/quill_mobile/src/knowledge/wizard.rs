//! Native GPUI host for the same authorised draft editor used on desktop and web.
use super::*;
use quill_design::vtt::can_design;
use quill_portal::{NativeWizard, Node};
use quill_sync::{WizardConfirmation, WizardSession};
use serde_json::Value;
use std::sync::mpsc::{Receiver, TryRecvError};

enum InputField {
    Username,
    Password,
    Factor,
    Draft(String),
}

pub(super) struct Panel {
    scope: String,
    username: String,
    password: String,
    factor: String,
    input: Option<(u64, InputField)>,
    browser: Option<WizardConfirmation>,
    opening: Option<Receiver<WizardSession>>,
    session: Option<WizardSession>,
    editor: Box<NativeWizard>,
    pending: Option<(String, Receiver<Value>)>,
    picker: String,
    revision: usize,
}

impl Panel {
    fn current(&self, reader: &Reader) -> bool {
        reader.page == Page::Wizard
            && self.scope == reader.scope()
            && reader.offers_wizard()
            && self
                .session
                .as_ref()
                .is_none_or(|s| s.current(&reader.state))
    }

    fn waiting_for_role(&self, reader: &Reader) -> bool {
        reader.page == Page::Wizard
            && reader.remote
            && self.scope == reader.scope()
            && self.session.is_none()
            && self.opening.is_none()
            && self
                .browser
                .as_ref()
                .is_some_and(|b| b.reconnecting(&reader.state))
    }
    fn dispatch(&mut self, state: &ClientState) {
        if self.pending.is_none()
            && let Some(s) = &self.session
            && let Some(op) = self.editor.request()
        {
            let tag = op["tag"].as_str().unwrap_or_default().to_owned();
            self.pending = Some((tag, s.request(state, op)));
        }
    }
    fn poll(&mut self, state: &ClientState) -> Result<bool, &'static str> {
        if let Some(check) = &mut self.browser {
            #[cfg(target_os = "android")]
            let open = android::open_browser;
            #[cfg(not(target_os = "android"))]
            let open = |_: &str| false;
            return check.poll(state, open).map_err(|_| "Browser confirmation expired or was cancelled. Reopen the wizard to try again.");
        }
        if let Some(rx) = &self.opening {
            match rx.try_recv() {
                Ok(session) if session.current(state) => {
                    self.opening = None;
                    self.session = Some(session);
                    self.dispatch(state);
                    return Ok(true);
                }
                Err(TryRecvError::Empty) => return Ok(false),
                _ => {
                    return Err(
                        "Could not verify GM access. Check your sign-in and campaign, then reopen the wizard.",
                    );
                }
            }
        }
        let Some((tag, rx)) = &self.pending else {
            return Ok(self.editor.expire_catalogue());
        };
        match rx.try_recv() {
            Ok(value) => self.editor.reply(tag, value),
            Err(TryRecvError::Empty) => return Ok(false),
            Err(TryRecvError::Disconnected) => self.editor.failed(tag),
        }
        self.pending = None;
        if !self.editor.active() {
            return Err("Wizard closed. Verify the saved draft before repeating a change.");
        }
        self.dispatch(state);
        self.revision += 1;
        Ok(true)
    }
    fn prompt(&mut self, field: InputField, name: &str, value: &str, multiline: bool) {
        if self.input.is_some()
            || self.browser.is_some()
            || self.opening.is_some()
            || self.pending.is_some()
        {
            return;
        }
        #[cfg(target_os = "android")]
        {
            let token = Uuid::new_v4().as_u128() as u64;
            if match field {
                InputField::Password | InputField::Factor => android::token(token, name),
                _ => android::edit(token, name, value, multiline),
            } {
                self.input = Some((token, field));
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = (field, name, value, multiline);
    }
    fn view_login(&self, cx: &Context<Reader>) -> Div {
        if self.opening.is_some() {
            return label("Verifying GM access…");
        }
        if let Some(check) = &self.browser {
            return if check.ready() {
                card().gap_2()
                    .child(label("Browser confirmation received. Continue with this campaign and your current account?"))
                    .child(action("wizard-confirm-browser","Verify GM access",true,cx,Reader::confirm_browser))
            } else {
                label(
                    "Sign in through your browser, then return here within a minute to confirm GM access.",
                )
            };
        }
        card().gap_2()
            .child(label("Verify your PWQ Server account to manage campaign drafts. Access lasts up to 15 minutes."))
            .child(action("wizard-user",if self.username.is_empty(){"Username"}else{&self.username},false,cx,|r|{
                if let Some(p)=r.current_wizard(){
                    let current=p.username.clone();
                    p.prompt(InputField::Username,"Username",&current,false);
                }
            }))
            .child(action("wizard-password",if self.password.is_empty(){"Enter password"}else{"Change password"},false,cx,|r|{
                if let Some(p)=r.current_wizard(){p.prompt(InputField::Password,"PWQ Server password","",false);}
            }))
            .child(action("wizard-factor",if self.factor.is_empty(){"Authenticator or recovery code (optional)"}else{"Change verification code"},false,cx,|r|{
                if let Some(p)=r.current_wizard(){p.prompt(InputField::Factor,"Authenticator or recovery code","",false);}
            }))
            .when(!self.username.trim().is_empty()&&!self.password.is_empty(),|v|v.child(action("wizard-verify","Verify GM access",true,cx,Reader::verify_wizard)))
            .child(action("wizard-browser", "Verify in browser", false, cx, Reader::start_browser))
    }
    fn node(&self, n: &Node, caption: &str, counter: &mut usize, cx: &Context<Reader>) -> Div {
        *counter += 1;
        let id = *counter;
        if n.kind == "h2" || n.has("wizard-context") {
            return div();
        }
        if n.kind == "label"
            && let [caption, field] = n.children.as_slice()
        {
            return self.node(field, &caption.text, counter, cx);
        }
        if n.kind == "button" {
            if n.disabled
                && n.has("tool-icon")
                && let Some(icon) = Glyph::ALL.iter().find(|g| g.path() == n.glyph)
            {
                return div()
                    .size(px(metrics::TOUCH))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Controls::new(colours(), 1.).glyph(icon.path(), 18., colours().muted));
            }
            if n.disabled || n.action.is_empty() {
                return label(n.text.clone())
                    .min_h(px(metrics::TOUCH))
                    .flex()
                    .items_center()
                    .px_2()
                    .when(n.action.starts_with("a:wizard-filter:"), |v| {
                        v.rounded_lg()
                            .text_color(rgb(colours().accent))
                            .border_1()
                            .border_color(rgb(colours().accent))
                    });
            }
            let action_id = n.action.clone();
            let revision = self.revision;
            let glyph = Glyph::ALL.iter().find(|g| g.path() == n.glyph);
            let compact = glyph.is_some() && (n.has("tool-icon") || n.action == "a:wizard-refresh");
            let component = n.has("template-component");
            let entry = !compact && (n.has("foundry-entry") || component);
            return div().max_w_full().when(entry, |v| v.w_full()).child(
                action_base(
                    ("wizard-action", id),
                    n.text.clone(),
                    n.has("primary"),
                    cx,
                    move |r| {
                        let state = Arc::clone(&r.state);
                        r.knowledge.notice.clear();
                        if let Some(p) = r
                            .current_wizard()
                            .filter(|p| p.revision == revision && p.pending.is_none())
                        {
                            p.picker.clear();
                            p.editor.activate(&action_id);
                            p.revision += 1;
                            p.dispatch(&state);
                        }
                    },
                )
                .when_some(glyph, |v, g| {
                    v.gap_2().child(Controls::new(colours(), 1.).glyph(
                        g.path(),
                        18.,
                        if n.has("primary") {
                            colours().paper
                        } else {
                            colours().accent
                        },
                    ))
                })
                .when(!compact && !entry, |v| v.child(n.text.clone()))
                .when(entry, |v| {
                    v.w_full()
                        .justify_start()
                        .px_3()
                        .bg(rgb(colours().panel))
                        .child(div().flex_1().min_w_0().py_2().child(n.text.clone()))
                        .when(!component, |v| {
                            v.child(Controls::new(colours(), 1.).glyph(
                                Glyph::ChevronRight.path(),
                                16.,
                                colours().muted,
                            ))
                        })
                })
                .when(component, |v| {
                    v.role(Role::CheckBox)
                        .aria_toggled(n.checked.into())
                        .border_1()
                        .border_color(rgb(if n.checked {
                            colours().accent
                        } else {
                            colours().border
                        }))
                })
                .max_w_full(),
            );
        }
        if matches!(
            n.kind.as_str(),
            "textinput" | "textarea" | "number" | "select"
        ) {
            let key = n.key.clone();
            let caption = if caption.is_empty() {
                n.hint.clone()
            } else {
                caption.to_string()
            };
            let value = n.value.clone();
            let multiline = n.kind == "textarea";
            let select = n.kind == "select";
            let display = n
                .options
                .iter()
                .find(|choice| choice.selected)
                .map_or_else(|| value.clone(), |choice| choice.label.clone());
            let display = if display.is_empty() {
                "Choose or enter a value".into()
            } else {
                display
            };
            let mut field = stack().gap_1().child(label(caption.clone()));
            if n.disabled || n.readonly {
                return field.child(label(display));
            }
            let revision = self.revision;
            let accessible = format!("{caption} · {display}");
            field = field.child(
                action(("wizard-field", id), display, false, cx, move |r| {
                    if let Some(p) = r.current_wizard().filter(|p| p.revision == revision) {
                        if select {
                            p.picker = if p.picker == key {
                                String::new()
                            } else {
                                key.clone()
                            };
                        } else {
                            p.picker.clear();
                            p.prompt(InputField::Draft(key.clone()), &caption, &value, multiline);
                        }
                    }
                })
                .when(select, |v| {
                    v.gap_2().child(Controls::new(colours(), 1.).glyph(
                        Glyph::ChevronDown.path(),
                        16.,
                        colours().text,
                    ))
                })
                .aria_label(accessible)
                .line_clamp(3)
                .max_w_full(),
            );
            if select && self.picker == n.key {
                let mut choices = row();
                for option in n.options.iter().filter(|o| !o.disabled) {
                    *counter += 1;
                    let key = n.key.clone();
                    let selected = option.value.clone();
                    choices = choices.child(action(
                        ("wizard-choice", *counter),
                        option.label.clone(),
                        option.selected,
                        cx,
                        move |r| {
                            if let Some(p) = r
                                .current_wizard()
                                .filter(|p| p.picker == key && p.revision == revision)
                            {
                                p.editor.edit(&key, &selected);
                                p.picker.clear();
                            }
                        },
                    ));
                }
                field = field.child(choices);
            }
            return field;
        }
        if let Some(cost) = n.action_pips {
            return row()
                .gap_2()
                .items_center()
                .child(
                    label(n.text.clone())
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(colours().accent))
                        .id(("wizard-label", id))
                        .role(Role::Label)
                        .aria_label(n.hint.clone()),
                )
                .child(Controls::new(colours(), 1.).action_pips(cost));
        }
        let mut result = if n.has("wizard-filter-head") {
            row().w_full().justify_between()
        } else if n.has("row") {
            row()
        } else if n.has("wizard-grid") {
            row().items_start().gap_y_2().w_full()
        } else if n.has("wizard-stat") {
            stack().gap_1().w(gpui::relative(0.32)).min_w(px(106.))
        } else if n.has("card") {
            card().gap_2()
        } else {
            stack()
        };
        if !n.text.is_empty() {
            let text = n.text.clone();
            result = result.child(
                if n.kind == "h3" {
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(18.))
                        .child(text.clone())
                } else if n.kind == "strong" {
                    label(text.clone())
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(colours().accent))
                } else {
                    label(text.clone())
                }
                .id(("wizard-label", id))
                .role(Role::Label)
                .aria_label(text),
            );
        }
        for child in &n.children {
            // The fixed page heading owns both the campaign and Back on a phone.
            // Leave explicit Discard controls in the editor.
            if (n.has("wizard-workspace") && child.has("row"))
                || (matches!(child.action.as_str(), "a:wizard-back" | "a:wizard-results")
                    && self.editor.back_action() == Some(child.action.as_str()))
            {
                continue;
            }
            let element = self.node(child, "", counter, cx);
            let number =
                child.kind == "label" && child.children.last().is_some_and(|c| c.kind == "number");
            result = result.child(if n.has("wizard-grid") && !child.has("wizard-stat") {
                // Number inputs have short, bounded values. Keep multiline text
                // and native picker lists full-width for long custom labels.
                if number {
                    element.w(gpui::relative(0.48)).min_w(px(120.))
                } else {
                    element.w_full()
                }
            } else {
                element
            });
        }
        result
    }
}

impl Reader {
    pub(super) fn offers_wizard(&self) -> bool {
        self.visible_campaign()
            && self.state.paired
            && !self.state.account_id.is_empty()
            && self
                .state
                .workspace
                .as_ref()
                .is_some_and(|w| !w.user_id.is_empty() && w.user_id == self.state.shared.user_id)
            && can_design(&self.state.shared.role)
    }

    // The live catalogue can offer navigation, never a login or design grant.
    pub(crate) fn wizard_destination(&self) -> bool {
        if self.knowledge_dirty()
            || !self.remote
            || !self.state.paired
            || self.state.status != Status::Connected
            || self.state.account_id.is_empty()
        {
            return false;
        }
        if self.campaign.as_ref() == Some(&self.state.shared.campaign) {
            return self.offers_wizard();
        }
        self.campaign.as_ref().is_some_and(|id| {
            self.state.gm_campaigns.contains(id) && !self.state.campaign_paused(id)
        })
    }
    fn show_wizard(&mut self) {
        if self.page != Page::Wizard || !self.offers_wizard() || self.knowledge_dirty() {
            return;
        }
        let Some(workspace) = &self.state.workspace else {
            return;
        };
        let Some(editor) = NativeWizard::open(
            &workspace.id,
            &self.state.shared.campaign,
            self.campaign_name().map_or("Campaign", String::as_str),
            &self.state.shared.role,
        ) else {
            return;
        };
        self.knowledge.notice.clear();
        self.knowledge.input = None;
        self.knowledge.wizard = Some(Panel {
            scope: self.scope(),
            username: workspace.username.clone(),
            password: String::new(),
            factor: String::new(),
            input: None,
            browser: None,
            opening: None,
            session: None,
            editor: Box::new(editor),
            pending: None,
            picker: String::new(),
            revision: 0,
        });
    }
    fn current_wizard(&mut self) -> Option<&mut Panel> {
        if !self.knowledge.wizard.as_ref()?.current(self) {
            return None;
        }
        self.knowledge.wizard.as_mut()
    }
    fn start_browser(&mut self) {
        if !self
            .knowledge
            .wizard
            .as_ref()
            .is_some_and(|p| p.current(self))
        {
            return;
        }
        if let (Some(p), Some(client)) = (&mut self.knowledge.wizard, &self.client)
            && p.session.is_none()
            && p.opening.is_none()
            && p.input.is_none()
            && p.browser.is_none()
        {
            p.password = String::new();
            p.factor = String::new();
            p.browser = client.wizard_browser(&self.state);
            if p.browser.is_none() {
                self.knowledge.wizard = None;
                self.goto(Page::Knowledge);
                self.knowledge.notice = "Could not start browser confirmation. Check your connection and reopen the wizard.".into();
            }
        }
    }
    fn confirm_browser(&mut self) {
        if !self
            .knowledge
            .wizard
            .as_ref()
            .is_some_and(|p| p.current(self))
        {
            return;
        }
        if let (Some(p), Some(client)) = (&mut self.knowledge.wizard, &self.client)
            && p.session.is_none()
            && p.opening.is_none()
            && p.browser.as_ref().is_some_and(WizardConfirmation::ready)
            && let Some(check) = p.browser.take()
        {
            p.opening = Some(client.confirm_wizard(&self.state, check));
        }
    }
    fn verify_wizard(&mut self) {
        if !self
            .knowledge
            .wizard
            .as_ref()
            .is_some_and(|w| w.current(self))
        {
            return;
        }
        if let (Some(p), Some(client)) = (&mut self.knowledge.wizard, &self.client)
            && p.session.is_none()
            && p.opening.is_none()
            && p.browser.is_none()
            && !p.password.is_empty()
            && !p.username.trim().is_empty()
        {
            p.opening = Some(client.open_wizard(
                &self.state,
                p.username.trim().into(),
                std::mem::take(&mut p.password),
                std::mem::take(&mut p.factor),
            ));
        }
    }

    pub(super) fn accept_wizard(&mut self, token: u64, value: Option<&str>) -> bool {
        let Some(p) = self.current_wizard() else {
            return false;
        };
        if !p.input.as_ref().is_some_and(|(id, _)| *id == token) {
            return false;
        }
        if let Some((_, field)) = p.input.take()
            && let Some(value) = value
        {
            match field {
                InputField::Username => value.clone_into(&mut p.username),
                InputField::Password => value.clone_into(&mut p.password),
                InputField::Factor => value.trim().clone_into(&mut p.factor),
                InputField::Draft(key) => p.editor.edit(&key, value),
            }
        }
        true
    }
    pub(crate) fn poll_wizard(&mut self) -> bool {
        if self.page != Page::Wizard {
            return false;
        }
        if self.knowledge.wizard.is_none() {
            let shared = &self.state.shared;
            if self.state.status == Status::Connected
                && (shared.busy
                    || self.campaign.as_ref() != Some(&shared.campaign)
                        && self.wizard_destination())
            {
                return false;
            }
            self.show_wizard();
            if self.knowledge.wizard.is_some() {
                return true;
            }
        }
        if self
            .knowledge
            .wizard
            .as_ref()
            .is_some_and(|p| p.waiting_for_role(self))
        {
            return false;
        }
        let outcome = if self
            .knowledge
            .wizard
            .as_ref()
            .is_some_and(|w| w.current(self))
        {
            self.knowledge
                .wizard
                .as_mut()
                .expect("open wizard")
                .poll(&self.state)
        } else {
            Err("Wizard access ended. Reopen it to verify your campaign.")
        };
        match outcome {
            Ok(changed) => changed,
            Err(message) => {
                self.knowledge.wizard = None;
                self.goto(Page::Knowledge);
                self.knowledge.notice = message.into();
                true
            }
        }
    }
    pub(crate) fn wizard_guarded(&self) -> bool {
        self.knowledge.wizard.as_ref().is_some_and(|p| {
            p.current(self) && p.session.is_some() && p.editor.navigation_guarded()
        })
    }

    pub(crate) fn guard_wizard_exit(&mut self) -> bool {
        if !self.wizard_guarded() {
            return false;
        }
        self.knowledge.notice = if self
            .knowledge
            .wizard
            .as_ref()
            .is_some_and(|p| p.pending.is_some())
        {
            "Wait for the current request to finish."
        } else {
            "Finish or discard your changes before leaving the wizard."
        }
        .into();
        self.drawer = false;
        true
    }

    pub(crate) fn wizard_back(&mut self) -> bool {
        let state = Arc::clone(&self.state);
        let Some(panel) = self.current_wizard() else {
            return false;
        };
        if !panel.picker.is_empty() {
            panel.picker.clear();
            return true;
        }
        if panel.session.is_none() {
            return false;
        }
        if let Some(action) = panel.editor.back_action() {
            panel.editor.activate(action);
            panel.revision += 1;
            panel.dispatch(&state);
            self.knowledge.notice.clear();
            return true;
        }
        self.guard_wizard_exit()
    }
    pub(crate) fn wizard_panel(&self, cx: &Context<Self>) -> Div {
        let mut view = self
            .knowledge
            .wizard
            .as_ref()
            .filter(|p| p.current(self) && p.session.is_some())
            .map(|p| p.editor.view());
        let system = view.as_mut().and_then(|page| {
            page.children.iter_mut().find_map(|panel| {
                let index = panel.children.iter().position(|n| n.has("wizard-system"))?;
                Some(panel.children.remove(index).text)
            })
        });
        let layout = stack().flex_1().min_h_0().p_3().child(
            row()
                .gap_2()
                .child(
                    Controls::new(colours(), 1.)
                        .icon_button("wizard-back", tr("Back"), Glyph::Back.path())
                        .flex()
                        .items_center()
                        .justify_center()
                        .min_w(px(metrics::TOUCH))
                        .min_h(px(metrics::TOUCH))
                        .on_click(cx.listener(|r, _, _, cx| {
                            r.back();
                            cx.notify();
                        })),
                )
                .child(
                    stack()
                        .flex_1()
                        .gap_0()
                        .child(
                            title(Page::Wizard.title())
                                .id("reader-title")
                                .role(Role::Heading)
                                .aria_level(1)
                                .aria_label(Page::Wizard.title()),
                        )
                        .when_some(self.campaign_name(), |header, name| {
                            header.child(label(name.clone()).truncate())
                        }),
                )
                .when_some(system, |header, system| {
                    header.child(
                        label(system)
                            .text_color(rgb(colours().accent))
                            .bg(rgb(colours().panel))
                            .px_2()
                            .py_1()
                            .rounded_md(),
                    )
                }),
        );
        let Some(p) = &self.knowledge.wizard else {
            return layout.child(label("Checking campaign access…"));
        };
        if p.waiting_for_role(self) {
            return layout.child(label("Waiting for the server to verify campaign access…"));
        }
        if !p.current(self) {
            return layout.child(label("Access ended."));
        }
        let body = if let Some(page) = view {
            p.node(&page, "", &mut 0, cx)
        } else {
            p.view_login(cx)
        };
        layout
            .when(!self.knowledge.notice.is_empty(), |v| {
                v.child(label(self.knowledge.notice.clone()))
            })
            .child(
                div()
                    .id(("wizard-scroll", p.revision))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn gm() -> Reader {
        let mut r = Reader::new(Preferences::default());
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        r.state = Arc::new(ClientState {
            paired: true,
            account_id: "server-scope".into(),
            status: Status::Connected,
            workspace: Some(quill_sync::Workspace {
                id: id.into(),
                name: "World".into(),
                role: "owner".into(),
                user_id: id.into(),
                username: "example".into(),
                display_name: None,
            }),
            shared: Arc::new(quill_sync::SharedMaterials {
                role: "gm".into(),
                user_id: id.into(),
                campaign: id.into(),
                ..Default::default()
            }),
            ..Default::default()
        });
        r.remote = true;
        r.page = Page::Knowledge;
        r.campaign = Some(id.into());
        r.knowledge.scope = r.scope();
        r
    }

    #[test]
    fn drawer_hint_waits_for_live_grant_and_back_returns_to_origin() {
        let mut r = gm();
        let campaign = r.campaign.clone().expect("campaign");
        r.goto(Page::Sessions);
        let state = Arc::make_mut(&mut r.state);
        let authorised = Arc::clone(&state.shared);
        state.shared = Arc::default();
        assert!(!r.wizard_destination());
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).gm_campaigns).insert(campaign);
        assert!(r.wizard_destination());
        r.goto(Page::Wizard);
        assert_eq!(r.page, Page::Wizard);
        assert!(r.current_wizard().is_none());
        Arc::make_mut(&mut r.state).shared = authorised;
        assert!(r.poll_wizard());
        assert!(r.current_wizard().is_some());
        assert!(r.back());
        assert_eq!(r.page, Page::Sessions);
        assert!(r.knowledge.wizard.is_none());
    }

    #[test]
    fn revoked_grant_overrides_catalogue_hint() {
        let mut r = gm();
        let campaign = r.campaign.clone().expect("campaign");
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).gm_campaigns).insert(campaign);
        r.goto(Page::Wizard);
        assert!(r.current_wizard().is_some());
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).role = "player".into();
        assert!(r.poll_wizard());
        assert_eq!(r.page, Page::Knowledge);
        assert!(!r.wizard_destination());
        r.goto(Page::Wizard);
        assert_eq!(r.page, Page::Knowledge);
    }

    #[test]
    fn gm_grant_is_independent_of_ownership_and_late_input_is_dropped() {
        let mut reader = gm();
        reader.goto(Page::Wizard);
        reader.current_wizard().expect("campaign GM").input = Some((7, InputField::Password));
        assert!(!reader.accept_wizard(8, Some("not this field")));
        Arc::make_mut(&mut Arc::make_mut(&mut reader.state).shared).role = "owner".into();
        assert!(!reader.offers_wizard());
        assert!(!reader.accept_wizard(7, Some("stale input")));
        assert!(reader.poll_wizard());
        assert!(reader.knowledge.wizard.is_none());
    }

    #[test]
    fn pending_browser_is_exclusive_and_dropped_on_scope_change() {
        let directory = tempfile::tempdir().expect("temporary reader");
        let mut r = gm();
        r.client = Some(Arc::new(
            Client::start_server(directory.path(), [31; 32]).expect("reader"),
        ));
        r.goto(Page::Wizard);
        let panel = r.current_wizard().expect("wizard");
        panel.password = "synthetic".into();
        panel.factor = "synthetic".into();
        r.start_browser();
        let panel = r.current_wizard().expect("waiting for browser");
        assert!(panel.browser.is_some());
        assert!(panel.password.is_empty() && panel.factor.is_empty());
        r.confirm_browser();
        r.verify_wizard();
        assert!(r.current_wizard().expect("pending").opening.is_none());
        Arc::make_mut(&mut r.state).account_id = "other account".into();
        assert!(r.poll_wizard());
        assert!(r.knowledge.wizard.is_none());
    }

    #[test]
    fn back_and_navigation_close_wizard_and_return_to_knowledge() {
        let mut reader = gm();
        reader.goto(Page::Wizard);
        assert_eq!(reader.page, Page::Wizard);
        assert!(reader.back());
        assert_eq!(reader.page, Page::Knowledge);
        assert!(reader.knowledge.wizard.is_none());
        reader.goto(Page::Wizard);
        reader.knowledge_navigation(Page::Campaigns);
        assert!(reader.knowledge.wizard.is_none());
        reader.remote = false;
        assert!(!reader.offers_wizard());
    }
}
