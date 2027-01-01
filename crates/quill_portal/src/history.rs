//! Browser history points to destinations, never to documents, users, or
//! arbitrary controller actions. The host owns its history stack and checks
//! the document and scope before asking the current controller to navigate.
use super::*;

use quill_design::navigation::Page;

impl App {
    pub(super) fn retire_history(&mut self) {
        self.route_scope = self.route_scope.wrapping_add(1);
    }

    pub(super) fn select_session(&mut self, session: Value) {
        if session["campaign_id"] != self.selected["campaign_id"] {
            self.knowledge = Default::default();
            self.set("k:query", "");
        }
        if session["id"] != self.selected["id"]
            || session["campaign_id"] != self.selected["campaign_id"]
        {
            self.retire_history();
        }
        self.selected = session;
    }

    pub(super) fn current_route(&self) -> &'static str {
        if !self.logged_in {
            return "";
        }
        if self.tab == "Collections" {
            return self.collections.route();
        }
        Page::from_tab(&self.tab)
            .map(Page::token)
            .unwrap_or_default()
    }

    pub(super) fn restore_initial_route(&mut self) {
        let route = std::mem::take(&mut self.initial_route);
        if !route.is_empty() {
            self.restore_route(&route);
        }
    }

    pub(super) fn restore_route(&mut self, route: &str) {
        // A history request must never implicitly discard an editor or
        // confirmation. Republish the current route when rejecting a request.
        if !self.logged_in
            || !self.modal.is_empty()
            || self.tour.pending.is_some()
            || route == self.current_route()
        {
            return;
        }
        if self.accounts.saving.is_some() || self.protect_draft() {
            return;
        }
        let Some(page) = Page::from_token(route) else {
            return;
        };
        if page == Page::Handoffs {
            if self.administration_available() {
                self.accounts_action("a:handoffs", "");
            }
            return;
        }
        if page == Page::Preferences {
            self.accounts_action("a:preferences", "");
            return;
        }
        // Libraries check their own tier and workspace grants on every open.
        match route {
            "personal" => return self.collections_action("collection:personal", ""),
            "workspace" => return self.collections_action("collection:workspace", ""),
            "transfer" => return self.collections_action("collection:campaign", ""),
            _ => {}
        }
        let tab = page.tab();
        let allowed = match tab {
            "Wizard" => self.wizard_available(),
            "Settings" => !self.demo,
            "WorkspaceAdmin" => self.administration_available(),
            "CampaignAdmin" => {
                self.administration_available() && self.selected["campaign_id"].is_string()
            }
            "Home" => !self.demo && self.workspace["id"].is_string(),
            _ if !self.selected["id"].is_string() => false,
            "Board" | "Graph" | "Timeline" | "Prepare" => self.tabs().contains(&"Knowledge"),
            _ => self.tabs().contains(&tab),
        };
        if allowed {
            self.go(tab);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transfers_open_only_for_a_full_login_and_never_consume_an_offer() {
        let mut app = App {
            logged_in: true,
            tab: "Home".into(),
            ..Default::default()
        };
        app.accounts_start(json!({"qr":true}));
        app.restore_route("campaign-transfers");
        assert!(app.modal.is_empty());
        app.accounts_start(json!({"qr":false}));
        app.effects.clear();
        app.restore_route("campaign-transfers");
        assert_eq!(app.modal, "a:handoffs");
        assert_eq!(app.effects.len(), 1);
        assert_eq!(app.effects[0]["method"], "GET");
        assert_eq!(app.effects[0]["path"], "/campaign-transfers");
    }

    #[test]
    fn translated_tour_uses_stable_tokens_and_ignores_foreign_intents() {
        let mut c = Controller::start(json!({"demo":true,"auto":true,"languages":["de"]}));
        let first = c.view();
        assert_eq!(first.route, "transcript");
        for destination in [
            "notebook",
            "journal",
            "board",
            "graph",
            "timeline",
            "transcript",
        ] {
            c.event("history", destination);
            let root = c.view();
            assert_eq!(root.route, destination);
            assert_eq!(root.route_scope, first.route_scope);
        }
        assert!(c.effects().iter().all(|e| e["kind"] != "request"));
        for invalid in [
            "",
            "transfer",
            "personal",
            "settings",
            "workspace-admin",
            "campaign-admin",
            "a:end",
            "tab:Audio",
            "graph?user=me",
            "/editor/",
        ] {
            c.event("history", invalid);
            assert_eq!(c.view().route, "transcript");
            assert!(c.effects().is_empty());
        }
        c.event("reset", "");
        let reset = c.view();
        assert_ne!(reset.route_scope, first.route_scope);
        c.event("logout", "");
        c.event("history", "graph");
        let signed_out = c.view();
        assert_ne!(signed_out.route_scope, reset.route_scope);
        assert!(signed_out.route.is_empty());
    }

    #[test]
    fn history_never_discards_a_draft_or_restarts_the_same_page() {
        let mut c = Controller::start(json!({"demo":true,"auto":true}));
        c.event("history", "notebook");
        let origin = c.view();
        c.event("n:new", "");
        let editor = c.view();
        assert_eq!(editor.route, "notebook");
        fn draft(node: &Node) -> Option<&Node> {
            if node.key == "n:text" {
                return Some(node);
            }
            node.children.iter().find_map(draft)
        }
        let field = draft(&editor).expect("note body");
        c.input(field.id, "input", "Unsaved draft");
        c.event("history", "graph");
        let retained = c.view();
        assert_eq!(retained.route, "notebook");
        assert_eq!(retained.route_scope, origin.route_scope);
        let saved = draft(&retained).expect("retained note body");
        assert_eq!(saved.id, field.id);
        assert_eq!(saved.value, "Unsaved draft");
        c.event("escape", "");
        let after = c.view();
        assert_eq!(after.route_scope, origin.route_scope);
        c.event("history", "notebook");
        assert_eq!(c.view().id, after.id);
        c.event("history", "graph");
        assert_eq!(c.view().route, "graph");
    }

    #[test]
    fn server_history_rechecks_current_grants_and_expires_on_context_switch() {
        let mut app = App::default();
        app.accounts_reply(
            "a:spaces",
            json!([
                {"id":"one","user_id":"sample","role":"viewer","library_access":false},
                {"id":"two","user_id":"sample","role":"owner"}
            ]),
        );
        app.accounts_reply(
            "a:catalog:1",
            json!({"sessions":[
                {"id":"c/allowed","campaign_id":"c"},
                {"id":"c/restricted","campaign_id":"c","access":{"transcript":false,"audio":false}}
            ]}),
        );
        let scope = app.route_scope;
        for destination in [
            "settings",
            "workspace-admin",
            "campaign-admin",
            "audio",
            "transcript",
            "foundry",
            "transfer",
            "personal",
            "home",
        ] {
            app.restore_route(destination);
            assert_eq!(app.current_route(), destination);
            assert_eq!(app.route_scope, scope);
        }
        app.accounts_action("a:session:c/restricted", "");
        assert_ne!(app.route_scope, scope);
        let restricted = app.route_scope;
        app.effects.clear();
        for denied in ["transcript", "foundry", "audio", "jobs", "workspace"] {
            app.restore_route(denied);
            assert_eq!(app.current_route(), "notebook");
            assert!(app.effects.is_empty());
        }
        app.accounts_reply(
            "a:catalog:1",
            json!({"sessions":[
                {"id":"c/restricted","campaign_id":"c","access":{"transcript":true,"audio":false}}
            ]}),
        );
        let revised = app.route_scope;
        assert_ne!(revised, restricted);
        app.restore_route("transcript");
        assert_eq!(app.current_route(), "transcript");
        app.accounts_action("a:switch", "two");
        assert_ne!(app.route_scope, revised);
        app.restore_route("graph");
        assert_eq!(app.current_route(), "home");
    }
}
