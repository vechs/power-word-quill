//! Project inert PF2e v14 source facts into the portable Campaign Wizard editor.
//! Hosts supply a single authorised selection. No UUID, URL or Foundry script
//! is needed for assembly. The ordinary draft validator still runs on save.
use crate::pf2e::*;
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}
fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn name(v: &Value) -> Option<&str> {
    bounded_name(v, 80)
}
fn bounded_name(v: &Value, limit: usize) -> Option<&str> {
    let s = v.as_str()?.trim();
    (!s.is_empty()
        && s.chars().count() <= limit
        && !s.contains(['<', '>', '{', '}', '[', ']'])
        && !s.chars().any(char::is_control))
    .then_some(s)
}
fn number(v: &Value, min: i64, max: i64) -> Option<i64> {
    v.as_i64().filter(|n| (min..=max).contains(n))
}
fn add(target: &mut Value, key: &str, value: Value, missing: &mut Vec<String>) {
    if target[key].is_null() {
        target[key] = json!([]);
    }
    let Some(rows) = target[key].as_array_mut() else {
        return;
    };
    if rows.len() >= COMPONENT_LIMIT || (key == "attacks" && rows.len() >= ATTACK_LIMIT - 1) {
        missing.push(key.to_owned());
    } else {
        rows.push(value);
    }
}
fn hit(v: &Value) -> Option<Value> {
    let raw = v["damage"].as_str()?;
    let amount = raw
        .trim()
        .replace(" +", "+")
        .replace("+ ", "+")
        .replace(" -", "-")
        .replace("- ", "-");
    if v["unsupported"] == true || !damage(&amount) || !DAMAGE.contains(&text(&v["damageType"])) {
        return None;
    }
    let mut row = json!({"damage":amount,"damage_type":v["damageType"]});
    if let Some(c) = v["condition"].as_str() {
        row["condition"] = json!(c);
    }
    if let Some(c) = v["category"].as_str() {
        if !CATEGORIES.contains(&c) {
            return None;
        }
        row["category"] = json!(c);
    }
    Some(row)
}
fn strike(v: &Value) -> Option<Value> {
    let (first, rest) = list(&v["damage"]).split_first()?;
    let mut row = hit(first)?;
    row["attack"] = json!(number(&v["attack"], -10, 60)?);
    for key in ["condition", "category"] {
        if let Some(value) = row.as_object_mut()?.remove(key) {
            row[format!("damage_{key}")] = value;
        }
    }
    if !rest.is_empty() {
        row["extra_damage"] = json!(rest.iter().map(hit).collect::<Option<Vec<_>>>()?);
    }
    if !list(&v["traits"]).is_empty() {
        row["attack_traits"] = v["traits"].clone();
    }
    if !v["range"].is_null() {
        let range = v["range"].as_object()?;
        let (k, n) = range.iter().next()?;
        if range.len() != 1 || !matches!(k.as_str(), "max" | "increment") {
            return None;
        }
        row[format!("range_{k}")] = json!(number(n, 1, i64::from(MAX_STRIKE_FEET))?);
    }
    Some(row)
}
fn rules(v: &Value, row: &mut Value, missing: &mut Vec<String>, accept: fn(&Value) -> bool) {
    let rules = list(&v["rules"]);
    if !rules.is_empty() {
        if rules.len() <= RULE_LIMIT && rules.iter().all(accept) {
            row["rules"] = json!(rules);
        } else {
            missing.push(format!("{} · rules", text(&v["name"])));
        }
    }
}
/// Translate one supported embedded or separately selected component.
/// The caller provides the same rule schema check as its manual editor.
#[must_use]
pub fn component(
    v: &Value,
    missing: &mut Vec<String>,
    accept: fn(&Value) -> bool,
) -> Option<(&'static str, Value)> {
    if v["type"] == "lore" {
        let title = bounded_name(&v["name"], 160)?;
        return Some((
            "skills",
            json!({"kind":"lore","name":title,"modifier":number(&v["modifier"],-10,200)?}),
        ));
    }
    let title = name(&v["name"])?;
    let mut row = json!({"name":title,"description":text(&v["description"])});
    let key = match text(&v["type"]) {
        "melee" => {
            row = strike(v)?;
            row["name"] = json!(title);
            return Some(("attacks", row));
        }
        "action" if v["action"] == "passive" => "passives",
        "action" => {
            row["cost"] = match text(&v["action"]) {
                "reaction" => json!("reaction"),
                "free" => json!(0),
                "action" => json!(number(&v["cost"], 1, 3)?),
                _ => return None,
            };
            if let Some(f) = v.get("frequency").filter(|f| !f.is_null()) {
                let per = match text(&f["per"]) {
                    "PT1M" => "minute",
                    "PT10M" => "10-minutes",
                    "PT1H" => "hour",
                    "P1D" => "day",
                    "P1W" => "week",
                    "P1M" => "month",
                    "P1Y" => "year",
                    s => s,
                };
                if ACTION_PERIODS.contains(&per) && number(&f["max"], 1, 100).is_some() {
                    row["frequency"] = json!({"per":per,"max":f["max"]});
                } else {
                    missing.push(format!("{title} · frequency"));
                }
            }
            "actions"
        }
        "effect" => "effects",
        "ammo" | "armor" | "backpack" | "book" | "consumable" | "equipment" | "shield"
        | "treasure" | "weapon" => "items",
        _ => return None,
    };
    rules(v, &mut row, missing, accept);
    Some((key, row))
}

fn casting(source: &Value, draft: &mut Value, missing: &mut Vec<String>) {
    let items = list(&source["items"]);
    // Rituals use an actor-level DC, independent of the other casting entries.
    let dc = number(&source["ritual_dc"], 1, 100).unwrap_or_default();
    let ritual = json!({"name":"Rituals","mode":"ritual","dc":dc,"attack":0});
    let mut assigned = vec![false; items.len()];
    for entry in items
        .iter()
        .filter(|v| v["type"] == "spellcastingEntry")
        .chain([&ritual])
    {
        let mode = text(&entry["mode"]);
        let title = text(&entry["name"]);
        if !matches!(
            mode,
            "prepared" | "innate" | "spontaneous" | "focus" | "ritual"
        ) || (mode != "ritual" && !entry["slot"].is_u64())
        {
            missing.push(title.into());
            continue;
        }
        let mut row = json!({"name":title,"mode":mode,"attack":entry["attack"],"dc":entry["dc"]});
        if mode != "ritual" {
            row["tradition"] = entry["tradition"].clone();
        }
        if entry["flexible"] == true {
            missing.push(format!("{title} · flexible casting"));
        }
        let mut slots = Vec::new();
        let mut chosen = BTreeMap::<u64, BTreeMap<i64, u64>>::new();
        for slot in list(&entry["slots"]) {
            let Some(rank) = number(&slot["rank"], 0, 10) else {
                missing.push(title.into());
                continue;
            };
            let i = rank as usize;
            if slots.len() <= i {
                slots.resize(i + 1, 0);
            }
            let capacity = number(&slot["max"], 0, 99).or_else(|| {
                let raw = slot["max"].as_str()?;
                (raw.len() <= 2 && raw.bytes().all(|b| b.is_ascii_digit()))
                    .then(|| raw.parse().ok())
                    .flatten()
            });
            if let Some(max) = capacity {
                slots[i] = max;
            } else {
                missing.push(format!("{title} · slot capacity"));
            }
            if mode == "prepared" {
                for id in list(&slot["prepared"]) {
                    if let Some(id) = id.as_u64() {
                        *chosen.entry(id).or_default().entry(rank).or_default() += 1;
                    } else {
                        missing.push(format!("{title} · unresolved slot"));
                    }
                }
            }
        }
        if !slots.is_empty() {
            row["slots"] = json!(slots);
        }
        for (index, spell) in items.iter().enumerate() {
            if spell["type"] != "spell"
                || (if spell["ritual"] == true {
                    mode != "ritual"
                } else {
                    mode == "ritual" || spell["entry"] != entry["slot"]
                })
            {
                continue;
            }
            let Some(label) = name(&spell["name"]) else {
                continue;
            };
            let prepared = spell["slot"].as_u64().and_then(|k| chosen.remove(&k));
            let mut push = |rank: i64, uses: Option<u64>| {
                let mut r = json!({"name":label,"rank":rank});
                if let Some(uses) = uses {
                    r["uses"] = json!(uses);
                }
                add(&mut row, "spells", r, missing);
                assigned[index] = true;
            };
            if let Some(prepared) = prepared {
                for (rank, n) in prepared {
                    push(rank, Some(n));
                }
            } else if let Some(rank) = number(&spell["rank"], 0, 10)
                && (spell["uses"].is_null() || number(&spell["uses"], 1, 100).is_some())
            {
                push(rank, spell["uses"].as_u64());
            }
            if spell["special"] == true {
                missing.push(format!("{label} · heightening"));
            }
        }
        if !chosen.is_empty() {
            missing.push(format!("{title} · unresolved slots"));
        }
        if mode != "ritual" || dc > 0 || row["spells"].is_array() {
            add(draft, "spellcasting", row, missing);
        }
    }
    for (v, assigned) in items.iter().zip(assigned) {
        if v["type"] == "spell" && !assigned {
            missing.push(format!("{} · spell entry", text(&v["name"])));
        }
    }
}

fn defenses(v: &Value, d: &mut Value, missing: &mut Vec<String>) {
    for key in [
        "immunities",
        "resistances",
        "weaknesses",
        "senses",
        "speeds",
    ] {
        for item in list(&v[key]) {
            let Some(kind) = name(&item["type"]) else {
                missing.push(key.to_owned());
                continue;
            };
            let mut row = json!({"name":kind});
            if key == "senses" {
                let acuity = match item["acuity"].as_str() {
                    Some(a) => a,
                    None if matches!(
                        kind,
                        "darkvision"
                            | "greater-darkvision"
                            | "low-light-vision"
                            | "see-invisibility"
                    ) =>
                    {
                        "precise"
                    }
                    None => {
                        missing.push(kind.into());
                        continue;
                    }
                };
                row["acuity"] = json!(acuity);
                if item["range"].is_i64() {
                    row["range"] = item["range"].clone();
                }
            } else if key != "immunities" {
                let max = if key == "speeds" {
                    if !matches!(kind, "fly" | "swim" | "climb" | "burrow") {
                        missing.push(kind.to_owned());
                        continue;
                    }
                    500
                } else {
                    999
                };
                let Some(amount) = number(&item["value"], 1, max) else {
                    missing.push(kind.to_owned());
                    continue;
                };
                row["value"] = json!(amount);
            }
            add(d, key, row, missing);
        }
    }
    for skill in list(&v["skills"]) {
        let Some(label) = name(&skill["name"]) else {
            continue;
        };
        add(
            d,
            "skills",
            json!({"name":label,"modifier":skill["base"]}),
            missing,
        );
        for special in list(&skill["special"]) {
            if special["conditional"] == true {
                missing.push(format!("{label} · predicate"));
            }
            if let Some(condition) = special["label"].as_str().filter(|c| !c.is_empty()) {
                add(
                    d,
                    "skill_modifiers",
                    json!({"name":label,"modifier":special["base"],"condition":condition}),
                    missing,
                );
            }
        }
    }
}

/// Return a draft with explicit omissions. Reject unrepresentable base stats
/// and currency rather than rounding a price or inventing a monster level.
#[must_use]
pub fn project(v: &Value, accept: fn(&Value) -> bool) -> Option<Value> {
    let mut missing = Vec::new();
    let mut d =
        json!({"name":name(&v["name"])?,"description":text(&v["description"]),"system":"pf2e"});
    match text(&v["type"]) {
        "equipment" => {
            let mut cp = 0;
            for (unit, n) in v["price"].as_object()? {
                cp += number(n, 0, 100_000_000)?
                    * match unit.as_str() {
                        "cp" => 1,
                        "sp" => 10,
                        "gp" => 100,
                        "pp" => 1000,
                        _ => return None,
                    };
            }
            if cp % 100 != 0 || cp > 100_000_000 {
                return None;
            }
            d["price_gp"] = json!(cp / 100);
            d["bulk"] = json!(if v["bulk"] == 0.1 {
                "L".into()
            } else {
                number(&v["bulk"], 0, 5)?.to_string()
            });
            d["level"] = json!(number(&v["level"], 0, 30)?);
            d["rarity"] = v["rarity"].clone();
            d["kind"] = json!("item");
            rules(v, &mut d, &mut missing, accept);
        }
        "npc" => {
            d["kind"] = json!("monster");
            for (key, min, max) in [
                ("level", -1, 25),
                ("hp", 1, 5000),
                ("ac", 1, 80),
                ("speed", 0, 200),
                ("perception", -10, 60),
                ("fortitude", -10, 60),
                ("reflex", -10, 60),
                ("will", -10, 60),
            ] {
                d[key] = if key == "speed" && v[key].is_null() {
                    json!(0)
                } else {
                    json!(number(&v[key], min, max)?)
                };
            }
            if matches!(text(&v["adjustment"]), "weak" | "normal" | "elite") {
                d["adjustment"] = v["adjustment"].clone();
            }
            for key in ["traits", "languages"] {
                for x in list(&v[key]) {
                    if name(x).is_some() {
                        add(&mut d, key, x.clone(), &mut missing);
                    }
                }
            }
            defenses(v, &mut d, &mut missing);
            let items = list(&v["items"]);
            casting(v, &mut d, &mut missing);
            for item in items {
                if matches!(text(&item["type"]), "spellcastingEntry" | "spell") {
                    continue;
                }
                let Some((key, mut part)) = component(item, &mut missing, accept) else {
                    missing.push(text(&item["name"]).into());
                    continue;
                };
                if key == "attacks" && d.get("strike").is_none() {
                    d["strike"] = part.as_object_mut()?.remove("name")?;
                    d.as_object_mut()?.extend(part.as_object()?.clone());
                } else {
                    add(&mut d, key, part, &mut missing);
                }
            }
        }
        _ => return None,
    }
    if d.to_string().len() > 29000 {
        return None;
    }
    Some(json!({"draft":d,"omitted":missing}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_unsupported_variants_without_blocking_the_other_components() {
        let npc = json!({
            "name":"Watcher", "type":"npc","level":2,"hp":10,"ac":14,
            "perception":5,"fortitude":3,"reflex":4,"will":5,
            "speeds":[{"type":"swim","value":10},{"type":"Paddler","value":10}],
            "weaknesses":[{"type":"fire","value":0},{"type":"cold","value":5}],
            "ritual_dc":48,
            "items":[{"type":"spell","name":"Stars","ritual":true,"rank":4,"uses":100}]
        });
        let result = project(&npc, |_| false).expect("valid base stats");
        let draft = &result["draft"];
        assert_eq!(draft["speeds"], json!([{"name":"swim","value":10}]));
        assert_eq!(draft["weaknesses"], json!([{"name":"cold","value":5}]));
        assert_eq!(result["omitted"], json!(["fire", "Paddler"]));
        assert_eq!(draft["spellcasting"][0]["dc"], 48);
        assert_eq!(draft["spellcasting"][0]["spells"][0]["uses"], 100);
    }
}
