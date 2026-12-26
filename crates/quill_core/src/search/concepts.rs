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
        "fighting",
        "fought",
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
        "deception",
        "deceive",
        "deceived",
        "lie",
        "lied",
        "lying",
        "bluff",
        "bluffed",
        "disguise",
        "disguised",
        "forgery",
        "forged",
    ],
    &[
        "escape",
        "escaped",
        "escaping",
        "flee",
        "fled",
        "retreat",
        "retreated",
        "run away",
        "ran away",
        "get away",
        "got away",
        "break free",
        "broke free",
    ],
    &[
        "healing",
        "healer",
        "healers",
        "healing potion",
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
        "imprisonment",
        "prison",
        "prisoner",
        "prisoners",
        "captive",
        "captives",
        "imprisoned",
        "shackles",
        "locked up",
        "jail",
        "gaol",
        "hostage",
    ],
    &[
        "investigation",
        "investigate",
        "investigated",
        "searched",
        "searching",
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
        "negotiated",
        "negotiating",
        "bargained",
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
        "promise",
        "promises",
        "promised",
        "swear",
        "swore",
        "sworn",
        "oath",
        "vow",
        "vowed",
        "pledge",
        "pledged",
        "gave my word",
    ],
    &[
        "rescue",
        "rescued",
        "rescuing",
        "freed",
        "liberated",
        "set free",
        "save them",
        "saved them",
        "let them go",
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
        "sneaked",
        "snuck",
        "hid",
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
        "theft",
        "steal",
        "stealing",
        "stole",
        "stolen",
        "thief",
        "thieves",
        "robbed",
        "robbery",
        "pickpocket",
        "pickpocketed",
        "burglary",
    ],
    &[
        "travel",
        "traveled",
        "travelled",
        "traveling",
        "travelling",
        "sailed",
        "sailing",
        "journey",
        "voyage",
        "depart",
        "departed",
        "arrive",
        "arrived",
        "road",
        "ride",
        "wagon",
        "horses",
        "ferry",
        "boat",
        "ship",
        "harbour",
        "harbor",
        "set sail",
    ],
    &[
        "treasure",
        "loot",
        "looted",
        "looting",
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
    // A canonical name is always authoritative. Alias collisions such as
    // "gold" must never silently choose between treasure and payment.
    if let Some(group) = CONCEPTS.iter().copied().find(|g| g[0] == name) {
        return Some(group);
    }
    let mut groups = CONCEPTS.iter().copied().filter(|g| g.contains(&name));
    let group = groups.next()?;
    groups.next().is_none().then_some(group)
}

// ASCII folding preserves source byte offsets. Treat a line wrap or hyphen
// inside a phrase as a space, but do not cross a sentence or a comma.
pub(crate) fn cue(text: &str, terms: &[&str]) -> Option<std::ops::Range<usize>> {
    let lower = text.to_ascii_lowercase();
    let boundary = |c: char| !c.is_alphanumeric() && c != '_';
    let separator = |c: char| c.is_whitespace() || matches!(c, '-' | '‐' | '‑' | '–' | '—');
    terms
        .iter()
        .filter_map(|term| {
            let mut words = term.split_ascii_whitespace();
            let first = words.next()?;
            lower.match_indices(first).find_map(|(at, matched)| {
                if !lower[..at].chars().next_back().is_none_or(boundary) {
                    return None;
                }
                let mut tail = &lower[at + matched.len()..];
                for word in words.clone() {
                    let next = tail.trim_start_matches(separator);
                    if next.len() == tail.len() {
                        return None;
                    }
                    tail = next.strip_prefix(word)?;
                }
                tail.chars()
                    .next()
                    .is_none_or(boundary)
                    .then_some(at..lower.len() - tail.len())
            })
        })
        .min_by_key(|range| (range.start, std::cmp::Reverse(range.end)))
}

pub(crate) fn position(text: &str, terms: &[&str]) -> Option<usize> {
    cue(text, terms).map(|range| range.start)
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

    #[test]
    fn aliases_are_explicit_and_phrases_keep_the_actual_wording() {
        assert_eq!(resolve("ferry"), resolve("travel"));
        assert_eq!(resolve("set sail"), resolve("travel"));
        assert!(resolve("gold").is_none());
        assert!(resolve("silver").is_none());
        assert!(resolve("sai").is_none());
        let travel = resolve("travel").expect("travel");
        for source in ["港 · SET\n  SAIL!", "港 · SET‑SAIL!"] {
            let found = cue(source, travel).expect("cue");
            assert_eq!(&source[found], &source["港 · ".len()..source.len() - 1]);
        }
        for source in [
            "set. Sail",
            "set, sail",
            "upset sail",
            "set sailing_away",
            "setsail",
        ] {
            assert_eq!(position(source, travel), None, "{source}");
        }
        let text = "treasure chest";
        assert_eq!(
            cue(text, resolve("treasure").expect("group")),
            Some(0..text.len())
        );
        for terms in CONCEPTS {
            assert_eq!(resolve(terms[0]), Some(*terms));
        }
    }
}
