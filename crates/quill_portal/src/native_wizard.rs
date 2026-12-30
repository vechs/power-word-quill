//! Native hosts share the portal's form state and versioned operations.
//! Credential issuance and Foundry submission require the separate browser
//! approval workflow. Drop this state whenever the authorised scope changes.
use super::*;

/// One volatile editor for a fully signed-in GM. The server authorises every request.
pub struct NativeWizard(App);

impl std::fmt::Debug for NativeWizard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWizard").finish_non_exhaustive()
    }
}

fn available(node: &Node, action: &str) -> bool {
    !node.disabled && (node.action == action || node.children.iter().any(|c| available(c, action)))
}

fn native(node: &mut Node) {
    if node.action == "a:wizard-review" {
        *node = caption(
            "small",
            "To send this saved draft, open Campaign settings → Campaign wizard in the browser. Choose this campaign and draft, then Review for Foundry.",
        );
        return;
    }
    if node.action == "a:wizard-sources" {
        *node = caption(
            "small",
            "Open Campaign settings in the browser to review cited sources before copying this draft.",
        );
        return;
    }
    node.children
        .retain(|n| !matches!(n.action.as_str(), "a:wizard-mcp" | "close"));
    for child in &mut node.children {
        native(child);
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
        Some(Self(app))
    }

    /// Whether this form still has an active campaign.
    #[must_use]
    pub fn active(&self) -> bool {
        self.0.modal == "a:wizard"
    }

    /// Portable controls for the current editor step.
    #[must_use]
    pub fn view(&self) -> Node {
        let mut root = if self.active() {
            self.0.accounts_modal()
        } else {
            node("div")
        };
        native(&mut root);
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

    /// Dispatch only a visible, enabled control.
    pub fn activate(&mut self, action: &str) {
        if action.starts_with("a:wizard-") && available(&self.view(), action) {
            self.0.accounts_action(action, "");
        }
    }

    /// Take the next single-use, relative API request. The host attaches authentication.
    pub fn request(&mut self) -> Option<Value> {
        self.0.effects.drain(..).find(|v| v["kind"] == "request")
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
    fn saved_drafts_explain_the_handoff_without_enabling_native_publication() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        for provider in ["foundry", "owlbear", "none"] {
            let mut w = NativeWizard::open(id, id, "Test", "gm").expect("GM");
            w.request().expect("load");
            w.reply(
                "a:wizard-load",
                json!({
                    "revision":3, "system":"pf2e", "review_provider":provider,
                    "drafts":[{"id":id, "draft":{"name":"Key","kind":"item","system":"pf2e"}}]
                }),
            );
            w.activate("a:wizard-view:0");
            let view = w.view();
            assert_eq!(
                format!("{view:?}").contains("Review for Foundry"),
                provider == "foundry"
            );
            assert!(!available(&view, "a:wizard-review"));
            w.activate("a:wizard-review");
            assert!(w.request().is_none());
        }
    }

    #[test]
    fn shared_forms_keep_scope_and_reject_browser_only_actions() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        assert!(NativeWizard::open(id, id, "Test", "owner").is_none());
        let mut w = NativeWizard::open(id, id, "Test", "gm").expect("GM");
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
        w.activate("a:wizard-new:encounter");
        assert!(available(&w.view(), "a:wizard-save"));
        w.edit("wizard-name", "Riptide");
        w.edit("wizard-0-name", "Crab");
        w.activate("a:wizard-save");
        let save = w.request().expect("save");
        assert_eq!(save["body"]["base"], 4);
        w.failed("a:wizard-save");
        assert!(!w.active());
    }
}
