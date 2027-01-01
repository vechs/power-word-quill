//! Manual 5e preparation. No Foundry writes, system documents or executable fields.
use super::*;

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Draft {
    Item {
        system: String,
        name: String,
        description: String,
        price_gp: u32,
        weight_lb: u32,
        rarity: String,
        attunement: String,
    },
    Monster {
        system: String,
        name: String,
        description: String,
        cr: String,
        hp: u32,
        ac: u32,
        speed: u32,
        attack: i32,
        damage: String,
    },
    Encounter {
        system: String,
        name: String,
        description: String,
        party_size: u32,
        party_level: u32,
        creatures: Vec<Creature>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Creature {
    name: String,
    cr: String,
    count: u32,
}

fn challenge(cr: &str) -> bool {
    matches!(cr, "0" | "1/8" | "1/4" | "1/2")
        || cr
            .parse::<u8>()
            .is_ok_and(|v| (1..=30).contains(&v) && v.to_string() == cr)
}

pub(super) fn validate(value: &Value) -> ApiResult<Value> {
    let valid = |system: &str, name: &str, desc: &str| {
        system == "dnd5e" && pf2e::plain(name, false) && pf2e::plain(desc, true)
    };
    let ok = match Draft::deserialize(value).map_err(|_| INVALID)? {
        Draft::Item {
            system,
            name,
            description,
            price_gp,
            weight_lb,
            rarity,
            attunement,
        } => {
            valid(&system, &name, &description)
                && price_gp <= 1_000_000
                && weight_lb <= 10_000
                && matches!(
                    rarity.as_str(),
                    "common" | "uncommon" | "rare" | "very rare" | "legendary" | "artifact"
                )
                && matches!(attunement.as_str(), "none" | "required")
        }
        Draft::Monster {
            system,
            name,
            description,
            cr,
            hp,
            ac,
            speed,
            attack,
            damage,
        } => {
            valid(&system, &name, &description)
                && challenge(&cr)
                && (1..=5000).contains(&hp)
                && (1..=50).contains(&ac)
                && speed <= 500
                && (-10..=50).contains(&attack)
                && pf2e::damage(&damage)
                && !damage.contains('-')
                && damage
                    .split_once('d')
                    .is_some_and(|(n, _)| n.parse::<u8>().is_ok_and(|n| n <= 10))
        }
        Draft::Encounter {
            system,
            name,
            description,
            party_size,
            party_level,
            creatures,
        } => {
            valid(&system, &name, &description)
                && (1..=12).contains(&party_size)
                && (1..=20).contains(&party_level)
                && (1..=12).contains(&creatures.len())
                && creatures.iter().all(|c| {
                    pf2e::plain(&c.name, false) && challenge(&c.cr) && (1..=20).contains(&c.count)
                })
        }
    };
    if !ok {
        return Err(INVALID);
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_manual_drafts_only() {
        let item = json!({"kind":"item","system":"dnd5e","name":"Lamp","description":"","price_gp":2,"weight_lb":1,"rarity":"rare","attunement":"required"});
        let monster = json!({"kind":"monster","system":"dnd5e","name":"Moth","description":"","cr":"1/8","hp":8,"ac":12,"speed":30,"attack":2,"damage":"1d4"});
        let encounter = json!({"kind":"encounter","system":"dnd5e","name":"Bridge","description":"","party_size":4,"party_level":1,"creatures":[{"name":"Moth","cr":"1/4","count":2}]});
        for mut d in [item, monster, encounter] {
            assert!(validate(&d).is_ok());
            d["description"] = json!("@UUID[Actor.Bad]");
            assert!(validate(&d).is_err());
            d["description"] = json!("");
            d["level"] = json!(1);
            assert!(validate(&d).is_err());
        }
        for bad in ["1/3", "-1", "00", "31", "9 + 1"] {
            assert!(!challenge(bad))
        }
    }
}
