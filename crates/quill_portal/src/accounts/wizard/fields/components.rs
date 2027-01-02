//! The same controlled component forms are used for manual entries and imported
//! catalogue rows. Only fields from the allowlist make it into the saved draft.
mod nested;
use super::*;
use quill_design::pf2e_editor::ATTACK_LIMIT;
use quill_design::{
    Glyph,
    pf2e::{profile_rule, rule_profile},
    pf2e_editor::{RULE_LIMIT, RULE_PROFILES, RULES, Section, sections},
};

#[derive(Default)]
pub(in super::super) struct Parts {
    pub(in super::super) open: Option<&'static str>,
    primary: bool,
    nested: std::collections::BTreeMap<String, Vec<String>>,
    rows: Vec<Part>,
    item_rules: Vec<Rule>,
    next: usize,
    filter: Option<String>,
    pub(in super::super) packs: Value,
}

struct Part {
    inert: Option<Value>,
    section: Section,
    prefix: String,
    rules: Vec<Rule>,
}

struct Rule {
    kind: &'static str,
    prefix: String,
}

impl Parts {
    fn attacks(&self) -> usize {
        usize::from(self.primary)
            + self
                .rows
                .iter()
                .filter(|p| p.section.key == "attacks")
                .count()
    }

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
    if rule_profile(v).is_some() {
        return true;
    }
    let kind = s(v, "key");
    let spec = specs("pf2e", kind);
    RULES.iter().any(|(key, _)| *key == kind)
        && v.as_object().is_some_and(|o| {
            o.keys()
                .all(|k| k == "key" || spec.iter().any(|(name, _, _)| k == name))
        })
        && spec.iter().all(|(key, _, field)| match field {
            Choice(values) => values.contains(&s(v, key)),
            Text(_) if *key == "option" => valid_slug(s(v, key), true),
            Tokens if *key == "predicate" => v.get(*key).is_none_or(|p| {
                p.as_array().is_some_and(|terms| {
                    (1..=16).contains(&terms.len())
                        && terms
                            .iter()
                            .all(|t| t.as_str().is_some_and(|t| valid_slug(t, true)))
                })
            }),
            Expression(..) if v[key] == "@actor.level" => true,
            Expression(min, max) | Number(min, max, _) => v[key]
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
        if kind == "monster" {
            self.accounts.wizard.parts.primary = draft["strike"].is_string();
            self.wizard_seed("primary", "", draft);
            self.child_seed("primary", draft);
        }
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
        if parts.rows(section).count() >= section.capacity(parts.primary) {
            return;
        }
        let prefix = parts.prefix(section.field);
        parts.open = Some(section.key);
        let inert = section.key == "preserved";
        if inert && !v["data"].is_object() {
            return;
        }
        parts.rows.push(Part {
            inert: inert.then(|| v.clone()),
            section,
            prefix: prefix.clone(),
            rules: Vec::new(),
        });
        if inert {
            return;
        }
        self.wizard_seed(section.field, &prefix, v);
        self.child_seed(&prefix, v);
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
            self.add_rule(
                target,
                rule_profile(rule).unwrap_or_else(|| s(rule, "key")),
                rule,
            );
        }
    }

    fn add_rule(&mut self, target: &str, kind: &str, v: &Value) {
        let Some(kind) = RULES
            .iter()
            .map(|r| r.0)
            .chain(RULE_PROFILES.iter().map(|r| r.0))
            .find(|k| *k == kind)
        else {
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
            "strike" if w.kind == "monster" && target == "toggle" => {
                if w.parts.primary || w.parts.attacks() < ATTACK_LIMIT {
                    w.parts.primary = !w.parts.primary;
                }
            }
            "child" | "unchild" => self.child_action(op, target),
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
            "filter" | "packs"
                if active == Some(target) && section.is_some_and(Section::searchable) =>
            {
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
                if op == "packs" && self.accounts.wizard.foundry() {
                    self.catalogue(catalogue::Job::Components(target.into()),json!({"op":"search","q":query,"component":target,"kind":"reference","page":0,"remaster":false}));
                    return;
                }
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
                    && let Some((_, _, v, receipt)) = self
                        .pf_choices(section)
                        .into_iter()
                        .find(|(index, _, _, _)| index == self.get("wizard-component-choice"))
                {
                    if receipt["handle"].is_u64() {
                        let op = if matches!(target, "traits" | "languages" | "skills") {
                            "verify"
                        } else {
                            "read"
                        };
                        let query = json!({"op":op,"handle":receipt["handle"],"version":receipt["version"]});
                        self.catalogue(
                            catalogue::Job::Component(target.into(), receipt.clone()),
                            query,
                        );
                        return;
                    }
                    let sources = Wizard::provenance(receipt);
                    self.add_part(section, &v.clone());
                    self.accounts.wizard.remember(sources);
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
                if RULE_PROFILES.iter().any(|r| r.0 == rule.kind) {
                    v = profile_rule(rule.kind, &v).ok_or("Check the Rule Element settings.")?;
                } else {
                    v["key"] = json!(rule.kind);
                }
                values.push(v);
            }
            data["rules"] = Value::Array(values);
        }
        Ok(())
    }

    pub(super) fn pf_save(&self, draft: &mut Value) -> Result<(), String> {
        let w = &self.accounts.wizard;
        if w.kind == "monster" && w.parts.primary {
            self.child_save("primary", draft)?;
            let strike = self.wizard_values("primary", "")?;
            for (k, v) in strike.as_object().expect("strike fields") {
                draft[k] = v.clone();
            }
        }
        if w.kind == "item" {
            self.save_rules(draft, &w.parts.item_rules)?;
        }
        for &section in sections(&w.kind) {
            let mut entries = Vec::new();
            for part in w.parts.rows(section) {
                if let Some(value) = &part.inert {
                    entries.push(value.clone());
                    continue;
                }
                let mut row = self.wizard_values(section.field, &part.prefix)?;
                self.child_save(&part.prefix, &mut row)?;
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
        if rules
            .iter()
            .any(|rule| RULES.iter().any(|r| r.0 == rule.kind))
        {
            rows.push(caption("small","All listed roll options must match. Leave conditions blank for an unconditional rule."));
        }
        for rule in rules {
            let preset = RULE_PROFILES.iter().find(|r| r.0 == rule.kind);
            rows.push(row(vec![
                text("strong", preset.map_or(rule.kind, |r| r.1)),
                tool_icon(
                    "Remove Rule Element",
                    format!("a:wizard-pf:unrule:{owner}:{}", rule.prefix),
                    Glyph::Remove,
                ),
            ]));
            if let Some((_, _, help)) = preset {
                rows.push(caption("small", help));
            }
            if !specs("pf2e", rule.kind).is_empty() {
                rows.push(self.wizard_grid(rule.kind, &rule.prefix));
            }
        }
        if rules.len() < RULE_LIMIT {
            let add = |key: &str, label: &'static str| {
                command(label, format!("a:wizard-pf:rule:{owner}:{key}")).glyph(Glyph::Add.path())
            };
            rows.push(row(RULES
                .iter()
                .map(|(key, label)| add(key, label))
                .collect()));
            rows.push(row(RULE_PROFILES
                .iter()
                .map(|(key, label, _)| add(key, label))
                .collect()));
        }
    }

    /// Keep clicks bound to row positions in this authorised snapshot. Equal
    /// names can refer to distinct entries and should never be matched by name.
    fn pf_choices<'a>(&'a self, section: Section) -> Vec<(String, String, &'a Value, &'a Value)> {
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
                    .map(move |v| (v, s(draft, "name"), d))
            });
        let source = |data, receipts: &'a Value| {
            arr(data, section.key)
                .iter()
                .enumerate()
                .map(move |(i, v)| (v, "", &receipts[i]))
        };
        let mut collect =
            |origin: &str, iter: &mut dyn Iterator<Item = (&'a Value, &'a str, &'a Value)>| {
                let matches = iter
                    .enumerate()
                    .filter_map(|(index, (v, parent, receipt))| {
                        let name = v.as_str().unwrap_or_else(|| s(v, "name"));
                        if name.trim().is_empty()
                            || (origin != "Pack"
                                && !needle.is_empty()
                                && !name.to_lowercase().contains(needle))
                        {
                            return None;
                        }
                        let mut label = format!("{name} · {origin}");
                        if receipt["handle"].is_u64() {
                            label = format!("{name} · Foundry · {}", templates::source(receipt));
                        }
                        if !parent.is_empty() && name != parent {
                            label.push_str(&format!(" · {parent}"));
                        }
                        Some((format!("{origin}-{index}"), label, v, receipt))
                    });
                options.extend(matches.take(20));
            };
        collect("Foundry", &mut source(&w.data["choices"], &Value::Null));
        collect("Saved", &mut material);
        collect(
            "Pack",
            &mut source(&w.parts.packs["choices"], &w.parts.packs["choice_sources"]),
        );
        options
    }

    fn component_picker(&self, section: Section) -> Node {
        let w = &self.accounts.wizard;
        if !section.searchable() {
            return command("Add custom", format!("a:wizard-pf:add:{}", section.key))
                .glyph(Glyph::Add.path());
        }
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
            let valid = results.iter().any(|(key, _, _, _)| key == selected);
            let mut choices = vec![(String::new(), self.message("Choose a component").to_owned())];
            choices.extend(results.into_iter().map(|(key, label, _, _)| (key, label)));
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

    pub(in super::super) fn missing_descriptions(&self) -> Vec<String> {
        self.accounts
            .wizard
            .parts
            .rows
            .iter()
            .filter(|part| part.section.key == "actions")
            .enumerate()
            .filter(|(_, part)| {
                self.get(&key(&part.prefix, "description"))
                    .trim()
                    .is_empty()
            })
            .map(|(i, part)| {
                let name = self.get(&key(&part.prefix, "name")).trim();
                if name.is_empty() {
                    format!("Action {}", i + 1)
                } else {
                    name.to_owned()
                }
            })
            .collect()
    }

    pub(in super::super) fn casting_label(&self, label: &str, spells: usize) -> String {
        let unit = self.message(if spells == 1 { "spell" } else { "spells" });
        format!("{label} · {spells} {unit}")
    }

    pub(in super::super) fn pf_editor(&self, rows: &mut Vec<Node>) {
        let w = &self.accounts.wizard;
        if w.kind == "monster" {
            if w.parts
                .rows
                .iter()
                .filter_map(|part| part.inert.as_ref())
                .any(legacy_range)
            {
                rows.push(caption("strong", "Older pack ranges are in Preserved mechanics. Check each strike and enter its range before exporting."));
            }
            let present = w.parts.primary;
            rows.push(row(vec![
                caption("strong", "Primary strike"),
                text(
                    "small",
                    format!("{} / {ATTACK_LIMIT} attacks", w.parts.attacks()),
                ),
                tool_icon(
                    if present {
                        "Remove primary strike"
                    } else {
                        "Add primary strike"
                    },
                    "a:wizard-pf:strike:toggle",
                    if present { Glyph::Remove } else { Glyph::Add },
                )
                .disabled(!present && w.parts.attacks() >= ATTACK_LIMIT),
            ]));
            if present {
                rows.push(self.wizard_grid("primary", ""));
                self.child_form(rows, "primary");
            }
        }
        for &section in sections(&w.kind) {
            let count = w.parts.rows(section).count();
            let active = w.parts.open == Some(section.key);
            let title = self.message(if section.key == "attacks" && !w.parts.primary {
                "Attacks"
            } else {
                section.label
            });
            let mut label = format!("{title} · {count}");
            if section.key == "spellcasting" && count > 0 {
                let spells = w
                    .parts
                    .rows(section)
                    .map(|p| w.parts.children(&p.prefix).len())
                    .sum();
                label = self.casting_label(&label, spells);
            }
            rows.push(disclosure(
                label,
                &format!("a:wizard-pf:open:{}", section.key),
                active,
            ));
            if section.key == "actions" {
                let missing = self.missing_descriptions();
                if !missing.is_empty() {
                    rows.push(text(
                        "strong",
                        format!(
                            "Action descriptions needed · {} · {}",
                            missing.len(),
                            missing
                                .iter()
                                .take(3)
                                .cloned()
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    ));
                    rows.push(caption("small", "Describe each action you keep or remove it before saving. Add a trigger for reactions when known."));
                }
            }
            if !active {
                continue;
            }
            if section.key == "preserved" {
                rows.push(caption(
                    "small",
                    "Read-only GM records stay in PWQ. They are excluded from AI, MCP and Foundry.",
                ));
            } else if count < section.capacity(w.parts.primary) {
                rows.push(self.component_picker(section));
            }
            for (i, p) in w.parts.rows(section).enumerate() {
                let mut card = vec![
                    row(vec![
                        text(
                            "strong",
                            if section.key == "attacks" {
                                format!("Attack {}", i + 1 + usize::from(w.parts.primary))
                            } else {
                                format!("{} {}", self.message(section.label), i + 1)
                            },
                        ),
                        tool_icon(
                            "Remove component",
                            format!("a:wizard-pf:remove:{}", p.prefix),
                            Glyph::Remove,
                        ),
                    ]),
                    if let Some(info) = &p.inert {
                        group(
                            "stack",
                            vec![
                                text(
                                    "strong",
                                    format!("{} · {}", s(info, "name"), s(info, "kind")),
                                ),
                                text("p", info["data"].to_string()).class("foundry-body"),
                            ],
                        )
                    } else {
                        self.wizard_grid(section.field, &p.prefix)
                    },
                ];
                self.child_form(&mut card, &p.prefix);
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
        if let Some(profile) = rule_profile(rule) {
            let summary = match profile {
                "FrightfulPresence" => format!(
                    "Frightful presence · {} ft · emotion, fear, mental",
                    rule["radius"]
                ),
                "SaveResilience" => format!(
                    "Mythic resilience · {} · one degree better",
                    s(rule, "selector")
                ),
                "PhysicalResistance" => format!(
                    "Physical resistance {} · except magical bludgeoning",
                    rule["value"]
                ),
                _ => "Void healing".to_owned(),
            };
            rows.push(text("small", summary));
            continue;
        }
        let mut summary = match s(rule, "key") {
            "FlatModifier" => format!(
                "Flat modifier · {} · {} · {}",
                s(rule, "selector"),
                s(rule, "type"),
                val(&rule["value"])
            ),
            "RollOption" => format!(
                "Roll option · {} · {}",
                s(rule, "domain"),
                s(rule, "option")
            ),
            "DamageDice" => format!(
                "{}{} {} · {}",
                rule["diceNumber"],
                s(rule, "dieSize"),
                s(rule, "damageType"),
                s(rule, "selector")
            ),
            _ => format!(
                "{} · {} · {}",
                s(rule, "key"),
                s(rule, "type"),
                val(&rule["value"])
            ),
        };
        let terms = arr(rule, "predicate");
        if !terms.is_empty() {
            summary.push_str(&format!(
                " · when {}",
                terms.iter().map(val).collect::<Vec<_>>().join(" and ")
            ));
        }
        rows.push(text("small", summary));
    }
}

// An old archive has no stable strike ID. Never infer a match from a name.
fn legacy_range(record: &Value) -> bool {
    record["kind"] == "melee" && record["data"]["range"].is_object()
}

pub(super) fn details(rows: &mut Vec<Node>, draft: &Value) {
    if arr(draft, "preserved").iter().any(legacy_range) {
        rows.push(caption(
            "strong",
            "Check strike ranges in Edit. Archived ranges alone will not reach Foundry.",
        ));
    }
    rule_details(rows, draft);
    if draft["strike"].is_string() {
        nested::strike_details(rows, draft);
    }
    for &section in sections(s(draft, "kind")) {
        let entries = arr(draft, section.key);
        if entries.is_empty() {
            continue;
        }
        if section.key == "preserved" {
            rows.push(text(
                "strong",
                format!(
                    "{} preserved records stay in PWQ and are excluded from AI, MCP and Foundry.",
                    entries.len()
                ),
            ));
            continue;
        }
        rows.push(caption(
            "h3",
            if section.key == "attacks" && draft["strike"].is_null() {
                "Attacks"
            } else {
                section.label
            },
        ));
        for (index, v) in entries.iter().enumerate() {
            let name = s(v, "name");
            rows.push(if section.key == "actions" {
                action_heading(v, index)
            } else {
                text(
                    "strong",
                    match section.key {
                        "resistances" | "weaknesses" => format!("{name} · {}", v["value"]),
                        "speeds" => format!("{name} · {} ft", v["value"]),
                        "senses" => format!(
                            "{name} · {}{}",
                            s(v, "acuity"),
                            v["range"]
                                .as_u64()
                                .map(|n| format!(" · {n} ft"))
                                .unwrap_or_default()
                        ),
                        "skill_modifiers" => {
                            format!("{name} · {} · {}", v["modifier"], s(v, "condition"))
                        }
                        "skills" if v["kind"] == "lore" => {
                            format!("Lore · {name} · {}", v["modifier"])
                        }
                        "skills" => format!("{name} · {}", v["modifier"]),
                        "attacks" => format!(
                            "{name} · {:+} · {} {}",
                            v["attack"].as_i64().unwrap_or_default(),
                            s(v, "damage"),
                            s(v, "damage_type")
                        ),
                        _ => v.as_str().unwrap_or(name).into(),
                    },
                )
            });
            if section.key == "spellcasting" {
                rows.push(text(
                    "small",
                    format!(
                        "{} {} · DC {} · Attack {}",
                        s(v, "tradition"),
                        s(v, "mode"),
                        v["dc"],
                        v["attack"]
                    ),
                ));
                if !arr(v, "slots").is_empty() {
                    rows.push(text(
                        "small",
                        format!(
                            "Slots by rank · {}",
                            arr(v, "slots")
                                .iter()
                                .map(val)
                                .collect::<Vec<_>>()
                                .join(", ")
                        ),
                    ));
                }
                for spell in arr(v, "spells") {
                    rows.push(text(
                        "p",
                        format!(
                            "{} · Rank {}{}",
                            s(spell, "name"),
                            spell["rank"],
                            spell["uses"]
                                .as_u64()
                                .map(|n| format!(" × {n}"))
                                .unwrap_or_default()
                        ),
                    ));
                }
            }
            if section.key == "attacks" {
                nested::strike_details(rows, v);
            }
            if section.key == "actions" {
                action_context(rows, v);
            }
            if !s(v, "description").is_empty() {
                rows.push(text("p", s(v, "description")).class("foundry-body"));
            }
            rule_details(rows, v);
        }
    }
}

pub(in super::super) fn action_context(rows: &mut Vec<Node>, v: &Value) {
    for (k, title) in [("trigger", "Trigger"), ("requirements", "Requirements")] {
        if !s(v, k).is_empty() {
            rows.push(row(vec![caption("strong", title), text("p", s(v, k))]));
        }
    }
    let freq = &v["frequency"];
    if let Some(max) = freq["max"].as_u64() {
        rows.push(text("small", format!("{max} per {}", s(freq, "per"))));
    }
}
