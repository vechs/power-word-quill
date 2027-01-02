//! Shared classification rules independent of storage, UI runtime and protocol transport.
use serde::{Deserialize, Serialize};

/// Localisable writing prompts for a fresh private entry. Unknown categories
/// keep an empty body rather than silently choosing a different collection.
pub fn outline(category: &str) -> &'static [&'static str] {
    match category {
        "Session" => &["Summary", "Decisions", "Open questions"],
        "Character" => &["Aliases", "Affiliations", "Relationships", "Appearances"],
        "Monster" => &["Description", "Abilities", "Appearances"],
        "Lore" => &["Summary", "History", "Evidence", "Open questions"],
        "Location" => &["Description", "Characters", "Events"],
        "Faction" => &["Leadership", "Members", "Allies and enemies"],
        "Item" => &["Owner", "Acquisition", "Properties"],
        "Quest" => &["Objectives", "Progress", "Rewards"],
        "Event" => &["Participants", "Locations", "Consequences"],
        _ => &[],
    }
}

// Share the wire order without pulling the claim planner into mobile sync.
// The independent server image already packages this source in its own crate.
#[path = "../../../quill_intelligence/src/categories.rs"]
mod categories;
pub use categories::CATEGORIES;

/// The journal can also display ordinary Notebook material.
pub const COLLECTIONS: [&str; 10] = {
    let mut names = ["Notebook"; 10];
    let mut index = 0;
    while index < CATEGORIES.len() {
        names[index] = CATEGORIES[index];
        index += 1;
    }
    names
};

/// Return the stable index used for a collection, defaulting to Lore for legacy kinds.
pub fn collection_index(category: &str) -> usize {
    COLLECTIONS.iter().position(|c| *c == category).unwrap_or(3)
}

/// Original Gold collection colours, before platform-specific contrast adjustments.
pub fn collection_tint(index: usize) -> u32 {
    const PALETTE: [u32; COLLECTIONS.len()] = [
        0xaacaff, 0xffab96, 0xffada2, 0xd6b7ff, 0xffda76, 0x8ae1c8, 0xb5d2ff, 0xffda76, 0x8ae1c8,
        0xd6b7ff,
    ];
    PALETTE.get(index).copied().unwrap_or(PALETTE[3])
}

/// Reliability of a claim, independent of its category and audience.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ClaimStatus {
    /// Awaiting review.
    #[default]
    Unverified,
    /// A player's interpretation.
    Theory,
    /// A statement attributed to a character.
    Statement,
    /// Conflicts with another account.
    Contradiction,
    /// Verified by the author.
    Confirmed,
}

impl ClaimStatus {
    /// Stable status order for editing and filtering.
    pub const ALL: [Self; 5] = [
        Self::Unverified,
        Self::Theory,
        Self::Statement,
        Self::Contradiction,
        Self::Confirmed,
    ];
    /// Translation keys also used by legacy Android drafts.
    pub const LABELS: [&str; 5] = [
        "Unverified",
        "Player theory",
        "Character statement",
        "Contradiction",
        "Confirmed",
    ];
    /// Normalized protocol and desktop JSON labels.
    pub const WIRE: [&str; 5] = [
        "unverified",
        "theory",
        "statement",
        "contradiction",
        "confirmed",
    ];
    /// Board grouping labels, in display order.
    pub const LANES: [&str; 3] = ["Confirmed", "Open questions", "Player theories"];
    /// Initial claim status for a new card in each board lane.
    pub const DEFAULTS: [Self; 3] = [Self::Confirmed, Self::Unverified, Self::Theory];

    /// English translation key for this status.
    pub const fn label_key(self) -> &'static str {
        Self::LABELS[self as usize]
    }

    /// Resolve a stored display label. Unknown labels stay unverified.
    pub fn from_label(value: &str) -> Self {
        Self::ALL
            .into_iter()
            .find(|s| s.label_key() == value)
            .unwrap_or_default()
    }

    /// Index in the verification board. Statements and contradictions stay open.
    pub const fn lane(self) -> usize {
        match self {
            Self::Confirmed => 0,
            Self::Theory => 2,
            Self::Statement | Self::Unverified | Self::Contradiction => 1,
        }
    }
}
