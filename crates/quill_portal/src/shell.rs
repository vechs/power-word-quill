use super::*;
use quill_design::navigation::{Access, Page, Platform};
use quill_design::plugins::Slot;

#[derive(Clone, Copy)]
pub(crate) enum CampaignNav {
    Bar,
    Menu,
    Palette,
}

/// The account draft must be saved or cancelled before leaving its scope.
/// Keep the current campaign visible without binding navigation actions.
fn disable_navigation(node: &mut Node) {
    if !node.action.is_empty() {
        node.disabled = true;
    }
    for child in &mut node.children {
        disable_navigation(child);
    }
}

impl App {
    pub(super) fn tabs(&self) -> Vec<&'static str> {
        let access = &self.selected["access"];
        let transcript = access["transcript"] != false;
        [
            Page::Home,
            Page::Sessions,
            Page::Notebook,
            Page::Knowledge,
            Page::Foundry,
            Page::Wizard,
            Page::Audio,
            Page::Jobs,
        ]
        .into_iter()
        .filter(|page| {
            page.available(Platform::Browser, |grant| match grant {
                Access::Workspace => !self.demo,
                Access::Transcript => transcript,
                Access::Campaign => true,
                Access::Foundry => !self.demo && transcript,
                Access::Owner => self.wizard_available(),
                Access::Audio => !self.demo && access["audio"] != false,
                Access::Jobs => {
                    !self.demo
                        && self.editor()
                        && transcript
                        && access["copy"] != false
                        && access["edit"] != false
                }
                _ => false,
            })
        })
        .map(|page| {
            if page == Page::Knowledge {
                "Knowledge"
            } else {
                page.tab()
            }
        })
        .collect()
    }
    /// Both navigation surfaces use the same grants and current destination.
    /// Keep transcript routes and history tokens stable behind the Sessions label.
    pub(crate) fn campaign_links(&self, surface: CampaignNav) -> Vec<Node> {
        let allowed = self.tabs();
        let sessions = allowed.contains(&"Transcript");
        let knowledge = self.library_tab()
            || (self.tab == "Collections" && self.selected["campaign_id"].is_string());
        let compact = self.compact && !self.demo;
        let mut links = allowed
            .into_iter()
            .filter_map(|choice| {
                let current = self.tab == choice
                    || choice == "Knowledge" && knowledge && self.tab != "Notebook";
                use quill_design::navigation::CampaignSlot;
                let kind = match choice {
                    "Audio" => CampaignSlot::Audio,
                    "Jobs" | "Foundry" | "Wizard" | "Home" => CampaignSlot::Secondary,
                    _ => CampaignSlot::Main,
                };
                let placement =
                    quill_design::navigation::CampaignLink::place(compact, kind, sessions, current);
                let visible = match surface {
                    CampaignNav::Menu => kind != CampaignSlot::Main || choice == "Transcript",
                    CampaignNav::Bar => placement.bar,
                    CampaignNav::Palette => true,
                };
                if !visible {
                    return None;
                }
                let page = if choice == "Knowledge" {
                    Page::Knowledge
                } else {
                    Page::from_tab(choice)?
                };
                let link = command(page.title(), format!("tab:{choice}"))
                    .hint(page.title())
                    .checked(current);
                let link = if matches!(surface, CampaignNav::Bar)
                    && !matches!(choice, "Jobs" | "Wizard")
                {
                    link
                } else {
                    link.glyph(page.icon().path())
                };
                let link = if matches!(surface, CampaignNav::Menu) {
                    link.class("menu-destination")
                } else {
                    link
                };
                Some((placement.slot, link))
            })
            .collect::<Vec<_>>();
        if matches!(surface, CampaignNav::Bar) {
            links.sort_by_key(|(slot, _)| *slot);
        }
        links.into_iter().map(|(_, node)| node).collect()
    }

    fn navigation_sheet(&self) -> Node {
        use quill_design::{Glyph, navigation::page_matches};
        let query = self.get("x:query");
        let mut pages = vec![];
        if self.selected.is_object() {
            pages.extend(self.campaign_links(CampaignNav::Palette));
            if !self.campaign_paused() && self.tabs().contains(&"Knowledge") {
                pages.retain(|node| node.action != "tab:Knowledge");
                pages.extend(self.knowledge_links());
            }
            if self.administration_available() && self.role() == "owner" {
                pages.push(self.campaign_control());
            }
        }
        if self.administration_available() {
            pages.extend(self.plugin_links(Slot::Navbar));
            pages.extend(self.plugin_links(Slot::Knowledge));
            pages.push(
                command("Workspace settings", "a:workspace-admin").glyph(Glyph::Settings.path()),
            );
        }
        if self.demo {
            pages.push(command("Preferences", "a:preferences").glyph(Glyph::Settings.path()));
        } else {
            pages.extend(self.account_destinations().into_iter().map(|node| {
                let icon = match node.action.as_str() {
                    "a:plan" => return node,
                    a if a.starts_with("a:surface:") => return node,
                    "a:profile" => Glyph::UserTag,
                    "a:security" => Glyph::Lock,
                    "a:licenses" => Glyph::Book,
                    _ => Glyph::Settings,
                };
                node.glyph(icon.path())
            }));
        }
        let mut seen = std::collections::HashSet::new();
        pages.retain(|n| !n.has("plugin-link") || seen.insert(n.action.clone()));
        let mut input = field("search", "x:query", query).hint("Find a page");
        input.focused = query.is_empty();
        let mut controls = vec![input];
        let mut last_group = "";
        for mut link in pages {
            let title = if link.action == "tab:Home" {
                "Campaign home"
            } else {
                &link.text
            };
            let translated = if link.has("plugin-link") {
                &link.text
            } else {
                self.labels[title].as_str().unwrap_or(&link.text)
            };
            let journal_alias = link.action == "tab:Journal"
                && (page_matches("Knowledge", query)
                    || page_matches(self.message("Knowledge"), query));
            if !journal_alias
                && !page_matches(translated, query)
                && !page_matches(&link.text, query)
            {
                continue;
            }
            if query.trim().is_empty() {
                let group = match link.action.as_str() {
                    "tab:Journal"
                    | "tab:Graph"
                    | "tab:Board"
                    | "tab:Timeline"
                    | "tab:Prepare"
                    | "collection:campaign" => "Knowledge",
                    "a:campaign-admin" | "a:workspace-admin" => "Settings",
                    a if a.starts_with("a:") => "Account settings",
                    _ => "Campaign",
                };
                if group != last_group {
                    controls.push(caption("h3", group).class("page-group"));
                    last_group = group;
                }
            }
            if link.action.strip_prefix("tab:") == Some(self.tab.as_str())
                || link.action == "collection:campaign" && self.current_route() == "transfer"
            {
                link.action = "close".into();
            }
            if controls.len() == 1 && !query.trim().is_empty() {
                link = link.class("primary menu-destination");
            } else {
                link = link.class("menu-destination");
            }
            controls.push(link);
        }
        if controls.len() == 1 {
            controls.push(caption("p", "No results"));
        }
        sheet("Quick navigation", controls).class("page-palette")
    }

    pub(super) fn protect_draft(&self) -> bool {
        self.wizard_guard()
            || self.get("plugin-saving") == "true"
            || self.tab == "Preferences"
                && (self.accounts.saving.is_some() || self.preferences_changed())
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
        if tab == "Wizard" {
            if !self.wizard_available() {
                self.notice = self.wizard_access().guidance().into();
                return;
            }
            if self.tab == tab {
                return;
            }
        }
        let previous = self.current_route();
        if self.tab == "Wizard" {
            self.stop_wizard();
        }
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
        if let Some(
            page @ (Page::Journal | Page::Graph | Page::Board | Page::Timeline | Page::Prepare),
        ) = Page::from_tab(tab)
        {
            self.knowledge.last_page = Some(page);
        }
        tab.clone_into(&mut self.tab);
        self.knowledge.status = knowledge::LibraryStatus::Unavailable;
        if self.demo {
            self.knowledge.status = knowledge::LibraryStatus::Ready;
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
                self.knowledge.status = knowledge::LibraryStatus::Loading;
                self.request("items", "GET", &self.materials_path(), Value::Null);
            }
        }
        match tab {
            "Wizard" => self.start_wizard(previous),
            "Notebook" | "Knowledge" | "Prepare" => self.notebook_load(),
            "Transcript" | "Foundry" | "Audio" | "Jobs" => self.sessions_load(),
            "Home" | "Settings" | "CampaignAdmin" | "WorkspaceAdmin" => self.accounts_load(),
            _ => {}
        }
    }
    fn knowledge_links(&self) -> Vec<Node> {
        use quill_design::navigation::{KnowledgeHeader as Header, KnowledgePage};
        let header = Header {
            transfer: !self.demo,
        };
        let mut tools = vec![];
        for page in header.pages() {
            let mode = page.as_str();
            let button = if page == KnowledgePage::Transfer {
                command(mode, "collection:campaign").checked(self.current_route() == "transfer")
            } else {
                command(mode, format!("tab:{mode}")).checked(page.page().tab() == self.tab)
            };
            tools.push(button.glyph(page.icon().path()).hint(mode));
        }
        tools.push(
            command("Prepare", "tab:Prepare")
                .checked(self.tab == "Prepare")
                .glyph("spark.svg")
                .hint("Prepare"),
        );
        tools
    }
    fn knowledge_header(&self) -> Node {
        let mut tools = vec![caption(
            "h2",
            quill_design::navigation::KnowledgeHeader::TITLE,
        )];
        tools.extend(self.knowledge_links());
        if !self.compact || self.tab == "Collections" {
            tools.extend(self.plugin_shortcut(Slot::Knowledge));
        }
        if self.tab == "Collections" {
            return group("actions knowledge-nav", tools);
        }
        tools.extend(self.resume_action());
        tools.push(
            field("search", "k:query", self.get("k:query"))
                .hint(quill_design::navigation::KnowledgeHeader::SEARCH)
                .action("k:search"),
        );
        if self.tab != "Prepare" {
            tools.extend(self.journal_new_entry());
        }
        if self.compact {
            tools.extend(self.plugin_shortcut(Slot::Knowledge));
        }
        group("actions knowledge-nav", tools)
    }

    fn library(&self) -> Node {
        let layout = node("main").key("library");
        if let Some(surface) = self.surface_view() {
            return layout.child(
                node("section")
                    .key("page")
                    .child(group("", vec![surface]).key("view")),
            );
        }
        let mut sections = vec![];
        let library = self.library_tab()
            || (self.tab == "Collections" && self.selected["campaign_id"].is_string());
        let tab = self.tab.as_str();
        if self.selected.is_object() {
            let managing = matches!(
                tab,
                "Settings" | "CampaignAdmin" | "WorkspaceAdmin" | "Preferences" | "Wizard"
            );
            let mut tabs = if self.compact && !self.demo {
                vec![]
            } else {
                vec![self.campaign_picker()]
            };
            tabs.extend(self.campaign_links(CampaignNav::Bar));
            if !managing && !self.compact && tab != "Home" && self.editor_available() {
                tabs.push(command("Open editor", "editor"));
            }
            if tab == "Notebook" && !self.campaign_paused() {
                tabs.extend(self.notebook_actions());
            }
            if self.protect_draft() {
                for tab in &mut tabs {
                    disable_navigation(tab);
                }
            }
            sections.push(group("actions section-tabs", tabs));
            if self.drawer && !self.demo && !self.compact && !self.protect_draft() {
                sections.push(group("campaign-drawer", vec![self.accounts_nav()]));
            }
            if library && tab != "Notebook" && !self.campaign_paused() {
                sections.push(self.knowledge_header());
            }
        }
        if self.campaign_paused() && !matches!(tab, "Settings" | "WorkspaceAdmin" | "Preferences") {
            sections.push(row(vec![
                caption("strong", "Working offline"),
                command("Campaign connection", "x:status")
                    .glyph(quill_design::Glyph::CloudOffline.path()),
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
            "Wizard" => self.wizard_workspace(),
            "Preferences" => self.preferences_view(),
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
                Some(b'x') if self.modal == "x:jump" => self.navigation_sheet(),
                Some(b'x') if self.modal == "x:menu" => self.side_menu(),
                Some(b'x') if self.modal == "x:extensions-navbar" => {
                    sheet("Menu", self.plugin_links(Slot::Navbar))
                }
                Some(b'x') if self.modal == "x:extensions-knowledge" => {
                    sheet("Knowledge", self.plugin_links(Slot::Knowledge))
                }
                Some(b'x') => self.connection_details(),
                Some(b'c') => self.collections_modal(),
                Some(b'n') => self.notebook_modal(),
                Some(b's') => self.sessions_modal(),
                Some(b'a') if self.modal == "a:surface" => self
                    .surface_view()
                    .unwrap_or_else(|| sheet("Unavailable", vec![])),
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
        if compact && self.selected.is_object() {
            header.children.push(self.campaign_picker());
        } else {
            header.children.push(caption("strong", "Power Word Quill"));
        }
        if self.demo {
            header
                .children
                .push(caption("span", "Demo").class("demo-badge"));
        }
        if !compact {
            header.children.extend(self.plugin_shortcut(Slot::Navbar));
        }
        header.children.push(node("div").class("spacer"));
        if self.demo && self.logged_in {
            header.children.push(node("small").children(vec![
                caption("text", "Resets in "),
                text("timestamp", &self.tour.clock).key("clock"),
            ]));
            header.children.push(command("Reset now", "reset?"));
        }
        if self.logged_in && !compact && self.tab != "Preferences" && !self.demo {
            header.children.push(tool_icon(
                "Quick navigation",
                "x:jump",
                quill_design::Glyph::Search,
            ));
        }
        header.children.extend(self.accounts_header());
        if self.protect_draft() {
            disable_navigation(&mut header);
        }
        root.children.push(header);
        if compact && self.drawer && !self.protect_draft() {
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
        if matches!(
            self.modal.as_str(),
            "x:menu" | "x:jump" | "x:extensions-navbar" | "x:extensions-knowledge"
        ) && !action.is_empty()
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
            self.fields.remove("x:query");
            self.modal.clear();
            self.form_epoch += 1;
            if matches!(action, "close" | "escape") {
                return;
            }
        }
        match action {
            "x:jump" if self.logged_in && self.modal.is_empty() && self.tab != "Preferences" => {
                self.drawer = false;
                self.form_epoch += 1;
                self.modal = action.into();
            }
            "editor-ready" if !self.demo => self.editor_available = true,
            "editor" if self.editor_available() => {
                if let Some((campaign, session)) = s(&self.selected, "id").split_once('/') {
                    self.effect(json!({"kind":"editor","params":{"workspace":self.workspace["id"],"campaign":campaign,"session":session}}));
                }
            }
            "drawer" => self.toggle_campaign_drawer(),
            "escape" if self.drawer && self.modal.is_empty() => self.drawer = false,
            "x:menu" | "x:extensions-navbar" | "x:extensions-knowledge"
                if !self.demo && self.logged_in =>
            {
                self.drawer = false;
                self.form_epoch += 1;
                self.modal = action.into();
            }
            "x:status" if self.logged_in => self.open("x:status"),
            "x:plugin-sessions" | "x:plugin-notebook" => self.dashboard_action(action),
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
            "k:clear-filters" if matches!(self.tab.as_str(), "Graph" | "Knowledge") => {
                self.fields.remove("k:query");
                self.knowledge.reset_pages();
                if self.tab == "Knowledge" {
                    self.notebook_action("n:journal:clear-filters", "");
                }
            }
            _ if action.starts_with("k:") => self.knowledge_action(action, value),
            _ if action.starts_with("home:") => self.home_action(action),
            _ if action.starts_with("read:") => self.open_note(&action[5..]),
            "tab:Knowledge" | "tab:Journal" => {
                if self.tabs().contains(&"Knowledge") {
                    let target = if action == "tab:Journal" || self.campaign_paused() {
                        Page::Journal
                    } else {
                        self.knowledge.last_page.unwrap_or(Page::Journal)
                    };
                    if target == Page::Transfer && !self.demo {
                        if self.tab != "Collections" {
                            self.collections_action("collection:campaign", "");
                        }
                    } else if self.tab != target.tab() {
                        self.go(target.tab());
                    }
                }
            }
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
                self.knowledge.status = if data.is_array() {
                    knowledge::LibraryStatus::Ready
                } else {
                    knowledge::LibraryStatus::Unavailable
                };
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
            _ if tag.starts_with("k:statistics:") => self.statistics_reply(tag, data),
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
            labels: std::mem::take(&mut self.labels),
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
        self.workspace = json!({"id":"sample","user_id":"demo","role":"owner"});
        self.selected = json!({"campaign_id":"coast","id":format!("coast/{}",s(&self.tour.data,"id")),"campaign":self.tour.data["campaign"],"name":self.tour.data["name"]});
        self.catalog = json!({"sessions":[self.selected]});
        self.go("Transcript");
        self.restore_initial_route();
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn transfer_shortcut_switches_out_of_personal_and_workspace_libraries() {
        for route in ["personal", "workspace", "transfer"] {
            let mut app = App {
                logged_in: true,
                workspace: json!({"id":"w","user_id":"me","role":"owner"}),
                selected: json!({"id":"c/s","campaign_id":"c","access":{}}),
                ..App::default()
            };
            app.restore_route(route);
            assert_eq!(app.current_route(), route);
            let palette = app.navigation_sheet();
            let link = palette.children[1]
                .children
                .iter()
                .find(|n| n.text == "Transfer")
                .expect("transfer destination");
            assert_eq!(
                link.action,
                if route == "transfer" {
                    "close"
                } else {
                    "collection:campaign"
                }
            );
            app.action(&link.action, "");
            assert_eq!(app.current_route(), "transfer");
        }
    }

    #[test]
    fn palette_reuses_available_knowledge_and_account_destinations() {
        let mut app = App {
            logged_in: true,
            workspace: json!({"role":"owner"}),
            selected: json!({"id":"coast/beacon", "access":{}}),
            ..App::default()
        };
        let links = app.knowledge_links();
        assert!(links.iter().any(|n| n.action == "collection:campaign"));
        let menu = app.navigation_sheet();
        for link in links.into_iter().chain(app.account_destinations()) {
            assert!(
                menu.children[1]
                    .children
                    .iter()
                    .any(|n| n.action == link.action),
                "{}",
                link.action
            );
        }
        app.demo = true;
        assert!(
            !app.navigation_sheet().children[1]
                .children
                .iter()
                .any(|n| matches!(
                    n.action.as_str(),
                    "collection:campaign" | "a:security" | "a:plan"
                ))
        );
    }

    #[test]
    fn knowledge_resumes_last_view_while_journal_is_explicit_and_campaign_scoped() {
        let mut app = App {
            demo: true,
            ..Default::default()
        };
        app.enter_demo();
        app.action("tab:Graph", "");
        app.action("tab:Notebook", "");
        app.action("tab:Knowledge", "");
        assert_eq!(app.current_route(), "graph");
        app.action("tab:Journal", "");
        assert_eq!(app.current_route(), "journal");
        app.action("tab:Timeline", "");
        app.select_session(json!({"id":"other","campaign_id":"other"}));
        app.action("tab:Knowledge", "");
        assert_eq!(app.current_route(), "journal");
    }

    #[test]
    fn compact_navigation_marks_only_the_current_authorised_destination() {
        let mut app = App {
            compact: true,
            logged_in: true,
            workspace: json!({"role":"owner"}),
            selected: json!({"id":"coast/beacon", "access":{}}),
            ..App::default()
        };
        for title in ["Jobs", "Foundry", "Home", "Audio"] {
            app.tab = title.into();
            let bar = app.campaign_links(CampaignNav::Bar);
            assert_eq!(
                bar.iter().map(|n| n.hint.as_str()).collect::<Vec<_>>(),
                ["Sessions", "Notebook", "Knowledge"]
            );
            assert!(bar.iter().all(|n| !n.checked));
            let links = app.campaign_links(CampaignNav::Menu);
            let active: Vec<_> = links.iter().filter(|link| link.checked).collect();
            assert_eq!(active.len(), 1);
            assert_eq!(active[0].hint, title);
            assert_eq!(active[0].action, format!("tab:{title}"));
        }
        app.tab = "Jobs".into();
        app.selected["access"] = json!({"copy":false,"audio":false});
        for surface in [CampaignNav::Bar, CampaignNav::Menu] {
            assert!(
                app.campaign_links(surface)
                    .iter()
                    .all(|link| !matches!(link.action.as_str(), "tab:Jobs" | "tab:Audio"))
            );
        }
        app.tab = "Graph".into();
        let links = app.campaign_links(CampaignNav::Bar);
        assert_eq!(links.len(), 3);
        assert!(
            links
                .iter()
                .any(|link| link.checked && link.action == "tab:Knowledge")
        );

        app.selected["access"] = json!({"transcript":false,"audio":true});
        let links = app.campaign_links(CampaignNav::Bar);
        assert_eq!(links[0].action, "tab:Audio");
        assert_eq!(links[0].hint, "Audio");
        assert!(!links.iter().any(|link| link.action == "tab:Transcript"));
    }
}
