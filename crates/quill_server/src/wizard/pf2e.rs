//! Pathfinder Second Edition. Derive encounter budgets from GM Core pp. 75–76.
//! A draft is inert, bounded data. It never contains raw Foundry documents.
use super::*;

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
    },
    Monster {
        system: String,
        name: String,
        description: String,
        level: i32,
        hp: i32,
        ac: i32,
        fortitude: i32,
        reflex: i32,
        will: i32,
        perception: i32,
        speed: i32,
        strike: String,
        attack: i32,
        damage: String,
        damage_type: String,
        #[serde(default)]
        actions: Vec<Action>,
    },
    Encounter {
        system: String,
        name: String,
        description: String,
        party_level: i32,
        party_size: i32,
        creatures: Vec<Creature>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    name: String,
    cost: i32,
    description: String,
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
    use unicode_properties::{GeneralCategory, UnicodeGeneralCategory};
    let enriches = |after: &str| {
        let suffix = after.trim_start_matches(|c: char| c.is_alphanumeric() || "_.:-".contains(c));
        suffix.len() != after.len() && suffix.trim_start().starts_with('[')
    };
    s.chars().count() <= if description { 3000 } else { 80 }
        && (description || (!s.is_empty() && s.trim() == s))
        && !s.chars().any(|c| {
            (c.is_control() && !(description && c == '\n'))
                || c.general_category() == GeneralCategory::Format
                || matches!(c, '<' | '>')
        })
        && !["[[", "]]", "{{"].iter().any(|marker| s.contains(marker))
        && !s.split('@').skip(1).any(enriches)
        && !s
            .split(|c: char| !c.is_ascii_hexdigit())
            .any(|run| run.len() >= 64)
}

pub(super) fn damage(s: &str) -> bool {
    fn decimal(raw: &str, min: u8, max: u8) -> bool {
        raw.len() <= 3
            && raw.as_bytes().iter().all(u8::is_ascii_digit)
            && !(raw.len() > 1 && raw.starts_with('0'))
            && raw.parse::<u8>().is_ok_and(|x| (min..=max).contains(&x))
    }
    let Some((n, rest)) = s.split_once('d') else {
        return false;
    };
    let die = if let Some((die, bonus)) = rest.split_once('+') {
        if !decimal(bonus, 0, 100) {
            return false;
        }
        die
    } else {
        rest
    };
    decimal(n, 1, 10) && matches!(die, "4" | "6" | "8" | "10" | "12")
}

fn encounter(level: i32, size: i32, creatures: &[Creature]) -> ApiResult<Value> {
    if !(1..=20).contains(&level)
        || !(1..=12).contains(&size)
        || !(1..=12).contains(&creatures.len())
    {
        return Err(INVALID);
    }
    let mut xp = 0;
    for c in creatures {
        if !plain(&c.name, false) || !(-1..=25).contains(&c.level) || !(1..=20).contains(&c.count) {
            return Err(INVALID);
        }
        let i = (c.level - level + 4) as usize;
        xp += c.count
            * [10, 15, 20, 30, 40, 60, 80, 120, 160]
                .get(i)
                .ok_or(INVALID)?;
    }
    let levels = [
        ("Trivial", 10 * size),
        ("Low", 60 + 20 * (size - 4)),
        ("Moderate", 20 * size),
        ("Severe", 30 * size),
        ("Extreme", 40 * size),
    ];
    let difficulty = levels
        .iter()
        .find(|(_, budget)| xp <= *budget)
        .map_or("Beyond extreme", |(name, _)| *name);
    let budgets = levels
        .into_iter()
        .map(|(name, value)| (name.to_lowercase(), json!(value)))
        .collect::<serde_json::Map<_, _>>();
    Ok(json!({"xp":xp,"difficulty":difficulty,"budgets":budgets}))
}

pub(super) fn validate(value: &Value) -> ApiResult<Value> {
    let draft = Draft::deserialize(value).map_err(|_| INVALID)?;
    match &draft {
        Draft::Item {
            system,
            name,
            description,
            ..
        }
        | Draft::Monster {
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
            if system != "pf2e" || !plain(name, false) || !plain(description, true) {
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
            item_type: ItemType::Equipment | ItemType::Treasure,
            ..
        } if (0..=30).contains(&level)
            && (0..=1_000_000).contains(&price_gp)
            && matches!(rarity.as_str(), "common" | "uncommon" | "rare" | "unique")
            && matches!(bulk.as_str(), "0" | "L" | "1" | "2" | "3" | "4" | "5") =>
        {
            Ok(Value::Null)
        }
        Draft::Monster {
            level,
            hp,
            ac,
            fortitude,
            reflex,
            will,
            perception,
            speed,
            strike,
            attack,
            damage: roll,
            damage_type,
            actions,
            ..
        } if (-1..=25).contains(&level)
            && (1..=5000).contains(&hp)
            && (1..=80).contains(&ac)
            && (0..=200).contains(&speed)
            && [fortitude, reflex, will, perception, attack]
                .into_iter()
                .all(|x| (-10..=60).contains(&x))
            && actions.len() <= 3
            && (value.get("actions").is_none() || !actions.is_empty())
            && actions.iter().all(|action| {
                plain(&action.name, false)
                    && (1..=3).contains(&action.cost)
                    && !action.description.trim().is_empty()
                    && action.description.chars().count() <= 500
                    && plain(&action.description, true)
            })
            && plain(&strike, false)
            && damage(&roll)
            && matches!(
                damage_type.as_str(),
                "slashing" | "piercing" | "bludgeoning" | "fire" | "cold" | "electricity"
            ) =>
        {
            Ok(Value::Null)
        }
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
        for valid in ["1d4", "2d6+0", "10d12+100"] {
            assert!(damage(valid));
        }
        for bad in [
            "11d6",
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
        for invalid in [
            json!([action, action, action, action]),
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
