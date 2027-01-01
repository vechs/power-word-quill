//! An explicit, one-action preview. Running the model and using its candidate
//! are independent decisions. Neither writes a creation or calls Foundry.
use super::*;
use quill_design::{Glyph, pf2e_editor::RULE_LIMIT};

impl Wizard {
    fn actions_for_review(&self) -> &[Value] {
        let entry = self.selected();
        let draft = &entry["draft"];
        if draft["system"] == "pf2e"
            && draft["kind"] == "monster"
            && entry["citation_count"].as_u64().unwrap_or_default() == 0
        {
            arr(draft, "actions")
        } else {
            &[]
        }
    }

    pub(super) fn rule_buttons(&self, rows: &mut Vec<Node>) {
        for (i, action) in self.actions_for_review().iter().enumerate() {
            rows.push(
                button(
                    format!("Suggest rules · {}", s(action, "name")),
                    format!("a:wizard-rules-open:{i}"),
                )
                .glyph(Glyph::WandMagic.path())
                .disabled(arr(action, "rules").len() >= RULE_LIMIT),
            );
        }
    }

    fn combined(&self) -> Option<Vec<Value>> {
        let run = &self.suggestion["run"];
        let action = self.actions_for_review().get(self.action_index)?;
        let mut existing = arr(action, "rules").to_vec();
        let before = existing.len();
        if run["status"] != "completed" || arr(run, "rules").len() > RULE_LIMIT {
            return None;
        }
        for rule in arr(run, "rules") {
            if !fields::supported_rule(rule) {
                return None;
            }
            if !existing.contains(rule) {
                existing.push(rule.clone());
            }
        }
        (existing.len() > before && existing.len() <= RULE_LIMIT).then_some(existing)
    }

    fn selection(&self) -> Value {
        json!({"base":self.data["revision"],"id":self.selected()["id"],"index":self.action_index})
    }
}

impl App {
    pub(crate) fn waiting_for_rules(&self) -> bool {
        let w = &self.accounts.wizard;
        self.wizard_active()
            && w.step == Step::RuleReview
            && matches!(
                w.suggestion["run"]["status"].as_str(),
                Some("queued" | "running")
            )
    }
    pub(super) fn rule_action(&mut self, action: &str) {
        let w = &self.accounts.wizard;
        if let Some(index) = action
            .strip_prefix("a:wizard-rules-open:")
            .and_then(|s| s.parse::<usize>().ok())
        {
            if w.step != Step::Review
                || w.actions_for_review()
                    .get(index)
                    .is_none_or(|a| arr(a, "rules").len() >= RULE_LIMIT)
            {
                return;
            }
            self.fields.remove("wizard-rule-model");
            let w = &mut self.accounts.wizard;
            w.action_index = index;
            w.suggestion = Value::Null;
            let selection = w.selection();
            self.wizard_request("a:wizard-rules-check", "POST", "/rules/check", selection);
            return;
        }
        if w.step != Step::RuleReview {
            return;
        }
        match action {
            "a:wizard-rules-back" => {
                self.accounts.wizard.step = Step::Review;
                self.accounts.wizard.suggestion = Value::Null;
            }
            "a:wizard-rules-check" => {
                self.wizard_request(action, "POST", "/rules/check", w.selection())
            }
            "a:wizard-rules-managed" | "a:wizard-rules-workspace"
                if !self.waiting_for_rules() && w.suggestion["run"]["status"] != "completed" =>
            {
                let location = if action == "a:wizard-rules-managed" {
                    "managed"
                } else {
                    "workspace"
                };
                if w.suggestion[location] != true {
                    return;
                }
                let mut request = json!({"selection":w.selection(),"location":location});
                let alias = self.get("wizard-rule-model");
                if location == "managed" && !alias.is_empty() {
                    if !arr(&w.suggestion, "models").iter().any(|v| v == alias) {
                        return;
                    }
                    request["model"] = json!(alias);
                }
                self.wizard_request("a:wizard-rules-submit", "POST", "/rules", request);
            }
            "a:wizard-rules-stage" => {
                if let Some(rules) = w.combined() {
                    let mut draft = w.selected()["draft"].clone();
                    draft["actions"][w.action_index]["rules"] = Value::Array(rules);
                    self.library_edit("monster", &draft);
                    self.pf_action("open:actions");
                    self.notice = "Suggestion staged. Check the action before saving.".into();
                }
            }
            _ => {}
        }
    }
    pub(super) fn rule_panel(&self, rows: &mut Vec<Node>) {
        let w = &self.accounts.wizard;
        rows.push(command("Back to entry", "a:wizard-rules-back"));
        let Some(action) = w.actions_for_review().get(w.action_index) else {
            return;
        };
        rows.push(caption("h3", "Rule Element suggestion"));
        rows.push(text(
            "strong",
            format!("{} · Cost {}", s(action, "name"), action["cost"]),
        ));
        rows.push(text("p", s(action, "description")));
        let data = &w.suggestion;
        let run = &data["run"];
        match s(run, "location") {
            "managed" => rows.push(caption("small", "Managed AI · personal allowance")),
            "workspace" => rows.push(caption("small", "Workspace worker")),
            _ => {}
        }
        if self.waiting_for_rules() {
            rows.push(row(vec![
                caption("p", "Waiting for a model response…"),
                refresh_button("Refresh", "a:wizard-rules-check"),
            ]));
            rows.push(caption(
                "small",
                "You can return to this action later. Editing the library cancels this request.",
            ));
            return;
        }
        if run["status"] == "completed" {
            if arr(run, "rules").is_empty() {
                rows.push(caption(
                    "p",
                    "No supported unconditional rule was suggested.",
                ));
            } else {
                if !arr(action, "rules").is_empty() {
                    rows.push(caption("strong", "Existing rules"));
                    fields::rule_details(rows, action);
                }
                rows.push(caption("strong", "Suggested rules"));
                fields::rule_details(rows, run);
                rows.push(caption("small","These rules apply unconditionally. Check the trigger, duration and values before saving."));
                if w.combined().is_some() {
                    rows.push(primary("Add to editor", "a:wizard-rules-stage"));
                } else {
                    rows.push(caption("small","No supported additions fit alongside the existing rules. Edit the action manually."));
                }
            }
            return;
        }
        if run.is_object() {
            rows.push(caption(
                "p",
                "No usable response. You can request another suggestion.",
            ));
        }
        rows.push(caption("small","Only this action’s name, cost and description go to the selected model. Review the text before sending."));
        if data["workspace"] == true {
            rows.push(command("Ask workspace worker", "a:wizard-rules-workspace"));
        }
        if data["managed"] == true {
            let mut choices = vec![("".into(), "Automatic".into())];
            for model in arr(data, "models").iter().filter_map(Value::as_str) {
                choices.push((model.into(), model.into()));
            }
            if choices.len() > 1 {
                rows.push(labelled(
                    "Managed model",
                    select("wizard-rule-model", self.get("wizard-rule-model"), choices),
                ));
            }
            rows.push(caption("small", "Uses your personal monthly AI allowance."));
            rows.push(primary("Ask managed AI", "a:wizard-rules-managed"));
        } else if data["workspace"] != true {
            rows.push(caption(
                "small",
                "No workspace language worker or managed allowance is available.",
            ));
        }
    }
}
