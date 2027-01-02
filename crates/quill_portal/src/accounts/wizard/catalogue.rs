//! Shared, transient provider state. A relay response is never used until
//! the original campaign and destination pass a second server check.
use super::*;
use quill_design::{Glyph, pf2e_catalogue, pf2e_editor::sections};

#[derive(Default)]
pub(super) struct Live {
    operator: Option<bool>,
    lease: String,
    count: u64,
    #[cfg(not(target_arch = "wasm32"))]
    legacy_deadline: Option<std::time::SystemTime>,
    job: Option<Job>,
    answer: Value,
}
pub(super) enum Job {
    Open,
    Close,
    UseTemplate,
    UseRoster(String),
    Templates,
    Template(usize),
    Components(String),
    Component(String, Value),
    Roster,
}

impl Wizard {
    fn live_available(&self) -> bool {
        // A campaign GM may draft without owning this campaign. The server
        // provides the owner's scope after checking the paired GM destination.
        let source = &self.data["catalogue"];
        source["available"] == true
            && s(source, "source").starts_with("foundry:")
            && self.paired_target().is_some()
    }

    pub(super) fn foundry(&self) -> bool {
        self.live_available()
            && !self
                .live
                .operator
                .unwrap_or_else(|| self.data["catalogue"]["preferred"] != "foundry")
    }
    pub(super) fn connected(&self) -> bool {
        self.foundry() && !self.live.lease.is_empty()
    }
    pub(super) fn uses_foundry(&self) -> bool {
        self.restricted() || self.source_ids.iter().any(|s| s.starts_with("foundry:"))
    }
    pub(super) fn restricted(&self) -> bool {
        arr(self.selected(), "game_sources")
            .iter()
            .any(|v| v["license"] == "Foundry")
    }
    pub(super) fn reset_live(&mut self) {
        self.live = Live {
            operator: self.live.operator,
            ..Default::default()
        };
        self.parts.packs = Value::Null;
        self.templates = Value::Null;
        self.pack.selected = None;
        self.monsters.results = Value::Null;
    }
    pub(super) fn source_controls(&self, rows: &mut Vec<Node>) {
        if self.data["system"] != "pf2e" || !self.data["catalogue"].is_object() {
            return;
        }
        if !self.live_available() {
            return;
        }
        let mut controls = vec![];
        if self.connected() {
            let label = if self.live.count == 1 {
                "Foundry · 1 source".into()
            } else {
                format!("Foundry · {} sources", self.live.count)
            };
            controls.push(text("strong", label));
            controls.push(
                command("Disconnect catalogue", "a:wizard-cat-close").glyph(Glyph::Back.path()),
            );
        } else {
            controls.push(
                command("Open Foundry catalogue", "a:wizard-cat-open").glyph(Glyph::Book.path()),
            );
            if self.foundry() {
                controls.push(command("Use operator index", "a:wizard-cat-operator"));
            }
        }
        rows.push(row(controls));
    }
}

impl App {
    pub(crate) fn expire_live_catalogue(&mut self, lease: &str) -> bool {
        let w = &mut self.accounts.wizard;
        if !w.connected() {
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        let expired = lease.is_empty()
            && w.live
                .legacy_deadline
                .is_some_and(|t| t <= std::time::SystemTime::now());
        #[cfg(target_arch = "wasm32")]
        let expired = false;
        if expired || lease == w.live.lease {
            if w.pending.starts_with("a:wizard-cat") {
                w.pending.clear();
            }
            w.reset_live();
            self.notice = "Foundry catalogue expired. Reconnect to browse again.".into();
            return true;
        }
        false
    }

    pub(super) fn catalogue_action(&mut self, action: &str) {
        let w = &mut self.accounts.wizard;
        if !matches!(
            w.step,
            Step::List | Step::Templates | Step::Monsters | Step::Edit
        ) || w.data["system"] != "pf2e"
        {
            return;
        }
        match action {
            "a:wizard-cat-open" if !w.connected() && w.live_available() => {
                w.reset_live();
                w.live.operator = Some(false);
                self.catalogue(Job::Open, json!({"op":"open"}))
            }
            "a:wizard-cat-close" if w.connected() => {
                self.catalogue(Job::Close, json!({"op":"close"}))
            }
            "a:wizard-cat-operator" if !w.connected() && w.foundry() => {
                w.reset_live();
                w.live.operator = Some(true);
            }
            _ => {}
        }
    }
    pub(super) fn catalogue(&mut self, job: Job, mut query: Value) {
        let w = &mut self.accounts.wizard;
        if !w.foundry()
            || w.paired_target().is_none()
            || (!matches!(job, Job::Open) && !w.connected())
        {
            self.notice = "Connect Foundry to browse the shared sources.".into();
            return;
        }
        if !matches!(job, Job::Open) {
            query["lease"] = json!(w.live.lease);
        }
        w.live.job = Some(job);
        let body = json!({"base":w.data["revision"],"destination":w.data["review_target"],"request":query});
        self.wizard_request("a:wizard-catalogue", "POST", "/catalogue", body);
    }

    pub(super) fn catalogue_reply(&mut self, tag: &str, data: Value) {
        let w = &mut self.accounts.wizard;
        if tag == "a:wizard-catalogue" && data.is_object() && data["unavailable"] != true {
            w.live.answer = data;
            let body = json!({"base":w.data["revision"],"destination":w.data["review_target"],"request":{"op":"check"}});
            self.wizard_request("a:wizard-cat-current", "POST", "/catalogue", body);
            return;
        }
        if data["current"] != true || !self.apply_selection() {
            self.accounts.wizard.reset_live();
            self.notice =
                "Foundry catalogue unavailable or changed. Check the active GM and reconnect."
                    .into();
        }
    }
    fn apply_selection(&mut self) -> bool {
        let w = &mut self.accounts.wizard;
        let Some(job) = w.live.job.take() else {
            return false;
        };
        let mut data = w.live.answer.take();
        let prefix = s(&w.data["catalogue"], "source");
        if !prefix.starts_with("foundry:") {
            return false;
        }
        if let Some(list) = data["templates"].as_array_mut() {
            if list.len() > 20 {
                return false;
            }
            for t in list {
                let book = s(t, "publication");
                if book.is_empty()
                    || book.len() > 640
                    || !t["handle"].is_u64()
                    || !t["version"].is_u64()
                    || s(t, "title").is_empty()
                    || s(t, "title").chars().count() > 80
                    || !t["draft"].is_null()
                {
                    return false;
                }
                t["game_sources"] = json!([{"id":format!("{prefix}{book}")}]);
            }
        }
        match job {
            Job::Open => {
                if s(&data, "lease").len() != 36 || !data["count"].is_u64() {
                    return false;
                }
                if data["count"] == 0 {
                    w.reset_live();
                    self.notice = "No sources shared. In Foundry, open Settings → PW: Quill (Connector) → Configure Compendiums, then reconnect.".into();
                    return true;
                }
                w.live.lease = s(&data, "lease").into();
                // Only older connectors issue a catalogue deadline.
                #[cfg(not(target_arch = "wasm32"))]
                {
                    w.live.legacy_deadline = data["until"].as_u64().and_then(|ms| {
                        std::time::UNIX_EPOCH.checked_add(std::time::Duration::from_millis(ms))
                    });
                }
                w.live.count = data["count"].as_u64().unwrap_or_default();
                self.notice="Foundry connected. Selected content stays in this campaign and is excluded from AI.".into();
            }
            Job::Close => w.reset_live(),
            Job::UseTemplate if data["current"] == true => {
                self.template_action("a:wizard-verified-template")
            }
            Job::UseRoster(key) if data["current"] == true => {
                self.monster_action(&format!("verified:{key}"))
            }
            Job::UseTemplate | Job::UseRoster(_) => return false,
            Job::Templates => {
                if !data["templates"].is_array()
                    || (w.pack.remaster
                        && arr(&data, "templates")
                            .iter()
                            .any(|t| t["remaster"] != true))
                {
                    return false;
                }
                for t in data["templates"].as_array_mut().into_iter().flatten() {
                    if t["kind"] == "reference" {
                        t["summary"] =
                            json!(format!("{} · {}", s(t, "subtype"), templates::source(t)));
                    }
                }
                w.templates = data;
            }
            Job::Template(index) => {
                let Some(t) = w.templates["templates"].get_mut(index) else {
                    return false;
                };
                let Some(result) = pf2e_catalogue::project(&data["source"], fields::supported_rule)
                else {
                    self.notice =
                        "This entry uses mechanics or a price the editor cannot represent.".into();
                    return true;
                };
                if result["draft"]["name"] != t["title"] || result["draft"]["kind"] != t["kind"] {
                    return false;
                }
                t["public_descriptions"] = json!(data["public_descriptions"] == true);
                t["draft"] = result["draft"].clone();
                t["omitted"] = result["omitted"].clone();
                self.template_action(&format!("a:wizard-template:{index}"));
            }
            Job::Components(key) => {
                let entries = arr(&data, "templates");
                if entries.iter().any(|v| v["component"] != key) {
                    return false;
                }
                let choices = entries
                    .iter()
                    .map(|v| json!({"name":v["title"]}))
                    .collect::<Vec<_>>();
                w.parts.packs = json!({"choices":{(key):choices},"choice_sources":entries});
                if data["more"] == true {
                    self.notice =
                        "Showing 20 matches. Narrow the component name to see more.".into();
                }
            }
            Job::Component(key, receipt)
                if matches!(key.as_str(), "skills" | "traits" | "languages") =>
            {
                let Some(section) = sections("monster").iter().find(|s| s.key == key) else {
                    return false;
                };
                if w.parts.open != Some(section.key) || data["current"] != true {
                    return false;
                }
                let value = if section.named_only() {
                    receipt["title"].clone()
                } else {
                    json!({"name":receipt["title"]})
                };
                w.remember(Wizard::provenance(&receipt));
                self.add_part(*section, &value);
                self.fields.remove("wizard-component-choice");
            }
            Job::Component(key, receipt) => {
                let mut missing = vec![];
                let Some((group, part)) = pf2e_catalogue::component(
                    &data["source"],
                    &mut missing,
                    fields::supported_rule,
                ) else {
                    self.notice = "This component cannot be represented. Add it manually.".into();
                    return true;
                };
                if key != group || receipt["title"] != part["name"] || w.parts.open != Some(group) {
                    return false;
                }
                let Some(section) = sections("monster").iter().find(|s| s.key == group) else {
                    return false;
                };
                w.remember(Wizard::provenance(&receipt));
                self.add_part(*section, &part);
                self.fields.remove("wizard-component-choice");
                if !missing.is_empty() {
                    self.notice = format!("Check omitted mechanics · {}", missing.join(", "));
                }
            }
            Job::Roster => w.monsters.extend_live(&data),
        }
        true
    }
}
