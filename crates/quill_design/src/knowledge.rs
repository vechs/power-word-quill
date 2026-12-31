//! Host-independent presentation of an authorised Knowledge entry.
//! The caller supplies only visible links and excerpts, never private records.
use crate::Glyph;
use serde::{Deserialize, Serialize};

/// One card on the board, timeline or graph.
#[derive(Debug, Clone)]
pub struct KnowledgeCard {
    /// Localised collection or relationship.
    pub category: String,
    /// Collection or relationship symbol.
    pub glyph: Glyph,
    /// Unmodified document name.
    pub title: String,
    /// Short, visible body text.
    pub excerpt: String,
    /// The source library rather than a network address.
    pub origin: String,
    /// Story date if available.
    pub date: String,
    /// Number of visible links. None for compact graph nodes.
    pub links: Option<usize>,
}

impl KnowledgeCard {
    /// A compact single-action target. Keep the heading separate from its metadata.
    pub fn compact(category: &str, glyph: Glyph, title: &str) -> Self {
        Self {
            category: category.into(),
            glyph,
            title: title.into(),
            excerpt: String::new(),
            origin: String::new(),
            date: String::new(),
            links: None,
        }
    }
}

/// The same symbols are used for the singular model names and desktop collections.
pub fn collection_glyph(category: &str) -> Glyph {
    match category {
        "Session" | "Sessions" => Glyph::AudioBars,
        "Character" | "Characters" => Glyph::Group,
        "Monster" | "Monsters" => Glyph::D20,
        "Lore" => Glyph::Book,
        "Location" | "Locations" => Glyph::Pin,
        "Faction" | "Factions" => Glyph::Flag,
        "Item" | "Items" => Glyph::Sword,
        "Quest" | "Quests" => Glyph::Spark,
        "Event" | "Timeline" => Glyph::Clock,
        _ => Glyph::Note,
    }
}

/// Direction of a visible direct link relative to the inspected entry.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Default, Serialize, Deserialize)]
pub enum Direction {
    /// Include links in both directions.
    #[default]
    Both,
    /// Other entries that link here.
    Incoming,
    /// Targets of links on this entry.
    Outgoing,
}

impl Direction {
    /// Direction of a direct link relative to the focused entry. Shared
    /// evidence and indirect paths are not direct links.
    pub const fn from_edges(incoming: bool, outgoing: bool) -> Option<Self> {
        match (incoming, outgoing) {
            (true, true) => Some(Self::Both),
            (true, false) => Some(Self::Incoming),
            (false, true) => Some(Self::Outgoing),
            (false, false) => None,
        }
    }

    /// Pair the symbol with a direction label in reading views.
    pub const fn symbol(self) -> &'static str {
        match self {
            Self::Both => "↔",
            Self::Incoming => "←",
            Self::Outgoing => "→",
        }
    }

    /// Include references to the focus.
    pub fn inbound(self) -> bool {
        self != Self::Outgoing
    }

    /// Include references from the focus.
    pub fn outbound(self) -> bool {
        self != Self::Incoming
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_and_direction_are_stable_across_hosts() {
        assert_eq!(collection_glyph("Item"), collection_glyph("Items"));
        assert_eq!(collection_glyph("Monster"), Glyph::D20);
        assert_eq!(collection_glyph("handout"), Glyph::Note);
        assert!(!Direction::Incoming.outbound());
        assert!(!Direction::Outgoing.inbound());
        let both = Direction::default();
        assert!(both.inbound() && both.outbound());
        assert_eq!(serde_json::json!(both), "Both");
    }
}
