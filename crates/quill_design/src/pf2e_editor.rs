//! Shared PF2e component and automation controls for creation editors.

/// Shared action symbols. Regular actions overlap by half a diamond.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionPips {
    /// Free action, shown as a hollow diamond.
    Free,
    /// Triggered reaction, shown as a clockwise return arrow.
    Reaction,
    /// Single action.
    One,
    /// Two actions.
    Two,
    /// Three actions.
    Three,
}

impl ActionPips {
    /// Stable selection values. Only the reaction is a string on the wire.
    pub const CHOICES: [(&'static str, Self); 5] = [
        ("0", Self::Free),
        ("1", Self::One),
        ("2", Self::Two),
        ("3", Self::Three),
        ("reaction", Self::Reaction),
    ];

    /// Unknown costs must not imply a single action.
    #[must_use]
    pub fn from_cost(cost: u64) -> Option<Self> {
        match cost {
            0 => Some(Self::Free),
            1 => Some(Self::One),
            2 => Some(Self::Two),
            3 => Some(Self::Three),
            _ => None,
        }
    }

    /// Shared asset, logical width in pixels and spoken cost.
    #[must_use]
    pub fn display(self) -> (crate::Glyph, u8, &'static str) {
        match self {
            Self::Free => (crate::Glyph::ActionFree, 16, "Free action"),
            Self::Reaction => (crate::Glyph::ActionReaction, 16, "Reaction"),
            Self::One => (crate::Glyph::ActionOne, 16, "1 action"),
            Self::Two => (crate::Glyph::ActionTwo, 24, "2 actions"),
            Self::Three => (crate::Glyph::ActionThree, 32, "3 actions"),
        }
    }
}

/// Resource ceiling per list. The encoded creation has its own byte budget.
pub const COMPONENT_LIMIT: usize = 256;
/// Includes the optional primary strike on older drafts.
pub const ATTACK_LIMIT: usize = 10;
/// Common modifiers for every strike damage roll.
pub const CATEGORIES: &[&str] = &["persistent", "precision", "splash"];

/// Component families exposed by the PF2e editor. The server independently
/// validates everything on save and the connector before Foundry review.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Section {
    /// Plural JSON property, also used for catalogue searches.
    pub key: &'static str,
    /// Disclosure heading.
    pub label: &'static str,
    /// Name of the form for each member.
    pub field: &'static str,
    /// Maximum number of components on a creation.
    pub limit: usize,
}
impl Section {
    /// Additional strikes share the ten-attack budget with the primary strike.
    #[must_use]
    pub fn capacity(self, primary: bool) -> usize {
        self.limit - usize::from(primary && self.key == "attacks")
    }

    /// Whether individual components are indexed separately in the packs.
    #[must_use]
    pub fn searchable(self) -> bool {
        self.automated() || self.named_only() || matches!(self.key, "skills" | "attacks")
    }
    /// Whether the entry owns its own automation.
    #[must_use]
    pub fn automated(self) -> bool {
        matches!(self.key, "items" | "actions" | "passives" | "effects")
    }
    /// Whether the wire format is a simple string instead of an object.
    #[must_use]
    pub fn named_only(self) -> bool {
        matches!(self.key, "traits" | "languages")
    }
}

/// Available component forms, in reading order, for a single PF2e creation.
#[must_use]
pub fn sections(kind: &str) -> &'static [Section] {
    const ALL: &[Section] = &[
        Section {
            key: "traits",
            label: "Traits",
            field: "trait",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "languages",
            label: "Languages",
            field: "language",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "skills",
            label: "Skills",
            field: "skill",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "items",
            label: "Items",
            field: "equipment",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "attacks",
            label: "Additional attacks",
            field: "attack",
            limit: ATTACK_LIMIT,
        },
        Section {
            key: "actions",
            label: "Actions",
            field: "action",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "passives",
            label: "Passives",
            field: "passive",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "effects",
            label: "Effects",
            field: "effect",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "immunities",
            label: "Immunities",
            field: "immunity",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "resistances",
            label: "Resistances",
            field: "defence",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "weaknesses",
            label: "Weaknesses",
            field: "defence",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "speeds",
            label: "Movement",
            field: "movement",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "senses",
            label: "Senses",
            field: "sense",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "skill_modifiers",
            label: "Conditional skills",
            field: "conditional",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "spellcasting",
            label: "Spellcasting",
            field: "casting",
            limit: COMPONENT_LIMIT,
        },
        Section {
            key: "preserved",
            label: "Preserved mechanics",
            field: "inert",
            limit: COMPONENT_LIMIT,
        },
    ];
    match kind {
        "item" => &ALL[..1],
        "monster" => ALL,
        _ => &[],
    }
}

/// PF2e automation choices, including their human-readable label.
pub const RULES: &[(&str, &str)] = &[
    ("FlatModifier", "Flat modifier"),
    ("Resistance", "Resistance"),
    ("Weakness", "Weakness"),
    ("RollOption", "Roll option"),
    ("DamageDice", "Damage dice"),
];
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
/// Resistances and weaknesses exclude the final untyped choice.
pub const TYPED_DAMAGE: &[&str] = DAMAGE.split_at(DAMAGE.len() - 1).0;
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
