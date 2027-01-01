//! Native hosts share the portal's form state and versioned operations.
//! Credential issuance and Foundry submission require the separate browser
//! approval workflow. Drop this state whenever the authorised scope changes.
use super::*;

/// One volatile editor for a signed-in campaign owner. The server authorises every request.
pub struct NativeWizard(App, bool);

impl std::fmt::Debug for NativeWizard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWizard").finish_non_exhaustive()
    }
}

fn available(node: &Node, action: &str) -> bool {
    !node.disabled && (node.action == action || node.children.iter().any(|c| available(c, action)))
}

fn native(node: &mut Node, artwork: bool) {
    if node.has("wizard-artwork") && !artwork {
        *node = caption(
            "small",
            "Manage artwork in Campaign wizard on desktop or in the browser.",
        );
        return;
    }
    if node.has("wizard-panel") {
        node.class = "wizard-panel".into();
    } else if node.has("row") && !node.has("wizard-filter-head") {
        node.class = "row".into();
    }
    if node.has("wizard-destination") {
        *node = caption(
            "small",
            "Save your creations here. A Foundry connection is optional.",
        );
        return;
    }
    if node.action == "a:wizard-review" {
        *node = caption(
            "small",
            "Open Campaign wizard in the browser to send this entry for GM approval.",
        );
        return;
    }
    if node.action == "a:wizard-sources" {
        *node = caption(
            "small",
            "Review cited sources in the browser Campaign wizard before copying this entry.",
        );
        return;
    }
    node.children
        .retain(|n| !matches!(n.action.as_str(), "a:wizard-mcp" | "close"));
    for child in &mut node.children {
        native(child, artwork);
    }
}

impl NativeWizard {
    /// Start with a fresh server read. The host supplies the actual campaign role.
    #[must_use]
    pub fn open(workspace: &str, campaign: &str, name: &str, role: &str) -> Option<Self> {
        let workspace = workspace.parse::<uuid::Uuid>().ok()?;
        let campaign = campaign.parse::<uuid::Uuid>().ok()?;
        if workspace.is_nil() || campaign.is_nil() || !quill_design::vtt::can_design(role) {
            return None;
        }
        let mut app = App {
            logged_in: true,
            tab: "Foundry".into(),
            workspace: json!({"id":workspace.to_string(),"role":role}),
            selected: json!({"campaign_id":campaign.to_string(),"campaign":name}),
            ..App::default()
        };
        app.accounts_action("a:wizard", "");
        Some(Self(app, false))
    }

    /// Enable only on a host with a secure local raster picker and upload transport.
    pub fn enable_artwork(&mut self) {
        self.1 = true;
    }

    /// A local picker cancellation never submits a request.
    pub fn cancel_artwork(&mut self, invalid: bool) {
        let message = if invalid {
            "Choose a PNG within the displayed size limit."
        } else {
            "Upload cancelled."
        };
        self.0.accounts_error("a:wizard-art-pick", 422, message);
    }

    /// Whether this form still has an active campaign.
    #[must_use]
    pub fn active(&self) -> bool {
        self.0.wizard_active()
    }

    /// Whether leaving requires finishing an edit, confirmation or pending request.
    #[must_use]
    pub fn navigation_guarded(&self) -> bool {
        self.0.wizard_guard()
    }

    /// Resolve a native Back action without discarding an unsaved creation.
    /// If absent, check the navigation guard before leaving the workspace.
    #[must_use]
    pub fn back_action(&self) -> Option<&'static str> {
        self.0.wizard_back_action()
    }

    /// Portable controls for the current editor step.
    #[must_use]
    pub fn view(&self) -> Node {
        let mut root = if self.active() {
            // Native headers extract this node from the panel. The browser
            // inserts it in wizard_workspace instead.
            let mut panel = self.0.wizard_panel();
            if let Some(badge) = self.0.wizard_system_badge() {
                panel.children.insert(0, badge);
            }
            group(
                "wizard-workspace",
                vec![
                    row(vec![
                        caption("h2", "Campaign wizard"),
                        text("small", s(&self.0.selected, "campaign")).class("wizard-context"),
                    ]),
                    panel,
                ],
            )
        } else {
            node("div")
        };
        native(&mut root, self.1);
        if !self.0.notice.is_empty() {
            root.children.insert(0, text("p", &self.0.notice));
        }
        root
    }

    /// Update a non-secret draft field.
    pub fn edit(&mut self, key: &str, value: &str) {
        if self.active()
            && key.starts_with("wizard-")
            && !matches!(key, "wizard-token" | "wizard-issued" | "wizard-context")
        {
            self.0.set(key, value);
        }
    }

    /// Refresh the visible component picker from a live, authorised GM catalogue.
    /// Only matching names cross the presentation boundary. Revocation clears a
    /// pending selection before its positional handle can be reused.
    pub fn live_components<'a>(&mut self, rows: impl Iterator<Item = (&'a str, &'a str)>) {
        let labels = if let Some((kind, query)) = self.0.native_component_query() {
            let names = rows
                .filter(|(family, name)| {
                    *family == kind
                        && !name.trim().is_empty()
                        && name.chars().count() <= 80
                        && !name.contains(char::is_control)
                        && (query.is_empty() || name.to_lowercase().contains(query))
                })
                .take(20)
                .map(|(_, name)| json!({"name":name}))
                .collect::<Vec<_>>();
            json!({(kind):names})
        } else {
            Value::Null
        };
        self.0.native_component_labels(labels);
    }

    /// Drop expired source handles while retaining explicitly copied edits.
    pub fn expire_catalogue(&mut self) -> bool {
        self.0.expire_live_catalogue("")
    }

    /// Dispatch only a visible, enabled control.
    pub fn activate(&mut self, action: &str) {
        if self.expire_catalogue() {
            return;
        }
        if action.starts_with("a:wizard-") && available(&self.view(), action) {
            self.0.accounts_action(action, "");
        }
    }

    /// Take the next single-use, relative API request. The host attaches authentication.
    pub fn request(&mut self) -> Option<Value> {
        self.0
            .effects
            .drain(..)
            .find(|v| v["kind"] == "request" && s(v, "tag").starts_with("a:wizard-"))
    }

    /// Apply a response only to the matching pending operation.
    pub fn reply(&mut self, tag: &str, data: Value) {
        if self.active() && tag.starts_with("a:wizard-") {
            self.0.accounts_reply(tag, data);
        }
    }

    /// Discard the draft on any ambiguous result or lost permission. Never retry a write.
    pub fn failed(&mut self, tag: &str) {
        if self.active() && tag.starts_with("a:wizard-") {
            self.0.accounts_error(tag,403,"Check your campaign access and reopen the wizard. Verify any pending change before retrying.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_and_browser_headers_keep_one_system_badge_during_navigation() {
        fn badges(root: &Node) -> Vec<&str> {
            root.children
                .iter()
                .flat_map(|row| &row.children)
                .filter(|node| node.has("wizard-system"))
                .map(|node| node.text.as_str())
                .collect()
        }
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        for (system, label) in [("pf2e", "PF2e"), ("dnd5e", "D&D 5e")] {
            let mut wizard = NativeWizard::open(id, id, "Test", "owner").expect("GM");
            wizard.request().expect("load");
            assert!(badges(&wizard.view()).is_empty());
            wizard.reply(
                "a:wizard-load",
                json!({
                    "revision": 3, "system": system,
                    "drafts": [{"id": id, "draft": {"name": "Key", "kind": "item", "system": system}}]
                }),
            );
            assert_eq!(badges(&wizard.view()), [label]);
            assert_eq!(badges(&wizard.0.wizard_workspace()), [label]);
            wizard.activate("a:wizard-view:0");
            assert_eq!(badges(&wizard.view()), [label]);
            assert_eq!(badges(&wizard.0.wizard_workspace()), [label]);
        }
    }

    #[test]
    fn only_picker_hosts_can_attach_a_file_and_cancellation_never_posts() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        let mut wizard = NativeWizard::open(id, id, "Test", "owner").expect("GM");
        wizard.request().expect("load");
        wizard.reply(
            "a:wizard-load",
            json!({"revision":3,"system":"pf2e","artwork":true,
            "drafts":[{"id":id,"draft":{"name":"Key","kind":"item","system":"pf2e"}}]}),
        );
        wizard.activate("a:wizard-view:0");
        wizard.activate("a:wizard-art-pick");
        assert!(wizard.request().is_none());
        wizard.enable_artwork();
        wizard.activate("a:wizard-art-pick");
        assert_eq!(wizard.request().expect("picker")["method"], "PUT");
        wizard.cancel_artwork(false);
        assert!(!wizard.navigation_guarded());
        assert!(wizard.request().is_none());
        assert!(available(&wizard.view(), "a:wizard-art-pick"));
    }
    #[test]
    fn saved_drafts_explain_the_handoff_without_enabling_native_publication() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        for provider in ["foundry", "owlbear", "none"] {
            let mut w = NativeWizard::open(id, id, "Test", "owner").expect("GM");
            w.request().expect("load");
            w.reply(
                "a:wizard-load",
                json!({
                    "revision":3, "system":"pf2e", "review_provider":provider,
                    "drafts":[{"id":id, "draft":{"name":"Key","kind":"item","system":"pf2e"}}]
                }),
            );
            assert!(!format!("{:?}", w.view()).contains("Use HTTPS"));
            w.activate("a:wizard-view:0");
            let view = w.view();
            assert_eq!(
                format!("{view:?}").contains("send this entry for GM approval"),
                provider == "foundry"
            );
            assert_eq!(
                format!("{view:?}").contains("Items → PWQ Exports"),
                provider == "foundry"
            );
            assert!(!available(&view, "a:wizard-review"));
            w.activate("a:wizard-review");
            assert!(w.request().is_none());
        }
    }

    #[test]
    fn revoking_the_catalogue_drops_selected_names_before_reuse() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        let mut w = NativeWizard::open(id, id, "Test", "owner").expect("GM");
        w.request().expect("load");
        w.reply(
            "a:wizard-load",
            json!({"revision":1,"system":"pf2e","drafts":[]}),
        );
        w.activate("a:wizard-new:monster");
        w.activate("a:wizard-pf:open:actions");
        w.live_components([("items", "Private item"), ("actions", "Flare")].into_iter());
        let view = format!("{:?}", w.view());
        assert!(view.contains("Flare"));
        assert!(!view.contains("Private item"));
        w.edit("wizard-component-choice", "Foundry-0");
        w.live_components([("actions", "Replacement")].into_iter());
        assert!(w.0.get("wizard-component-choice").is_empty());
        w.live_components(std::iter::empty());
        assert!(!format!("{:?}", w.view()).contains("Replacement"));
    }

    #[test]
    fn shared_forms_keep_scope_and_reject_browser_only_actions() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        assert!(NativeWizard::open(id, id, "Test", "owner").is_some());
        assert!(NativeWizard::open(id, id, "Test", "viewer").is_none());
        let mut w = NativeWizard::open(id, id, "Test", "owner").expect("GM");
        assert_eq!(
            w.request().expect("load")["path"],
            format!("/workspaces/{id}/campaigns/{id}/wizard")
        );
        w.reply(
            "a:wizard-load",
            json!({"revision":4,"system":"pf2e","drafts":[]}),
        );
        w.activate("a:wizard-mcp");
        w.activate("a:wizard-issue");
        assert!(w.request().is_none());
        assert!(!w.navigation_guarded());
        assert_eq!(w.back_action(), None);
        assert!(w.view().has("wizard-workspace"));
        assert!(!available(&w.view(), "close"));
        w.activate("a:wizard-new:encounter");
        assert!(w.navigation_guarded());
        assert_eq!(w.back_action(), None);
        assert!(available(&w.view(), "a:wizard-save"));
        w.edit("wizard-name", "Riptide");
        w.edit("wizard-0-name", "Crab");
        w.activate("a:wizard-save");
        let save = w.request().expect("save");
        assert_eq!(save["body"]["base"], 4);
        w.failed("a:wizard-save");
        assert!(!w.active());
        assert!(!w.navigation_guarded());
        assert!(w.request().is_none());
    }

    #[test]
    fn native_template_back_returns_to_results_and_copy_keeps_selected_parts() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        let mut w = NativeWizard::open(id, id, "Test", "owner").expect("GM");
        w.request().expect("load");
        w.reply(
            "a:wizard-load",
            json!({"revision":4,"system":"pf2e","drafts":[]}),
        );
        w.activate("a:wizard-templates");
        w.edit("wizard-q", "Guard");
        w.activate("a:wizard-find");
        let find = w.request().expect("pack search");
        assert!(s(&find, "path").ends_with("/templates?kind=monster&q=Guard"));
        w.reply("a:wizard-find", json!({"templates":[]}));
        w.activate("a:wizard-remaster");
        let filtered = w.request().expect("filtered templates");
        assert!(s(&filtered, "path").ends_with("/templates?kind=monster&q=Guard&remaster=true"));
        w.reply("a:wizard-find",json!({"templates":[{"title":"Guard","pack":"pf2e.coast","publication":"Coastal Creatures","remaster":true,"draft":{
            "name":"Guard","kind":"monster","system":"pf2e","level":3,"hp":48,"ac":19,"speed":25,
            "fortitude":10,"reflex":8,"will":7,"perception":9,"strike":"Claw","attack":12,
            "damage":"1d8+5","damage_type":"slashing","traits":["water","elemental"],
            "description":"A warder watches the reef. See [[Gale|Spell]].",
            "spellcasting":[{"name":"Tide","mode":"prepared","tradition":"primal","dc":18,"attack":8,
                "slots":[0,2],"spells":[{"name":"Gale","rank":1,"uses":2}]}],
            "actions":[{"name":"Gale","cost":2,"description":""}]
        }}]}));
        w.activate("a:wizard-template:0");
        assert_eq!(w.back_action(), Some("a:wizard-results"));
        w.activate("a:wizard-results");
        assert!(available(&w.view(), "a:wizard-template:0"));
        w.activate("a:wizard-template:0");
        w.activate("a:wizard-keep:traits:1");
        w.activate("a:wizard-keep:actions:0");
        w.activate("a:wizard-use-template");
        assert!(w.navigation_guarded());
        assert!(w.request().is_none());
        w.edit("wizard-name", "Reef guard");
        w.activate("a:wizard-save");
        let save = w.request().expect("save");
        let draft = &save["body"]["draft"];
        assert_eq!(draft["name"], "Reef guard");
        assert_eq!(
            draft["description"],
            "A warder watches the reef. See [[Gale|Spell]]."
        );
        assert_eq!(
            draft["spellcasting"][0]["spells"],
            json!([{"name":"Gale","rank":1,"uses":2}])
        );
        assert_eq!(draft["traits"], json!(["water"]));
        assert!(draft.get("actions").is_none());
    }
}
