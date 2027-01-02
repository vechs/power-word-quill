//! Mechanical data is parsed, never evaluated. Permit only literal AND
//! predicates and one validated level expression shared with the relay.
pub(super) use super::combat::slug;
pub(crate) use super::combat::{
    ACTION_PERIODS as PERIODS, CATEGORIES, COMPONENT_LIMIT as MAX_COMPONENTS,
    DAMAGE as DAMAGE_TYPES, DOMAINS, MAX_STRIKE_FEET, RULE_LIMIT as MAX_RULES, SELECTORS,
};
use super::*;

// Use the same canonical forms for MCP schemas and model instructions.
// The instances contain no campaign data or user-supplied field names.
pub(crate) fn rule_profile_examples() -> [Value; 4] {
    [
        ("FrightfulPresence", json!({"radius":30})),
        ("SaveResilience", json!({"selector":"will"})),
        ("VoidHealing", json!({})),
        ("PhysicalResistance", json!({"value":5})),
    ]
    .map(|(name, fields)| combat::profile_rule(name, &fields).expect("valid static PF2e example"))
}

#[derive(Deserialize)]
#[serde(tag = "key", deny_unknown_fields)]
pub(super) enum Rule {
    FlatModifier {
        selector: String,
        r#type: String,
        value: Value,
        #[serde(default, deserialize_with = "nonempty")]
        predicate: Vec<String>,
    },
    Resistance {
        r#type: String,
        value: Value,
        #[serde(default, deserialize_with = "nonempty")]
        predicate: Vec<String>,
    },
    Weakness {
        r#type: String,
        value: Value,
        #[serde(default, deserialize_with = "nonempty")]
        predicate: Vec<String>,
    },
    RollOption {
        domain: String,
        option: String,
        #[serde(default, deserialize_with = "nonempty")]
        predicate: Vec<String>,
    },
    DamageDice {
        selector: String,
        #[serde(rename = "diceNumber")]
        number: u8,
        #[serde(rename = "dieSize")]
        size: String,
        #[serde(rename = "damageType")]
        damage_type: String,
        #[serde(default, deserialize_with = "nonempty")]
        predicate: Vec<String>,
    },
    // Some profiles share a key with a simpler rule (e.g. Resistance).
    // Validate the original object, including every nested field.
    #[serde(untagged)]
    Profile(Value),
}

pub(super) fn rules(rows: &[Rule]) -> bool {
    let permitted =
        |predicate: &[String]| predicate.len() <= 16 && predicate.iter().all(|s| slug(s, b":_-"));
    rows.len() <= MAX_RULES
        && rows.iter().all(|row| match row {
            Rule::Profile(value) => combat::rule_profile(value).is_some(),
            Rule::FlatModifier {
                selector,
                r#type,
                value,
                predicate,
            } => {
                permitted(predicate)
                    && SELECTORS.contains(&selector.as_str())
                    && matches!(
                        r#type.as_str(),
                        "status" | "circumstance" | "item" | "untyped"
                    )
                    && (value == "@actor.level"
                        || value
                            .as_i64()
                            .is_some_and(|v| (-20..=20).contains(&v) && v != 0))
            }
            Rule::Resistance {
                r#type,
                value,
                predicate,
            }
            | Rule::Weakness {
                r#type,
                value,
                predicate,
            } => {
                permitted(predicate)
                    && r#type != "untyped"
                    && DAMAGE_TYPES.contains(&r#type.as_str())
                    && (value == "@actor.level"
                        || value.as_i64().is_some_and(|v| (1..=50).contains(&v)))
            }
            Rule::RollOption {
                domain,
                option,
                predicate,
            } => permitted(predicate) && DOMAINS.contains(&domain.as_str()) && slug(option, b":_-"),
            Rule::DamageDice {
                selector,
                number,
                size,
                damage_type,
                predicate,
            } => {
                permitted(predicate)
                    && matches!(selector.as_str(), "damage" | "strike-damage")
                    && (1..=20).contains(number)
                    && matches!(size.as_str(), "d4" | "d6" | "d8" | "d10" | "d12")
                    && DAMAGE_TYPES.contains(&damage_type.as_str())
            }
        })
}

pub(super) fn nonempty<'de, D, T>(de: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    let rows = Vec::deserialize(de)?;
    if !(1..=MAX_COMPONENTS).contains(&rows.len()) {
        return Err(serde::de::Error::custom("Invalid component count"));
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

pub(super) fn detail(value: &str, limit: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= limit && plain(value, true)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Frequency {
    max: u8,
    per: String,
}

impl Frequency {
    pub(crate) fn valid(&self) -> bool {
        (1..=100).contains(&self.max) && PERIODS.contains(&self.per.as_str())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Action {
    name: String,
    cost: Value,
    #[serde(default, deserialize_with = "nonempty")]
    rules: Vec<Rule>,
    description: String,
    #[serde(default, deserialize_with = "provided")]
    trigger: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    requirements: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    frequency: Option<Frequency>,
}
impl Action {
    pub(super) fn valid(&self, template: bool) -> bool {
        plain(&self.name, false)
            && valid_action_cost(&self.cost)
            && rules(&self.rules)
            && (!self.description.trim().is_empty()
                && self.description.chars().count() <= 500
                && prose(&self.description)
                || template && self.description.is_empty())
            && self.trigger.as_deref().is_none_or(|s| detail(s, 500))
            && self.requirements.as_deref().is_none_or(|s| detail(s, 500))
            && self.frequency.as_ref().is_none_or(Frequency::valid)
    }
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
            && prose(&self.description)
            && rules(&self.rules)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Skill {
    name: String,
    modifier: i32,
    #[serde(default, deserialize_with = "provided")]
    kind: Option<String>,
}
impl Skill {
    pub(super) fn valid(&self) -> bool {
        match self.kind.as_deref() {
            None => plain(&self.name, false) && (-10..=60).contains(&self.modifier),
            // Keep the printed modifiers of outlier NPCs, without relaxing ordinary skills.
            Some("lore") => {
                text(&self.name, false, false, 160) && (-10..=200).contains(&self.modifier)
            }
            Some(_) => false,
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ExtraDamage {
    damage: String,
    damage_type: String,
    #[serde(default, deserialize_with = "provided")]
    category: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    condition: Option<String>,
}

fn valid_damage(roll: &str, kind: &str, category: Option<&str>) -> bool {
    damage(roll) && DAMAGE_TYPES.contains(&kind) && category.is_none_or(|c| CATEGORIES.contains(&c))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attack {
    pub(super) name: String,
    pub(super) attack: i32,
    pub(super) damage: String,
    pub(super) damage_type: String,
    #[serde(default, deserialize_with = "nonempty")]
    pub(super) attack_traits: Vec<String>,
    #[serde(default, deserialize_with = "provided")]
    pub(super) range_increment: Option<i32>,
    #[serde(default, deserialize_with = "provided")]
    pub(super) range_max: Option<i32>,
    #[serde(default, deserialize_with = "nonempty")]
    pub(super) extra_damage: Vec<ExtraDamage>,
    #[serde(default, deserialize_with = "provided")]
    pub(super) damage_category: Option<String>,
    #[serde(default, deserialize_with = "provided")]
    pub(super) damage_condition: Option<String>,
}
impl Attack {
    pub(super) fn valid(&self) -> bool {
        plain(&self.name, false)
            && (-10..=60).contains(&self.attack)
            && matches!(
                (self.range_increment, self.range_max),
                (None, None)
                    | (Some(1..=MAX_STRIKE_FEET), None)
                    | (None, Some(1..=MAX_STRIKE_FEET))
            )
            && valid_damage(
                &self.damage,
                &self.damage_type,
                self.damage_category.as_deref(),
            )
            && self
                .damage_condition
                .as_deref()
                .is_none_or(|s| detail(s, 160))
            && self.attack_traits.iter().all(|s| slug(s, b"_-"))
            && self.extra_damage.iter().all(|e| {
                valid_damage(&e.damage, &e.damage_type, e.category.as_deref())
                    && e.condition.as_deref().is_none_or(|s| detail(s, 160))
            })
    }
}
pub(super) fn labels(rows: &[String]) -> bool {
    rows.iter().all(|s| plain(s, false))
}
