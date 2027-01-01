//! Whitelist only numeric, unconditional rules. Never pass through predicates,
//! arbitrary selectors, formulas, UUIDs or embedded Foundry documents.
use super::*;

#[derive(Deserialize)]
#[serde(tag = "key", deny_unknown_fields)]
pub(super) enum Rule {
    FlatModifier {
        selector: String,
        r#type: String,
        value: i32,
    },
    Resistance {
        r#type: String,
        value: i32,
    },
    Weakness {
        r#type: String,
        value: i32,
    },
}

fn physical_or_elemental(kind: &str) -> bool {
    matches!(
        kind,
        "slashing" | "piercing" | "bludgeoning" | "fire" | "cold" | "electricity"
    )
}

pub(super) fn rules(rows: &[Rule]) -> bool {
    rows.len() <= 6
        && rows.iter().all(|row| match row {
            Rule::FlatModifier {
                selector,
                r#type,
                value,
            } => {
                matches!(
                    selector.as_str(),
                    "ac" | "fortitude"
                        | "reflex"
                        | "will"
                        | "perception"
                        | "attack-roll"
                        | "damage"
                ) && matches!(
                    r#type.as_str(),
                    "status" | "circumstance" | "item" | "untyped"
                ) && (-20..=20).contains(value)
                    && *value != 0
            }
            Rule::Resistance { r#type, value } | Rule::Weakness { r#type, value } => {
                physical_or_elemental(r#type) && (1..=50).contains(value)
            }
        })
}

pub(super) fn nonempty<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    let rows = Vec::deserialize(de)?;
    if rows.is_empty() {
        return Err(serde::de::Error::custom("Omit empty lists"));
    }
    Ok(rows)
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Adjustment {
    Weak,
    #[default]
    Normal,
    Elite,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Feature {
    name: String,
    description: String,
    #[serde(default, deserialize_with = "nonempty")]
    rules: Vec<Rule>,
}
impl Feature {
    pub(super) fn valid(&self) -> bool {
        plain(&self.name, false)
            && self.description.chars().count() <= 500
            && plain(&self.description, true)
            && rules(&self.rules)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Skill {
    name: String,
    modifier: i32,
}
impl Skill {
    pub(super) fn valid(&self) -> bool {
        plain(&self.name, false) && (-10..=60).contains(&self.modifier)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attack {
    name: String,
    attack: i32,
    damage: String,
    damage_type: String,
}
impl Attack {
    pub(super) fn valid(&self) -> bool {
        plain(&self.name, false)
            && (-10..=60).contains(&self.attack)
            && damage(&self.damage)
            && physical_or_elemental(&self.damage_type)
    }
}
pub(super) fn labels(rows: &[String]) -> bool {
    rows.len() <= 16 && rows.iter().all(|s| plain(s, false))
}
