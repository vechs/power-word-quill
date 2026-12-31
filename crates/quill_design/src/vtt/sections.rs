//! Current, authorised VTT library categories and navigation.
use crate::Glyph;
use serde::Deserialize;

/// Shared order, navigation labels and glyphs for live library views.
#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum LibrarySection {
    /// World journal pages.
    #[default]
    Journal,
    /// Actor sheets.
    Actor,
    /// World and inventory items.
    Item,
    /// Scenes and map links.
    Scene,
    /// Compendium directory.
    #[serde(skip)]
    Packs,
    /// Public events.
    #[serde(skip)]
    Events,
}

impl LibrarySection {
    /// Shared order. Hosts omit tabs without a usable capability.
    pub const TABS: [Self; 6] = [
        Self::Journal,
        Self::Actor,
        Self::Item,
        Self::Scene,
        Self::Packs,
        Self::Events,
    ];

    /// Localisation key for fixed navigation text.
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Journal => "Journals",
            Self::Actor => "Actors",
            Self::Item => "Items",
            Self::Scene => "Scenes",
            Self::Packs => "Compendiums",
            Self::Events => "Events",
        }
    }

    /// Wire document kind. Navigation-only destinations cannot be documents.
    #[must_use]
    pub const fn document_kind(self) -> Option<&'static str> {
        match self {
            Self::Journal => Some("journal"),
            Self::Actor => Some("actor"),
            Self::Item => Some("item"),
            Self::Scene => Some("scene"),
            Self::Packs | Self::Events => None,
        }
    }

    /// Host-independent asset key.
    #[must_use]
    pub const fn icon(self) -> &'static str {
        match self {
            Self::Journal => Glyph::Note.path(),
            Self::Actor => Glyph::GroupAdd.path(),
            Self::Item => Glyph::Sword.path(),
            Self::Scene => Glyph::Pin.path(),
            Self::Packs => Glyph::Folder.path(),
            Self::Events => Glyph::History.path(),
        }
    }

    /// Default private destination for an explicit local copy.
    #[must_use]
    pub const fn destination(self) -> Option<&'static str> {
        match self {
            Self::Journal => Some("Notebook"),
            Self::Actor => Some("Cast"),
            Self::Item => Some("Knowledge"),
            Self::Scene | Self::Packs | Self::Events => None,
        }
    }
}

#[test]
fn only_documents_are_decodable_as_library_entries() {
    for kind in LibrarySection::TABS {
        let name = kind.document_kind().unwrap_or_else(|| kind.label_key());
        assert_eq!(
            serde_json::from_value::<LibrarySection>(serde_json::json!(name)).ok(),
            kind.document_kind().map(|_| kind)
        );
    }
}
