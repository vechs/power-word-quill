use super::*;

impl App {
    /// A workspace switch is checked by the host before this finer guard.
    /// Account-wide events and the current catalogue may outlive a dialog.
    pub(crate) fn accounts_current(&self, tag: &str, generation: u64, form_epoch: u64) -> bool {
        if tag.starts_with("a:capabilities:") {
            return self.plan_current(tag);
        }
        if tag.starts_with("a:peer:") {
            return self.logged_in;
        }
        if let Some(ticket) = tag.strip_prefix("a:catalog:") {
            return ticket.parse::<u64>().ok() == Some(self.accounts.refresh);
        }
        match tag {
            "a:handoff-count" | "a:spaces" | "a:identity" | "a:policy" | "a:providers"
            | "a:password-changed" | "a:end" => true,
            "a:members" | "a:devices" | "a:hints" | "a:workers" | "a:usage" | "a:links" => {
                generation == self.generation
            }
            _ => generation == self.generation && form_epoch == self.form_epoch,
        }
    }
    pub(crate) fn administration_available(&self) -> bool {
        self.logged_in && !self.demo && !self.accounts.qr
    }
    pub(crate) fn accounts_load(&mut self) {
        if !self.administration_available() {
            return;
        }
        if self.tab == "Settings" {
            for (tag, path) in [("a:devices", "/devices"), ("a:links", "/oauth/providers")] {
                self.request(tag, "GET", path, Value::Null);
            }
        }
        if self.tab == "WorkspaceAdmin" && self.workspace["role"] == "owner" {
            for (tag, path) in [
                ("a:members", "members"),
                ("a:hints", "role-hints"),
                ("a:workers", "workers"),
                ("a:usage", "usage"),
            ] {
                self.request(tag, "GET", &format!("{}/{path}", self.root()), Value::Null);
            }
        }
    }
    pub(crate) fn accounts_action(&mut self, action: &str, value: &str) {
        if self.license_action(action, value) || (!self.demo && self.bridge_action(action, value)) {
            return;
        }
        if action == "a:menu" {
            self.accounts.menu = !self.accounts.menu;
            return;
        }
        self.accounts.menu = false;
        if action == "a:escape" && self.modal.is_empty() {
            return;
        }
        if action == "a:escape" {
            self.close();
            return;
        }
        if self.tab == "Preferences" && self.modal.is_empty() {
            if self.accounts.saving.is_some() {
                return;
            }
            if let Some(page) = action.strip_prefix("a:pref-tab:") {
                if page == "plan" {
                    if self.has_plan() {
                        self.enter_plan();
                    }
                } else {
                    self.set("pref-tab", page);
                }
                return;
            }
            match action {
                "a:preferences" => return,
                "a:signout" | "a:profile" | "a:security" | "a:handoffs" => self.exit_preferences(),
                "a:cancel-preferences" => {
                    self.exit_preferences();
                    return;
                }
                "a:save-preferences" => {
                    self.save_preferences();
                    return;
                }
                _ => {}
            }
        }
        match action {
            "a:show-login" if !self.logged_in => self.accounts.focus_login = true,
            "a:forget" => {
                self.remember_invite(String::new());
                if !self.accounts.optional {
                    self.accounts.registering = false;
                    self.fields.remove("password");
                }
            }
            "a:forgot" if !self.logged_in && self.accounts.recovery && !self.demo => {
                let username = self.get("username").to_owned();
                self.close();
                self.set("username", username);
                self.accounts.forgotten = true;
                self.accounts.focus_login = true;
            }
            "a:request-reset" if self.accounts.forgotten && !self.logged_in => {
                if self.get("username").trim().is_empty() {
                    self.notice = "Enter your username.".into();
                } else {
                    self.request(
                        "a:enter-reset",
                        "POST",
                        "/recovery",
                        json!({"username":self.get("username").trim()}),
                    );
                }
            }
            "a:enter-reset" if self.accounts.forgotten && !self.logged_in => {
                self.close();
                self.accounts.resetting = true;
            }
            "a:reset" if self.accounts.resetting && !self.logged_in => {
                if self.get("next") != self.get("again")
                    || !(12..=512).contains(&self.get("next").len())
                {
                    self.notice = "Enter matching passwords of 12 to 512 bytes.".into();
                } else {
                    self.request("a:reset","POST","/recovery/reset",json!({"code":self.get("reset-code").trim(),"replacement":self.get("next")}));
                }
                self.fields.clear();
            }
            "a:signup" | "a:signin" if !self.logged_in && !self.demo => {
                if self.accounts.forgotten {
                    self.close();
                }
                self.accounts.forgotten = false;
                self.accounts.resetting = false;
                self.fields.remove("factor");
                self.accounts.registering = action == "a:signup"
                    && (self.accounts.optional || !self.accounts.invite.is_empty());
                self.accounts.invalid_username = false;
                self.accounts.invalid_password = false;
                self.accounts.focus_login = true;
                self.fields.remove("password");
                self.notice.clear();
            }
            "a:login" if !self.logged_in && !self.accounts.registering => self.login(false),
            "a:register" if !self.logged_in && self.accounts.registering => self.login(true),
            "a:proof" => self.proof(value),
            "a:poll"
                if self.modal == "a:authorization"
                    && value == self.accounts.qr_id
                    && !value.is_empty()
                    && !self.logged_in =>
            {
                self.request(
                    &format!("a:exchange:{}", self.accounts.attempt),
                    "POST",
                    "/browser/exchange",
                    json!({"method":"qr","id":value,"verifier":self.accounts.proof}),
                );
            }
            a if a.starts_with("a:image:")
                && self.modal == "a:authorization"
                && a[8..] == self.accounts.qr_id =>
            {
                self.accounts.qr_image = value.into()
            }
            a if a.starts_with("a:provider:") && !self.logged_in && !self.demo => {
                self.open("a:authorization");
                self.accounts.provider = a[11..].into();
                self.accounts.attempt += 1;
                self.accounts.qr_image.clear();
                self.accounts.qr_id.clear();
                self.effect(json!({"kind":"a:proof","attempt":self.accounts.attempt}));
            }
            _ if !self.logged_in => {}
            "a:signout" => self.open("a:signout"),
            "a:end" if self.demo => self.logout(),
            "a:end" => self.request("a:end", "POST", "/logout", Value::Null),
            "a:profile" | "a:preferences" => {
                self.request(action, "GET", "/account/settings", Value::Null)
            }
            "a:save-profile" => {
                self.request(
                    "a:saved-profile",
                    "PUT",
                    "/account/settings",
                    json!({"display_name":self.get("display_name").trim(),"default_visibility":self.get("visibility"),"base":self.profile["version"]}),
                );
            }
            "a:security" if self.demo => self.open("a:security"),
            _ if self.demo => {}
            a if a.starts_with("a:plan") => self.billing_action(a),
            a if a.starts_with("a:wizard") && self.wizard_available() => {
                self.wizard_action(a, value)
            }
            a if a.starts_with("a:relay") && self.administration_available() => {
                self.relay_action(a, value)
            }
            a if a.starts_with("a:handoff") && self.administration_available() => {
                self.handoff_action(a)
            }
            "a:security" => self.go("Settings"),
            a if a.starts_with("a:section:") => self.select_admin_section(a),
            "a:workspace-admin" if self.administration_available() => self.go("WorkspaceAdmin"),
            "a:campaign-admin"
                if self.administration_available() && self.selected["campaign_id"].is_string() =>
            {
                self.go("CampaignAdmin")
            }
            "a:owner-gm" => {
                if let Some(active) = self.personal_gm() {
                    self.open(action);
                    self.set("campaign", s(&self.selected, "campaign_id").to_owned());
                    self.set("expected", active);
                }
            }
            "a:confirm-gm" if self.modal == "a:owner-gm" => {
                let cid = s(&self.selected, "campaign_id");
                if let Some(active) = self.personal_gm()
                    && self.get("campaign") == cid
                    && self.get("expected") == active.to_string()
                {
                    self.request(
                        "a:gm-changed",
                        "PUT",
                        &format!("{}/campaigns/{cid}/owner-gm", self.root()),
                        json!({"enabled":!active,"expected":active,"confirmation":"GM"}),
                    );
                } else {
                    self.close();
                    self.accounts_refresh();
                }
            }
            "a:refresh" => self.accounts_refresh(),
            "a:filter" => {
                self.accounts.filter = value.into();
                self.accounts.limit = 50;
            }
            "a:more" => self.accounts.limit = self.accounts.limit.max(50) + 50,
            "a:switch" => self.switch_space(value),
            "a:pick-space"
                if self.drawer
                    && self
                        .accounts
                        .spaces
                        .iter()
                        .any(|space| space["id"] == value) =>
            {
                self.switch_space(value);
                // Keep the selector open while the new workspace loads its grants.
                self.drawer = true;
            }
            a if self.drawer && a.starts_with("a:expand:") => {
                let campaign = &a["a:expand:".len()..];
                if self.accounts.expanded_campaign == campaign {
                    self.accounts.expanded_campaign.clear();
                } else if arr(&self.catalog, "sessions").iter().any(|session| {
                    session["campaign_id"] == campaign && session["notebook"] != true
                }) {
                    campaign.clone_into(&mut self.accounts.expanded_campaign);
                }
            }
            a if a.starts_with("a:home:") => self.choose(&a[7..], true),
            a if a.starts_with("a:session:") => self.choose(&a[10..], false),
            "a:new-campaign" | "a:new-workspace" | "a:join" => self.open(action),
            "a:save-campaign" | "a:save-workspace" => {
                let name = self.get("name").trim();
                if name.is_empty() {
                    self.notice = "Enter a name.".into();
                    return;
                }
                let path = if action == "a:save-campaign" {
                    format!("{}/campaigns", self.root())
                } else {
                    "/workspaces".into()
                };
                self.request(action, "POST", &path, json!({"name":name}));
            }
            "a:submit-code" => {
                if let Some(code) = invitation(self.get("join"), &self.accounts.base) {
                    self.remember_invite(code.to_owned());
                    self.close();
                    self.review_invite();
                } else {
                    self.notice = "Check the invitation link or code.".into()
                }
            }
            "a:review" => self.review_invite(),
            "a:accept" | "a:decline"
                if self.modal == "a:review" && !self.accounts.invite.is_empty() =>
            {
                self.request(
                    action,
                    "POST",
                    if action == "a:accept" {
                        "/join"
                    } else {
                        "/join/decline"
                    },
                    json!({"invitation":self.accounts.invite}),
                );
            }
            _ => self.manage_action(action, value),
        }
    }
    pub(crate) fn accounts_error(&mut self, tag: &str, status: u16, message: &str) {
        if tag.starts_with("a:peer:") {
            self.peer_reply(tag, &Value::Null, Some(status));
            return;
        }
        if tag.starts_with("a:capabilities:") || tag == "a:plan-location" {
            self.plan_error(tag);
            return;
        }
        if tag.starts_with("a:wizard") {
            self.wizard_error(tag, status, message);
            return;
        }
        if tag == "a:handoff-count" {
            return; // Older servers do not expose an inbox.
        }
        if tag == "a:handoff-saved" {
            self.open("a:handoffs");
            self.accounts.handoffs = Value::Null;
            self.notice = "Check the transfer status before trying again.".into();
            if status != 0 {
                message.clone_into(&mut self.notice);
            }
            return;
        }
        if tag == "a:relay-recorded" {
            self.close();
            self.notice="Roll recording stopped. Check saved rolls, the active room and your access before reconnecting.".into();
            return;
        }
        if tag == "a:relay-clock" {
            return; // The optional microphone clock can be unavailable.
        }
        if tag.starts_with("a:relay") {
            self.close();
        }
        // Recovery codes still work if the operator lost the sealing key.
        if tag == "a:login" && status == 403 {
            self.accounts.factor = true;
        }
        if tag == "a:invited" {
            self.fields.remove("invite-pending");
        }
        if tag == "a:saved-preferences" {
            self.accounts.saving = None;
        }
        if tag == "a:end" {
            self.logout();
            return;
        }
        if tag.starts_with("a:catalog:") && tag == format!("a:catalog:{}", self.accounts.refresh) {
            if status == 0 && self.campaign_paused() {
                // Loss of transport isn't a grant revocation.
                return;
            }
            if matches!(status, 403 | 404) {
                self.prune_offline(true);
            }
            self.initial_route.clear();
            self.accounts.preferred_session.clear();
            self.catalog = Value::Null;
            self.select_session(Value::Null);
            self.items.clear();
            self.transcript = Value::Null;
            self.close();
            self.go("Home");
        }
        if matches!(tag, "a:preview" | "a:accept" | "a:decline") && status == 404 {
            self.remember_invite(String::new());
            self.close();
        }
        if !matches!(tag, "a:policy" | "a:providers") {
            self.notice = message.into();
        }
    }
    pub(crate) fn accounts_reply(&mut self, tag: &str, data: Value) {
        match tag {
            t if t.starts_with("a:capabilities:") || t == "a:plan-location" => {
                self.plan_reply(t, data)
            }
            t if t.starts_with("a:peer:") => self.peer_reply(t, &data, None),
            t if t.starts_with("a:wizard") => self.wizard_reply(t, data),
            t if t.starts_with("a:relay") => self.relay_reply(t, data),
            "a:policy" => {
                self.accounts.optional = data["require_invitation"] == false;
                self.accounts.recovery = data["recovery"] == true;
                self.accounts.factor = data["factor"] == true;
            }
            "a:enter-reset" => self.accounts_action("a:enter-reset", ""),
            "a:reset" => {
                self.accounts_action("a:signin", "");
                self.notice = "Password changed. Sign in again on each device.".into();
            }
            "a:providers" => self.accounts.providers = data,
            "a:login" => self.logged_in(&data, false),
            t if ["a:oauth:", "a:qr:", "a:exchange:"]
                .iter()
                .any(|p| t.starts_with(p)) =>
            {
                self.auth_reply(t, &data)
            }
            "a:spaces" => {
                self.logged_in = true;
                self.effect(json!({"kind":"a:ready"}));
                self.accounts.spaces = list(&data).to_vec();
                let id = std::mem::take(&mut self.accounts.preferred);
                self.profile = self.accounts.spaces.first().cloned().unwrap_or_default();
                if self.profile.is_null() {
                    self.request("a:identity", "GET", "/account/settings", Value::Null);
                }
                self.switch_space(&id);
                self.accounts.incoming = 0;
                if self.administration_available() && self.accounts.invite.is_empty() {
                    self.request("a:handoff-count", "GET", "/campaign-transfers", Value::Null);
                }
            }
            t if t.starts_with("a:handoff") => self.handoff_reply(t, data),
            "a:cycle" => {
                self.request(
                    "a:cycled",
                    "PUT",
                    "/account/settings",
                    preferences::cycle(&data),
                );
            }
            "a:cycled" => self.request("a:identity", "GET", "/account/settings", Value::Null),
            "a:identity" if self.tab != "Preferences" && self.modal.is_empty() => {
                if self.profile["version"].as_i64() <= data["version"].as_i64() {
                    self.profile = data;
                }
            }
            t if t.starts_with("a:catalog:") => {
                if t == format!("a:catalog:{}", self.accounts.refresh) {
                    self.apply_catalog(data);
                }
            }
            "a:preferences" | "a:plan-settings" => {
                self.profile = data;
                self.start_preferences();
                if tag == "a:plan-settings" && self.has_plan() {
                    self.enter_plan();
                } else if self.accounts.billing.returning && self.has_plan() {
                    self.accounts.billing.returning = false;
                    self.set("pref-tab", "plan");
                }
                self.accounts.focus_preferences = Some(PreferencesFocus::Title);
            }
            "a:profile" => {
                self.open(tag);
                self.set("display_name", s(&data, "display_name"));
                self.set("visibility", s(&data, "default_visibility"));
                self.profile = data;
            }
            "a:saved-profile" | "a:saved-preferences" => {
                self.profile["version"] = data["version"].clone();
                if tag == "a:saved-preferences" {
                    let Some((p, visibility)) = self.accounts.saving.take() else {
                        return;
                    };
                    self.save_device_zoom();
                    self.profile["preferences"] = json!(p);
                    self.profile["default_visibility"] = json!(visibility);
                } else {
                    self.profile["display_name"] = json!(self.get("display_name").trim());
                    self.profile["default_visibility"] = json!(self.get("visibility"));
                }
                for space in self
                    .accounts
                    .spaces
                    .iter_mut()
                    .chain(std::iter::once(&mut self.workspace))
                {
                    if !space.is_null() {
                        for key in ["display_name", "default_visibility", "preferences"] {
                            space[key] = self.profile[key].clone();
                        }
                    }
                }
                if tag == "a:saved-preferences" {
                    self.exit_preferences();
                } else {
                    self.close();
                }
            }
            "a:gm-changed" => {
                self.close();
                self.accounts_refresh();
            }
            "a:end" => self.logout(),
            "a:save-campaign" => {
                self.accounts.new_campaign = s(&data, "id").into();
                self.accounts.filter.clear();
                self.close();
                self.accounts_refresh();
            }
            "a:preview" => {
                self.accounts.review = data;
                self.open("a:review");
            }
            "a:save-workspace" | "a:accept" | "a:departed" => {
                self.close();
                if tag == "a:accept" {
                    self.remember_invite(String::new());
                }
                self.accounts.preferred = s(&data, "id").into();
                self.fetch_spaces();
            }
            "a:decline" => {
                self.close();
                self.remember_invite(String::new());
                self.notice = "Invitation declined.".into();
            }
            "a:devices" => self.accounts.devices = data,
            "a:members" => self.accounts.members = data,
            "a:hints" => self.accounts.hints = data,
            "a:links" => self.accounts.links = data,
            "a:workers" => self.accounts.workers = data,
            "a:usage" => self.accounts.usage = data,
            _ => self.manage_reply(tag, data),
        }
    }
    pub(crate) fn accounts_modal(&self) -> Node {
        let a = &self.accounts;
        let info = &a.review;
        match self.modal.as_str() {
            "a:handoffs" | "a:handoff-review" => self.handoff_modal(),
            "a:relay" => self.relay_modal(),
            "a:loading" => sheet(
                "Workspace",
                vec![text(
                    "p",
                    if self.notice.is_empty() {
                        "Loading…"
                    } else {
                        "Close to try again."
                    },
                )],
            ),
            "a:authorization" if a.provider == "qr" => sheet(
                "QR login",
                vec![
                    caption(
                        "p",
                        "Scan with PWQ on your phone and compare the code before approving.",
                    ),
                    node("img").value(&a.qr_image),
                    text("strong", short(&a.qr_id).to_uppercase()),
                ],
            ),
            "a:authorization" => sheet(
                "Sign in",
                vec![caption("p", "Opening your identity provider…")],
            ),
            "a:licenses" => self.licenses_sheet(),
            "a:signout" => sheet(
                "Sign out of Power Word Quill?",
                vec![primary("Sign out", "a:end")],
            ),
            "a:profile" => sheet(
                "Profile",
                vec![
                    text("small", format!("@{}", s(&self.profile, "username"))),
                    labelled(
                        "Display name",
                        field("textinput", "display_name", self.get("display_name")),
                    ),
                    primary("Save", "a:save-profile"),
                ],
            ),
            "a:security" => sheet(
                "Security",
                vec![caption(
                    "p",
                    "Security settings are unavailable in the demo.",
                )],
            ),
            "a:owner-gm" => {
                let active = self.get("expected") == "true";
                sheet(
                    if active {
                        "Step down as GM?"
                    } else {
                        "Become a GM?"
                    },
                    vec![
                        text("strong", s(&self.selected, "campaign")),
                        caption(
                            "p",
                            if active {
                                "Keep ownership but lose GM access. This also revokes your wizard keys and public handout links in this campaign."
                            } else {
                                "Grant yourself GM access to this campaign, including private GM material, secret blocks and Foundry publication."
                            },
                        ),
                        caption("small", "This change appears in workspace activity."),
                        primary(
                            if active {
                                "Step down as GM"
                            } else {
                                "Become a GM"
                            },
                            "a:confirm-gm",
                        ),
                    ],
                )
            }
            "a:new-campaign" => sheet(
                "New Campaign",
                vec![
                    labelled(
                        "Campaign name",
                        field("textinput", "name", self.get("name")),
                    ),
                    primary("Save", "a:save-campaign"),
                ],
            ),
            "a:new-workspace" => sheet(
                "Create workspace",
                vec![
                    labelled(
                        "Workspace name",
                        field("textinput", "name", self.get("name")),
                    ),
                    primary("Create", "a:save-workspace"),
                ],
            ),
            "a:join" => sheet(
                "Join workspace",
                vec![
                    labelled(
                        "Invitation code or link",
                        field("textinput", "join", self.get("join")),
                    ),
                    primary("Review invitation", "a:submit-code"),
                ],
            ),
            "a:review" => sheet(
                "Review invitation",
                vec![
                    text("strong", s(info, "workspace")),
                    text(
                        "p",
                        format!(
                            "@{} · {} · {}",
                            s(info, "username"),
                            if info["campaign_id"] == WORKSPACE_ONLY {
                                "Workspace only"
                            } else {
                                info["campaign"]
                                    .as_str()
                                    .unwrap_or("All current and future campaigns")
                            },
                            s(info, "role")
                        ),
                    ),
                    invite_access(
                        s(info, "campaign_id"),
                        info["hold_sessions"] == true,
                        info["guest_hours"].as_u64(),
                    ),
                    row(vec![
                        caption("small", "Expires"),
                        local_time(s(info, "expires")),
                    ]),
                    row(vec![
                        command("Decline", "a:decline"),
                        primary("Accept", "a:accept"),
                    ]),
                ],
            ),
            _ => self.manage_modal(),
        }
    }
}
