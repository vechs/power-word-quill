//! Shared PF2e component and automation controls for creation editors.

/// A one-to-three action cost, drawn at a fixed height with half-width overlaps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionPips {
    /// Single action.
    One,
    /// Two actions.
    Two,
    /// Three actions.
    Three,
}

impl ActionPips {
    /// Unknown costs must not imply a single action.
    #[must_use]
    pub fn from_cost(cost: u64) -> Option<Self> {
        match cost {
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
            Self::One => (crate::Glyph::ActionOne, 16, "1 action"),
            Self::Two => (crate::Glyph::ActionTwo, 24, "2 actions"),
            Self::Three => (crate::Glyph::ActionThree, 32, "3 actions"),
        }
    }
}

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
            limit: 16,
        },
        Section {
            key: "languages",
            label: "Languages",
            field: "language",
            limit: 16,
        },
        Section {
            key: "skills",
            label: "Skills",
            field: "skill",
            limit: 12,
        },
        Section {
            key: "items",
            label: "Items",
            field: "equipment",
            limit: 8,
        },
        Section {
            key: "attacks",
            label: "Additional attacks",
            field: "attack",
            limit: 6,
        },
        Section {
            key: "actions",
            label: "Actions",
            field: "action",
            limit: 8,
        },
        Section {
            key: "passives",
            label: "Passives",
            field: "passive",
            limit: 8,
        },
        Section {
            key: "effects",
            label: "Effects",
            field: "effect",
            limit: 8,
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
];
/// Rule Elements per embedded PF2e document.
pub const RULE_LIMIT: usize = 6;
/// Supported damage for strikes, resistances and weaknesses.
pub const DAMAGE: &[&str] = &[
    "slashing",
    "piercing",
    "bludgeoning",
    "fire",
    "cold",
    "electricity",
];
