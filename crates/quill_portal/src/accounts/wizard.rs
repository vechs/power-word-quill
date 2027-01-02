//! Campaign-specific, server-versioned GM proposals. Foundry is a separate
//! explicit review in the active GM's tab, never an effect of saving a draft.
use super::*;
mod artwork;
mod catalogue;
mod fields;
mod monsters;
mod panel;
mod rule_assist;
mod templates;
mod world;

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Step {
    #[default]
    List,
    Templates,
    Monsters,
    CollectionMonster,
    DeleteMonster,
    Edit,
    Balance,
    Review,
    Artwork,
    PreviewArt,
    RuleReview,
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
    live: catalogue::Live,
    source_ids: Vec<String>,
    template_origin: Value,
    show_notices: bool,
    campaign: String,
    workspace: String,
    user: String,
    previous: &'static str,
    library_only: bool,
    epoch: u64,
    data: Value,
    step: Step,
    pending: String,
    selected: Option<usize>,
    folder: String,
    filter: String,
    action_index: usize,
    suggestion: Value,
    kind: String,
    creatures: usize,
    monsters: monsters::Browser,
    parts: fields::Parts,
    world: Option<world::Lookup>,
    templates: Value,
    pack: templates::Selection,
    sources: Vec<Value>,
    destinations: Vec<Value>,
    target: Option<usize>,
    approved: Value,
    art_png: String,
    outcome: String,
    mcp: String,
}
fn digest_hex(body: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(body.as_bytes())
        .iter()
        .fold(String::with_capacity(64), |mut hex, b| {
            use std::fmt::Write as _;
            write!(&mut hex, "{b:02x}").expect("writing to String");
            hex
        })
}

impl Wizard {
    fn destination(&self) -> Option<&Value> {
        self.target.and_then(|i| self.destinations.get(i))
    }
    fn remember(&mut self, sources: Vec<String>) {
        for key in sources {
            if !self.source_ids.contains(&key) {
                self.source_ids.push(key);
            }
        }
    }
    fn provenance(entry: &Value) -> Vec<String> {
        arr(entry, "game_sources")
            .iter()
            .filter_map(|v| v["id"].as_str().map(String::from))
            .collect()
    }
    fn drafts(&self) -> &[Value] {
        arr(&self.data, "drafts")
    }
    fn library(&self) -> quill_design::vtt::CampaignLibrary<'_> {
        quill_design::vtt::CampaignLibrary::at(
            &self.folder,
            self.drafts()
                .iter()
                .enumerate()
                .filter(|(_, entry)| {
                    self.filter.is_empty()
                        || (entry["status"] == "saved") == (self.filter == "saved")
                })
                .map(|(i, entry)| {
                    let d = &entry["draft"];
                    (i, s(entry, "collection"), s(d, "kind"), s(d, "name"))
                }),
        )
    }
    fn can_publish(&self) -> bool {
        quill_design::vtt::supports(
            s(&self.data, "review_provider"),
            quill_design::vtt::Capability::Publish,
        )
    }
    fn publication_destination(&self) -> Option<&'static str> {
        if self.data["system"] != "pf2e" || !self.can_publish() {
            return None;
        }
        // Native hosts share this preview, but only the secure browser can submit it.
        match s(&self.selected()["draft"], "kind") {
            "item" => Some("Items → PWQ Exports · New private item"),
            "monster" => Some("Actors → PWQ Exports · New private NPC"),
            "encounter" => Some(
                "Scenes and Journals → PWQ Exports · An inactive scene links to a private journal and an unstarted combat.",
            ),
            _ => None,
        }
    }
    fn paired_target(&self) -> Option<&Value> {
        let target = &self.data["review_target"];
        (target["revision"].is_i64()
            && s(target, "relay_url").starts_with("https://")
            && !s(target, "world").is_empty())
        .then_some(target)
    }
    fn notice_bundle(&self) -> Option<Value> {
        let mut notices = json!({});
        for source in arr(self.selected(), "game_sources") {
            if let Some(id) = source.get("notice_id") {
                let key = id.as_str()?;
                if notices.get(key).is_some() {
                    continue;
                }
                let body = self.data["game_notices"][key].as_str()?;
                if body.len() > 131072 || digest_hex(body) != key {
                    return None;
                }
                notices[key] = json!(body);
            }
        }
        Some(notices)
    }
    fn can_export(&self) -> bool {
        let prefix = s(&self.data["catalogue"], "source");
        self.notice_bundle().is_some()
            && arr(self.selected(), "game_sources").iter().all(|source| {
                source["export"] == true
                    || (source["license"] == "Foundry"
                        && self.paired_target().is_some()
                        && !prefix.is_empty()
                        && s(source, "id").starts_with(prefix))
            })
    }
    fn ready_to_publish(&self, secure: bool) -> bool {
        secure
            && self.can_export()
            && (!self.attached() || self.paired_target().is_some())
            && self.publication_destination().is_some()
            && self.sources_reviewed()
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

fn action_heading(action: &Value, index: usize) -> Node {
    let mut title = text("strong", s(action, "name"));
    use quill_design::pf2e_editor::ActionPips;
    let symbol = match &action["cost"] {
        Value::String(kind) if kind == "reaction" => Some(ActionPips::Reaction),
        cost => cost.as_u64().and_then(ActionPips::from_cost),
    };
    if let Some(cost) = symbol {
        title.action_pips = Some(cost);
        title.key = format!("wizard-action-heading-{index}");
        title.hint = format!("{}, {}", title.text, cost.display().2);
    }
    title
}

fn pack_query(raw: &str) -> String {
    use std::fmt::Write;
    let mut query = String::new();
    let raw = raw.trim();
    for b in raw[..raw.floor_char_boundary(raw.len().min(150))].bytes() {
        if b.is_ascii_alphanumeric() {
            query.push(char::from(b));
        } else {
            write!(query, "%{b:02X}").expect("write to String");
        }
    }
    query
}

impl App {
    pub(crate) fn wizard_access(&self) -> quill_design::navigation::WizardAccess {
        quill_design::navigation::WizardAccess::check(
            self.administration_available() && !self.campaign_paused(),
            !s(&self.selected, "campaign_id").is_empty(),
            quill_design::vtt::can_design(&self.role()),
        )
    }
    pub(crate) fn wizard_available(&self) -> bool {
        self.wizard_access() == quill_design::navigation::WizardAccess::Open
    }
    pub(crate) fn stop_wizard(&mut self) {
        self.accounts.wizard = Wizard::default();
        self.effect(json!({"kind":"a:wizard-stop"}));
    }
    pub(crate) fn start_wizard(&mut self, previous: &'static str) {
        self.accounts.wizard = Wizard {
            campaign: s(&self.selected, "campaign_id").into(),
            workspace: s(&self.workspace, "id").into(),
            user: s(&self.workspace, "user_id").into(),
            previous,
            // This access lease can outlast a navigation menu or profile dialog.
            epoch: self.form_epoch,
            ..Wizard::default()
        };
        self.effect(json!({"kind":"a:wizard-open","epoch":self.form_epoch}));
        self.wizard_request("a:wizard-load", "GET", "", Value::Null);
    }

    pub(crate) fn wizard_guard(&self) -> bool {
        let w = &self.accounts.wizard;
        self.wizard_active()
            && ((w.step == Step::Monsters && w.kind == "encounter")
                || !w.pending.is_empty()
                || matches!(
                    w.step,
                    Step::Edit
                        | Step::Artwork
                        | Step::DeleteMonster
                        | Step::Balance
                        | Step::Authorise
                        | Step::Sending
                        | Step::Mcp
                        | Step::ConfirmCopy
                        | Step::Delete
                ))
    }

    pub(crate) fn wizard_back_action(&self) -> Option<&'static str> {
        let w = &self.accounts.wizard;
        if !self.wizard_active() || !w.pending.is_empty() {
            return None;
        }
        match w.step {
            Step::List if !w.folder.is_empty() => Some("a:wizard-up"),
            Step::List | Step::Edit | Step::Sending => None,
            Step::Templates if w.pack.selected.is_some() => Some("a:wizard-results"),
            Step::Monsters | Step::CollectionMonster | Step::DeleteMonster => {
                Some("a:wizard-monster:back")
            }
            Step::Artwork | Step::PreviewArt => Some("a:wizard-art-cancel"),
            Step::Balance => Some("a:wizard-resume"),
            Step::RuleReview => Some("a:wizard-rules-back"),
            _ => Some("a:wizard-back"),
        }
    }

    pub(crate) fn wizard_active(&self) -> bool {
        self.tab == "Wizard"
            && self.wizard_available()
            && self.selected["campaign_id"] == self.accounts.wizard.campaign
            && s(&self.workspace, "id") == self.accounts.wizard.workspace
            && s(&self.workspace, "user_id") == self.accounts.wizard.user
    }
    fn wizard_request(&mut self, tag: &str, method: &str, suffix: &str, mut body: Value) {
        let state = &mut self.accounts.wizard;
        if body["draft"].is_object() && !state.source_ids.is_empty() {
            body["source_ids"] = json!(state.source_ids);
        }
        // Older servers reject unknown request fields.
        if matches!(tag, "a:wizard-save" | "a:wizard-monster-saved") && body.get("id").is_some() {
            for capability in [
                "strike_ranges",
                "wizard_rule_profiles",
                "wizard_template_origin",
            ] {
                if state.data[capability] == true {
                    body[capability] = json!(true);
                }
            }
        }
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
        w.source_ids.clear();
        w.template_origin = Value::Null;
        w.show_notices = false;
        w.parts = fields::Parts::default();
        w.art_png.clear();
        w.mcp.clear();
        w.suggestion = Value::Null;
        w.templates = Value::Null;
        w.pack = Default::default();
        w.monsters = Default::default();
        w.kind.clear();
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
    fn library_edit(&mut self, kind: &str, draft: &Value) {
        let w = &self.accounts.wizard;
        let path = if w.selected.is_some() {
            s(w.selected(), "collection").to_owned()
        } else {
            w.folder.clone()
        };
        self.wizard_edit(kind, draft);
        self.set("wizard-collection", path);
    }

    pub(super) fn wizard_action(&mut self, action: &str, value: &str) {
        if action == "a:wizard-library" {
            if self.modal.is_empty()
                && self.current_route() == "transfer"
                && self.wizard_available()
                && !self.protect_draft()
            {
                self.go("Wizard");
                self.accounts.wizard.library_only = true;
            }
            return;
        }
        if action == "a:wizard" && self.modal.is_empty() {
            self.go("Wizard");
            return;
        }
        if !self.wizard_active() {
            return;
        }
        if action == "a:wizard-exit" && !self.wizard_guard() {
            self.restore_route(self.accounts.wizard.previous);
            if self.tab == "Wizard" {
                self.go("Home");
            }
            return;
        }
        if action == "a:wizard-status" {
            let Ok(msg) = serde_json::from_str::<Value>(value) else {
                return;
            };
            if msg["epoch"] != self.accounts.wizard.epoch {
                return;
            }
            if msg["status"] == "suspended" {
                self.go("Home");
                return;
            }
            if matches!(s(&msg, "status"), "choices" | "expired") {
                self.world_status(&msg);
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
        if w.world.is_some() || action == "a:wizard-world" {
            self.world_action(action);
            return;
        }
        if action == "a:wizard-verified-template"
            || action.starts_with("a:wizard-monster:verified:")
        {
            return;
        }
        let step = w.step;
        let selected = w.selected();
        let base = &w.data["revision"];
        let configured = !s(&w.data, "system").is_empty();
        self.notice.clear();
        match action {
            a if a.starts_with("a:wizard-cat-") => self.catalogue_action(a),
            a if w.data["system"] == "pf2e" && a.starts_with("a:wizard-monster:") => {
                self.monster_action(a.trim_start_matches("a:wizard-monster:"))
            }
            a if a.starts_with("a:wizard-art-") => self.artwork_action(a),
            a if a.starts_with("a:wizard-rules-") => self.rule_action(a),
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
            "a:wizard-up" if step == Step::List => {
                self.accounts.wizard.folder = w
                    .folder
                    .rsplit_once('/')
                    .map_or("", |(parent, _)| parent)
                    .to_owned();
            }
            a if step == Step::List && a.starts_with("a:wizard-folder:") => {
                if let Ok(i) = a.trim_start_matches("a:wizard-folder:").parse::<usize>()
                    && let Some(child) = w.library().folders.keys().nth(i)
                {
                    self.accounts.wizard.folder = if w.folder.is_empty() {
                        (*child).to_string()
                    } else {
                        format!("{}/{child}", w.folder)
                    };
                }
            }
            a if step == Step::List && a.starts_with("a:wizard-filter:") => {
                let filter = a.trim_start_matches("a:wizard-filter:");
                if matches!(filter, "" | "draft" | "saved") {
                    filter.clone_into(&mut self.accounts.wizard.filter);
                }
            }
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
                let open = w.foundry() && !w.connected();
                self.accounts.wizard.step = Step::Templates;
                self.set("wizard-pack-kind", "monster");
                if open {
                    self.catalogue_action("a:wizard-cat-open");
                }
            }
            a if step == Step::Templates => self.template_action(a),
            a if step == Step::List && configured && a.starts_with("a:wizard-new:") => {
                self.library_edit(a.trim_start_matches("a:wizard-new:"), &Value::Null);
            }
            a if step == Step::List && a.starts_with("a:wizard-view:") => {
                if let Ok(index) = a.trim_start_matches("a:wizard-view:").parse::<usize>()
                    && index < w.drafts().len()
                {
                    self.accounts.wizard.selected = Some(index);
                    self.accounts.wizard.step = Step::Review;
                }
            }
            "a:wizard-notices" => self.accounts.wizard.show_notices = !w.show_notices,
            "a:wizard-edit" if step == Step::Review => {
                let draft = selected["draft"].clone();
                self.library_edit(s(&draft, "kind"), &draft);
            }
            "a:wizard-add" if step == Step::Edit && w.kind == "encounter" && w.creatures < 12 => {
                self.accounts.wizard.creatures += 1
            }
            "a:wizard-remove" if step == Step::Edit && w.kind == "encounter" && w.creatures > 1 => {
                self.wizard_seed("creature", &(w.creatures - 1).to_string(), &Value::Null);
                self.accounts.wizard.creatures -= 1
            }
            a if step == Step::Edit
                && w.data["system"] == "pf2e"
                && matches!(w.kind.as_str(), "monster" | "item")
                && a.starts_with("a:wizard-pf:") =>
            {
                self.pf_action(a.trim_start_matches("a:wizard-pf:"));
            }
            "a:wizard-party"
                if step == Step::Edit && w.kind == "encounter" && w.data["system"] == "pf2e" =>
            {
                if let Some((level, count, _)) = self.party_estimate() {
                    self.set("wizard--party_level", level.to_string());
                    self.set("wizard--party_size", count.to_string());
                }
            }
            "a:wizard-loot"
                if step == Step::Balance && w.kind == "encounter" && w.data["system"] == "pf2e" =>
            {
                if let Some(loot) = self.wizard_estimate().and_then(|e| self.wizard_loot(e.xp)) {
                    let old = self.get("wizard-description").trim_end();
                    if !old.contains(&loot) {
                        let next = if old.is_empty() {
                            loot
                        } else {
                            format!("{old}\n\n{loot}")
                        };
                        if next.chars().count() > 3000 {
                            self.notice = "Shorten the description before adding loot.".into();
                            return;
                        }
                        self.set("wizard-description", next);
                    }
                    self.accounts.wizard.step = Step::Edit;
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
            "a:wizard-draft" | "a:wizard-save" if step == Step::Edit => {
                let collection = self.get("wizard-collection").trim();
                if !quill_design::library_path::valid(collection) {
                    self.notice = "Use up to six collection names separated by /, 48 characters each and 256 bytes in total. Leave blank for the root.".into();
                    return;
                }
                if w.kind == "monster"
                    && w.data["system"] == "pf2e"
                    && let Some(first) = self.missing_descriptions().first()
                {
                    if w.parts.open != Some("actions") {
                        self.pf_action("open:actions");
                    }
                    self.notice = format!(
                        "Add a description for {first} under Actions or remove the action before saving."
                    );
                    return;
                }
                let status = if action == "a:wizard-save" {
                    "saved"
                } else {
                    "draft"
                };
                let draft = match self.wizard_draft() {
                    Ok(d) => d,
                    Err(message) => {
                        self.notice = message;
                        return;
                    }
                };
                if w.kind == "monster"
                    && w.data["system"] == "pf2e"
                    && self.monster_scope() != "campaign"
                {
                    if status == "saved" {
                        self.save_collection_monster(&draft);
                    }
                    return;
                }
                let mut body =
                    json!({"base":base,"draft":draft,"collection":collection,"status":status});
                if w.selected.is_some() {
                    body["id"] = selected["id"].clone();
                }
                self.wizard_request("a:wizard-save", "POST", "", body);
            }
            "a:wizard-sources" if step == Step::Review && !w.sources_reviewed() => {
                self.wizard_request(
                    action,
                    "POST",
                    "/sources",
                    json!({"base":base,"id":selected["id"]}),
                );
            }
            "a:wizard-destinations"
                if step == Step::Review
                    && w.sources_reviewed()
                    && w.can_export()
                    && !w.restricted() =>
            {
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
            "a:wizard-review" | "a:wizard-send"
                if matches!(
                    (action, step),
                    ("a:wizard-review", Step::Review) | ("a:wizard-send", Step::Authorise)
                ) && w.ready_to_publish(self.accounts.secure) =>
            {
                if step == Step::Authorise {
                    let key = self.get("wizard-token");
                    if key.len() != 64
                        || !key
                            .bytes()
                            .all(|v| v.is_ascii_digit() || matches!(v, b'a'..=b'f'))
                    {
                        self.notice = "Enter the separate 64-character GM library token.".into();
                        return;
                    }
                }
                let mut body = json!({"base":base,"id":selected["id"]});
                if step == Step::Review
                    && let Some(target) = w.paired_target()
                {
                    body["destination"] = target.clone();
                }
                self.wizard_request(action, "POST", "/review", body);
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
            "a:wizard-catalogue" | "a:wizard-cat-current" => self.catalogue_reply(tag, data),
            "a:wizard-art-preview" => self.preview_art(data),
            "a:wizard-rules-check" | "a:wizard-rules-submit" => {
                w.suggestion = data;
                w.step = Step::RuleReview;
            }
            "a:wizard-sources" => {
                w.sources = arr(&data, "sources").to_vec();
                if !w.sources_reviewed() {
                    w.sources.clear();
                    self.notice = "The cited sources changed. Refresh the wizard.".into();
                }
            }
            "a:wizard-review" | "a:wizard-send" => {
                // Review the exact publishable projection, and reject changes
                // to the omitted GM-only count or to the second acknowledgement.
                let mut expected = w.selected()["draft"].clone();
                if !w.restricted()
                    && let Some(sources) = w.selected().get("game_sources")
                {
                    expected["attribution"] = sources.clone();
                    if let Some(bundle) = w.notice_bundle()
                        && bundle != json!({})
                    {
                        expected["game_notices"] = bundle;
                    }
                }
                let count = arr(&expected, "preserved").len();
                if count > 0
                    && let Some(object) = expected.as_object_mut()
                {
                    object.remove("preserved");
                }
                if !w.ready_to_publish(self.accounts.secure)
                    || !w.review_art(&mut expected, &data)
                    || data["draft"] != expected
                    || (count > 0 && data["preserved_count"].as_u64() != Some(count as u64))
                    || (count == 0 && data.get("preserved_count").is_some())
                    || !s(&data, "relay_url").starts_with("https://")
                    || s(&data, "world").is_empty()
                    || (tag == "a:wizard-send" && data != w.approved)
                {
                    self.go("Home");
                    self.notice = "The draft or relay changed. Reopen the campaign wizard.".into();
                } else if tag == "a:wizard-review"
                    && (w.paired_target().is_some() || data.get("approval").is_some())
                {
                    // A scoped proof is an ephemeral transport effect, never a field,
                    // persisted draft or part of the render tree.
                    let approval = &data["approval"];
                    let target = &w.data["review_target"];
                    let wire = serde_json::from_str::<Value>(s(approval, "wire")).ok();
                    if w.step != Step::Review
                        || w.paired_target().is_none()
                        || target["relay_url"] != data["relay_url"]
                        || target["world"] != data["world"]
                        || approval["ticket"]["world"] != data["world"]
                        || wire != Some(json!({"op":"wizard","draft":expected}))
                    {
                        self.go("Home");
                        self.notice =
                            "The approved destination or creation changed. Review it again.".into();
                        return;
                    }
                    w.step = Step::Sending;
                    w.approved = json!({"draft":{"kind":expected["kind"]}});
                    self.effect(json!({"kind":"a:wizard-send","requiresRuleProfiles":quill_design::pf2e::uses_rule_profiles(&data["draft"]),"epoch":self.accounts.wizard.epoch,
                        "relay":data["relay_url"],"world":data["world"],"draft":data["draft"],"approval":approval}));
                } else if tag == "a:wizard-review" {
                    w.approved = data;
                    w.step = Step::Authorise;
                } else if w.step == Step::Authorise
                    && let Some(key) = self.fields.remove("wizard-token")
                {
                    w.step = Step::Sending;
                    self.effect(json!({"kind":"a:wizard-send","requiresRuleProfiles":quill_design::pf2e::uses_rule_profiles(&data["draft"]),"epoch":self.accounts.wizard.epoch,"relay":data["relay_url"],"world":data["world"],"draft":data["draft"],"token":key}));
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
                self.notice = "Copied to the destination campaign library.".into();
            }
            "a:wizard-world" | "a:wizard-world-start" | "a:wizard-world-use" => {
                self.world_reply(tag, &data)
            }
            "a:wizard-monsters" if w.step == Step::Monsters => {
                w.monsters.receive(data, w.kind == "encounter");
                if w.kind == "encounter"
                    && w.connected()
                    && let Some(query) = w.monsters.live_query()
                {
                    self.catalogue(catalogue::Job::Roster, query);
                }
            }
            "a:wizard-monsters" => {}
            "a:wizard-monster-saved" | "a:wizard-monster-deleted" => {
                self.wizard_list();
                self.notice = if tag == "a:wizard-monster-saved" {
                    "Monster saved to its collection."
                } else {
                    "Monster removed from its collection."
                }
                .into();
            }
            "a:wizard-find" => {
                if w.pack.remaster
                    && arr(&data, "templates")
                        .iter()
                        .any(|t| t["remaster"] != true)
                {
                    w.templates = Value::Null;
                    self.notice = "Update the server and PF2e index to filter by edition.".into();
                } else {
                    w.templates = data;
                }
            }
            "a:wizard-choices" => w.parts.packs = data,
            "a:wizard-issue" => {
                w.mcp = s(&data, "token").to_owned();
                self.fields.remove("wizard-context");
            }
            "a:wizard-revoke" => {
                w.mcp.clear();
                self.notice = "MCP key revoked.".into();
            }

            _ => {
                let saved = matches!(
                    tag,
                    "a:wizard-save" | "a:wizard-art-apply" | "a:wizard-art-pick"
                );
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
                if let Some(i) = index {
                    w.folder = s(&data["drafts"][i], "collection").to_owned();
                    w.filter.clear();
                } else if matches!(tag, "a:wizard-load" | "a:wizard-confirm") {
                    w.folder.clear();
                    w.filter.clear();
                }
                if w.data["review_target"] != data["review_target"]
                    || w.data["catalogue"] != data["catalogue"]
                    || w.data["system"] != data["system"]
                {
                    w.live = Default::default();
                }
                w.data = data;
                self.wizard_list();
                if let Some(index) = index {
                    self.accounts.wizard.selected = Some(index);
                    self.accounts.wizard.step = Step::Review;
                }
                if saved {
                    self.notice = if tag == "a:wizard-art-pick" {
                        "Artwork saved to the campaign library."
                    } else if tag == "a:wizard-art-apply" {
                        "Artwork removed."
                    } else if self.accounts.wizard.selected()["status"] == "saved" {
                        "Saved to the campaign library."
                    } else {
                        "Draft saved in the campaign library."
                    }
                    .into();
                }
            }
        }
    }
    pub(super) fn wizard_error(&mut self, tag: &str, status: u16, message: &str) {
        if !self.wizard_active() || self.accounts.wizard.pending != tag {
            return;
        }
        self.accounts.wizard.pending.clear();
        if tag.starts_with("a:wizard-cat") {
            self.accounts.wizard.reset_live();
        }
        if tag == "a:wizard-art-apply" {
            self.accounts.wizard.step = Step::Review;
        }
        if tag.starts_with("a:wizard-world") {
            self.end_world();
        }
        self.accounts.wizard.sources.clear();
        self.fields.remove("wizard-token");
        if tag == "a:wizard-load"
            || (tag.starts_with("a:wizard-art-") && status == 409)
            || tag == "a:wizard-transfer"
            || status == 403
            || (tag.starts_with("a:wizard-rules-") && status == 409)
        {
            self.go("Home");
        }
        self.notice = if tag == "a:wizard-choices" && status != 403 {
            "Pack search unavailable. You can still add a custom component."
        } else if tag == "a:wizard-find" {
            "No templates available. Start a manual draft instead."
        } else {
            message
        }
        .into();
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod workspace_tests;
