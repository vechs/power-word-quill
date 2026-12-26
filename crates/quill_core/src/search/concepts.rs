//! A small local English thesaurus. The first term in each group is its
//! canonical filter name. These are cues, never claims about a transcript.
/// English concept names, each followed by the exact words and phrases it accepts.
pub const CONCEPTS: &[&[&str]] = &[
    &[
        "combat",
        "attack",
        "attacks",
        "attacked",
        "attacking",
        "fight",
        "battle",
        "initiative",
        "melee",
        "draw weapons",
        "roll to hit",
        "damage",
    ],
    &[
        "danger",
        "trap",
        "traps",
        "ambush",
        "poison",
        "poisoned",
        "hazard",
        "warning",
        "threat",
        "unsafe",
        "watch out",
    ],
    &[
        "death",
        "dying",
        "dead",
        "died",
        "killed",
        "slain",
        "corpse",
        "funeral",
        "grave",
        "death saves",
        "last breath",
    ],
    &[
        "healing",
        "heal",
        "heals",
        "healed",
        "cure",
        "bandages",
        "recover",
        "recovered",
        "restore",
        "regain",
        "hit points back",
        "patch up",
    ],
    &[
        "investigation",
        "investigate",
        "investigating",
        "search",
        "clue",
        "clues",
        "trail",
        "evidence",
        "footprints",
        "tracks",
        "inspect",
        "rumour",
        "rumor",
    ],
    &[
        "magic",
        "spell",
        "spells",
        "cantrip",
        "casting",
        "arcane",
        "enchantment",
        "ritual",
        "curse",
        "magical",
        "sorcery",
    ],
    &[
        "negotiation",
        "negotiate",
        "bargain",
        "deal",
        "truce",
        "treaty",
        "persuade",
        "persuasion",
        "convince",
        "offer",
        "agreement",
    ],
    &[
        "payment", "pay", "paid", "cost", "price", "gold", "coins", "coin", "silver", "copper",
        "reward", "debt", "bribe", "owed",
    ],
    &[
        "rest",
        "resting",
        "sleep",
        "slept",
        "camp",
        "campfire",
        "inn",
        "take watch",
        "keep watch",
        "bedroll",
    ],
    &[
        "stealth",
        "sneak",
        "sneaks",
        "sneaking",
        "hide",
        "hiding",
        "hidden",
        "unseen",
        "silently",
        "quietly",
        "without being seen",
    ],
    &[
        "travel", "journey", "voyage", "depart", "departed", "arrive", "arrived", "road", "ride",
        "wagon", "horses", "ferry", "boat", "ship", "harbour", "harbor", "set sail",
    ],
    &[
        "treasure",
        "loot",
        "treasury",
        "hoard",
        "jewels",
        "gems",
        "gold",
        "silver",
        "valuables",
        "relic",
        "spoils",
        "treasure chest",
    ],
];

pub(super) fn resolve(name: &str) -> Option<&'static [&'static str]> {
    CONCEPTS
        .iter()
        .copied()
        .find(|terms| terms.first() == Some(&name))
}

// English terms are ASCII. ASCII folding keeps UTF-8 byte offsets aligned
// for the source preview. Do not match "inn" in "dinner" or "ship" in "friendship".
pub(crate) fn position(text: &str, terms: &[&str]) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    let boundary = |c: char| !c.is_alphanumeric() && c != '_';
    terms
        .iter()
        .filter_map(|word| {
            lower.match_indices(word).find_map(|(at, matched)| {
                let before = lower[..at].chars().next_back();
                let after = lower[at + matched.len()..].chars().next();
                (before.is_none_or(boundary) && after.is_none_or(boundary)).then_some(at)
            })
        })
        .min()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_terms_and_phrases_keep_original_offsets() {
        let travel = resolve("travel").expect("travel");
        let source = "港 · We SET SAIL.";
        assert_eq!(position(source, travel), source.find("SET"));
        assert_eq!(position("friendship", travel), None);
        assert_eq!(position("dinner", resolve("rest").expect("rest")), None);
        assert!(resolve("unknown").is_none());
    }
}
