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

/// Knowledge navigation shared between native and browser hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum KnowledgePage {
    /// Browse and edit one document.
    #[default]
    Journal,
    /// Group entries by verification status.
    Board,
    /// Traverse the links of a selected document.
    Graph,
    /// Sort entries by story date.
    Timeline,
    /// Transfer a document between available providers.
    Transfer,
}

impl KnowledgePage {
    /// Canonical display order.
    pub const ALL: [Self; 5] = [
        Self::Journal,
        Self::Board,
        Self::Graph,
        Self::Timeline,
        Self::Transfer,
    ];

    /// Display label.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Journal => "Journal",
            Self::Board => "Board",
            Self::Graph => "Graph",
            Self::Timeline => "Timeline",
            Self::Transfer => "Transfer",
        }
    }

    /// Recognise a host navigation command.
    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|tab| tab.as_str().eq_ignore_ascii_case(name))
    }
}

impl KnowledgePage {
    /// The default glyph for this page.
    pub const fn icon(self) -> Glyph {
        match self {
            Self::Journal => Glyph::Book,
            Self::Board => Glyph::Board,
            Self::Graph => Glyph::Graph,
            Self::Timeline => Glyph::Clock,
            Self::Transfer => Glyph::Transfer,
        }
    }
}

/// Knowledge tools. A host with no transfer capability omits Transfer.
pub const KNOWLEDGE: [(&str, Glyph); 5] = {
    let mut pages = [("", Glyph::Book); 5];
    let mut i = 0;
    while i < pages.len() {
        let page = KnowledgePage::ALL[i];
        pages[i] = (page.as_str(), page.icon());
        i += 1;
    }
    pages
};
