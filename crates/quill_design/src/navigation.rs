//! Ordered, platform-independent navigation. Hosts supply available capabilities
//! and translate labels at render time. Visibility is never an access check.
use crate::Glyph;

/// Campaign picker endpoint. The preceding cloud button already opens sync status.
/// Hosts choose whether campaign administration is available for this account.
pub const fn campaign_control(editable: bool) -> (&'static str, Glyph) {
    if editable {
        ("Campaign settings", Glyph::Edit)
    } else {
        ("Campaign details", Glyph::Book)
    }
}

/// Campaign cloud status and its translatable name. A deliberate pause or
/// transport loss takes precedence over stale in-flight work. Hosts supply
/// (receiving, sending) only for the visible campaign.
pub fn cloud_status(online: bool, paused: bool, direction: (bool, bool)) -> (Glyph, &'static str) {
    if paused {
        return (Glyph::CloudOffline, "Sync paused");
    }
    if !online {
        return (Glyph::CloudOffline, "Offline");
    }
    match direction {
        (true, true) => (Glyph::CloudExchange, "Uploading and downloading"),
        (false, true) => (Glyph::CloudUpload, "Uploading"),
        (true, false) => (Glyph::CloudDownload, "Downloading"),
        _ => (Glyph::CloudConnected, "Connected"),
    }
}

/// Keep optional sections' direction cues consistent across hosts.
pub const fn disclosure_glyph(expanded: bool) -> Glyph {
    if expanded {
        Glyph::ChevronDown
    } else {
        Glyph::ChevronRight
    }
}

/// Profile sections offered by browser hosts, in keyboard traversal order.
pub const PREFERENCE_TABS: [(&str, Glyph); 4] = [
    ("General", Glyph::Settings),
    ("Theme", Glyph::Palette),
    ("Hotkeys", Glyph::Keyboard),
    ("Playback", Glyph::Headphones),
];

/// One mark for all account buttons. Omit the domain of an email address.
/// An absent account has its own mark, distinct from a signed-in profile
/// whose public name is temporarily unavailable.
pub fn avatar(name: Option<&str>) -> String {
    let Some(name) = name else {
        return "?".into();
    };
    let mut words = name
        .split('@')
        .next()
        .unwrap_or_default()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty());
    let Some(first) = words.next() else {
        return "PW".into();
    };
    let mut chars = first.chars();
    let initial = chars.next();
    let last = words
        .next_back()
        .and_then(|s| s.chars().next())
        .or_else(|| chars.next());
    initial
        .into_iter()
        .chain(last)
        .flat_map(char::to_uppercase)
        .take(2)
        .collect()
}

/// Shared presentation for the active capture group. The host supplies
/// elapsed audio time (excluding pauses) and owns the actual recording.
#[derive(Debug)]
pub struct RecordingBar {
    /// Clock displayed in the return-to-live button.
    pub clock: String,
    /// Localisable active state.
    pub status: &'static str,
    /// The visible action and glyph swap together when capture pauses.
    pub toggle: (&'static str, Glyph),
}

impl RecordingBar {
    /// Build only for active captures. Starting and finalising have no transport.
    pub fn new(seconds: u64, paused: bool) -> Self {
        Self {
            clock: format!(
                "{:02}:{:02}:{:02}",
                seconds / 3600,
                seconds / 60 % 60,
                seconds % 60
            ),
            status: if paused { "Paused" } else { "Recording" },
            toggle: if paused {
                ("Resume", Glyph::Play)
            } else {
                ("Pause", Glyph::Pause)
            },
        }
    }
}

/// Campaign destinations in presentation order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Destination {
    /// Session history or the selected session's transcript.
    #[default]
    Sessions,
    /// Personal notes and shared documents.
    Notebook,
    /// Journal and visual exploration.
    Knowledge,
    /// Visible Foundry events.
    Foundry,
    /// GM-authorised campaign library and creation tools.
    Wizard,
}

impl Destination {
    /// Text catalogue key for the desktop workspace.
    pub const fn title(self) -> &'static str {
        match self {
            Self::Sessions => "Sessions",
            Self::Notebook => "Notebook",
            Self::Knowledge => "Knowledge",
            Self::Foundry => "Foundry",
            Self::Wizard => "Campaign wizard",
        }
    }

    /// Default navigation glyph.
    pub const fn icon(self) -> Glyph {
        match self {
            Self::Sessions => Glyph::Headphones,
            Self::Notebook => Glyph::Book,
            Self::Knowledge => Glyph::Graph,
            Self::Foundry => Glyph::Anvil,
            Self::Wizard => Glyph::WandMagic,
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

/// Add the optional GM workspace without changing the order of the other
/// destinations. Hosts must supply the current campaign grant independently
/// of Foundry access.
pub fn campaign_destinations(
    sessions: bool,
    foundry: bool,
    wizard: bool,
) -> impl Iterator<Item = Destination> {
    destinations(sessions, foundry).chain(wizard.then_some(Destination::Wizard))
}

/// Layout for a single, already authorised campaign link. The three main
/// destinations keep their slots even when a secondary page is active.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CampaignLink {
    /// Whether to include this destination in the tab strip.
    pub bar: bool,
    /// Position within the strip, preserving provider order inside a slot.
    pub slot: u8,
}

/// Which campaign bar position can host an authorised destination.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CampaignSlot {
    /// Sessions, Notebook and Knowledge.
    Main,
    /// Home, Foundry and Jobs use the phone menu.
    Secondary,
    /// Audio appears instead of Sessions for audio-only grants.
    Audio,
}

impl CampaignLink {
    /// Audio takes the Sessions slot when transcript access is missing.
    pub fn place(compact: bool, kind: CampaignSlot, sessions: bool, current: bool) -> Self {
        let fixed = match kind {
            CampaignSlot::Audio => !sessions,
            CampaignSlot::Main => true,
            CampaignSlot::Secondary => !compact,
        };
        Self {
            // The active secondary page identifies itself in its heading and
            // drawer. The phone's three primary destinations never reflow.
            bar: fixed || (!compact && current),
            slot: u8::from(!compact || kind != CampaignSlot::Audio),
        }
    }
}

/// Match a translated page title locally. All terms must be present.
pub fn page_matches(title: &str, query: &str) -> bool {
    let title = title.to_lowercase();
    query
        .split_whitespace()
        .all(|term| title.contains(&term.to_lowercase()))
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
    #[test]
    fn campaign_wizard_needs_its_own_grant() {
        use super::{Destination::*, campaign_destinations};
        assert_eq!(
            campaign_destinations(true, true, false).collect::<Vec<_>>(),
            [Sessions, Notebook, Knowledge, Foundry]
        );
        assert_eq!(
            campaign_destinations(false, false, true).collect::<Vec<_>>(),
            [Notebook, Knowledge, Wizard]
        );
        assert_eq!(campaign_destinations(true, true, true).last(), Some(Wizard));
    }

    #[test]
    fn campaign_link_placement_separates_secondary_pages_and_audio_only_access() {
        use super::{CampaignLink, CampaignSlot};
        let main = CampaignLink::place(true, CampaignSlot::Main, true, false);
        let jobs = CampaignLink::place(true, CampaignSlot::Secondary, true, true);
        let audio = CampaignLink::place(true, CampaignSlot::Audio, false, false);
        assert!(audio.bar && audio.slot < main.slot);
        assert!(!jobs.bar);
        assert!(!CampaignLink::place(true, CampaignSlot::Audio, true, true).bar);
        assert!(CampaignLink::place(false, CampaignSlot::Audio, true, true).bar);
        assert!(!CampaignLink::place(true, CampaignSlot::Secondary, true, false).bar);
        assert!(CampaignLink::place(false, CampaignSlot::Secondary, true, false).bar);
        assert!(!CampaignLink::place(false, CampaignSlot::Audio, true, false).bar);
    }

    use super::*;

    #[test]
    fn paused_and_disconnected_states_override_activity_and_remain_distinct() {
        for (direction, glyph, text) in [
            ((false, false), Glyph::CloudConnected, "Connected"),
            ((true, false), Glyph::CloudDownload, "Downloading"),
            ((false, true), Glyph::CloudUpload, "Uploading"),
            (
                (true, true),
                Glyph::CloudExchange,
                "Uploading and downloading",
            ),
        ] {
            assert_eq!(cloud_status(true, false, direction), (glyph, text));
            assert_eq!(
                cloud_status(false, false, direction),
                (Glyph::CloudOffline, "Offline")
            );
            for online in [true, false] {
                assert_eq!(
                    cloud_status(online, true, direction),
                    (Glyph::CloudOffline, "Sync paused")
                );
            }
        }
    }

    #[test]
    fn account_marks_distinguish_sign_in_and_never_include_email_domains() {
        assert_eq!(avatar(None), "?");
        assert_eq!(avatar(Some("")), "PW");
        assert_eq!(avatar(Some("robin.lark@example.test")), "RL");
        assert_eq!(avatar(Some("é@example.test")), "É");
        assert_eq!(avatar(Some("Robin North Lark")), "RL");
        assert_eq!(avatar(Some("林.雲")), "林雲");
        assert_eq!(avatar(Some("ßon")), "SS");
    }

    #[test]
    fn transport_keeps_the_recording_clock_and_swaps_the_action() {
        let live = RecordingBar::new(45_023, false);
        assert_eq!(live.clock, "12:30:23");
        assert_eq!(live.toggle, ("Pause", Glyph::Pause));
        let paused = RecordingBar::new(45_023, true);
        assert_eq!(live.clock, paused.clock);
        assert_eq!(paused.status, "Paused");
        assert_eq!(paused.toggle, ("Resume", Glyph::Play));
    }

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
