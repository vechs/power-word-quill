use super::*;
mod components;
pub(super) use components::{Parts, rule_details, supported_rule};
use quill_design::pf2e_editor::{ActionPips, DAMAGE};
pub(super) enum Field {
    ActionCost,
    Number(i32, i32, i32),
    Text(&'static str),
    Description,
    Choice(&'static [&'static str]),
}
use Field::{ActionCost, Choice, Description, Number, Text};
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
            ("strike", "Strike", Text("Claw")),
            ("attack", "Attack", Number(-10, 60, 7)),
            ("damage", "Damage dice", Text("1d6+2")),
            ("damage_type", "Damage type", Choice(DAMAGE)),
            (
                "adjustment",
                "Adjustment",
                Choice(&["normal", "weak", "elite"]),
            ),
        ],
        "trait" => &[("name", "Trait", Text(""))],
        "language" => &[("name", "Language", Text(""))],
        "skill" => &[
            ("name", "Skill", Text("")),
            ("modifier", "Modifier", Number(-10, 60, 0)),
        ],
        "attack" => &[
            ("name", "Attack name", Text("")),
            ("attack", "Attack bonus", Number(-10, 60, 7)),
            ("damage", "Damage dice", Text("1d6+2")),
            ("damage_type", "Damage type", Choice(DAMAGE)),
        ],
        "equipment" | "passive" | "effect" => &[
            ("name", "Name", Text("")),
            ("description", "Description", Description),
        ],
        "FlatModifier" => &[
            (
                "selector",
                "Applies to",
                Choice(&[
                    "ac",
                    "fortitude",
                    "reflex",
                    "will",
                    "perception",
                    "attack-roll",
                    "damage",
                ]),
            ),
            (
                "type",
                "Modifier type",
                Choice(&["status", "circumstance", "item", "untyped"]),
            ),
            ("value", "Modifier", Number(-20, 20, 1)),
        ],
        "Resistance" | "Weakness" => &[
            ("type", "Damage type", Choice(DAMAGE)),
            ("value", "Amount", Number(1, 50, 1)),
        ],
        "action" => &[
            ("name", "Action name", Text("")),
            ("cost", "Action cost", ActionCost),
            ("description", "Action description", Description),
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
    fn wizard_seed(&mut self, kind: &str, prefix: &str, draft: &Value) {
        for (k, _, spec) in specs(s(&self.accounts.wizard.data, "system"), kind) {
            let value = if draft[k].is_null() {
                match spec {
                    ActionCost => "1".into(),
                    Number(_, _, d) => d.to_string(),
                    Text(d) => (*d).into(),
                    Description => String::new(),
                    Choice(c) => c[0].into(),
                }
            } else {
                val(&draft[k])
            };
            self.set(&key(prefix, k), value);
        }
    }
    pub(super) fn wizard_edit(&mut self, kind: &str, draft: &Value) {
        if !matches!(kind, "item" | "monster" | "encounter") {
            return;
        }
        self.fields.clear();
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
                            Number(min, max, _) => Node {
                                min: min.to_string(),
                                max: max.to_string(),
                                step: "1".into(),
                                ..field("number", &key, value)
                            },
                            Choice(c) => select(&key, value, options(c)),
                            Text(_) => field("textinput", &key, value),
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
            row[k] = match spec {
                ActionCost => match raw {
                    "reaction" => json!("reaction"),
                    _ => json!(
                        raw.parse::<u8>()
                            .ok()
                            .filter(|&n| raw.len() == 1 && n <= 3)
                            .ok_or("Choose an action cost.")?
                    ),
                },
                Number(min, max, _) => json!(
                    raw.parse::<i32>()
                        .ok()
                        .filter(|v| (*min..=*max).contains(v))
                        .ok_or_else(|| format!("{title} must be from {min} to {max}."))?
                ),
                Text(_) if raw.is_empty() || raw.chars().count() > 80 => {
                    return Err(format!("Use 1–80 characters for {title}."));
                }
                Description if kind == "action" && raw.is_empty() => {
                    return Err("Use 1–500 characters for each action description.".into());
                }
                Description if raw.chars().count() > 500 => {
                    return Err("Use up to 500 characters for component descriptions.".into());
                }
                Choice(c) if !c.contains(&raw) => {
                    return Err(format!("Choose a value for {title}."));
                }
                _ => json!(raw),
            };
        }
        Ok(row)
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
    rows.push(text("p", s(d, "description")).class("foundry-body"));
    rows.push(group(
        "wizard-grid",
        specs(s(d, "system"), s(d, "kind"))
            .iter()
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
