//! Ordered, platform-independent navigation. Hosts supply available capabilities
//! and translate labels at render time. Visibility is never an access check.
use crate::Glyph;

/// Campaign destinations in presentation order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Destination {
    /// Session history or the selected session's transcript.
    Sessions,
    /// Personal notes and shared documents.
    Notebook,
    /// Journal and visual exploration.
    Knowledge,
    /// Visible Foundry events.
    Foundry,
}

impl Destination {
    /// Text catalogue key for the desktop workspace.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Sessions => "Sessions",
            Self::Notebook => "Notebook",
            Self::Knowledge => "Knowledge",
            Self::Foundry => "Foundry",
        }
    }

    /// Default navigation glyph.
    pub const fn icon(self) -> Glyph {
        match self {
            Self::Sessions => Glyph::Headphones,
            Self::Notebook => Glyph::Book,
            Self::Knowledge => Glyph::Graph,
            Self::Foundry => Glyph::Fort,
        }
    }
}

/// Main destinations shared across the desktop and authorised browser views.
pub fn destinations(sessions: bool, foundry: bool) -> impl Iterator<Item = Destination> {
    use Destination::{Foundry, Knowledge, Notebook, Sessions};
    [Sessions, Notebook, Knowledge, Foundry]
        .into_iter()
        .filter(move |item| match item {
            Sessions => sessions,
            Foundry => foundry,
            _ => true,
        })
}

/// Knowledge tools. A host with no transfer capability omits Transfer.
pub const KNOWLEDGE: [(&str, Glyph); 5] = [
    ("Journal", Glyph::Book),
    ("Board", Glyph::Board),
    ("Graph", Glyph::Graph),
    ("Timeline", Glyph::Clock),
    ("Transfer", Glyph::Transfer),
];
