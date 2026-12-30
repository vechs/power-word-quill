//! Campaign-specific, server-versioned GM proposals. Foundry is a separate
//! explicit review in the active GM's tab, never an effect of saving a draft.
use super::*;
mod fields;
mod panel;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Step {
    #[default]
    List,
    Templates,
    Edit,
    Balance,
    Review,
    Destinations,
    ConfirmCopy,
    Delete,
    Authorise,
    Sending,
    Result,
    Mcp,
}
#[derive(Default)]
pub(super) struct Wizard {
    campaign: String,
    data: Value,
    step: Step,
    pending: String,
    selected: Option<usize>,
    kind: String,
    creatures: usize,
    actions: usize,
    templates: Value,
    sources: Vec<Value>,
    destinations: Vec<Value>,
    target: Option<usize>,
    approved: Value,
    outcome: String,
    mcp: String,
}
impl Wizard {
    fn destination(&self) -> Option<&Value> {
        self.target.and_then(|i| self.destinations.get(i))
    }
    fn drafts(&self) -> &[Value] {
        arr(&self.data, "drafts")
    }
    fn can_publish(&self) -> bool {
        quill_design::vtt::supports(
            s(&self.data, "review_provider"),
            quill_design::vtt::Capability::Publish,
        )
    }
    fn sources_reviewed(&self) -> bool {
        self.selected()["citation_count"]
            .as_u64()
            .unwrap_or_default()
            == self.sources.len() as u64
    }
    fn selected(&self) -> &Value {
        self.selected
            .and_then(|i| self.drafts().get(i))
            .unwrap_or(&Value::Null)
    }
}

impl App {
    pub(crate) fn wizard_available(&self) -> bool {
        matches!(
            self.tab.as_str(),
            "Foundry" | "CampaignAdmin" | "Collections" | "Home"
        ) && self.administration_available()
            && quill_design::vtt::can_design(&self.role())
            && !s(&self.selected, "campaign_id").is_empty()
    }
    pub(crate) fn stop_wizard(&mut self) {
        self.accounts.wizard = Wizard::default();
        self.effect(json!({"kind":"a:wizard-stop"}));
    }
    fn wizard_active(&self) -> bool {
        self.modal == "a:wizard"
            && self.wizard_available()
            && self.selected["campaign_id"] == self.accounts.wizard.campaign
    }
    fn wizard_request(&mut self, tag: &str, method: &str, suffix: &str, body: Value) {
        let state = &mut self.accounts.wizard;
        state.pending = tag.into();
        let path = format!(
            "{}/campaigns/{}/wizard{suffix}",
            self.root(),
            s(&self.selected, "campaign_id")
        );
        self.request(tag, method, &path, body);
    }
    fn wizard_list(&mut self) {
        self.fields.clear();
        let w = &mut self.accounts.wizard;
        w.step = Step::List;
        w.mcp.clear();
        w.templates = Value::Null;
        w.sources.clear();
        w.destinations.clear();
        w.target = None;
        w.selected = None;
        w.approved = Value::Null;
        let system = if w.data["system"] == "" {
            arr(&w.data, "systems").first().map_or("", |v| s(v, "id"))
        } else {
            s(&w.data, "system")
        }
        .to_owned();
        self.set("wizard-system", system);
    }
    pub(super) fn wizard_action(&mut self, action: &str, value: &str) {
        if action == "a:wizard" && self.modal.is_empty() {
            self.open("a:wizard");
            self.accounts.wizard.campaign = s(&self.selected, "campaign_id").into();
            self.effect(json!({"kind":"a:wizard-open","epoch":self.form_epoch}));
            self.wizard_request("a:wizard-load", "GET", "", Value::Null);
            return;
        }
        if !self.wizard_active() {
            return;
        }
        if action == "a:wizard-status" {
            let Ok(msg) = serde_json::from_str::<Value>(value) else {
                return;
            };
            if msg["epoch"] != self.form_epoch {
                return;
            }
            if msg["status"] == "suspended" {
                self.close();
                return;
            }
            let w = &mut self.accounts.wizard;
            if w.step == Step::Sending {
                w.outcome = s(&msg, "status").to_owned();
                w.step = Step::Result;
            }
            return;
        }
        let w = &self.accounts.wizard;
        if !w.pending.is_empty() || w.step == Step::Sending {
            return;
        }
        let step = w.step;
        let selected = w.selected();
        let base = &w.data["revision"];
        let configured = !s(&w.data, "system").is_empty();
        self.notice.clear();
        match action {
            "a:wizard-mcp" if step == Step::List && w.data["system"] == "pf2e" => {
                self.accounts.wizard.step = Step::Mcp
            }
            "a:wizard-issue" if step == Step::Mcp && w.mcp.is_empty() => self.wizard_request(
                action,
                "POST",
                "/mcp",
                json!({"context":self.get("wizard-context")=="true"}),
            ),
            "a:wizard-revoke" if step == Step::Mcp => {
                self.wizard_request(action, "DELETE", "/mcp", Value::Null)
            }
            "a:wizard-copy" if step == Step::Mcp && !w.mcp.is_empty() => {
                let key = std::mem::take(&mut self.accounts.wizard.mcp);
                self.effect(json!({"kind":"a:copy","value":key}));
            }
            "a:wizard-back" => self.wizard_list(),
            "a:wizard-refresh" if step == Step::List => {
                self.wizard_request("a:wizard-load", "GET", "", Value::Null)
            }
            "a:wizard-system"
                if step == Step::List
                    && w.drafts().is_empty()
                    && arr(&w.data, "systems")
                        .iter()
                        .any(|v| v["id"] == self.get("wizard-system")) =>
            {
                self.wizard_request(
                    "a:wizard-system",
                    "PUT",
                    "",
                    json!({"base":base,"system":self.get("wizard-system")}),
                );
            }
            "a:wizard-templates" if step == Step::List && w.data["system"] == "pf2e" => {
                self.accounts.wizard.step = Step::Templates;
                self.set("wizard-pack-kind", "item");
            }
            "a:wizard-find" if step == Step::Templates => {
                let kind = self.get("wizard-pack-kind");
                if !matches!(kind, "item" | "monster" | "encounter" | "reference") {
                    return;
                }
                let mut query = String::new();
                for b in self.get("wizard-q").trim().bytes().take(150) {
                    if b.is_ascii_alphanumeric() {
                        query.push(char::from(b));
                    } else {
                        use std::fmt::Write;
                        write!(query, "%{b:02X}").expect("write to String");
                    }
                }
                self.wizard_request(
                    "a:wizard-find",
                    "GET",
                    &format!("/templates?kind={kind}&q={query}"),
                    Value::Null,
                );
            }
            a if step == Step::Templates && a.starts_with("a:wizard-template:") => {
                if let Some(t) = a
                    .trim_start_matches("a:wizard-template:")
                    .parse::<usize>()
                    .ok()
                    .and_then(|i| arr(&w.templates, "templates").get(i))
                    && t["draft"]["system"] == w.data["system"]
                    && t["draft"].is_object()
                {
                    let draft = t["draft"].clone();
                    self.wizard_edit(s(&draft, "kind"), &draft);
                }
            }
            a if step == Step::List && configured && a.starts_with("a:wizard-new:") => {
                self.wizard_edit(a.trim_start_matches("a:wizard-new:"), &Value::Null);
            }
            a if step == Step::List && a.starts_with("a:wizard-view:") => {
                if let Ok(index) = a.trim_start_matches("a:wizard-view:").parse::<usize>()
                    && index < w.drafts().len()
                {
                    self.accounts.wizard.selected = Some(index);
                    self.accounts.wizard.step = Step::Review;
                }
            }
            "a:wizard-edit" if step == Step::Review => {
                let draft = selected["draft"].clone();
                self.wizard_edit(s(&draft, "kind"), &draft);
            }
            "a:wizard-add" if step == Step::Edit && w.creatures < 12 => {
                self.accounts.wizard.creatures += 1
            }
            "a:wizard-remove" if step == Step::Edit && w.creatures > 1 => {
                self.accounts.wizard.creatures -= 1
            }
            "a:wizard-add-action" | "a:wizard-remove-action"
                if step == Step::Edit && w.data["system"] == "pf2e" && w.kind == "monster" =>
            {
                let n = w.actions;
                if action == "a:wizard-add-action" && n < 3 {
                    self.accounts.wizard.actions = n + 1;
                } else if action == "a:wizard-remove-action" && n > 0 {
                    self.accounts.wizard.actions = n - 1;
                }
            }
            "a:wizard-balance"
                if step == Step::Edit && w.kind == "encounter" && w.data["system"] == "pf2e" =>
            {
                if self.wizard_estimate().is_some() {
                    self.accounts.wizard.step = Step::Balance;
                } else {
                    self.notice = "Check the party and group counts. Use creature levels within four levels of the party.".into();
                }
            }
            "a:wizard-resume" if step == Step::Balance => {
                self.accounts.wizard.step = Step::Edit;
            }
            a if step == Step::Balance && a.starts_with("a:wizard-adjust:") => {
                if let Some(report) = self.wizard_estimate()
                    && let Some(change) = report
                        .alternatives
                        .iter()
                        .find(|change| a == format!("a:wizard-adjust:{}", change.difficulty))
                {
                    self.set(
                        &format!("wizard-{}-count", change.group),
                        change.count.to_string(),
                    );
                    self.accounts.wizard.step = Step::Edit;
                }
            }
            "a:wizard-save" if step == Step::Edit => {
                let draft = match self.wizard_draft() {
                    Ok(d) => d,
                    Err(message) => {
                        self.notice = message;
                        return;
                    }
                };
                let mut body = json!({"base":base,"draft":draft});
                if w.selected.is_some() {
                    body["id"] = selected["id"].clone();
                }
                self.wizard_request(action, "POST", "", body);
            }
            "a:wizard-sources" if step == Step::Review && !w.sources_reviewed() => {
                self.wizard_request(
                    action,
                    "POST",
                    "/sources",
                    json!({"base":base,"id":selected["id"]}),
                );
            }
            "a:wizard-destinations" if step == Step::Review && w.sources_reviewed() => {
                self.wizard_request(action, "GET", "/destinations", Value::Null);
            }
            a if step == Step::Destinations && a.starts_with("a:wizard-target:") => {
                if let Ok(i) = a.trim_start_matches("a:wizard-target:").parse::<usize>()
                    && i < w.destinations.len()
                {
                    self.accounts.wizard.target = Some(i);
                    self.accounts.wizard.step = Step::ConfirmCopy;
                }
            }
            "a:wizard-transfer" if step == Step::ConfirmCopy => {
                if let Some(dest) = w.destination() {
                    self.wizard_request(
                        action,
                        "POST",
                        "/copy",
                        json!({
                            "base":base,"id":selected["id"],"workspace_id":dest["workspace_id"],
                            "campaign_id":dest["campaign_id"],"target_base":dest["revision"]
                        }),
                    );
                }
            }
            "a:wizard-delete" if step == Step::Review => self.accounts.wizard.step = Step::Delete,
            "a:wizard-confirm" if step == Step::Delete => {
                let Some(id) = s(selected, "id").parse::<uuid::Uuid>().ok() else {
                    return;
                };
                self.wizard_request(action, "DELETE", &format!("/{id}?base={base}"), Value::Null);
            }
            "a:wizard-review"
                if step == Step::Review
                    && w.can_publish()
                    && w.sources_reviewed()
                    && self.accounts.secure
                    && w.data["system"] == "pf2e" =>
            {
                self.wizard_request(
                    action,
                    "POST",
                    "/review",
                    json!({"base":base,"id":selected["id"]}),
                );
            }
            "a:wizard-send" if step == Step::Authorise && self.accounts.secure => {
                let key = self.get("wizard-token");
                if key.len() != 64
                    || !key
                        .bytes()
                        .all(|v| v.is_ascii_digit() || matches!(v, b'a'..=b'f'))
                {
                    self.notice = "Enter the separate 64-character GM library token.".into();
                    return;
                }
                self.wizard_request(
                    action,
                    "POST",
                    "/review",
                    json!({"base":base,"id":selected["id"]}),
                );
            }
            _ => {}
        }
    }
    pub(super) fn wizard_reply(&mut self, tag: &str, data: Value) {
        if !self.wizard_active() || self.accounts.wizard.pending != tag {
            return;
        }
        let w = &mut self.accounts.wizard;
        w.pending.clear();
        match tag {
            "a:wizard-sources" => {
                w.sources = arr(&data, "sources").to_vec();
                if !w.sources_reviewed() {
                    w.sources.clear();
                    self.notice = "The cited sources changed. Refresh the wizard.".into();
                }
            }
            "a:wizard-review" | "a:wizard-send" => {
                if data["draft"] != w.selected()["draft"]
                    || !s(&data, "relay_url").starts_with("https://")
                    || s(&data, "world").is_empty()
                    || (tag == "a:wizard-send" && data != w.approved)
                {
                    self.close();
                    self.notice = "The draft or relay changed. Reopen the campaign wizard.".into();
                } else if tag == "a:wizard-review" {
                    w.approved = data;
                    w.step = Step::Authorise;
                } else if w.step == Step::Authorise
                    && let Some(key) = self.fields.remove("wizard-token")
                {
                    w.step = Step::Sending;
                    self.effect(json!({"kind":"a:wizard-send","epoch":self.form_epoch,"relay":data["relay_url"],"world":data["world"],"draft":data["draft"],"token":key}));
                }
            }
            "a:wizard-destinations" => {
                w.destinations = data
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter(|target| {
                        target["system"] == w.data["system"]
                            && target["campaign_id"] != w.campaign
                            && target["campaign_id"].is_string()
                            && target["workspace_id"].is_string()
                            && target["revision"].is_u64()
                    })
                    .cloned()
                    .collect();
                w.step = Step::Destinations;
            }
            "a:wizard-transfer" => {
                self.wizard_list();
                self.notice = "Draft copied. Open the destination campaign to review it.".into();
            }
            "a:wizard-find" => w.templates = data,
            "a:wizard-issue" => {
                w.mcp = s(&data, "token").to_owned();
                self.fields.remove("wizard-context");
            }
            "a:wizard-revoke" => {
                w.mcp.clear();
                self.notice = "MCP key revoked.".into();
            }

            _ => {
                let saved = tag == "a:wizard-save";
                let id = w.selected()["id"].clone();
                let index = saved
                    .then(|| {
                        arr(&data, "drafts").iter().position(|entry| {
                            if id.is_string() {
                                entry["id"] == id
                            } else {
                                !w.drafts().iter().any(|d| d["id"] == entry["id"])
                            }
                        })
                    })
                    .flatten();
                w.data = data;
                self.wizard_list();
                if let Some(index) = index {
                    self.accounts.wizard.selected = Some(index);
                    self.accounts.wizard.step = Step::Review;
                }
                if saved {
                    self.notice = "Draft saved. Review it before sending to Foundry.".into();
                }
            }
        }
    }
    pub(super) fn wizard_error(&mut self, tag: &str, status: u16, message: &str) {
        if !self.wizard_active() || self.accounts.wizard.pending != tag {
            return;
        }
        self.accounts.wizard.pending.clear();
        self.accounts.wizard.sources.clear();
        self.fields.remove("wizard-token");
        if tag == "a:wizard-load" || tag == "a:wizard-transfer" || status == 403 {
            self.close();
        }
        self.notice = if tag == "a:wizard-find" {
            "No templates available. Start a manual draft instead."
        } else {
            message
        }
        .into();
    }
}

#[cfg(test)]
mod tests;
