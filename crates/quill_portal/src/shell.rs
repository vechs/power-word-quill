use super::*;
impl App {
    pub(super) fn tabs(&self) -> Vec<&'static str> {
        use quill_design::navigation::{Destination, destinations};
        let access = &self.selected["access"];
        let transcript = access["transcript"] != false;
        let mut tabs = Vec::new();
        if !self.demo {
            tabs.push("Home");
        }
        tabs.extend(
            destinations(transcript, !self.demo && transcript).map(|item| {
                if item == Destination::Sessions {
                    "Transcript"
                } else {
                    item.title()
                }
            }),
        );
        if self.demo {
            return tabs;
        }
        if access["audio"] != false {
            tabs.push("Audio");
        }
        if self.editor() && transcript && access["copy"] != false && access["edit"] != false {
            tabs.push("Jobs");
        }
        tabs
    }
    pub(crate) fn editor_available(&self) -> bool {
        !self.demo
            && !self.campaign_paused()
            && self.editor_available
            && self.selected["id"].is_string()
            && self.selected["access"]["transcript"] != false
            && self.selected["access"]["copy"] != false
    }
    fn library_tab(&self) -> bool {
        matches!(
            self.tab.as_str(),
            "Knowledge" | "Notebook" | "Board" | "Graph" | "Timeline" | "Prepare"
        )
    }
    pub(super) fn go(&mut self, tab: &str) {
        if self.tab == "Home" || tab == "Home" {
            self.clear_home_search();
        }
        self.close();
        self.accounts.saving = None;
        if self.tab == "Collections" && tab != "Collections" {
            self.collections = collections::Library::default();
        }
        self.knowledge.desk = Default::default();
        self.generation += 1;
        self.offline = Default::default();
        self.drawer = false;
        if !self.demo {
            self.effect(json!({"kind":"s:stop"}));
        }
        tab.clone_into(&mut self.tab);
        if self.demo {
            self.items = arr(&self.tour.data, "items").to_vec();
            self.transcript = self.tour.data.clone();
            self.transcript["campaign_id"] = json!("coast");
            self.graph_start();
        } else {
            self.items.clear();
            self.transcript = Value::Null;
            let access = &self.selected["access"];
            let read = access["transcript"] != false && self.selected["id"].is_string();
            if read
                && (matches!(tab, "Transcript" | "Foundry")
                    || (self.library_tab() && access["copy"] != false))
            {
                self.request(
                    "transcript",
                    "GET",
                    &format!("{}?view=true", self.session_path()),
                    Value::Null,
                );
            }
            if self.selected["campaign_id"].is_string() && (self.library_tab() || tab == "Home") {
                self.request("items", "GET", &self.materials_path(), Value::Null);
            }
        }
        match tab {
            "Notebook" | "Knowledge" | "Prepare" => self.notebook_load(),
            "Transcript" | "Foundry" | "Audio" | "Jobs" => self.sessions_load(),
            "Home" | "Settings" | "CampaignAdmin" | "WorkspaceAdmin" => self.accounts_load(),
            _ => {}
        }
    }
    fn knowledge_header(&self) -> Node {
        use quill_design::navigation::{KnowledgeHeader as Header, KnowledgePage};
        let header = Header {
            transfer: !self.demo,
        };
        let mut tools = vec![caption("h2", Header::TITLE)];
        for page in header.pages() {
            let mode = page.as_str();
            let button = if page == KnowledgePage::Transfer {
                command(mode, "collection:campaign").checked(self.tab == "Collections")
            } else {
                let route = if page == KnowledgePage::Journal {
                    "Knowledge"
                } else {
                    mode
                };
                command(mode, format!("tab:{route}")).checked(route == self.tab)
            };
            tools.push(button.glyph(page.icon().path()).hint(mode));
        }
        tools.push(
            command("Prepare", "tab:Prepare")
                .checked(self.tab == "Prepare")
                .glyph("spark.svg")
                .hint("Prepare"),
        );
        if self.tab == "Collections" {
            return group("actions knowledge-nav", tools);
        }
        tools.extend(self.resume_action());
        tools.push(
            field("search", "k:query", self.get("k:query"))
                .hint(Header::SEARCH)
                .action("k:search"),
        );
        if self.tab != "Prepare" {
            tools.extend(self.journal_new_entry());
        }
        group("actions knowledge-nav", tools)
    }

    fn library(&self) -> Node {
        let layout = node("main").key("library");
        if self.tab == "Preferences" {
            return layout.child(
                node("section")
                    .key("page")
                    .child(self.preferences_view().key("view")),
            );
        }
        let mut sections = vec![];
        let library = self.library_tab()
            || (self.tab == "Collections" && self.selected["campaign_id"].is_string());
        let tab = self.tab.as_str();
        if self.selected.is_object()
            && !matches!(tab, "Settings" | "CampaignAdmin" | "WorkspaceAdmin")
        {
            let mut tabs = if self.compact && !self.demo {
                vec![]
            } else {
                vec![self.campaign_picker()]
            };
            for choice in self.tabs() {
                if choice == "Audio" && self.tabs().contains(&"Transcript")
                    || self.compact && !self.demo && matches!(choice, "Jobs" | "Foundry" | "Home")
                {
                    continue;
                }
                // Keep existing transcript routes and history tokens stable.
                let title = if choice == "Transcript" {
                    quill_design::navigation::Destination::Sessions.title()
                } else {
                    choice
                };
                tabs.push(command(title, format!("tab:{choice}")).hint(title).checked(
                    choice == tab || choice == "Knowledge" && library && tab != "Notebook",
                ));
            }
            if !self.compact && tab != "Home" && self.editor_available() {
                tabs.push(command("Open editor", "editor"));
            }
            if tab == "Notebook" && !self.campaign_paused() {
                tabs.extend(self.notebook_actions());
            }
            sections.push(group("actions section-tabs", tabs));
            if self.drawer && !self.demo && !self.compact {
                sections.push(group("campaign-drawer", vec![self.accounts_nav()]));
            }
            if library && tab != "Notebook" && !self.campaign_paused() {
                sections.push(self.knowledge_header());
            }
        }
        if self.campaign_paused() && !matches!(tab, "Settings" | "WorkspaceAdmin") {
            sections.push(row(vec![
                caption("strong", "Working offline"),
                command("Campaign connection", "x:status")
                    .glyph(quill_design::Glyph::CloudConnected.path()),
            ]));
            if tab != "Transcript" || self.transcript.is_null() {
                if tab == "Home" {
                    sections.extend(self.campaign_inbox(false));
                }
                if matches!(tab, "Knowledge" | "Notebook") {
                    sections.extend(self.paused_writing());
                }
                sections.push(caption("p", "Resume sync to open campaign content."));
                return layout.child(
                    node("section")
                        .key("page")
                        .child(group("", sections).key("view")),
                );
            }
        }
        sections.push(match tab {
            "Notebook" | "Knowledge" => self.notebook_view(),
            "Board" | "Graph" | "Timeline" | "Prepare" => self.knowledge_view(),
            "Transcript" | "Foundry" | "Audio" | "Jobs" => self.sessions_view(),
            "Collections" => self.collections_view(),
            _ => self.accounts_view(),
        });
        layout.child(
            node("section")
                .key("page")
                .child(group("", sections).key("view")),
        )
    }
    pub(super) fn view(&self) -> Node {
        let mut root = node("root");
        if !self.modal.is_empty() {
            let mut sheet = match self.modal.as_bytes().first() {
                Some(b'x') if self.modal == "x:menu" => self.side_menu(),
                Some(b'x') => self.connection_details(),
                Some(b'c') => self.collections_modal(),
                Some(b'n') => self.notebook_modal(),
                Some(b's') => self.sessions_modal(),
                Some(b'a') => self.accounts_modal(),
                _ => sheet(
                    "Reset demo",
                    vec![
                        caption("p", "Discard your demo changes and start again?"),
                        command("Reset now", "reset").class("primary"),
                    ],
                ),
            };
            if !self.notice.is_empty() {
                sheet.children.insert(
                    1.min(sheet.children.len()),
                    text("p", &self.notice).key("problem"),
                );
            }
            return root.child(sheet);
        }
        let mut header = node("header");
        let compact = self.compact && self.logged_in && !self.demo;
        if compact {
            header = header.class("phone-header").child(
                command("Menu", "x:menu")
                    .glyph(quill_design::Glyph::Menu.path())
                    .class("tool-icon"),
            );
        }
        header.children.push(node("img").class("app-logo"));
        if compact
            && self.selected.is_object()
            && !matches!(
                self.tab.as_str(),
                "Settings" | "CampaignAdmin" | "WorkspaceAdmin" | "Preferences"
            )
        {
            header.children.push(self.campaign_picker());
        } else {
            header.children.push(caption("strong", "Power Word Quill"));
        }
        if self.demo {
            header
                .children
                .push(caption("span", "Demo").class("demo-badge"));
        }
        header.children.push(node("div").class("spacer"));
        if self.demo && self.logged_in {
            header.children.push(node("small").children(vec![
                caption("text", "Resets in "),
                text("timestamp", &self.tour.clock).key("clock"),
            ]));
            header.children.push(command("Reset now", "reset?"));
        }
        header.children.extend(self.accounts_header());
        root.children.push(header);
        if compact && self.drawer {
            root.children
                .push(group("campaign-drawer", vec![self.accounts_nav()]));
        }
        if !self.notice.is_empty() {
            root.children.push(text("p", &self.notice).key("notice"));
        }
        root.child(if self.logged_in {
            self.library()
        } else {
            self.accounts_login()
        })
    }
    pub(super) fn action(&mut self, action: &str, value: &str) {
        if self.modal == "x:menu"
            && !matches!(
                action,
                "refresh-view"
                    | "watch"
                    | "network"
                    | "editor-ready"
                    | "profile-refresh"
                    | "compact"
            )
        {
            self.close();
        }
        match action {
            "editor-ready" if !self.demo => self.editor_available = true,
            "editor" if self.editor_available() => {
                if let Some((campaign, session)) = s(&self.selected, "id").split_once('/') {
                    self.effect(json!({"kind":"editor","params":{"workspace":self.workspace["id"],"campaign":campaign,"session":session}}));
                }
            }
            "drawer" => self.drawer = !self.drawer,
            "escape" if self.drawer && self.modal.is_empty() => self.drawer = false,
            "x:menu" if !self.demo && self.logged_in => {
                self.drawer = false;
                self.open("x:menu");
            }
            "x:status" if self.logged_in => self.open("x:status"),
            "x:pause" => self.set_campaign_paused(true),
            "x:resume" => self.set_campaign_paused(false),
            "x:retry" if self.logged_in && !self.demo => {
                self.close();
                self.accounts_refresh();
                self.go(&self.tab.clone());
            }
            "network" => {
                self.connection.online = match value {
                    "offline" => Some(false),
                    "online" => Some(true),
                    _ => None,
                }
            }
            "close" | "escape" => self.accounts_action("a:escape", ""),
            "reset?" if self.demo => self.open("reset"),
            "reset" if self.demo => {
                self.tour.data = Value::Null;
                self.enter_demo();
            }
            "profile-refresh"
                if self.logged_in
                    && !self.demo
                    && self.tab != "Preferences"
                    && self.modal.is_empty() =>
            {
                self.request("a:identity", "GET", "/account/settings", Value::Null);
            }
            "watch" if !self.demo => {
                self.accounts_refresh();
                if self.tab == "Collections" {
                    self.collections_refresh();
                }
            }
            _ if !self.demo
                && self.logged_in
                && (action.starts_with("collection:") || action.starts_with("c:")) =>
            {
                self.collections_action(action, value)
            }
            "error" => value.clone_into(&mut self.notice),
            "k:search" => self.knowledge.reset_pages(),
            _ if action.starts_with("k:") => self.knowledge_action(action, value),
            _ if action.starts_with("home:") => self.home_action(action),
            _ if action.starts_with("read:") => self.open_note(&action[5..]),
            _ if action.starts_with("tab:") => self.go(&action[4..]),
            _ if action.starts_with("a:") => self.accounts_action(action, value),
            _ if action.starts_with("s:") => self.sessions_action(action, value),
            _ if action.starts_with("n:") => self.notebook_action(action, value),
            _ => {}
        }
    }
    pub(super) fn reply(&mut self, tag: &str, data: Value) {
        match tag {
            "items" => {
                self.items = data.as_array().cloned().unwrap_or_default();
                self.knowledge.desk.refresh_evidence(&self.items);
                if data.is_array() {
                    self.prune_writing();
                }
                self.graph_start();
            }
            "transcript" => {
                self.transcript = data;
                self.load_offline();
            }
            _ if tag.starts_with("k:alerts:") => self.announcement_reply(tag, &data),
            _ if tag.starts_with("c:") => self.collections_reply(tag, data),
            _ if tag.starts_with("a:") => self.accounts_reply(tag, data),
            _ if tag.starts_with("home:result:") => self.home_reply(tag, data),
            _ if tag.starts_with("s:") => self.sessions_reply(tag, data),
            _ if tag.starts_with("n:") => self.notebook_reply(tag, data),
            _ => {}
        }
    }
    pub(super) fn logout(&mut self) {
        self.end_session(true);
    }
    pub(super) fn end_session(&mut self, explicit: bool) {
        let demo = self.demo;
        let generation = self.generation + 1;
        let user = explicit.then(|| self.workspace["user_id"].clone());
        *self = Self {
            demo,
            generation,
            route_scope: self.route_scope.wrapping_add(1),
            zoom: self.zoom,
            ..Self::default()
        };
        self.effect(json!({"kind":"a:wizard-stop"}));
        self.effect(json!({"kind":"a:relay-stop"}));
        self.effect(json!({"kind":"logout","user":user}));
    }
    pub(super) fn enter_demo(&mut self) {
        if !self.demo {
            return;
        }
        self.retire_history();
        self.logged_in = true;
        if !self.tour.data.is_object() {
            self.tour.data = serde_json::from_str(tour::SAMPLE).expect("validated tour");
            self.tour.data["profile"] = json!({"username":"demo","display_name":"","default_visibility":"private","version":0});
            self.effect(json!({"kind":"save","slot":self.tour.slot,"data":self.tour.data}));
        }
        self.profile = self.tour.data["profile"].clone();
        self.workspace = json!({"id":"sample","user_id":"demo","role":"gm"});
        self.selected = json!({"campaign_id":"coast","id":format!("coast/{}",s(&self.tour.data,"id")),"campaign":self.tour.data["campaign"],"name":self.tour.data["name"]});
        self.catalog = json!({"sessions":[self.selected]});
        self.go("Transcript");
        self.restore_initial_route();
    }
}
