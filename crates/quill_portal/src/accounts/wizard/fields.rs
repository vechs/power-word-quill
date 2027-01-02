use super::*;
mod components;
pub(super) use components::{Parts, action_context, rule_details, supported_rule};
use quill_design::pf2e::MAX_STRIKE_FEET;
use quill_design::pf2e_editor::{ActionPips, CATEGORIES, DAMAGE};
pub(super) enum Field {
    Slots,
    Tokens,
    Expression(i32, i32),
    ActionCost,
    OptionalText(usize),
    OptionalNumber(i32, i32),
    OptionalChoice(&'static [&'static str]),
    Number(i32, i32, i32),
    Text(&'static str),
    Description,
    Choice(&'static [&'static str]),
}
use Field::{
    ActionCost, Choice, Description, Expression, Number, OptionalChoice, OptionalNumber,
    OptionalText, Slots, Text, Tokens,
};
fn valid_slug(term: &str, colon: bool) -> bool {
    quill_design::pf2e::slug(term, if colon { b":_-" } else { b"_-" })
}
pub(super) fn specs(system: &str, kind: &str) -> &'static [(&'static str, &'static str, Field)] {
    if system == "dnd5e" && kind != "encounter" {
        const CR: &[&str] = &[
            "0", "1/8", "1/4", "1/2", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10", "11",
            "12", "13", "14", "15", "16", "17", "18", "19", "20", "21", "22", "23", "24", "25",
            "26", "27", "28", "29", "30",
        ];
        return match kind {
            "item" => &[
                ("price_gp", "Price in gold", Number(0, 1_000_000, 1)),
                ("weight_lb", "Weight in pounds", Number(0, 10_000, 1)),
                (
                    "rarity",
                    "Rarity",
                    Choice(&[
                        "common",
                        "uncommon",
                        "rare",
                        "very rare",
                        "legendary",
                        "artifact",
                    ]),
                ),
                ("attunement", "Attunement", Choice(&["none", "required"])),
            ],
            "monster" => &[
                ("cr", "Challenge rating", Choice(CR)),
                ("hp", "Hit points", Number(1, 5000, 20)),
                ("ac", "Armour class", Number(1, 50, 15)),
                ("speed", "Speed in feet", Number(0, 500, 30)),
                ("attack", "Attack bonus", Number(-10, 50, 3)),
                ("damage", "Damage dice", Text("1d6+2")),
            ],
            "creature" => &[
                ("name", "Creature", Text("")),
                ("cr", "Challenge rating", Choice(CR)),
                ("count", "Count", Number(1, 20, 1)),
            ],
            _ => &[],
        };
    }
    match kind {
        "item" => &[
            ("item_type", "Item type", Choice(&["equipment", "treasure"])),
            ("level", "Level", Number(0, 30, 1)),
            ("price_gp", "Price in gold", Number(0, 1_000_000, 1)),
            (
                "rarity",
                "Rarity",
                Choice(&["common", "uncommon", "rare", "unique"]),
            ),
            ("bulk", "Bulk", Choice(&["0", "L", "1", "2", "3", "4", "5"])),
        ],
        "monster" => &[
            ("level", "Level", Number(-1, 25, 1)),
            ("hp", "Hit points", Number(1, 5000, 20)),
            ("ac", "Armour class", Number(1, 80, 15)),
            ("speed", "Speed", Number(0, 200, 25)),
            ("fortitude", "Fortitude", Number(-10, 60, 5)),
            ("reflex", "Reflex", Number(-10, 60, 5)),
            ("will", "Will", Number(-10, 60, 5)),
            ("perception", "Perception", Number(-10, 60, 5)),
            (
                "adjustment",
                "Adjustment",
                Choice(&["normal", "weak", "elite"]),
            ),
        ],
        "primary" => &[
            ("strike", "Strike", Text("Claw")),
            ("attack", "Attack", Number(-10, 60, 7)),
            ("damage", "Damage dice", Text("1d6+2")),
            ("damage_type", "Damage type", Choice(DAMAGE)),
            ("damage_category", "Category", OptionalChoice(CATEGORIES)),
            ("damage_condition", "Only when", OptionalText(160)),
            ("attack_traits", "Attack traits (comma-separated)", Tokens),
            (
                "range_increment",
                "Range increment (ft)",
                OptionalNumber(1, MAX_STRIKE_FEET),
            ),
            (
                "range_max",
                "Maximum range (ft)",
                OptionalNumber(1, MAX_STRIKE_FEET),
            ),
        ],
        "damage_row" => &[
            ("damage", "Additional damage", Text("1d6")),
            ("damage_type", "Damage type", Choice(DAMAGE)),
            ("category", "Category", OptionalChoice(CATEGORIES)),
            ("condition", "Only when", OptionalText(160)),
        ],
        "immunity" => &[("name", "Immunity", Text(""))],
        "defence" => &[
            ("name", "Type", Text("")),
            ("value", "Amount", Number(1, 999, 5)),
        ],
        "movement" => &[
            (
                "name",
                "Movement type",
                Choice(&["fly", "swim", "climb", "burrow"]),
            ),
            ("value", "Feet", Number(1, 500, 25)),
        ],
        "sense" => &[
            ("name", "Sense", Text("")),
            (
                "acuity",
                "Acuity",
                Choice(&["precise", "imprecise", "vague"]),
            ),
            ("range", "Range in feet", OptionalNumber(1, 5000)),
        ],
        "conditional" => &[
            ("name", "Skill", Text("")),
            ("modifier", "Modifier", Number(-50, 100, 0)),
            ("condition", "Applies when", OptionalText(160)),
        ],
        "casting" => &[
            ("name", "Casting entry", Text("")),
            (
                "mode",
                "Casting mode",
                Choice(&["prepared", "spontaneous", "innate", "focus", "ritual"]),
            ),
            (
                "tradition",
                "Tradition",
                OptionalChoice(&["arcane", "divine", "occult", "primal"]),
            ),
            ("dc", "Spell DC", Number(0, 100, 16)),
            ("attack", "Spell attack", Number(-10, 60, 6)),
            ("slots", "Slots by rank (0–10)", Slots),
        ],
        "spell" => &[
            ("name", "Spell name", Text("")),
            ("rank", "Rank", Number(0, 10, 1)),
            ("uses", "Uses", OptionalNumber(1, 100)),
        ],
        "trait" => &[("name", "Trait", Text(""))],
        "language" => &[("name", "Language", Text(""))],
        "skill" => &[
            ("kind", "Skill type", OptionalChoice(&["lore"])),
            ("name", "Skill", Text("")),
            ("modifier", "Modifier", Number(-10, 200, 0)),
        ],
        "attack" => &[
            ("name", "Attack name", Text("")),
            ("attack", "Attack bonus", Number(-10, 60, 7)),
            ("damage", "Damage dice", Text("1d6+2")),
            ("damage_type", "Damage type", Choice(DAMAGE)),
            ("damage_category", "Category", OptionalChoice(CATEGORIES)),
            ("damage_condition", "Only when", OptionalText(160)),
            ("attack_traits", "Attack traits (comma-separated)", Tokens),
            (
                "range_increment",
                "Range increment (ft)",
                OptionalNumber(1, MAX_STRIKE_FEET),
            ),
            (
                "range_max",
                "Maximum range (ft)",
                OptionalNumber(1, MAX_STRIKE_FEET),
            ),
        ],
        "equipment" | "passive" | "effect" => &[
            ("name", "Name", Text("")),
            ("description", "Description", Description),
        ],
        "FrightfulPresence" => &[("radius", "Radius (ft)", Number(1, 240, 60))],
        "SaveResilience" => &[(
            "selector",
            "Saving throw",
            Choice(&["will", "reflex", "fortitude"]),
        )],
        "VoidHealing" => &[],
        "PhysicalResistance" => &[("value", "Resistance", Number(1, 50, 10))],
        "FlatModifier" => &[
            (
                "selector",
                "Applies to",
                Choice(quill_design::pf2e::SELECTORS),
            ),
            (
                "type",
                "Modifier type",
                Choice(&["status", "circumstance", "item", "untyped"]),
            ),
            ("value", "Modifier or @actor.level", Expression(-20, 20)),
            ("predicate", "All conditions (comma-separated)", Tokens),
        ],
        "Resistance" | "Weakness" => &[
            (
                "type",
                "Damage type",
                Choice(quill_design::pf2e_editor::TYPED_DAMAGE),
            ),
            ("value", "Amount or @actor.level", Expression(1, 50)),
            ("predicate", "All conditions (comma-separated)", Tokens),
        ],
        "RollOption" => &[
            ("domain", "Domain", Choice(quill_design::pf2e::DOMAINS)),
            ("option", "Option", Text("")),
            ("predicate", "All conditions (comma-separated)", Tokens),
        ],
        "DamageDice" => &[
            (
                "selector",
                "Applies to",
                Choice(&["damage", "strike-damage"]),
            ),
            ("diceNumber", "Dice", Number(1, 20, 1)),
            ("dieSize", "Die", Choice(&["d4", "d6", "d8", "d10", "d12"])),
            ("damageType", "Damage type", Choice(DAMAGE)),
            ("predicate", "All conditions (comma-separated)", Tokens),
        ],
        "action" => &[
            ("name", "Action name", Text("")),
            ("cost", "Action cost", ActionCost),
            ("description", "Action description", Description),
            ("trigger", "Trigger", OptionalText(500)),
            ("requirements", "Requirements", OptionalText(500)),
            ("max", "Uses", OptionalNumber(1, 100)),
            (
                "per",
                "Reset period",
                OptionalChoice(quill_design::pf2e_editor::ACTION_PERIODS),
            ),
        ],
        "encounter" => &[
            ("party_level", "Party level", Number(1, 20, 1)),
            ("party_size", "Party size", Number(1, 12, 4)),
        ],
        "creature" => &[
            ("name", "Creature", Text("")),
            ("level", "Level", Number(-1, 25, 1)),
            ("count", "Count", Number(1, 20, 1)),
        ],
        _ => &[],
    }
}
fn val(v: &Value) -> String {
    v.as_str().map_or_else(|| v.to_string(), str::to_owned)
}
fn key(prefix: &str, k: &str) -> String {
    format!("wizard-{prefix}-{k}")
}
impl App {
    pub(super) fn wizard_seed(&mut self, kind: &str, prefix: &str, draft: &Value) {
        for (k, _, spec) in specs(s(&self.accounts.wizard.data, "system"), kind) {
            let source = if kind == "action" && matches!(*k, "max" | "per") {
                &draft["frequency"]
            } else {
                draft
            };
            let value = if source[k].is_null() {
                match spec {
                    ActionCost | Expression(..) => "1".into(),
                    Number(_, _, d) => d.to_string(),
                    Text(d) => (*d).into(),
                    Description | Slots | Tokens | OptionalText(_) | OptionalNumber(..)
                    | OptionalChoice(_) => String::new(),
                    Choice(c) => c[0].into(),
                }
            } else {
                if let Some(values) = source[k].as_array() {
                    values.iter().map(val).collect::<Vec<_>>().join(", ")
                } else {
                    val(&source[k])
                }
            };
            self.set(&key(prefix, k), value);
        }
    }
    pub(super) fn wizard_edit(&mut self, kind: &str, draft: &Value) {
        if !matches!(kind, "item" | "monster" | "encounter") {
            return;
        }
        self.fields.clear();
        self.accounts.wizard.source_ids.clear();
        self.accounts.wizard.template_origin = draft["template_origin"].clone();
        self.set("wizard-name", s(draft, "name"));
        self.set("wizard-description", s(draft, "description"));
        self.wizard_seed(kind, "", draft);
        if kind == "encounter" {
            for i in 0..12 {
                self.wizard_seed("creature", &i.to_string(), &draft["creatures"][i]);
            }
        }
        if self.accounts.wizard.data["system"] == "pf2e" {
            self.pf_seed(kind, draft);
        }
        let w = &mut self.accounts.wizard;
        w.step = Step::Edit;
        kind.clone_into(&mut w.kind);
        w.creatures = arr(draft, "creatures").len().clamp(1, 12);
    }
    pub(super) fn wizard_grid(&self, kind: &str, prefix: &str) -> Node {
        group(
            "wizard-grid",
            specs(s(&self.accounts.wizard.data, "system"), kind)
                .iter()
                .map(|(k, name, spec)| {
                    let key = key(prefix, k);
                    let value = self.get(&key);
                    labelled(
                        name,
                        match spec {
                            ActionCost => {
                                let mut choices =
                                    vec![(String::new(), "Choose action cost".to_owned())];
                                choices.extend(
                                    ActionPips::CHOICES
                                        .into_iter()
                                        .map(|(id, symbol)| (id.into(), symbol.display().2.into())),
                                );
                                let mut node = select(&key, value, choices);
                                node.options[0].disabled = true;
                                node
                            }
                            OptionalChoice(_) if kind == "skill" && *k == "kind" => select(
                                &key,
                                value,
                                vec![
                                    (String::new(), "Standard".into()),
                                    ("lore".into(), "Lore".into()),
                                ],
                            ),
                            OptionalChoice(values) => {
                                let mut choices = options(values);
                                choices.insert(0, (String::new(), "—".into()));
                                select(&key, value, choices)
                            }
                            Slots | Tokens | OptionalText(_) => field("textinput", &key, value),
                            Number(min, max, _) | OptionalNumber(min, max) => Node {
                                min: min.to_string(),
                                max: max.to_string(),
                                step: "1".into(),
                                ..field("number", &key, value)
                            },
                            Choice(c) => select(&key, value, options(c)),
                            Expression(..) | Text(_) => field("textinput", &key, value),
                            Description => field("textarea", &key, value),
                        },
                    )
                })
                .collect(),
        )
    }
    fn wizard_values(&self, kind: &str, prefix: &str) -> Result<Value, String> {
        let mut row = json!({});
        for (k, title, spec) in specs(s(&self.accounts.wizard.data, "system"), kind) {
            let raw = self.get(&key(prefix, k)).trim();
            if raw.is_empty()
                && matches!(
                    spec,
                    Slots | Tokens | OptionalText(_) | OptionalNumber(..) | OptionalChoice(_)
                )
            {
                continue;
            }
            if *k == "damage" && matches!(kind, "primary" | "attack" | "damage_row") {
                let roll = if let Some((dice, rest)) = raw.split_once(['+', '-']) {
                    format!(
                        "{}{}{}",
                        dice.trim_end(),
                        &raw[dice.len()..=dice.len()],
                        rest.trim_start()
                    )
                } else {
                    raw.to_owned()
                };
                if !quill_design::pf2e::damage(&roll) {
                    return Err("Use a flat amount or one roll such as 2d6+4. Add a damage component for another roll.".into());
                }
                row[k] = json!(roll);
                continue;
            }
            let value = match spec {
                Slots => {
                    let counts = raw.split(',')
                        .map(|s| s.trim().parse::<u8>().ok().filter(|n| *n<=99))
                        .collect::<Option<Vec<_>>>()
                    .filter(|a|a.len()<=11)
                    .ok_or(
                        "Enter up to 11 slot counts from 0 to 99, separated by commas starting at rank 0.",
                    )?;
                    json!(counts)
                }
                Tokens => {
                    let terms = raw.split(',').map(str::trim).collect::<Vec<_>>();
                    let predicate = *k == "predicate";
                    if terms.len()
                        > if predicate {
                            16
                        } else {
                            quill_design::pf2e_editor::COMPONENT_LIMIT
                        }
                        || terms.iter().any(|term| !valid_slug(term, predicate))
                    {
                        return Err(format!(
                            "Check {title}. Use lowercase identifiers separated by commas."
                        ));
                    }
                    json!(terms)
                }
                ActionCost => match raw {
                    "reaction" => json!("reaction"),
                    _ => json!(
                        raw.parse::<u8>()
                            .ok()
                            .filter(|&n| raw.len() == 1 && n <= 3)
                            .ok_or("Choose an action cost.")?
                    ),
                },
                OptionalText(limit) if raw.chars().count() > *limit => {
                    return Err(format!("Use up to {limit} characters for {title}."));
                }
                Expression(..) if raw == "@actor.level" => json!(raw),
                Text(_) if *k == "option" && !valid_slug(raw, true) => {
                    return Err("Use a lowercase roll option such as self:lit.".into());
                }
                Expression(min, max) | Number(min, max, _) | OptionalNumber(min, max) => json!(
                    raw.parse::<i32>()
                        .ok()
                        .filter(|v| (*min..=*max).contains(v))
                        .ok_or_else(|| format!("{title} must be from {min} to {max}."))?
                ),
                Text(_) if kind == "skill" && row["kind"] == "lore" => {
                    if raw.is_empty() || raw.chars().count() > 160 {
                        return Err("Use 1–160 characters for a Lore skill.".into());
                    }
                    json!(raw)
                }
                Text(_) if raw.is_empty() || raw.chars().count() > 80 => {
                    return Err(format!("Use 1–80 characters for {title}."));
                }
                Description if kind == "action" && raw.is_empty() => {
                    return Err("Use 1–500 characters for each action description.".into());
                }
                Description if raw.chars().count() > 500 => {
                    return Err("Use up to 500 characters for component descriptions.".into());
                }
                Choice(c) | OptionalChoice(c) if !c.contains(&raw) => {
                    return Err(format!("Choose a value for {title}."));
                }
                _ => json!(raw),
            };
            if kind == "action" && matches!(*k, "max" | "per") {
                row["frequency"][k] = value;
            } else {
                row[k] = value;
            }
        }
        if kind == "skill"
            && row["kind"] != "lore"
            && row["modifier"].as_i64().is_some_and(|v| v > 60)
        {
            return Err("Ordinary skill modifiers must be from -10 to 60.".into());
        }
        if row.get("range_increment").is_some() && row.get("range_max").is_some() {
            return Err(
                "Use a range increment or a maximum range, never both. Leave both blank for melee."
                    .into(),
            );
        }
        if row["frequency"].is_object()
            && (row["frequency"]["per"].is_null() || row["frequency"]["max"].is_null())
        {
            return Err(
                "Set both the number of uses and a reset period, or leave both blank.".into(),
            );
        }
        if kind == "casting" && row["mode"] != "ritual" && row["tradition"].is_null() {
            return Err("Choose a tradition for each non-ritual casting entry.".into());
        }
        if kind == "conditional" && row["condition"].is_null() {
            return Err("Specify when the conditional skill applies.".into());
        }
        Ok(row)
    }
    pub(super) fn party_estimate(&self) -> Option<(i64, usize, bool)> {
        let levels = self.accounts.wizard.data["party_levels"].as_array()?;
        if !(1..=12).contains(&levels.len()) {
            return None;
        }
        let mut sorted = levels
            .iter()
            .map(|n| n.as_i64().filter(|n| (1..=20).contains(n)))
            .collect::<Option<Vec<_>>>()?;
        sorted.sort_unstable();
        let mid = sorted.len() / 2;
        let level = (sorted[mid] + sorted[(sorted.len() - 1) / 2] + 1) / 2;
        Some((level, sorted.len(), sorted.first() != sorted.last()))
    }

    pub(super) fn wizard_loot(&self, xp: i32) -> Option<String> {
        quill_design::pf2e::loot(
            self.get("wizard--party_level").trim().parse().ok()?,
            self.get("wizard--party_size").trim().parse().ok()?,
            xp,
        )
    }

    pub(super) fn wizard_estimate(&self) -> Option<quill_design::pf2e::Estimate> {
        let groups = (0..self.accounts.wizard.creatures)
            .map(|i| {
                Some((
                    self.get(&format!("wizard-{i}-level")).trim().parse().ok()?,
                    self.get(&format!("wizard-{i}-count")).trim().parse().ok()?,
                ))
            })
            .collect::<Option<Vec<_>>>()?;
        quill_design::pf2e::estimate(
            self.get("wizard--party_level").trim().parse().ok()?,
            self.get("wizard--party_size").trim().parse().ok()?,
            &groups,
        )
    }

    pub(super) fn wizard_draft(&self) -> Result<Value, String> {
        let w = &self.accounts.wizard;
        let name = self.get("wizard-name").trim();
        let description = self.get("wizard-description").trim();
        if name.is_empty() || name.chars().count() > 80 || description.chars().count() > 3000 {
            return Err(
                "Use a name of 1–80 characters and up to 3,000 for the description.".into(),
            );
        }
        let mut draft = self.wizard_values(&w.kind, "")?;
        draft["system"] = w.data["system"].clone();
        draft["kind"] = json!(w.kind);
        draft["name"] = json!(name);
        draft["description"] = json!(description);
        if w.kind == "encounter" {
            if w.data["system"] == "pf2e" && self.wizard_estimate().is_none() {
                return Err("Use creature levels within four levels of the party.".into());
            }
            draft["creatures"] = Value::Array(
                (0..w.creatures)
                    .map(|i| self.wizard_values("creature", &i.to_string()))
                    .collect::<Result<_, _>>()?,
            );
        }
        if w.data["system"] == "pf2e" {
            self.pf_save(&mut draft)?;
            if w.kind == "monster" && w.template_origin.is_object() {
                draft["template_origin"] = w.template_origin.clone();
            }
            if w.kind == "item" && draft["item_type"] == "equipment" {
                // Older relays already accept the implicit default.
                draft
                    .as_object_mut()
                    .expect("wizard fields")
                    .remove("item_type");
            }
            if draft.to_string().len() > 30_000 {
                return Err("This creation exceeds 30,000 bytes. Shorten descriptions or remove components before saving.".into());
            }
        }
        Ok(draft)
    }
}
pub(super) fn details(rows: &mut Vec<Node>, entry: &Value) {
    let d = &entry["draft"];
    rows.push(text(
        "small",
        format!("{} · {}", s(d, "system"), s(d, "kind")),
    ));
    rows.push(text("h3", s(d, "name")));
    if let Some(name) = d["template_origin"]["name"].as_str() {
        rows.push(text("small", format!("Foundry template · {name}")));
    }
    rows.push(text("p", s(d, "description")).class("foundry-body"));
    rows.push(group(
        "wizard-grid",
        specs(s(d, "system"), s(d, "kind"))
            .iter()
            .chain(
                specs("pf2e", "primary")
                    .iter()
                    .take(4)
                    .filter(|_| d["system"] == "pf2e" && d["strike"].is_string()),
            )
            .map(|(k, title, _)| {
                group(
                    "wizard-stat",
                    vec![
                        caption("small", title),
                        text(
                            "strong",
                            if *k == "item_type" && d[k].is_null() {
                                "equipment".into()
                            } else if *k == "adjustment" && d[k].is_null() {
                                "normal".into()
                            } else {
                                val(&d[k])
                            },
                        ),
                    ],
                )
            })
            .collect(),
    ));
    if d["system"] == "pf2e" {
        components::details(rows, d);
    }
    for c in arr(d, "creatures") {
        rows.push(text(
            "p",
            if d["system"] == "dnd5e" {
                format!("{} × {} · CR {}", c["count"], s(c, "name"), s(c, "cr"))
            } else {
                format!("{} × {} · level {}", c["count"], s(c, "name"), c["level"])
            },
        ));
    }
    let balance = &entry["balance"];
    if balance.is_object() {
        rows.push(text(
            "strong",
            format!("{} XP · {}", balance["xp"], s(balance, "difficulty")),
        ));
        rows.push(text(
            "small",
            ["trivial", "low", "moderate", "severe", "extreme"]
                .map(|k| format!("{k} {}", balance["budgets"][k]))
                .join(" · "),
        ));
    }
}
