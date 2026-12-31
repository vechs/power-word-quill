//! Only presentation values cross from the host to a Graph card. The host
//! retains the target identity and rechecks access before dispatching.
use crate::{
    Glyph, journal,
    knowledge::{KnowledgeCard, collection_glyph},
};

/// Primary interaction of a visible card.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum ActivateCard {
    /// Open the focused entry.
    Read,
    /// Centre the diagram on a linked entry.
    Follow,
}

/// The same title, source badge, symbol and action for each rendering engine.
#[derive(Debug)]
pub struct GraphCard {
    /// Authorised display fields.
    pub card: KnowledgeCard,
    /// What happens when this card is activated.
    pub action: ActivateCard,
}

impl GraphCard {
    /// Fixed name shared by translated cards and the default presentation.
    pub fn label_key(collection: usize) -> &'static str {
        journal::COLLECTIONS
            .get(collection)
            .copied()
            .unwrap_or("Notebook")
    }

    /// The first card is always the centre of the current diagram.
    pub fn new(index: usize, collection: usize, title: &str, origin: &str) -> Self {
        let label = Self::label_key(collection);
        let mut card = KnowledgeCard::compact(label, collection_glyph(label), title);
        card.origin = origin.into();
        Self {
            card,
            action: if index == 0 {
                ActivateCard::Read
            } else {
                ActivateCard::Follow
            },
        }
    }
}

/// The common header of the inspector. Source actions remain permission scoped.
#[derive(Debug)]
pub struct EntryHeading {
    /// Localisable collection label.
    pub label: &'static str,
    /// Symbol for this collection.
    pub glyph: Glyph,
    /// First visible line of the entry.
    pub summary: String,
}

impl EntryHeading {
    /// Extract the same limited Markdown preview on every host.
    pub fn new(collection: usize, body: &str) -> Self {
        let label = journal::collection_name(collection);
        Self {
            label,
            glyph: collection_glyph(label),
            summary: journal::preview_text(body, 600),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cards_and_inspector_share_collection_identity_and_keep_text_inert() {
        for (index, label) in journal::COLLECTIONS.iter().enumerate() {
            let hub = GraphCard::new(0, index, "Gate", "PWQ");
            let neighbour = GraphCard::new(1, index, "Beacon", "Server copy");
            let heading = EntryHeading::new(index, "\n> **Lamp** and *fog*\nUnrelated");
            assert_eq!(hub.action, ActivateCard::Read);
            assert_eq!(neighbour.action, ActivateCard::Follow);
            assert_eq!(hub.card.category, *label);
            assert_eq!(neighbour.card.glyph, heading.glyph);
            assert_eq!(heading.summary, "Lamp and fog");
        }
    }
}
