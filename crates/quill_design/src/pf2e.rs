//! Pathfinder 2e GM Core pp. 75–76 encounter estimates for editors and the server.
//! XP is a threat budget. It is not the award for each party member.

/// Resource ceiling per list. The encoded creation has its own byte budget.
pub const COMPONENT_LIMIT: usize = 256;
/// Includes the optional primary strike on older drafts.
pub const ATTACK_LIMIT: usize = 10;
/// Upper bound in feet for either PF2e strike range mode.
pub const MAX_STRIKE_FEET: i32 = 10_000;
/// Common modifiers for every strike damage roll.
pub const CATEGORIES: &[&str] = &["persistent", "precision", "splash"];

/// Rule Elements per embedded PF2e document.
pub const RULE_LIMIT: usize = 32;
/// Time periods for limited-use PF2e actions.
pub const ACTION_PERIODS: &[&str] = &[
    "turn",
    "round",
    "minute",
    "10-minutes",
    "hour",
    "day",
    "week",
    "month",
    "year",
];
/// Strike damage also supports untyped damage.
pub const DAMAGE: &[&str] = &[
    "slashing",
    "piercing",
    "bludgeoning",
    "fire",
    "cold",
    "electricity",
    "acid",
    "bleed",
    "sonic",
    "force",
    "vitality",
    "void",
    "mental",
    "poison",
    "spirit",
    "untyped",
];
/// Valid FlatModifier targets.
pub const SELECTORS: &[&str] = &[
    "ac",
    "fortitude",
    "reflex",
    "will",
    "perception",
    "attack-roll",
    "damage",
    "saving-throw",
    "skill-check",
    "initiative",
    "speed",
    "strike-attack-roll",
    "strike-damage",
];
/// Supported RollOption domains.
pub const DOMAINS: &[&str] = &["all", "attack-roll", "damage", "skill-check"];
/// Validate a literal option or trait.
#[must_use]
pub fn slug(s: &str, separators: &[u8]) -> bool {
    let alnum = |b: &u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    s.len() <= 80
        && s.as_bytes().first().is_some_and(alnum)
        && s.as_bytes()
            .iter()
            .all(|b| alnum(b) || separators.contains(b))
}

/// Validate one flat amount or dice term without evaluating expressions.
#[must_use]
pub fn damage(s: &str) -> bool {
    fn decimal(raw: &str, min: u16, max: u16) -> bool {
        raw.len() <= 3
            && raw.as_bytes().iter().all(u8::is_ascii_digit)
            && !(raw.len() > 1 && raw.starts_with('0'))
            && raw.parse::<u16>().is_ok_and(|x| (min..=max).contains(&x))
    }
    let Some((n, rest)) = s.split_once('d') else {
        return decimal(s, 1, 999);
    };
    let die = if let Some((die, bonus)) = rest.split_once(['+', '-']) {
        if !decimal(bonus, 0, 100) {
            return false;
        }
        die
    } else {
        rest
    };
    decimal(n, 1, 50) && matches!(die, "4" | "6" | "8" | "10" | "12")
}

/// A single proposed change to one group. Never remove a named group or change
/// its level, since a level can be tied to an exact creature at GM review.
#[derive(Debug, PartialEq, Eq)]
pub struct Adjustment {
    /// Zero-based index in the supplied roster.
    pub group: usize,
    /// Proposed new number of creatures in the group.
    pub count: i32,
    /// Total encounter cost for this roster.
    pub xp: i32,
    /// Threat tier after party-size adjustment.
    pub difficulty: &'static str,
}

/// The estimated threat of the current roster and possible one-group edits.
#[derive(Debug)]
pub struct Estimate {
    /// Total encounter cost for this roster.
    pub xp: i32,
    /// Threat tier after party-size adjustment.
    pub difficulty: &'static str,
    /// Threat ceilings in ascending tier order.
    pub budgets: [(&'static str, i32); 5],
    /// Cost of one member of each supplied group, in order.
    pub per_creature: Vec<i32>,
    /// Possible threat changes from changing one count.
    pub alternatives: Vec<Adjustment>,
}

/// Evaluate (level, count) pairs. Reject invalid input before any arithmetic.
/// Suggestions prefer the closest budget within a tier, then the fewest edits.
#[must_use]
pub fn estimate(level: i32, size: i32, groups: &[(i32, i32)]) -> Option<Estimate> {
    if !(1..=20).contains(&level) || !(1..=12).contains(&size) || !(1..=12).contains(&groups.len())
    {
        return None;
    }
    let mut xp = 0;
    let mut per_creature = Vec::with_capacity(groups.len());
    for &(foe, count) in groups {
        if !(-1..=25).contains(&foe) || !(1..=20).contains(&count) {
            return None;
        }
        let index = usize::try_from(foe - level + 4).ok()?;
        let cost = *[10, 15, 20, 30, 40, 60, 80, 120, 160].get(index)?;
        xp += cost * count;
        per_creature.push(cost);
    }
    let budgets = [
        ("Trivial", 10 * size),
        ("Low", 60 + 20 * (size - 4)),
        ("Moderate", 20 * size),
        ("Severe", 30 * size),
        ("Extreme", 40 * size),
    ];
    let difficulty = budgets
        .iter()
        .find(|(_, ceiling)| xp <= *ceiling)
        .map_or("Beyond extreme", |(name, _)| *name);
    let mut alternatives = Vec::new();
    let mut previous = 0;
    for (target, ceiling) in budgets {
        if target != difficulty && ceiling > previous {
            let best = groups
                .iter()
                .enumerate()
                .filter_map(|(group, &(_, old))| {
                    let cost = per_creature[group];
                    let rest = xp - old * cost;
                    let count = ((ceiling - rest) / cost).min(20);
                    let total = rest + count * cost;
                    (count >= 1 && total > previous).then_some((
                        (ceiling - total, (count - old).abs(), group),
                        Adjustment {
                            group,
                            count,
                            xp: total,
                            difficulty: target,
                        },
                    ))
                })
                .min_by_key(|(key, _)| *key);
            if let Some((_, change)) = best {
                alternatives.push(change);
            }
        }
        previous = previous.max(ceiling);
    }
    Some(Estimate {
        xp,
        difficulty,
        budgets,
        per_creature,
        alternatives,
    })
}

/// A planning suggestion, not a PF2e award rule. Allocate a share of the
/// four-character level budget (GM Core, Party Treasure by Level) based on
/// encounter XP. The encounter cost already reflects the size of the party.
/// Cap the share at an extreme encounter and keep the final amount editable.
#[must_use]
pub fn loot(level: i32, size: i32, xp: i32) -> Option<String> {
    const TOTAL_GP: [i32; 20] = [
        175, 300, 500, 850, 1350, 2000, 2900, 4000, 5700, 8000, 11500, 16500, 25000, 36500, 54500,
        82500, 128000, 208000, 355000, 490000,
    ];
    if !(1..=20).contains(&level) || !(1..=12).contains(&size) || xp <= 0 {
        return None;
    }
    let budget = (TOTAL_GP[usize::try_from(level - 1).ok()?] * xp.min(40 * size) + 500) / 1000;
    // PF2e v14 equipment pack. Leave at least half for coin or a GM choice.
    let potion = [
        (18, 5000, "Major"),
        (12, 400, "Greater"),
        (6, 50, "Moderate"),
        (3, 12, "Lesser"),
        (1, 4, "Minor"),
    ]
    .into_iter()
    .find(|&(rank, price, _)| rank <= level && price * 2 <= budget);
    Some(if let Some((_, price, grade)) = potion {
        let gold = budget - price;
        format!("Loot · [[Healing Potion ({grade})|Consumable]] and {gold} gp ({budget} gp total)")
    } else {
        format!("Loot · {budget} gp")
    })
}

/// Expand only the supported parameters. Imported properties can never choose
/// an arbitrary Actor path, adjustment, predicate or resistance exception.
#[must_use]
pub fn profile_rule(profile: &str, fields: &serde_json::Value) -> Option<serde_json::Value> {
    use serde_json::json;
    Some(match profile {
        "FrightfulPresence" => {
            let radius = fields["radius"]
                .as_u64()
                .filter(|n| (1..=240).contains(n))?;
            json!({"key":"Aura","slug":"frightful-presence","radius":radius,
                "traits":["emotion","fear","mental"]})
        }
        "SaveResilience" => {
            let selector = fields["selector"]
                .as_str()
                .filter(|s| matches!(*s, "fortitude" | "reflex" | "will"))?;
            json!({"key":"AdjustDegreeOfSuccess","selector":selector,"adjustment":{"all":"one-degree-better"}})
        }
        "VoidHealing" => json!({"key":"ActiveEffectLike","mode":"override",
            "path":"system.attributes.hp.negativeHealing","value":true}),
        "PhysicalResistance" => {
            let value = fields["value"].as_u64().filter(|n| (1..=50).contains(n))?;
            json!({"key":"Resistance","type":"physical","value":value,
                "exceptions":[{"definition":["item:magical","damage:type:bludgeoning"],
                    "label":"PF2E.IWR.Custom.MagicalBludgeoning"}]})
        }
        _ => return None,
    })
}

/// A round-trip comparison rejects extra conditions and unsupported variations.
#[must_use]
pub fn rule_profile(rule: &serde_json::Value) -> Option<&'static str> {
    let profile = match rule["key"].as_str()? {
        "Aura" => "FrightfulPresence",
        "AdjustDegreeOfSuccess" => "SaveResilience",
        "ActiveEffectLike" => "VoidHealing",
        "Resistance" if rule["type"] == "physical" => "PhysicalResistance",
        _ => return None,
    };
    (profile_rule(profile, rule)?.eq(rule)).then_some(profile)
}

/// Check only active Rule Elements, never inert preservation records or prose.
#[must_use]
pub fn uses_rule_profiles(draft: &serde_json::Value) -> bool {
    fn contains(row: &serde_json::Value) -> bool {
        row["rules"]
            .as_array()
            .is_some_and(|rules| rules.iter().any(|r| rule_profile(r).is_some()))
    }
    contains(draft)
        || ["items", "effects", "actions", "passives"]
            .iter()
            .any(|key| {
                draft[key]
                    .as_array()
                    .is_some_and(|rows| rows.iter().any(contains))
            })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_loot_uses_the_party_budget_once_and_caps_extreme_encounters() {
        assert_eq!(loot(1, 4, 10).as_deref(), Some("Loot · 2 gp"));
        assert_eq!(
            loot(3, 4, 80).as_deref(),
            Some("Loot · [[Healing Potion (Lesser)|Consumable]] and 28 gp (40 gp total)")
        );
        assert_ne!(loot(3, 4, 40), loot(3, 4, 80));
        assert_eq!(loot(3, 4, 80), loot(3, 5, 80));
        assert_eq!(loot(20, 12, 480), loot(20, 12, i32::MAX));
        assert!(loot(0, 4, 40).is_none());
        assert!(loot(20, 13, 40).is_none());
    }

    #[test]
    fn changes_reproduce_their_estimate_without_dropping_a_group() {
        for size in 1..=12 {
            for foe in 1..=9 {
                let mut roster = [(foe, 3), (3, 1)];
                let current = estimate(5, size, &roster).expect("roster");
                for change in current.alternatives {
                    let old = roster[change.group].1;
                    roster[change.group].1 = change.count;
                    let next = estimate(5, size, &roster).expect("adjustment");
                    assert_eq!((next.xp, next.difficulty), (change.xp, change.difficulty));
                    assert_ne!(current.difficulty, next.difficulty);
                    roster[change.group].1 = old;
                }
            }
        }
    }

    #[test]
    fn extreme_and_invalid_values_stay_bounded() {
        let current = estimate(5, 4, &[(5, 6)]).expect("large group");
        assert_eq!(current.difficulty, "Beyond extreme");
        assert_eq!(
            current
                .alternatives
                .iter()
                .find(|v| v.difficulty == "Moderate")
                .expect("pair")
                .count,
            2
        );
        for group in [(i32::MIN, 1), (1, i32::MAX), (10, 1), (3, 0)] {
            assert!(estimate(5, 4, &[group]).is_none());
        }
    }
}
