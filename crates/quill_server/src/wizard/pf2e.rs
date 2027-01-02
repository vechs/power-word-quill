//! Pathfinder Second Edition. Derive encounter budgets from GM Core pp. 75–76.
//! A draft is inert, bounded data. It never contains raw Foundry documents.
use super::*;
#[path = "../../../quill_design/src/pf2e.rs"]
mod combat;
pub(super) use combat::{damage, uses_rule_profiles};
pub(crate) mod mechanics;
mod monster;
mod preservation;
use mechanics::{Rule, labels, nonempty, rules};
use monster::Monster;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Draft {
    Item {
        system: String,
        name: String,
        description: String,
        level: i32,
        price_gp: i32,
        rarity: String,
        bulk: String,
        #[serde(default)]
        item_type: ItemType,
        #[serde(default, deserialize_with = "nonempty")]
        traits: Vec<String>,
        #[serde(default, deserialize_with = "nonempty")]
        rules: Vec<Rule>,
    },
    Monster(Box<Monster>),
    Encounter {
        system: String,
        name: String,
        description: String,
        party_level: i32,
        party_size: i32,
        creatures: Vec<Creature>,
    },
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum ItemType {
    #[default]
    Equipment,
    Treasure,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Creature {
    name: String,
    level: i32,
    count: i32,
}

// Mirror the connector's plain-text boundary, including hidden format controls,
// token-shaped strings and enrichers such as @UUID[...] or @Check [...].
pub(super) fn plain(s: &str, description: bool) -> bool {
    text(s, description, false, 80)
}

// Only the local GM connector can convert these names to Foundry UUIDs.
// Never permit inline rolls, raw enrichers or wiki tokens in names or rules.
fn prose(s: &str) -> bool {
    text(s, true, true, 80)
}

fn wiki_links(mut s: &str) -> bool {
    use unicode_properties::{
        GeneralCategoryGroup::{Letter, Mark, Number},
        UnicodeGeneralCategory,
    };
    while let Some((before, tail)) = s.split_once("[[") {
        let Some((token, after)) = tail.split_once("]]") else {
            return false;
        };
        let (name, hint) = token
            .split_once('|')
            .map_or((token, None), |(name, hint)| (name, Some(hint)));
        if before.contains("]]")
            || after.starts_with([']', '{'])
            || name.trim() != name
            || name.chars().count() > 80
            || !name.starts_with(|c: char| c.general_category_group() == Letter)
            || (name.starts_with(['D', 'd'])
                && name.as_bytes().get(1).is_some_and(u8::is_ascii_digit))
            || !name.chars().all(|c| {
                matches!(c.general_category_group(), Letter | Mark | Number)
                    || " '’‘-–—&.,:()".contains(c)
            })
            || hint.is_some_and(|kind| {
                kind.len() > 32
                    || !kind.starts_with(|c: char| c.is_ascii_alphabetic())
                    || !kind.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
        {
            return false;
        }
        s = after;
    }
    !s.contains("]]")
}

fn text(s: &str, description: bool, links: bool, label_limit: usize) -> bool {
    use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};
    let enriches = |after: &str| {
        let suffix = after.trim_start_matches(|c: char| c.is_alphanumeric() || "_.:-".contains(c));
        suffix.len() != after.len() && suffix.trim_start().starts_with('[')
    };
    s.chars().count() <= if description { 3000 } else { label_limit }
        && (description || (!s.is_empty() && s.trim() == s))
        && !s.chars().any(|c| {
            (c.is_control() && !(description && c == '\n'))
                || c.general_category() == GeneralCategory::Format
                || matches!(c, '<' | '>')
        })
        && !s.contains("{{")
        && (if links {
            wiki_links(s)
        } else {
            !s.contains("[[") && !s.contains("]]")
        })
        && !s.split('@').skip(1).any(enriches)
        && !s
            .split(|c: char| !c.is_ascii_hexdigit())
            .any(|run| run.len() >= 64)
}

fn encounter(level: i32, size: i32, creatures: &[Creature]) -> ApiResult<Value> {
    if creatures.len() > 12 || creatures.iter().any(|c| !plain(&c.name, false)) {
        return Err(INVALID);
    }
    let groups = creatures
        .iter()
        .map(|c| (c.level, c.count))
        .collect::<Vec<_>>();
    let report = combat::estimate(level, size, &groups).ok_or(INVALID)?;
    let budgets = report
        .budgets
        .into_iter()
        .map(|(name, value)| (name.to_lowercase(), json!(value)))
        .collect::<serde_json::Map<_, _>>();
    let alternatives = report.alternatives.iter().map(|change|json!({
        "group": change.group, "count":change.count,"difficulty": change.difficulty,"xp":change.xp
    })).collect::<Vec<_>>();
    Ok(
        json!({"xp":report.xp,"difficulty":report.difficulty,"budgets":budgets,
        "loot_suggestion":combat::loot(level,size,report.xp),
        "per_creature":report.per_creature,"alternatives":alternatives}),
    )
}

pub(super) fn valid_attack(value: &Value) -> bool {
    mechanics::Attack::deserialize(value).is_ok_and(|a| a.valid())
}

pub(super) fn valid_action_cost(cost: &Value) -> bool {
    cost == "reaction" || cost.as_u64().is_some_and(|n| n <= 3)
}

pub(crate) fn validate_rules(value: &Value) -> bool {
    Vec::<Rule>::deserialize(value).is_ok_and(|rows| !rows.is_empty() && rules(&rows))
}

pub(super) fn validate(value: &Value) -> ApiResult<Value> {
    validate_fields(value, false)
}

/// A template may lack source prose. An empty action description is only valid
/// while prefilling an editor, never on a save, transfer or publication.
pub(super) fn valid_template(value: &Value) -> bool {
    validate_fields(value, true).is_ok()
}

fn validate_fields(value: &Value, template: bool) -> ApiResult<Value> {
    if serde_json::to_vec(value).map_err(|_| INVALID)?.len() > 30_000 {
        return Err(INVALID);
    }
    let draft = Draft::deserialize(value).map_err(|_| INVALID)?;
    match &draft {
        Draft::Monster(_) => {}
        Draft::Item {
            system,
            name,
            description,
            ..
        }
        | Draft::Encounter {
            system,
            name,
            description,
            ..
        } => {
            if system != "pf2e" || !plain(name, false) || !prose(description) {
                return Err(INVALID);
            }
        }
    }
    match draft {
        Draft::Item {
            level,
            price_gp,
            rarity,
            bulk,
            traits,
            rules: elements,
            item_type: ItemType::Equipment | ItemType::Treasure,
            ..
        } if labels(&traits)
            && rules(&elements)
            && (0..=30).contains(&level)
            && (0..=1_000_000).contains(&price_gp)
            && matches!(rarity.as_str(), "common" | "uncommon" | "rare" | "unique")
            && matches!(bulk.as_str(), "0" | "L" | "1" | "2" | "3" | "4" | "5") =>
        {
            Ok(Value::Null)
        }
        Draft::Monster(m) => m.validate(template),
        Draft::Encounter {
            party_level,
            party_size,
            creatures,
            ..
        } => encounter(party_level, party_size, &creatures),
        _ => Err(INVALID),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires reviewed drafts from tests/server/pf2e_corpus.py"]
    fn validate_reviewed_corpus() {
        use std::io::{BufRead, BufReader};
        let root = std::path::PathBuf::from(
            std::env::var_os("QUILL_TEST_PF2E_CORPUS").expect("corpus directory"),
        );
        let input =
            BufReader::new(std::fs::File::open(root.join("reviewed.jsonl")).expect("input"));
        let mut total = 0;
        for (index, line) in input.lines().enumerate() {
            let sample: Value = serde_json::from_str(&line.expect("record")).expect("local corpus");
            assert!(
                validate_draft(&sample["entry"]["draft"]).is_ok(),
                "rejected draft {index}"
            );
            total += 1;
        }
        assert!(total > 0);
        println!("{total} reviewed NPC drafts passed server validation");
    }

    #[test]
    fn wiki_references_are_only_names_in_descriptions() {
        let text = "Uses [[Fireball|Spell]] or [[Dragon’s Breath]].";
        assert!(prose(text));
        assert!(!plain(text, false));
        assert!(!plain(text, true));
        for invalid in [
            "[[2d6]]",
            "[[d20]]",
            "[[/r 1d6]]",
            "[[Fireball|]]",
            "[[Fireball|A|B]]",
            "[[Fireball]]{x}",
            "[[[Fireball]]]",
            "[[ Fireball ]]",
            "[[Fireball",
            "[[x]] @UUID[Item.x]",
            "[[x]]]]",
            "[[a@x]]",
        ] {
            assert!(!prose(invalid), "{invalid}");
        }
    }

    #[test]
    fn equipment_requires_exact_schema_and_plain_text() {
        let item = json!({"system":"pf2e","kind":"item","name":"Lantern","level":0,"price_gp":8,"bulk":"L","rarity":"common","description":"Soft light.\nWarm glow."});
        assert!(validate_draft(&item).expect("equipment").is_null());
        let mut treasure = item.clone();
        treasure["item_type"] = json!("treasure");
        assert!(validate_draft(&treasure).is_ok());
        for (key, value) in [
            ("item_type", json!("weapon")),
            ("item_type", json!(null)),
            ("name", json!(" Lamp")),
            ("description", json!("@UUID[Item.secret]")),
            ("description", json!("@Check [type:will]")),
            ("description", json!("Hidden\u{202e}control")),
            ("description", json!("abc0".repeat(16))),
            ("description", json!("[[2d6]]")),
            ("description", json!("{{field}}")),
            ("description", json!("<script>")),
            ("name", json!("x\ty")),
            ("world", json!("other")),
            ("level", json!(31)),
            ("price_gp", json!(0.5)),
            ("description", json!(null)),
            ("bulk", json!(1)),
            ("system", json!("unknown")),
        ] {
            let mut bad = item.clone();
            bad[key] = value;
            assert!(validate_draft(&bad).is_err(), "{key}");
        }
    }
    #[test]
    fn strikes_do_not_accept_formulas() {
        for valid in ["1d4", "2d6+0", "10d12+100", "50d8-100", "999"] {
            assert!(damage(valid));
        }
        for bad in [
            "51d6",
            "0",
            "1000",
            "1d4-101",
            "0d6",
            "1d20",
            "1d6+101",
            "1d6+1d4",
            "2d6++4",
            "2d6 +2",
            "2d6+01",
            "1d6+@level",
        ] {
            assert!(!damage(bad));
        }
        let mut monster = json!({"system":"pf2e","kind":"monster","name":"Moth","description":"","level":-1,"hp":8,"ac":9,"fortitude":0,"reflex":2,"will":1,"perception":1,"speed":30,"strike":"Bite","attack":2,"damage":"1d4","damage_type":"piercing"});
        assert!(validate_draft(&monster).expect("monster").is_null());
        let action = json!({"name":"Flare","cost":2,"description":"A burst of light."});
        monster["actions"] = json!([action, action, action]);
        assert!(validate_draft(&monster).is_ok());
        monster["actions"][0]["cost"] = json!(0);
        assert!(validate_draft(&monster).is_ok());
        monster["actions"][1]["cost"] = json!("reaction");
        assert!(validate_draft(&monster).is_ok());
        for invalid in [
            json!([{"name":"Flare","cost":"0","description":"Flash"}]),
            json!([{"name":"Flare","cost":"passive","description":"Flash"}]),
            json!([{"name":"Flare","cost":-1,"description":"Flash"}]),
            json!([{"name":"Flare","cost":null,"description":"Flash"}]),
            json!([{"name":"Flare","description":"Flash"}]),
            json!(vec![action; 257]),
            json!([]),
            json!(null),
            json!([{"name":"Flare","cost":1,"description":"@UUID[Actor.secret]"}]),
            json!([{"name":"Flare","cost":4,"description":"Flash"}]),
            json!([{"name":"Flare","cost":1,"description":"Flash","rules":[]}]),
        ] {
            monster["actions"] = invalid;
            assert!(validate_draft(&monster).is_err());
        }
        monster.as_object_mut().expect("object").remove("actions");
        monster["adjustment"] = json!("elite");
        monster["skills"] = json!([{"name":"Tide Lore","modifier":170,"kind":"lore"}]);
        assert!(validate_draft(&monster).is_ok());
        for bad in [
            json!({"name":"Stealth","modifier":61}),
            json!({"name":"Tide Lore","modifier":201,"kind":"lore"}),
            json!({"name":"Tide Lore","modifier":1,"kind":null}),
            json!({"name":"Tide Lore","modifier":1,"kind":"other"}),
            json!({"name":"<bad>","modifier":1,"kind":"lore"}),
            json!({"name":"Tide Lore","modifier":1,"kind":"lore","rules":[]}),
        ] {
            monster["skills"] = json!([bad]);
            assert!(validate_draft(&monster).is_err());
        }
        monster["skills"] = json!([{"name":"Stealth","modifier":12}]);
        monster["attacks"] =
            json!([{"name":"Claw","attack":4,"damage":"1d6","damage_type":"slashing"}]);
        monster["passives"] = json!([{"name":"Ward","description":"","rules":[{"key":"Resistance","type":"cold","value":5},{"key":"FlatModifier","selector":"ac","type":"status","value":1}]}]);
        assert!(validate_draft(&monster).is_ok());
        for bad in [
            json!({"key":"Resistance","type":"cold","value":0}),
            json!({"key":"FlatModifier","selector":"ac","type":"item","value":"@actor"}),
            json!({"key":"Weakness","type":"cold","value":5,"predicate":[]}),
        ] {
            let mut altered = monster.clone();
            altered["passives"][0]["rules"][0] = bad;
            assert!(validate_draft(&altered).is_err());
        }
        monster["attack"] = json!(61);
        assert!(validate_draft(&monster).is_err());
    }

    #[test]
    fn budget_checks_each_group_and_party_adjustment() {
        let mut draft = json!({"system":"pf2e","kind":"encounter","name":"Guard","description":"","party_level":4,"party_size":4,"creatures":[{"name":"Guard","level":4,"count":2}]});
        let result = validate_draft(&draft).expect("two same-level creatures");
        assert_eq!(result["xp"], 80);
        assert_eq!(result["difficulty"], "Moderate");
        draft["party_size"] = json!(5);
        let result = validate_draft(&draft).expect("larger party");
        assert_eq!(result["budgets"]["low"], 80);
        assert_eq!(result["difficulty"], "Low");
        for level in [-1, 9, i32::MIN, i32::MAX] {
            draft["creatures"][0]["level"] = json!(level);
            assert!(validate_draft(&draft).is_err());
        }
        draft["creatures"][0]["level"] = json!(4);
        draft["creatures"][0]["id"] = json!("unsafe");
        assert!(validate_draft(&draft).is_err());
    }
}
