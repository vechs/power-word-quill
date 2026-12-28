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

/// Session inspector destinations shared between native and browser hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SessionTool {
    /// Session reference catalogue.
    #[default]
    References,
    /// Marked transcript passages.
    Highlights,
    /// Active session cast.
    Actors,
    /// Session chapters and campaign review.
    Curate,
}
impl SessionTool {
    /// Desktop inspector width in logical pixels.
    pub const WIDTH: f32 = 400.;
    /// Tab order in both hosts.
    pub const ALL: [Self; 4] = [
        Self::References,
        Self::Highlights,
        Self::Actors,
        Self::Curate,
    ];

    /// Text catalogue key.
    pub const fn title(self) -> &'static str {
        match self {
            Self::References => "References",
            Self::Highlights => "Highlights",
            Self::Actors => "Actors",
            Self::Curate => "Curate",
        }
    }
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

/// Knowledge toolbar layout. The caller supplies availability and dispatches
/// the selected action. Permission checks remain with the data provider.
#[derive(Clone, Copy, Debug)]
pub struct KnowledgeHeader {
    /// Hosts without an import or export provider omit the transfer route.
    pub transfer: bool,
}

impl KnowledgeHeader {
    /// Keys translated at the UI boundary.
    pub const TITLE: &'static str = "Knowledge";
    /// Search label.
    pub const SEARCH: &'static str = "Search campaign";
    /// Create action.
    pub const NEW: &'static str = "New entry";
    /// Hide inactive captions below this logical width.
    pub const COMPACT: f32 = 1150.;
    /// Collapse the title and creation caption below this width.
    pub const NARROW: f32 = 790.;
    /// Standard campaign field width.
    pub const FIELD: f32 = 205.;
    /// Compact field width.
    pub const SHORT_FIELD: f32 = 150.;
    /// Field height.
    pub const HEIGHT: f32 = 37.;

    /// The ordered destinations supported by this host.
    pub fn pages(&self) -> impl Iterator<Item = KnowledgePage> {
        KnowledgePage::ALL
            .into_iter()
            .filter(|p| self.transfer || *p != KnowledgePage::Transfer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_transfer_depends_on_provider_availability() {
        for transfer in [false, true] {
            let header = KnowledgeHeader { transfer };
            assert_eq!(
                header.pages().collect::<Vec<_>>(),
                &KnowledgePage::ALL[..if transfer { 5 } else { 4 }]
            );
        }
    }
}
