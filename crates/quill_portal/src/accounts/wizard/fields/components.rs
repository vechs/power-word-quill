//! The same controlled component forms are used for manual entries and imported
//! catalogue rows. Only fields from the allowlist make it into the saved draft.
use super::*;
use quill_design::{
    Glyph,
    pf2e_editor::{RULE_LIMIT, RULES, Section, sections},
};

#[derive(Default)]
pub(in super::super) struct Parts {
    pub(in super::super) open: Option<&'static str>,
    rows: Vec<Part>,
    item_rules: Vec<Rule>,
    next: usize,
    filter: Option<String>,
    pub(in super::super) packs: Value,
}

struct Part {
    section: Section,
    prefix: String,
    rules: Vec<Rule>,
}

struct Rule {
    kind: &'static str,
    prefix: String,
}

impl Parts {
    fn rows(&self, section: Section) -> impl Iterator<Item = &Part> {
        self.rows.iter().filter(move |p| p.section == section)
    }
    fn rules_mut(&mut self, target: &str) -> Option<&mut Vec<Rule>> {
        if target == "item" {
            Some(&mut self.item_rules)
        } else {
            self.rows
                .iter_mut()
                .find(|p| {
                    p.prefix == target && p.section.automated() && Some(p.section.key) == self.open
                })
                .map(|p| &mut p.rules)
        }
    }
    // Stable field handles keep unsaved edits attached to the same row when a
    // sibling is removed. Never derive an action from imported text or an ID.
    fn prefix(&mut self, kind: &str) -> String {
        let prefix = format!("{kind}-{}", self.next);
        self.next += 1;
        prefix
    }
}

pub(in super::super) fn supported_rule(v: &Value) -> bool {
    let kind = s(v, "key");
    let spec = specs("pf2e", kind);
    RULES.iter().any(|(key, _)| *key == kind)
        && v.as_object().is_some_and(|o| o.len() == 1 + spec.len())
        && spec.iter().all(|(key, _, field)| match field {
            Choice(values) => values.contains(&s(v, key)),
            Number(min, max, _) => v[key]
                .as_i64()
                .is_some_and(|n| n != 0 && (i64::from(*min)..=i64::from(*max)).contains(&n)),
            _ => false,
        })
}

impl App {
    pub(crate) fn native_component_query(&self) -> Option<(&'static str, &str)> {
        let w = &self.accounts.wizard;
        (self.wizard_active() && w.step == Step::Edit && w.data["system"] == "pf2e")
            .then_some((w.parts.open?, w.parts.filter.as_deref().unwrap_or_default()))
    }
    pub(crate) fn native_component_labels(&mut self, labels: Value) {
        let data = &mut self.accounts.wizard.data;
        if data.is_object() && data["choices"] != labels {
            if self
                .fields
                .get("wizard-component-choice")
                .is_some_and(|s| s.starts_with("Foundry-"))
            {
                self.fields.remove("wizard-component-choice");
            }
            data["choices"] = labels;
        }
    }

    pub(super) fn pf_seed(&mut self, kind: &str, draft: &Value) {
        self.accounts.wizard.parts = Parts::default();
        if kind == "item" {
            self.seed_rules("item", draft);
        }
        for &section in sections(kind) {
            for v in arr(draft, section.key).iter().take(section.limit) {
                self.add_part(section, v);
            }
        }
        self.accounts.wizard.parts.open = None;
    }

    pub(in super::super) fn add_part(&mut self, section: Section, v: &Value) {
        let parts = &mut self.accounts.wizard.parts;
        if parts.rows(section).count() >= section.limit {
            return;
        }
        let prefix = parts.prefix(section.field);
        parts.open = Some(section.key);
        parts.rows.push(Part {
            section,
            prefix: prefix.clone(),
            rules: Vec::new(),
        });
        self.wizard_seed(section.field, &prefix, v);
        // A name-only match carries no numeric mechanics. In particular, do
        // not silently treat a reaction or free action as a one-action ability.
        if !v.is_null() {
            for (k, _, field) in specs("pf2e", section.field) {
                if matches!(field, ActionCost | Number(_, _, _) | Text(_))
                    && v[k].is_null()
                    && *k != "name"
                {
                    self.set(&key(&prefix, k), "");
                }
            }
        }
        if let Some(name) = v.as_str() {
            self.set(&key(&prefix, "name"), name);
        }
        if section.automated() {
            self.seed_rules(&prefix, v);
        }
    }

    fn seed_rules(&mut self, target: &str, v: &Value) {
        let rules = arr(v, "rules");
        // Discard an entire unsupported rule set. Removing an individual
        // predicate or trigger can turn situational bonuses into permanent ones.
        if rules.len() > RULE_LIMIT || !rules.iter().all(supported_rule) {
            self.notice =
                "Skipped unsupported automation. Review the component before saving.".into();
            return;
        }
        for rule in rules {
            self.add_rule(target, s(rule, "key"), rule);
        }
    }

    fn add_rule(&mut self, target: &str, kind: &str, v: &Value) {
        let Some(&(kind, _)) = RULES.iter().find(|(k, _)| *k == kind) else {
            return;
        };
        let parts = &mut self.accounts.wizard.parts;
        let prefix = parts.prefix("rule");
        if let Some(rules) = parts.rules_mut(target)
            && rules.len() < RULE_LIMIT
        {
            rules.push(Rule {
                kind,
                prefix: prefix.clone(),
            });
            self.wizard_seed(kind, &prefix, v);
        }
    }

    pub(in super::super) fn pf_action(&mut self, a: &str) {
        let w = &mut self.accounts.wizard;
        let Some((op, target)) = a.split_once(':') else {
            return;
        };
        let section = sections(&w.kind)
            .iter()
            .find(|section| section.key == target)
            .copied();
        let active = w.parts.open;
        match op {
            "open" if section.is_some() => {
                w.parts.filter = None;
                w.parts.packs = Value::Null;
                self.fields.remove("wizard-component-query");
                self.fields.remove("wizard-component-choice");
                w.parts.open = if active == Some(target) {
                    None
                } else {
                    section.map(|s| s.key)
                }
            }
            "filter" | "packs" if active == Some(target) => {
                let query = self.get("wizard-component-query").trim().to_owned();
                if query.len() > 150 || query.chars().count() > 80 {
                    self.notice =
                        "Use up to 80 characters and 150 bytes for the component search.".into();
                    return;
                }
                let parts = &mut self.accounts.wizard.parts;
                parts.filter = Some(query.to_lowercase());
                parts.packs = Value::Null;
                self.fields.remove("wizard-component-choice");
                if op == "packs" {
                    self.wizard_request(
                        "a:wizard-choices",
                        "GET",
                        &format!("/choices?kind={target}&q={}", pack_query(&query)),
                        Value::Null,
                    );
                }
            }
            "pick" if active == Some(target) => {
                if let Some(section) = section
                    && let Some((_, _, v)) = self
                        .pf_choices(section)
                        .into_iter()
                        .find(|(index, _, _)| index == self.get("wizard-component-choice"))
                {
                    self.add_part(section, &v.clone());
                    self.fields.remove("wizard-component-choice");
                }
            }
            "add" if active == Some(target) => {
                if let Some(section) = section {
                    self.add_part(section, &Value::Null);
                }
            }
            "remove" => w
                .parts
                .rows
                .retain(|p| p.prefix != target || Some(p.section.key) != active),
            "rule" | "unrule" => {
                let Some((owner, detail)) = target.split_once(':') else {
                    return;
                };
                if owner == "item" && w.kind != "item" {
                    return;
                }
                if op == "rule" {
                    self.add_rule(owner, detail, &Value::Null);
                } else if let Some(rules) = w.parts.rules_mut(owner) {
                    rules.retain(|r| r.prefix != detail);
                }
            }
            _ => (),
        }
    }

    fn save_rules(&self, data: &mut Value, rules: &[Rule]) -> Result<(), String> {
        if !rules.is_empty() {
            let mut values = Vec::new();
            for rule in rules {
                let mut v = self.wizard_values(rule.kind, &rule.prefix)?;
                if v["value"] == 0 {
                    return Err("A flat modifier must be positive or negative.".into());
                }
                v["key"] = json!(rule.kind);
                values.push(v);
            }
            data["rules"] = Value::Array(values);
        }
        Ok(())
    }

    pub(super) fn pf_save(&self, draft: &mut Value) -> Result<(), String> {
        let w = &self.accounts.wizard;
        if w.kind == "item" {
            self.save_rules(draft, &w.parts.item_rules)?;
        }
        for &section in sections(&w.kind) {
            let mut entries = Vec::new();
            for part in w.parts.rows(section) {
                let mut row = self.wizard_values(section.field, &part.prefix)?;
                self.save_rules(&mut row, &part.rules)?;
                entries.push(if section.named_only() {
                    row["name"].take()
                } else {
                    row
                });
            }
            if !entries.is_empty() {
                draft[section.key] = Value::Array(entries);
            }
        }
        Ok(())
    }

    fn rule_form(&self, rows: &mut Vec<Node>, owner: &str, rules: &[Rule]) {
        rows.push(caption("strong", "Rule Elements"));
        for rule in rules {
            rows.push(row(vec![
                text("strong", rule.kind),
                tool_icon(
                    "Remove Rule Element",
                    format!("a:wizard-pf:unrule:{owner}:{}", rule.prefix),
                    Glyph::Remove,
                ),
            ]));
            rows.push(self.wizard_grid(rule.kind, &rule.prefix));
        }
        if rules.len() < RULE_LIMIT {
            rows.push(row(RULES
                .iter()
                .map(|(key, label)| {
                    command(label, format!("a:wizard-pf:rule:{owner}:{key}"))
                        .glyph(Glyph::Add.path())
                })
                .collect()));
        }
    }

    /// Keep clicks bound to row positions in this authorised snapshot. Equal
    /// names can refer to distinct entries and should never be matched by name.
    fn pf_choices<'a>(&'a self, section: Section) -> Vec<(String, String, &'a Value)> {
        let w = &self.accounts.wizard;
        let needle = w.parts.filter.as_deref().unwrap_or_default();
        let mut options = Vec::new();
        let mut material = w
            .drafts()
            .iter()
            .filter(|d| d["status"] == "saved" && d["draft"]["system"] == "pf2e")
            .flat_map(|d| {
                let draft = &d["draft"];
                let own = (section.key == "items" && draft["kind"] == "item").then_some(draft);
                own.into_iter()
                    .chain(arr(draft, section.key))
                    .map(move |v| (v, s(draft, "name")))
            });
        let source = |data| arr(data, section.key).iter().map(|v| (v, ""));
        let mut collect = |origin: &str, iter: &mut dyn Iterator<Item = (&'a Value, &'a str)>| {
            let matches = iter.enumerate().filter_map(|(index, (v, parent))| {
                let name = v.as_str().unwrap_or_else(|| s(v, "name"));
                if name.trim().is_empty()
                    || (origin != "Pack"
                        && !needle.is_empty()
                        && !name.to_lowercase().contains(needle))
                {
                    return None;
                }
                let mut label = format!("{name} · {origin}");
                if !parent.is_empty() && name != parent {
                    label.push_str(&format!(" · {parent}"));
                }
                Some((format!("{origin}-{index}"), label, v))
            });
            options.extend(matches.take(20));
        };
        collect("Foundry", &mut source(&w.data["choices"]));
        collect("Saved", &mut material);
        collect("Pack", &mut source(&w.parts.packs["choices"]));
        options
    }

    fn component_picker(&self, section: Section) -> Node {
        let w = &self.accounts.wizard;
        let mut controls = Vec::new();
        let mut actions = Vec::new();
        if w.data["choices"][section.key].is_array()
            || w.drafts().iter().any(|d| d["status"] == "saved")
        {
            actions.push(
                command(
                    "Filter library",
                    format!("a:wizard-pf:filter:{}", section.key),
                )
                .glyph(Glyph::Search.path()),
            );
        }
        if self.world_section().is_some() {
            actions.push(command("Live Foundry", "a:wizard-world").glyph(Glyph::Search.path()));
        }
        actions.push(
            command("Search packs", format!("a:wizard-pf:packs:{}", section.key))
                .glyph(Glyph::Search.path()),
        );
        actions.push(
            command("Add custom", format!("a:wizard-pf:add:{}", section.key))
                .glyph(Glyph::Add.path()),
        );
        controls.push(labelled(
            "Component name",
            field(
                "textinput",
                "wizard-component-query",
                self.get("wizard-component-query"),
            ),
        ));
        controls.push(row(actions));
        let results = self.pf_choices(section);
        if !results.is_empty() {
            let selected = self.get("wizard-component-choice");
            let valid = results.iter().any(|(key, _, _)| key == selected);
            let mut choices = vec![(String::new(), self.message("Choose a component").to_owned())];
            choices.extend(results.into_iter().map(|(key, label, _)| (key, label)));
            controls.push(labelled(
                "Matching components",
                select("wizard-component-choice", selected, choices),
            ));
            controls.push(
                command("Add selected", format!("a:wizard-pf:pick:{}", section.key))
                    .glyph(Glyph::Add.path())
                    .disabled(!valid),
            );
        } else if w.parts.filter.is_some() {
            controls.push(caption(
                "small",
                "No matching components. Try another name or add a custom entry.",
            ));
        }
        group("card", controls)
    }

    pub(in super::super) fn pf_editor(&self, rows: &mut Vec<Node>) {
        let w = &self.accounts.wizard;
        for &section in sections(&w.kind) {
            let count = w.parts.rows(section).count();
            let active = w.parts.open == Some(section.key);
            rows.push(disclosure(
                format!("{} · {count}", self.message(section.label)),
                &format!("a:wizard-pf:open:{}", section.key),
                active,
            ));
            if !active {
                continue;
            }
            if count < section.limit {
                rows.push(self.component_picker(section));
            }
            for (i, p) in w.parts.rows(section).enumerate() {
                let mut card = vec![
                    row(vec![
                        text(
                            "strong",
                            format!("{} {}", self.message(section.label), i + 1),
                        ),
                        tool_icon(
                            "Remove component",
                            format!("a:wizard-pf:remove:{}", p.prefix),
                            Glyph::Remove,
                        ),
                    ]),
                    self.wizard_grid(section.field, &p.prefix),
                ];
                if section.automated() {
                    self.rule_form(&mut card, &p.prefix, &p.rules);
                }
                rows.push(group("card", card));
            }
        }
        if w.kind == "item" {
            self.rule_form(rows, "item", &w.parts.item_rules);
        }
    }
}

pub(in super::super) fn rule_details(rows: &mut Vec<Node>, data: &Value) {
    for rule in arr(data, "rules") {
        let summary = if rule["key"] == "FlatModifier" {
            format!(
                "Flat modifier · {} · {} · {}",
                s(rule, "selector"),
                s(rule, "type"),
                rule["value"]
            )
        } else {
            format!(
                "{} · {} · {}",
                s(rule, "key"),
                s(rule, "type"),
                rule["value"]
            )
        };
        rows.push(text("small", summary));
    }
}

pub(super) fn details(rows: &mut Vec<Node>, draft: &Value) {
    rule_details(rows, draft);
    for &section in sections(s(draft, "kind")) {
        let entries = arr(draft, section.key);
        if entries.is_empty() {
            continue;
        }
        rows.push(caption("h3", section.label));
        for (index, v) in entries.iter().enumerate() {
            let name = s(v, "name");
            rows.push(if section.key == "actions" {
                action_heading(v, index)
            } else {
                text(
                    "strong",
                    match section.key {
                        "skills" => format!("{name} · {}", v["modifier"]),
                        "attacks" => format!(
                            "{name} · {} · {} {}",
                            v["attack"],
                            s(v, "damage"),
                            s(v, "damage_type")
                        ),
                        _ => v.as_str().unwrap_or(name).into(),
                    },
                )
            });
            if !s(v, "description").is_empty() {
                rows.push(text("p", s(v, "description")).class("foundry-body"));
            }
            rule_details(rows, v);
        }
    }
}
