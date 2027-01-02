//! Workspace-scoped controls. Server responses are authoritative, including
//! effective campaign roles, membership revisions and scoped invitations.
use super::*;
use quill_design::Glyph;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Section {
    General,
    Members,
    Workers,
    Membership,
}

impl Section {
    fn presentation(self) -> (&'static str, &'static str, Glyph) {
        match self {
            Self::General => ("General", "a:section:general", Glyph::Settings),
            Self::Members => ("Members", "a:section:members", Glyph::Group),
            Self::Workers => ("Workers", "a:section:workers", Glyph::Tools),
            Self::Membership => ("Membership", "a:section:membership", Glyph::UserTag),
        }
    }
}

fn settings_columns(nav: Vec<Node>, detail: Vec<Node>) -> Node {
    group(
        "admin-layout",
        vec![
            group("row admin-sections", nav),
            group("admin-detail", detail),
        ],
    )
}

const ROLES: &[&str] = &["viewer", "player", "editor"];

fn selector(title: &str, key: &str, value: &str, choices: Vec<(String, String)>) -> Node {
    label(title, select(key, value, choices))
}

fn query(scope: &str) -> String {
    if scope.is_empty() {
        String::new()
    } else {
        format!("?campaign_id={scope}")
    }
}

impl App {
    fn campaigns(&self) -> std::collections::BTreeMap<&str, &str> {
        arr(&self.catalog, "sessions")
            .iter()
            .map(|v| (s(v, "campaign_id"), s(v, "campaign")))
            .collect()
    }
    pub(super) fn owned(&self, id: &str) -> bool {
        self.campaign_role_for(id) == "owner"
    }
    pub(super) fn scope_name(&self, id: &str) -> String {
        match id {
            WORKSPACE_ONLY => "Workspace only",
            "" => "All current and future campaigns",
            _ => self.campaigns().get(id).copied().unwrap_or("Campaign"),
        }
        .into()
    }
    fn admin_sections(&self) -> &'static [Section] {
        use Section::{General, Members, Membership, Workers};
        if !self.administration_available() {
            return &[];
        }
        match self.tab.as_str() {
            "CampaignAdmin" if self.selected["campaign_id"].is_string() => &[General, Membership],
            "WorkspaceAdmin" if self.workspace["role"] == "owner" => &[General, Members, Workers],
            "WorkspaceAdmin" => &[General],
            _ => &[],
        }
    }

    pub(super) fn select_admin_section(&mut self, action: &str) {
        if self.modal.is_empty()
            && let Some(section) = self
                .admin_sections()
                .iter()
                .find(|s| s.presentation().1 == action)
        {
            self.accounts.admin_section = Some((self.generation, *section));
        }
    }

    pub(super) fn workspace_overview_active(&self) -> bool {
        matches!(
            self.admin_navigation().0,
            Section::General | Section::Membership
        )
    }

    fn admin_navigation(&self) -> (Section, Vec<Node>) {
        let sections = self.admin_sections();
        // Modal forms can close without losing the parent panel. Navigation
        // and a changed grant must never reopen the old privileged surface.
        let current = self
            .accounts
            .admin_section
            .filter(|(generation, section)| {
                *generation == self.generation && sections.contains(section)
            })
            .map_or(Section::General, |(_, section)| section);
        let buttons = sections
            .iter()
            .map(|section| {
                let (label, action, glyph) = section.presentation();
                command(label, action)
                    .glyph(glyph.path())
                    .checked(*section == current)
            })
            .collect();
        (current, buttons)
    }

    pub(super) fn campaign_admin(&self) -> Node {
        let id = s(&self.selected, "campaign_id");
        let (section, mut nav) = self.admin_navigation();
        nav.push(command("Virtual tabletop", "a:relay").glyph(Glyph::Anvil.path()));
        if self.compact && self.wizard_available() {
            nav.push(command("Campaign wizard", "a:wizard").glyph(Glyph::WandMagic.path()));
        }
        nav.push(command("Workspace settings", "a:workspace-admin").glyph(Glyph::Folder.path()));
        let rows = if section == Section::Membership {
            vec![group(
                "card danger-zone",
                vec![
                    caption("h3", "Membership"),
                    command(
                        if self.owned(id) {
                            "Transfer or delete campaign"
                        } else {
                            "Leave campaign"
                        },
                        format!("a:leave:{id}"),
                    )
                    .class("danger"),
                ],
            )]
        } else {
            self.campaign_overview(id)
        };
        group(
            "admin-page",
            vec![
                caption(
                    "p",
                    quill_design::navigation::campaign_control(self.owned(id)).0,
                )
                .class("kicker"),
                text("h1", s(&self.selected, "campaign")),
                settings_columns(nav, rows),
            ],
        )
    }

    fn campaign_overview(&self, id: &str) -> Vec<Node> {
        let mut rows = vec![text(
            "small",
            format!(
                "{} · Your role is {}",
                s(&self.workspace, "name"),
                self.role()
            ),
        )];
        rows.push(group(
            "row card campaign-roster",
            vec![
                caption("h3", "Campaign members"),
                command("Characters", format!("a:players:{id}"))
                    .glyph(Glyph::Group.path())
                    .class("primary"),
            ],
        ));
        if self.owned(id) {
            rows.push(group("card", vec![
                caption("h3", "Readers and invitations"),
                caption("small", "Each member’s role sets the defaults. Limit session and track access separately from shared notes and knowledge."),
                row(vec![
                    command("Session access", format!("a:access:{id}")).glyph(Glyph::Eye.path()),
                    command("Invite", format!("a:invite:{id}")).glyph(Glyph::GroupAdd.path()),
                    command("Pending invitations", format!("a:pending:{id}")),
                ]),
            ]));
        }
        rows
    }
    fn guest_hours(&self) -> Option<u64> {
        if self.get("role") != "viewer" || matches!(self.get("scope"), "" | WORKSPACE_ONLY) {
            return None;
        }
        self.get("guest-hours")
            .parse()
            .ok()
            .filter(|n| matches!(n, 6 | 24 | 168))
    }
    fn invitation_scopes(&self) -> Vec<(String, String)> {
        let mut choices = vec![];
        if self.workspace["role"] == "owner" {
            for scope in [WORKSPACE_ONLY, ""] {
                choices.push((scope.into(), self.scope_name(scope)));
            }
        }
        for (id, name) in self.campaigns() {
            if self.owned(id) {
                choices.push((id.into(), name.into()));
            }
        }
        choices
    }
    fn usage_size(&self, bytes: &Value) -> String {
        bytes.as_u64().map_or_else(
            || self.message("Unlimited").to_owned(),
            |n| {
                if n < 1048576 {
                    self.message_with("{} bytes", &[&n])
                } else {
                    format!("{:.2} MiB", n as f64 / 1048576.)
                }
            },
        )
    }

    fn usage_card(&self) -> Node {
        let usage = &self.accounts.usage;
        let limit = match usage.get("effective_limit") {
            Some(Value::Null) => self.message("Unlimited").to_owned(),
            Some(value) if value.is_u64() && usage["available"].is_u64() => {
                format!(
                    "{} · {}",
                    self.usage_size(value),
                    self.message_with("{} available", &[&self.usage_size(&usage["available"])])
                )
            }
            _ => self.message("Unavailable").to_owned(),
        };
        let mut entries = vec![
            text(
                "p",
                format!(
                    "{} {} · {} {} · {} {}",
                    self.message("Members"),
                    usage["members"],
                    self.message("Sessions"),
                    usage["sessions"],
                    self.message("Tracks"),
                    usage["tracks"]
                ),
            ),
            text(
                "p",
                self.message_with(
                    "{} stored · {} reserved · Incomplete uploads {}",
                    &[
                        &self.usage_size(&usage["received"]),
                        &self.usage_size(&usage["reserved"]),
                        &usage["pending"],
                    ],
                ),
            ),
            text(
                "strong",
                format!("{} · {limit}", self.message("Recording limit")),
            ),
        ];
        match s(usage, "pressure") {
            "high" => entries.push(caption(
                "strong",
                "At least 80% of the recording limit is reserved.",
            )),
            "full" => entries.push(caption(
                "strong",
                "Recording limit reached. Existing uploads can finish.",
            )),
            _ => {}
        }
        if usage["retired_bytes"].as_u64().is_some_and(|n| n > 0) {
            entries.push(text(
                "small",
                self.message_with(
                    "{} in retired recordings. Ask the operator about cleanup.",
                    &[&self.usage_size(&usage["retired_bytes"])],
                ),
            ));
        }
        let advanced = self.get("usage-advanced") == "true";
        entries.push(row(vec![
            command("Recording limit", "a:limit"),
            disclosure(self.message("Advanced"), "a:usage-advanced", advanced),
        ]));
        if advanced {
            entries.push(
                command("Copy workspace ID", "a:copy-workspace")
                    .glyph(quill_design::Glyph::Copy.path()),
            );
        }
        group("card", entries)
    }

    fn can_view_usage(&self) -> bool {
        self.tab == "WorkspaceAdmin"
            && self.administration_available()
            && self.workspace["role"] == "owner"
            && !s(&self.workspace, "id").is_empty()
    }

    pub(super) fn workspace_view(&self) -> Vec<Node> {
        let (section, nav) = self.admin_navigation();
        let title = caption("h1", "Workspace settings");
        let rows = match section {
            Section::Members => self.workspace_members(),
            Section::Workers => self.workspace_workers(),
            Section::General | Section::Membership => self.workspace_overview(),
        };
        if nav.len() <= 1 {
            return std::iter::once(title).chain(rows).collect();
        }
        vec![title, settings_columns(nav, rows)]
    }

    fn workspace_overview(&self) -> Vec<Node> {
        let mut rows = vec![row(vec![
            command("Create workspace", "a:new-workspace").glyph(Glyph::FolderAdd.path()),
            command("Join workspace", "a:join").glyph(Glyph::GroupAdd.path()),
        ])];
        if self.workspace.is_null() {
            rows.push(caption(
                "small",
                "Start your own workspace or join one using an invitation link.",
            ));
            return rows;
        }
        let mut actions = vec![text("strong", s(&self.workspace, "name"))];
        if self.workspace["role"] == "owner" {
            actions.push(command("New Campaign", "a:new-campaign").glyph(Glyph::Add.path()));
            actions.push(
                command("Invite member", format!("a:invite:{WORKSPACE_ONLY}"))
                    .glyph(Glyph::GroupAdd.path()),
            );
        }
        rows.push(row(actions));
        rows.extend(self.workspace_cards());
        if self.workspace["role"] != "owner" {
            return rows;
        }
        rows.push(row(vec![
            caption("h3", "Workspace usage"),
            refresh_button("Refresh usage", "a:refresh-usage"),
        ]));
        if self.accounts.usage.is_object() {
            rows.push(self.usage_card());
        }
        rows
    }

    fn workspace_members(&self) -> Vec<Node> {
        let a = &self.accounts;
        let mut rows = vec![];
        rows.push(text(
            "h3",
            format!(
                "{} · {}",
                s(&self.workspace, "name"),
                self.message("Members")
            ),
        ));
        rows.push(row(vec![
            command("Workspace activity", "a:audit").glyph(Glyph::History.path()),
            command("Invite member", format!("a:invite:{WORKSPACE_ONLY}")),
            command("Pending invitations", format!("a:pending:{WORKSPACE_ONLY}")),
        ]));
        let query = self.get("member-search").trim().to_lowercase();
        rows.push(field("search", "member-search", self.get("member-search")).hint("Search"));
        let start = rows.len();
        for m in list(&a.members) {
            if !query.is_empty()
                && !["name", "role"]
                    .iter()
                    .any(|key| s(m, key).to_lowercase().contains(&query))
            {
                continue;
            }
            let id = s(m, "user_id");
            let mut card = vec![
                text("strong", s(m, "name")),
                text(
                    "small",
                    format!(
                        "{} · {}",
                        s(m, "role"),
                        self.scope_name(s(m, "campaign_id"))
                    ),
                ),
            ];
            if let Some(expiry) = m["guest_until"].as_str() {
                card.push(caption("small", "Guest access ends"));
                card.push(local_time(expiry));
            } else if m["role"] != "owner" {
                if let Some(hint) = list(&a.hints)
                    .iter()
                    .find(|v| v["user_id"] == id && ROLES.contains(&s(v, "role")))
                {
                    card.push(button(
                        format!("Review SSO · {}", s(hint, "role")),
                        format!("a:sso:{id}"),
                    ));
                }
                card.push(command("Change role", format!("a:role:{id}")));
                if m["campaign_id"].is_null() {
                    card.push(command("Transfer ownership", format!("a:transfer:{id}")));
                }
            }
            if m["protected"] != true {
                card.push(command("Remove", format!("a:remove:{id}")).glyph("delete"));
            }
            rows.push(group("row card", card));
        }
        if rows.len() == start && !query.is_empty() {
            rows.push(caption("small", "No matches"));
        }
        rows.push(group(
            "danger-zone",
            vec![command("Expire all invitations", "a:expire").class("danger")],
        ));
        rows
    }

    fn workspace_workers(&self) -> Vec<Node> {
        let a = &self.accounts;
        let mut rows = vec![];
        rows.push(row(vec![
            caption("h3", "Workers"),
            command("Register worker", "a:new-worker").glyph(Glyph::Add.path()),
        ]));
        for w in list(&a.workers) {
            let labels = arr(w, "capabilities")
                .iter()
                .chain(arr(w, "models"))
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            rows.push(group(
                "row card",
                vec![
                    text("strong", s(w, "name")),
                    text("small", labels),
                    command("Revoke", format!("a:worker:{}", s(w, "id"))),
                ],
            ));
        }
        rows
    }

    fn keep_campaign(&self, index: usize) -> bool {
        matches!(self.get(&format!("keep-{index}")), "true" | "1" | "on")
    }

    fn workspace_transfer_fields(&self, rows: &mut Vec<Node>) {
        rows.push(caption("p","The new owner becomes GM of every campaign left in this workspace. You become an editor. Unused invitations expire."));
        let campaigns = list(&self.accounts.detail["campaigns"]);
        if campaigns.is_empty() {
            return;
        }
        let mut choices = vec![caption("h3", "Campaigns to keep")];
        let mut keep = false;
        for (i, campaign) in campaigns.iter().enumerate() {
            let checked = self.keep_campaign(i);
            keep |= checked;
            choices.push(label(
                s(campaign, "name"),
                field("checkbox", &format!("keep-{i}"), "")
                    .checked(checked)
                    .disabled(!self.get("saving").is_empty()),
            ));
        }
        rows.push(group("card transfer-campaigns", choices));
        if keep {
            rows.push(caption("p","Selected campaigns move first. They lose previous access grants, job history, public links and integrations. Invite players again."));
            self.destination_fields(None, rows);
        }
    }

    pub(super) fn workspace_modal(&self) -> Node {
        let a = &self.accounts;
        let d = &a.detail;
        let title = self.scope_name(&a.scope);
        let warn = |message: &str| text("p", message);
        match self.modal.as_str() {
            "a:new-worker" => sheet(
                "Register worker",
                vec![
                    labelled("Worker name", field("textinput", "name", self.get("name"))),
                    selector(
                        "Tasks",
                        "tasks",
                        self.get("tasks"),
                        vec![
                            ("whisper,rewhisper".into(), "Whisper and Rewhisper".into()),
                            ("llm".into(), "Language model".into()),
                            ("whisper,rewhisper,llm".into(), "All".into()),
                        ],
                    ),
                    primary("Create token", "a:worker-new"),
                ],
            ),
            "a:worker" => sheet(
                "Revoke worker?",
                vec![
                    text("strong", s(d, "name")),
                    primary("Revoke", "a:worker-delete"),
                ],
            ),
            "a:limit" => sheet(
                "Workspace recording limit",
                vec![
                    labelled("Limit in MiB", field("number", "limit", self.get("limit"))),
                    text(
                        "small",
                        format!(
                            "Server limit · {}. The lower limit applies. Clear to remove your limit, or enter zero to prevent new uploads.",
                            self.usage_size(&a.usage["operator_limit"])
                        ),
                    ),
                    primary("Save limit", "a:limit-save"),
                ],
            ),
            "a:invite" => {
                let scope = self.get("scope");
                let mut inputs = vec![
                    selector("Scope", "scope", scope, self.invitation_scopes()),
                    selector("Role", "role", self.get("role"), options(ROLES)),
                ];
                if !matches!(scope, "" | WORKSPACE_ONLY) {
                    if self.get("role") == "viewer" {
                        inputs.push(selector(
                            "Access duration",
                            "guest-hours",
                            self.get("guest-hours"),
                            vec![
                                ("".into(), "Until removed".into()),
                                ("6".into(), "Guest · 6 hours".into()),
                                ("24".into(), "Guest · 24 hours".into()),
                                ("168".into(), "Guest · 7 days".into()),
                            ],
                        ));
                    }
                    inputs.push(selector(
                        "Initial session access",
                        "start",
                        self.get("start"),
                        vec![
                            ("hold".into(), "No sessions until granted".into()),
                            ("all".into(), "All current and future sessions".into()),
                        ],
                    ));
                }
                inputs.push(invite_access(
                    scope,
                    self.get("start") == "hold",
                    self.guest_hours(),
                ));
                inputs.push(caption(
                    "small",
                    "A single recipient can accept this invitation within 24 hours.",
                ));
                if self.workspace["smtp_enabled"] == true {
                    inputs.push(labelled(
                        "Recipient email",
                        field("email", "invite-email", self.get("invite-email")),
                    ));
                    inputs.push(command("Send invitation", "a:send-invitation"));
                }
                inputs.push(primary("Create invitation", "a:create-invitation"));
                if self.get("invite-pending") == "true" {
                    for input in &mut inputs {
                        input.disabled = true;
                    }
                    inputs.push(caption("p", "Saving…"));
                }
                sheet("New invitation", inputs)
            }
            "a:invited" => sheet(
                "Single-use invitation",
                vec![
                    match self.get("delivery") {
                        "true" => caption("p", "Invitation accepted by the mail relay."),
                        "false" => {
                            caption("p", "Email delivery unconfirmed. Share the link manually.")
                        }
                        _ => node("div"),
                    },
                    text("p", self.get("key")),
                    text(
                        "small",
                        format!("Expires in 24 hours · #{}", self.get("reference")),
                    ),
                    primary("Copy link", "a:copy"),
                    command("Copy code", "a:copy-code"),
                ],
            ),
            "a:expire" => sheet(
                "Expire all invitations?",
                vec![
                    text(
                        "strong",
                        format!("{} · {} pending", s(&self.workspace, "name"), d["count"]),
                    ),
                    warn(
                        "This invalidates all pending invitation links across this workspace and its campaigns. Current members keep their access.",
                    ),
                    row(vec![
                        command("Cancel", "close"),
                        command("Expire all invitations", "a:expire-confirm")
                            .class("danger")
                            .disabled(d["count"].as_u64().unwrap_or_default() == 0),
                    ]),
                ],
            ),
            "a:pending" => {
                let mut rows = vec![labelled(
                    "Invitation scope",
                    select("pending-scope", &a.scope, self.invitation_scopes())
                        .action("a:filter-pending"),
                )];
                for entry in list(d) {
                    let id = s(entry, "id");
                    rows.push(group(
                        "card",
                        vec![
                            text("strong", format!("{} · #{}", s(entry, "role"), short(id))),
                            invite_access(
                                &a.scope,
                                entry["hold_sessions"] == true,
                                entry["guest_hours"].as_u64(),
                            ),
                            row(vec![
                                caption("small", "Expires"),
                                local_time(s(entry, "expires")),
                                node("div").class("spacer"),
                                command("Revoke", format!("a:revoke:{id}")),
                            ]),
                        ],
                    ));
                }
                if list(d).is_empty() {
                    rows.push(warn("No pending invitations for this scope."));
                }
                if list(d).len() >= 50 {
                    rows.push(command("Next invitations", "a:next"));
                }
                sheet("Pending invitations", rows)
            }
            "a:revoke" => sheet(
                "Revoke invitation?",
                vec![
                    text(
                        "strong",
                        format!("{} · #{}", title, short(self.get("revoke"))),
                    ),
                    primary("Revoke", "a:revoke-confirm"),
                ],
            ),
            "a:remove" => sheet(
                "Remove from workspace?",
                vec![
                    text(
                        "strong",
                        format!("{} · {}", s(d, "name"), s(&self.workspace, "name")),
                    ),
                    caption(
                        "p",
                        "Removing this member revokes their access to the workspace and all its campaigns.",
                    ),
                    row(vec![
                        command("Cancel", "close"),
                        command("Remove member", "a:remove-confirm").class("danger"),
                    ]),
                ],
            ),
            "a:role" | "a:transfer" | "a:sso" => {
                let mut rows = vec![text(
                    "strong",
                    format!("{} · {}", s(d, "name"), s(d, "role")),
                )];
                rows.push(text(
                    "small",
                    format!(
                        "{} · {}",
                        s(&self.workspace, "name"),
                        self.scope_name(s(d, "campaign_id"))
                    ),
                ));
                if self.modal == "a:transfer" {
                    self.workspace_transfer_fields(&mut rows);
                    rows.push(labelled(
                        "Type TRANSFER to confirm",
                        field("textinput", "confirmation", self.get("confirmation")),
                    ));
                } else {
                    if self.modal == "a:sso" {
                        rows.push(text("p", format!("Single sign-on recommends changing this role to {}. This will remain until changed manually.", self.get("role"))));
                    } else {
                        rows.push(selector("Role", "role", self.get("role"), options(ROLES)));
                    }
                    rows.push(text(
                        "p",
                        format!("New role for {} · {}", s(d, "name"), self.get("role")),
                    ));
                    if matches!(self.get("role"), "player" | "viewer") {
                        rows.push(warn("Switching to player or viewer cancels pending and active jobs for this member."));
                    }
                }
                rows.push(
                    primary(
                        if self.modal == "a:transfer" {
                            "Transfer workspace"
                        } else {
                            "Save role"
                        },
                        "a:role-save",
                    )
                    .disabled(!self.get("saving").is_empty()),
                );
                rows.push(command("Cancel", "close"));
                sheet(
                    if self.modal == "a:transfer" {
                        "Transfer workspace ownership"
                    } else {
                        "Change member role"
                    },
                    rows,
                )
            }
            "a:leave" => {
                let mut fields = vec![warn(
                    "You will lose access on all your devices. Local copies are unchanged.",
                )];
                if self.campaign_owner() {
                    let mut choices = vec![("".into(), "Choose an action".into())];
                    for member in list(d).iter().filter(|v| {
                        v["user_id"] != self.workspace["user_id"] && v["guest_until"].is_null()
                    }) {
                        choices.push((
                            s(member, "user_id").into(),
                            format!("Transfer to {}", s(member, "name")),
                        ));
                    }
                    fields.push(caption("p", "Sending pauses access and immediately revokes invitations and public links. Acceptance removes previous access grants, job history and integrations. You can cancel from your account menu."));
                    choices.push(("delete".into(), "Delete all campaign data".into()));
                    fields.push(selector(
                        "Campaign ownership",
                        "owner",
                        self.get("owner"),
                        choices,
                    ));
                    if self.get("owner") == "delete" {
                        fields.push(warn("This permanently removes all server sessions, recordings, notes, discussions and jobs for everyone."));
                        fields.push(labelled(
                            "Type DELETE to confirm",
                            field("textinput", "confirmation", self.get("confirmation")),
                        ));
                    }
                }
                let action = match self.get("owner") {
                    "delete" => "Delete campaign",
                    "" if self.campaign_owner() => "Choose an action",
                    "" => "Leave campaign",
                    _ => "Send transfer",
                };
                fields.push(row(vec![
                    command("Cancel", "close"),
                    command(action, "a:leave-confirm")
                        .class("danger")
                        .disabled(self.campaign_owner() && self.get("owner").is_empty()),
                ]));
                dialog(&format!("{action} · {title}"), fields)
            }
            _ => self.grants_modal(),
        }
    }
    fn campaign_owner(&self) -> bool {
        list(&self.accounts.detail)
            .iter()
            .any(|m| m["user_id"] == self.workspace["user_id"] && m["campaign_owner"] == true)
    }
    pub(super) fn workspace_action(&mut self, action: &str) {
        let root = self.root();
        let d = &self.accounts.detail;
        let base = format!("{root}/invitations");
        match action {
            "a:refresh-usage" if self.can_view_usage() => self.request("a:usage","GET",&format!("{root}/usage"),Value::Null),
            "a:usage-advanced" if self.can_view_usage() && self.accounts.usage.is_object() => {
                self.set("usage-advanced",self.get("usage-advanced")!="true");
            }
            "a:copy-workspace" if self.can_view_usage() && self.accounts.usage.is_object() && self.get("usage-advanced")=="true" => {
                self.effect(json!({"kind":"a:copy","value":self.workspace["id"]}));
            }
            "a:expire" if self.workspace["role"] == "owner" => {
                self.open("a:loading");
                self.request("a:expire","GET",&format!("{root}/invitation-summary"),Value::Null);
            }
            "a:expire-confirm" if self.modal == "a:expire" && d["count"].as_u64().is_some_and(|n| n>0) => {
                if let Some(revision)=invitation(s(d,"revision"),"") {
                    self.request("a:saved","DELETE",&format!("{base}?revision={revision}"),Value::Null);
                }
            }
            "a:filter-pending" if self.modal == "a:pending" => {
                let scope=self.get("pending-scope");
                if self.invitation_scopes().iter().any(|(id,_)| id==scope) {
                    self.workspace_action(&format!("a:pending:{scope}"));
                }
            }
            "a:limit" => {
                self.open(action);
                if let Some(bytes) = self.accounts.usage["owner_limit"].as_u64() {
                    self.set("limit", bytes as f64 / 1048576.);
                }
            }
            "a:limit-save" => {
                let bytes = if self.get("limit").is_empty() {
                    Value::Null
                } else if let Some(bytes) = self.get("limit").parse::<f64>().ok().map(|v| (v * 1048576.).round()).filter(|v| (0.0..=9007199254740991.).contains(v)) {
                    json!(bytes as u64)
                } else {
                    self.notice = "Enter a valid size in MiB.".into();
                    return;
                };
                self.request("a:saved", "PUT", &format!("{root}/usage"), json!({"expected":self.accounts.usage["owner_limit"],"bytes":bytes}));
            }
            "a:new-worker" => {
                self.open(action);
                self.set("tasks", "whisper,rewhisper");
            }
            "a:worker-new" => self.request("a:key", "POST", &format!("{root}/workers"), json!({"name":self.get("name"),"capabilities":self.get("tasks").split(',').collect::<Vec<_>>()})),
            "a:worker-delete" => self.request("a:saved", "DELETE", &format!("{root}/workers/{}", s(d, "id")), Value::Null),
            "a:role-save" => {
                let transfer = self.modal == "a:transfer";
                if !transfer && !ROLES.contains(&self.get("role")) {
                    return;
                }
                let mut patch = json!({"role":self.get("role"),"expected_role":d["role"],"campaign_id":d["campaign_id"]});
                if transfer {
                    if self.get("confirmation") != "TRANSFER" {
                        self.notice = "Type TRANSFER to confirm.".into();
                        return;
                    }
                    let Some(campaigns) = d["campaigns"].as_array() else { return };
                    if self.workspace["role"]!="owner" || !self.get("saving").is_empty() || !d["campaign_id"].is_null() {
                        return;
                    }
                    let all: Vec<_> = campaigns.iter().map(|c|s(c,"id")).collect();
                    let keep: Vec<_> = all.iter().enumerate().filter_map(|(i,&id)| self.keep_campaign(i).then_some(id)).collect();
                    if !keep.is_empty() {
                        if let Err(message) = self.destination_payload(None,&mut patch) {
                            self.notice = message.into();
                            return;
                        }
                        patch["keep"] = json!(keep);
                    }
                    patch["campaigns"] = json!(all);
                    patch["confirmation"] = json!("TRANSFER");
                }
                if self.modal == "a:sso" {
                    patch["suggestion"] = json!(self.get("suggestion"));
                }
                let path = format!("{root}/members/{}", s(d, "user_id"));
                if transfer { self.set("saving",true); }
                self.request("a:membership", "PATCH", &path, patch);
            }
            "a:remove-confirm" => self.request("a:saved", "DELETE", &format!("{root}/members/{}", s(d, "user_id")), Value::Null),
            "a:create-invitation" | "a:send-invitation" if self.modal == "a:invite" => {
                if self.get("invite-pending") == "true" || !ROLES.contains(&self.get("role")) {
                    return;
                }
                let scope = self.get("scope");
                let mut body = json!({
                    "role": self.get("role"),
                    "campaign_id": (!scope.is_empty()).then_some(scope),
                    "hold_sessions": !scope.is_empty() && scope != WORKSPACE_ONLY && self.get("start") == "hold",
                });
                if let Some(n) = self.guest_hours() {
                    body["guest_hours"] = json!(n);
                }
                if action == "a:send-invitation" {
                    let email = self.get("invite-email").trim();
                    if self.workspace["smtp_enabled"] != true || email.is_empty() {
                        self.notice = "Enter a recipient email address.".into();
                        return;
                    }
                    body["email"] = json!(email);
                }
                self.set("invite-pending", true);
                let endpoint = if body["guest_hours"].is_number() {
                    format!("{root}/guest-invitations")
                } else {
                    base
                };
                self.request("a:invited", "POST", &endpoint, body);
            }
            "a:copy-code" => self.effect(json!({"kind":"a:copy","value":self.get("code")})),
            "a:revoke-confirm" => self.request("a:saved", "DELETE", &format!("{base}/{}{}", self.get("revoke"), query(&self.accounts.scope)), Value::Null),
            "a:next" => {
                let scope = &self.accounts.scope;
                if let Some(last) = list(d).last() {
                    self.request("a:pending", "GET", &format!("{base}{}{}after={}", query(scope), if scope.is_empty() { "?" } else { "&" }, s(last, "id")), Value::Null);
                }
            }
            "a:leave-confirm" => {
                let body = if self.campaign_owner() {
                    let id = self.get("owner");
                    if id == "delete" && self.get("confirmation") == "DELETE" {
                        json!({"action":"delete","confirmation":"DELETE"})
                    } else if list(d).iter().any(|m| m["user_id"] == id && m["user_id"] != self.workspace["user_id"] && m["guest_until"].is_null()) {
                        json!({"action":"transfer","successor":id})
                    } else {
                        self.notice = "Choose a successor or confirm deletion by typing DELETE.".into();
                        return;
                    }
                } else {
                    json!({"action":"leave"})
                };
                self.request("a:departed", "POST", &format!("{root}/campaigns/{}/leave", self.accounts.scope), body);
            }
            _ => {
                let Some((op, id)) = action.rsplit_once(':') else { return };
                match op {
                    "a:invite" => {
                        self.accounts.scope = id.into();
                        self.open(op);
                        self.set("role", "viewer");
                        self.set("scope", id);
                        self.set("start", "hold");
                    }
                    "a:pending" => {
                        self.open("a:loading");
                        self.accounts.scope = id.into();
                        self.request(op, "GET", &format!("{base}{}", query(id)), Value::Null);
                    }
                    "a:revoke" => {
                        self.open(op);
                        self.set("revoke", id);
                    }
                    "a:worker" => {
                        if let Some(worker) = list(&self.accounts.workers).iter().find(|v| v["id"] == id) {
                            self.accounts.detail = worker.clone();
                            self.open(op);
                        }
                    }
                    "a:role" | "a:transfer" | "a:sso" | "a:remove" => {
                        let Some(m) = list(&self.accounts.members).iter().find(|v| v["user_id"] == id) else { return };
                        self.accounts.detail = m.clone();
                        if op == "a:transfer" {
                            self.open("a:loading");
                            self.request("a:transfer-campaigns","GET",&format!("{root}/campaigns"),Value::Null);
                            return;
                        }
                        self.open(op);
                        if op == "a:sso" {
                            let Some(hint) = list(&self.accounts.hints).iter().find(|v| v["user_id"] == id).cloned() else {
                                self.close();
                                return;
                            };
                            self.set("role", s(&hint, "role"));
                            self.set("suggestion", s(&hint, "id"));
                        } else {
                            let role = s(&self.accounts.detail, "role").to_owned();
                            self.set("role", role);
                        }
                    }
                    "a:leave" => {
                        self.open("a:loading");
                        self.accounts.scope = id.into();
                        self.request(op, "GET", &format!("{root}/members?campaign_id={id}"), Value::Null);
                    }
                    _ => self.grants_action(action),
                }
            }
        }
    }
    pub(super) fn workspace_reply(&mut self, tag: &str, data: Value) {
        match tag {
            "a:transfer-campaigns"
                if self.modal == "a:loading" && self.workspace["role"] == "owner" =>
            {
                let Value::Array(mut campaigns) = data else {
                    return;
                };
                campaigns.retain(|v| self.owned(s(v, "id")));
                self.accounts.detail["campaigns"] = Value::Array(campaigns);
                self.open("a:transfer");
                self.set("role", "owner");
                self.default_destination(false);
            }
            "a:membership" => {
                self.close();
                self.accounts.return_to_workspace = true;
                self.accounts.preferred = s(&self.workspace, "id").to_owned();
                self.fetch_spaces();
            }
            "a:pending" | "a:leave" | "a:expire" => {
                self.accounts.detail = data;
                self.open(tag);
            }
            "a:invited" => {
                self.open(tag);
                self.set(
                    "key",
                    format!("{}/#invite={}", self.accounts.base, s(&data, "invitation")),
                );
                if let Some(sent) = data["email_sent"].as_bool() {
                    self.set("delivery", sent);
                }
                self.set("code", s(&data, "invitation"));
                self.set("reference", short(s(&data, "id")));
            }
            _ => self.grants_reply(tag, data),
        }
    }
}
