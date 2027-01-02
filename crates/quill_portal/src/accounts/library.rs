use super::*;
use quill_design::{Glyph, plugins::Slot};

impl App {
    pub(crate) fn account_destinations(&self) -> Vec<Node> {
        let mut entries = vec![
            command("Profile", "a:profile"),
            command("Preferences", "a:preferences"),
            command("Security", "a:security"),
        ];
        if self.administration_available() {
            let action = if self.accounts.incoming == 0 {
                command("Campaign transfers", "a:handoffs")
            } else {
                button(
                    format!("Campaign transfers · {}", self.accounts.incoming),
                    "a:handoffs",
                )
            };
            entries.push(action.glyph(Glyph::Transfer.path()));
        }
        if let Some(page) = self.plan_page() {
            entries.push(
                if page.title == "Plan and usage" {
                    command("Plan and usage", "a:plan")
                } else {
                    button(page.title, "a:plan")
                }
                .glyph(page.icon.path()),
            );
        }
        entries.extend(self.plugin_links(Slot::AccountMenu));
        entries.push(command("Licenses", "a:licenses"));
        entries
    }

    pub(crate) fn side_menu(&self) -> Node {
        let mut choices = self.workspace_choices();
        if self.tab != "Preferences" {
            choices.insert(
                0,
                command("Quick navigation", "x:jump").glyph(quill_design::Glyph::Search.path()),
            );
        }
        if self.administration_available() {
            choices.push(
                command("Workspace settings", "a:workspace-admin")
                    .glyph(quill_design::Glyph::Settings.path()),
            );
        }
        if self.selected.is_object() {
            choices.extend(self.campaign_links(crate::shell::CampaignNav::Menu));
            if self.editor_available() {
                choices.push(command("Open editor", "editor"));
            }
        }
        choices.extend(self.plugin_links(Slot::Navbar));
        sheet("Menu", choices).class("side-menu")
    }
    fn workspace_choices(&self) -> Vec<Node> {
        let a = &self.accounts;
        let mut controls = vec![];
        if self.logged_in && !self.demo {
            if !a.invite.is_empty() {
                controls.push(command("Review invitation", "a:review"));
            }
            if self.tab != "Collections" {
                controls.push(command("Libraries", "collection:personal"));
            }
            if !a.spaces.is_empty() {
                controls.push(self.workspace_selector("workspace", "a:switch", "Workspace"));
            }
        }
        controls
    }
    fn workspace_selector(&self, key: &str, action: &str, hint: &str) -> Node {
        let options = self
            .accounts
            .spaces
            .iter()
            .map(|v| (s(v, "id").into(), s(v, "name").into()))
            .collect();
        select(key, s(&self.workspace, "id"), options)
            .action(action)
            .hint(hint)
    }
    pub(crate) fn accounts_header(&self) -> Vec<Node> {
        let a = &self.accounts;
        let mut controls = if self.compact && !self.demo {
            vec![]
        } else {
            self.workspace_choices()
        };
        let name = [
            s(&self.profile, "display_name"),
            s(&self.profile, "username"),
            s(&self.workspace, "display_name"),
            s(&self.workspace, "username"),
        ]
        .into_iter()
        .find(|s| !s.is_empty())
        .unwrap_or(if self.demo { "Demo" } else { "Account" });
        controls.push(
            button(
                quill_design::navigation::avatar(self.logged_in.then_some(name)),
                "a:menu",
            )
            .class(if a.incoming > 0 {
                "avatar transfers-pending"
            } else {
                "avatar"
            })
            .key("manage")
            .checked(a.menu)
            .hint(if self.logged_in && a.incoming > 0 {
                format!(
                    "{name} · Account settings · {} campaign transfers pending",
                    a.incoming
                )
            } else if self.logged_in {
                format!("{name} · Account settings")
            } else {
                "Account menu".into()
            }),
        );
        if a.menu {
            controls.push(
                row(if self.logged_in {
                    let mut entries = self.account_destinations();
                    entries.push(command("Sign out", "a:signout"));
                    entries
                } else {
                    vec![
                        command("Sign in", "a:show-login"),
                        command("Licenses", "a:licenses"),
                    ]
                })
                .key("account-menu"),
            );
        }
        vec![row(controls).key("account")]
    }
    pub(crate) fn toggle_campaign_drawer(&mut self) {
        self.drawer = !self.drawer;
        self.accounts.expanded_campaign.clear();
        self.accounts.filter.clear();
        self.accounts.limit = 50;
    }
    pub(crate) fn accounts_nav(&self) -> Node {
        let personal = command("Personal", "collection:personal")
            .glyph(Glyph::Home.path())
            .hint(format!(
                "{} · {}",
                self.message("Personal"),
                self.message("My knowledge")
            ));
        let workspace = if self.workspace_library_available() {
            command("Workspace", "collection:workspace").glyph(Glyph::Group.path())
        } else {
            // A campaign-only grant can switch spaces but cannot open this library.
            caption("strong", "Workspace")
        };
        let mut heading = vec![caption("strong", "Campaigns")];
        if self.workspace["role"] == "owner" {
            heading.push(tool_icon(
                "New Campaign",
                "a:new-campaign",
                Glyph::FolderAdd,
            ));
        }
        node("nav").children(vec![
            group(
                "row picker-row",
                vec![
                    personal,
                    named_tool(quill_design::tools::Tool::Close, "drawer"),
                ],
            ),
            group(
                "picker-tier",
                vec![
                    group(
                        "row picker-row",
                        vec![
                            workspace,
                            self.workspace_selector(
                                "picker-space",
                                "a:pick-space",
                                self.message("Switch workspace"),
                            ),
                        ],
                    ),
                    group(
                        "picker-tier",
                        vec![
                            group("row picker-row", heading),
                            field("search", "filter", &self.accounts.filter)
                                .hint(self.message("Find a campaign or session"))
                                .action("a:filter"),
                            self.campaign_choices(),
                        ],
                    ),
                ],
            ),
        ])
    }

    fn campaign_choices(&self) -> Node {
        let query = self.accounts.filter.trim().to_lowercase();
        let mut choices = vec![];
        let mut grouped: Vec<(&Value, Vec<&Value>)> = vec![];
        let mut index = std::collections::HashMap::new();
        for session in arr(&self.catalog, "sessions") {
            let cid = s(session, "campaign_id");
            let i = *index.entry(cid).or_insert_with(|| {
                grouped.push((session, vec![]));
                grouped.len() - 1
            });
            let (target, sessions) = &mut grouped[i];
            if session["id"] == self.selected["id"]
                || (self.selected["campaign_id"] != cid
                    && self
                        .accounts
                        .last_sessions
                        .get(cid)
                        .is_some_and(|id| id == s(session, "id")))
            {
                *target = session;
            }
            // Notebook-only grants are campaign handles, never real sessions.
            if session["notebook"] != true
                && (query.is_empty() || s(session, "name").to_lowercase().contains(&query))
            {
                sessions.push(session);
            }
        }
        let limit = self.accounts.limit.max(50);
        let matches = grouped.into_iter().filter(|(target, sessions)| {
            !sessions.is_empty()
                || query.is_empty()
                || s(target, "campaign").to_lowercase().contains(&query)
        });
        for (i, (target, sessions)) in matches.enumerate() {
            if i >= limit {
                choices.push(command("Show more", "a:more"));
                break;
            }
            let campaign = s(target, "campaign_id");
            let name = s(target, "campaign");
            let mut controls = vec![
                button(name, format!("a:home:{}", s(target, "id")))
                    .glyph(Glyph::D20.path())
                    .checked(self.selected["campaign_id"] == campaign),
            ];
            let expanded = self.accounts.expanded_campaign == campaign;
            if query.is_empty() && !sessions.is_empty() {
                controls.push(
                    disclosure(
                        format!("{} · {name}", self.message("Sessions")),
                        &format!("a:expand:{campaign}"),
                        expanded,
                    )
                    .class("disclosure tool-icon"),
                );
            }
            choices.push(group("row picker-row", controls));
            if sessions.is_empty() || (query.is_empty() && !expanded) {
                continue;
            }
            let mut visible = vec![];
            for item in sessions.iter().take(limit) {
                let title = if item["live"] == true {
                    format!("{} · Live", s(item, "name"))
                } else {
                    s(item, "name").to_owned()
                };
                visible.push(
                    button(title, format!("a:session:{}", s(item, "id")))
                        .checked(item["id"] == self.selected["id"]),
                );
            }
            if sessions.len() > limit {
                visible.push(command("Show more", "a:more"));
            }
            choices.push(group("picker-tier", visible));
        }
        if choices.is_empty() && self.catalog.is_object() {
            choices.push(caption("small", "No matches"));
        }
        group("picker-results", choices).key("sessions")
    }
    pub(super) fn switch_space(&mut self, id: &str) {
        let space = self
            .accounts
            .spaces
            .iter()
            .find(|v| s(v, "id") == id)
            .or_else(|| self.accounts.spaces.first())
            .cloned();
        if space.as_ref().is_none_or(|v| s(v, "id") != id) {
            self.accounts.preferred_session.clear();
        }
        self.retire_history();
        let a = &mut self.accounts;
        a.filter.clear();
        a.expanded_campaign.clear();
        a.last_sessions.clear();
        a.limit = 50;
        a.menu = false;
        a.members = Value::Null;
        a.usage = Value::Null;
        a.hints = Value::Null;
        a.workers = Value::Null;
        a.detail = Value::Null;
        self.close();
        self.catalog = Value::Null;
        self.selected = Value::Null;
        // Retire private data and stop media immediately, including while
        // the next catalogue is still loading or the connection is offline.
        self.notebook = notebook::State::default();
        self.sessions = sessions::State::default();
        self.offline_index = Default::default();
        self.knowledge = knowledge::Knowledge::default();
        self.set("k:query", "");
        self.workspace = space.unwrap_or_default();
        self.discover_plan();
        if self.workspace.is_null() {
            self.effect(json!({"kind":"watch","path":null}));
            self.go(if self.administration_available() {
                "WorkspaceAdmin"
            } else {
                "Settings"
            });
            self.restore_initial_route();
            self.review_invite();
            return;
        }
        self.go("Home");
        self.effect(json!({"kind":"watch","path":self.root()}));
        self.accounts_refresh();
    }
    pub(crate) fn accounts_refresh(&mut self) {
        if self.logged_in && !self.demo && !self.workspace.is_null() {
            self.accounts.refresh += 1;
            self.request(
                &format!("a:catalog:{}", self.accounts.refresh),
                "GET",
                &format!("{}/catalog?view=true", self.root()),
                Value::Null,
            );
        }
    }
    pub(super) fn apply_catalog(&mut self, mut catalog: Value) {
        let role = self.role();
        let wizard_owner = self.tab == "Wizard" && self.owned(s(&self.selected, "campaign_id"));
        let workspace_role = s(&self.workspace, "role").to_owned();
        // Refresh each whole map, including empty ones. Falling back to a
        // role from sign-in after revocation would leave GM controls visible.
        for key in ["role", "campaign_roles", "owned_campaigns"] {
            if let Some(value) = catalog.get(key) {
                self.workspace[key] = value.clone();
            }
        }
        // A notebook-only grant supplies a campaign handle, never a session.
        let notebooks = arr(&catalog,"notebooks").iter().map(|v| {
            json!({
                "id":format!("notebook/{}",s(v,"campaign_id")),
                "campaign_id":v["campaign_id"],"campaign":v["campaign"],
                "name":"Notebook","notebook":true,"revision":v["revision"],
                "access":{"revision":v["revision"],"transcript":false,"audio":false,"copy":false,"edit":false}
            })
        }).collect::<Vec<_>>();
        if let Some(rows) = catalog["sessions"].as_array_mut() {
            rows.extend(notebooks);
        }
        let sessions = arr(&catalog, "sessions");
        let cid = std::mem::take(&mut self.accounts.new_campaign);
        let created = sessions.iter().find(|v| s(v, "campaign_id") == cid);
        let resume = std::mem::take(&mut self.accounts.preferred_session);
        let selected = created
            .or_else(|| {
                sessions
                    .iter()
                    .find(|v| !resume.is_empty() && s(v, "id") == resume)
            })
            .or_else(|| sessions.iter().find(|v| v["id"] == self.selected["id"]))
            .or_else(|| {
                sessions
                    .iter()
                    .find(|v| v["campaign_id"] == self.selected["campaign_id"])
            })
            .or_else(|| sessions.first())
            .cloned()
            .unwrap_or_default();
        let start = self.catalog.is_null();
        let changed =
            self.selected["id"] != selected["id"] || self.selected["access"] != selected["access"];
        let new = created.is_some();
        let revised = self.selected["revision"] != selected["revision"];
        let keep_settings = self.tab == "CampaignAdmin"
            && self.administration_available()
            && selected["campaign_id"].is_string()
            && selected["campaign_id"] == self.selected["campaign_id"];
        if selected["campaign_id"] != self.selected["campaign_id"] {
            self.knowledge = Default::default();
            self.set("k:query", "");
        }
        self.selected = selected;
        self.catalog = catalog;
        self.prune_offline(false);
        let changed = changed
            || role != self.role()
            || workspace_role != s(&self.workspace, "role")
            || (self.tab == "Wizard"
                && wizard_owner != self.owned(s(&self.selected, "campaign_id")));
        if !changed && !new && !start {
            if self.tab == "Wizard" {
                self.invalidate_world();
            }
            if self.modal == "a:relay" {
                self.recheck_relay();
            }
            // Keep the current page, search, unsaved fields and audio playback.
            // An access change above still invalidates the entire page.
            if !self.modal.is_empty() {
                return;
            }
            match self.tab.as_str() {
                "Settings" | "WorkspaceAdmin" => self.accounts_load(),
                "Home" | "Notebook" | "Knowledge" | "Board" | "Graph" | "Timeline"
                    if self.selected["campaign_id"].is_string() =>
                {
                    self.request("items", "GET", &self.materials_path(), Value::Null);
                }
                "Transcript" | "Foundry"
                    if revised && self.selected["access"]["transcript"] != false =>
                {
                    self.request(
                        "transcript",
                        "GET",
                        &format!("{}?view=true", self.session_path()),
                        Value::Null,
                    );
                }
                _ => {}
            }
            return;
        }
        if start && !self.initial_route.is_empty() {
            self.restore_initial_route();
            if self.tab != "Home" || !self.modal.is_empty() {
                return;
            }
        }
        // A first catalogue arriving on Home need not navigate to Home again.
        // Keep profile requests and account-only drafts in their original epoch.
        if start
            && !new
            && self.accounts.mic.is_none()
            && !self.accounts.settings
            && !self.accounts.return_to_workspace
            && matches!(self.tab.as_str(), "Home" | "Preferences")
            && self.modal.is_empty()
        {
            if self.tab == "Home" && self.selected["campaign_id"].is_string() {
                self.request("items", "GET", &self.materials_path(), Value::Null);
            }
            if self.tab == "Home" {
                self.review_invite();
            }
            return;
        }
        if changed {
            self.retire_history();
            self.close();
            if self.workspace["role"] != "owner" {
                self.accounts.members = Value::Null;
                self.accounts.usage = Value::Null;
                self.accounts.workers = Value::Null;
                self.accounts.hints = Value::Null;
            }
        }
        let tab = if std::mem::take(&mut self.accounts.settings) {
            "Settings"
        } else if std::mem::take(&mut self.accounts.return_to_workspace)
            && self.administration_available()
        {
            "WorkspaceAdmin"
        } else if new {
            "Notebook"
        } else if keep_settings {
            "CampaignAdmin"
        } else if changed || start {
            "Home"
        } else {
            &self.tab
        }
        .to_owned();
        if self.modal.is_empty() {
            self.go(&tab);
        }
        if start && let Some((id, room)) = self.accounts.mic.take() {
            if let Some(session) = arr(&self.catalog, "sessions")
                .iter()
                .find(|v| v["id"] == id)
            {
                self.select_session(session.clone());
                if self.editor()
                    && self.selected["access"]["audio"] != false
                    && self.selected["access"]["edit"] != false
                {
                    self.go("Audio");
                    self.open_room_link(&room);
                    return;
                }
            }
            self.notice =
                "This microphone invitation requires access to the session and recordings.".into();
        } else if start {
            self.review_invite();
        }
    }
    pub(super) fn choose(&mut self, id: &str, home: bool) {
        let Some(selection) = arr(&self.catalog, "sessions")
            .iter()
            .find(|v| s(v, "id") == id)
        else {
            return;
        };
        // Retain only in-memory hints per workspace. Resolve every return
        // against the current catalogue so a revoked session cannot reappear.
        if self.selected["notebook"] != true
            && let (Some(campaign), Some(session)) = (
                self.selected["campaign_id"].as_str(),
                self.selected["id"].as_str(),
            )
        {
            self.accounts
                .last_sessions
                .insert(campaign.into(), session.into());
        }
        self.select_session(selection.clone());
        self.go(if home {
            "Home"
        } else if self.selected["access"]["transcript"] != false {
            "Transcript"
        } else if self.selected["access"]["audio"] != false {
            "Audio"
        } else {
            "Notebook"
        });
    }
    pub(crate) fn accounts_view(&self) -> Node {
        if self.tab == "Settings" {
            return self.settings_view();
        }
        if self.tab == "WorkspaceAdmin" && self.administration_available() {
            return group("admin-page", self.workspace_view());
        }
        if self.tab == "CampaignAdmin"
            && self.administration_available()
            && self.selected["campaign_id"].is_string()
        {
            return self.campaign_admin();
        }
        if self.workspace.is_null() || self.catalog.is_null() {
            return caption("p", "Loading your library…");
        }
        if self.selected.is_null() {
            return group(
                "",
                vec![
                    caption("h1", "Your library is ready"),
                    if self.workspace["role"] == "owner" {
                        primary("New Campaign", "a:new-campaign")
                    } else {
                        command("Join workspace", "a:join")
                    },
                ],
            );
        }
        let mut groups = vec![row(vec![
            text("h1", s(&self.selected, "campaign")),
            refresh_button("Refresh", "a:refresh"),
        ])];
        if let Some(expiry) = self.workspace["guest_until"].as_str() {
            groups.push(row(vec![
                caption("strong", "Guest access ends"),
                local_time(expiry),
            ]));
        }
        if self.wizard_available() && (self.compact || !self.selected.is_object()) {
            groups.push(
                command("Campaign wizard", "a:wizard").glyph(quill_design::Glyph::WandMagic.path()),
            );
        }
        groups.push(self.home_search());
        if self.home_searching() {
            return group("campaign-home", groups);
        }
        if let Some(inbox) = self.campaign_inbox(!self.accounts.invite.is_empty()) {
            groups.push(inbox);
        }
        let sessions = arr(&self.catalog, "sessions")
            .iter()
            .filter(|v| v["notebook"] != true && v["campaign_id"] == self.selected["campaign_id"])
            .take(5);
        let mut recent = vec![caption("h2", "Sessions")];
        if self.selected["notebook"] != true && self.selected["id"].is_string() {
            let label = self.message("Return to session");
            let name = s(&self.selected, "name");
            recent.push(
                button(
                    format!("{label} · {name}"),
                    format!("a:session:{}", s(&self.selected, "id")),
                )
                .glyph(Glyph::Headphones.path())
                .class("primary home-link"),
            );
        }
        for item in sessions.filter(|item| item["id"] != self.selected["id"]) {
            recent.push(
                button(s(item, "name"), format!("a:session:{}", s(item, "id"))).class("home-link"),
            );
        }
        if recent.len() == 1 {
            recent.push(caption(
                "small",
                if self.owned(s(&self.selected, "campaign_id")) {
                    "No sessions yet. Publish a session from the desktop app."
                } else {
                    "No sessions are shared with you. You can still read shared campaign material."
                },
            ));
        }
        groups.push(group("card", recent));
        let mut articles = self
            .items
            .iter()
            .filter(|item| item["local"] != true)
            .collect::<Vec<_>>();
        articles.sort_by(|a, b| s(b, "changed_at").cmp(s(a, "changed_at")));
        for (heading, kind) in [
            ("Session recap", "Session"),
            ("Quests", "Quest"),
            ("Handouts", "handout"),
            ("Notes", "note"),
            ("GM preparation", "prep"),
        ] {
            let mut section = vec![text("h2", heading)];
            if kind == "prep" && self.can_prepare_session() {
                section.push(command("Prepare session", "home:prepare").glyph("add"));
            }
            for item in &articles {
                let prep = item["visibility"] == "gm"
                    || (item["visibility"] == "private"
                        && arr(item, "tags").iter().any(|t| {
                            t.as_str()
                                .is_some_and(|tag| tag.eq_ignore_ascii_case("prep"))
                        }));
                let show = if prep {
                    kind == "prep" && self.role() == "owner"
                } else {
                    item["kind"] == kind
                        || (item["kind"] == "knowledge"
                            && item["category"] == kind
                            && item["progress"] != "done")
                };
                if show {
                    section.push(
                        button(
                            format!(
                                "{}\n{} · {}",
                                s(item, "title"),
                                s(item, "visibility"),
                                s(item, "changed_at")
                            ),
                            format!("home:material:{}", s(item, "id")),
                        )
                        .class("home-link"),
                    );
                    if kind == "Session" {
                        section.push(text(
                            "p",
                            s(item, "text").chars().take(300).collect::<String>(),
                        ));
                        break;
                    }
                    if section.len() >= 5 {
                        break;
                    }
                }
            }
            if section.len() > 1 {
                groups.push(group("card", section));
            }
        }
        group("campaign-home", groups)
    }
}

#[cfg(test)]
mod resume_tests {
    use super::*;
    #[test]
    fn campaign_switcher_resumes_the_last_still_granted_session() {
        let mut app = App {
            logged_in: true,
            catalog: json!({"sessions":[
            {"campaign_id":"one","id":"a","name":"Opening"},
            {"campaign_id":"one","id":"b","name":"Return"},
            {"campaign_id":"two","id":"c","name":"Departure"}]}),
            ..Default::default()
        };
        app.choose("b", false);
        app.choose("c", false);
        assert!(format!("{:?}", app.campaign_choices()).contains("a:home:b"));
        app.catalog["sessions"]
            .as_array_mut()
            .expect("sessions")
            .remove(1);
        let controls = format!("{:?}", app.campaign_choices());
        assert!(controls.contains("a:home:a"));
        assert!(!controls.contains("a:home:b"));
    }
}
