//! Closed vocabulary shared by the server manifest reader and the UI hosts.
//! Sections bind to existing, authorised host values, never to a URL or query.
use serde::{Deserialize, Serialize};

/// A single declared dashboard section, prior to validation.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Section {
    /// Host component type.
    pub component: String,
    /// Optional short label.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Host-owned read model.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Host-owned action.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<String>,
    /// Bundled glyph name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Unit of a usage meter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
}

/// A validated component and its data or action, without provider-specific identifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Binding {
    /// Current account plan.
    Summary,
    /// Object storage in bytes.
    Storage,
    /// Owned campaigns.
    Campaigns,
    /// Model input in bytes.
    Intelligence,
    /// Monthly model budget.
    Budget,
    /// Current offers from the authorised capabilities snapshot.
    Offers,
    /// Open the subscription manager on explicit confirmation.
    Manage,
    /// Navigate to the comparison table locally.
    Compare,
    /// Currently selected workspace.
    WorkspaceOverview,
    /// Number of accessible campaigns in the current workspace.
    WorkspaceCampaigns,
    /// Currently selected campaign.
    CampaignOverview,
    /// Number of accessible sessions.
    SessionCount,
    /// Navigate to Sessions.
    Sessions,
    /// Navigate to Notebook.
    Notebook,
}

/// Only names of known, bundled assets are supported.
pub fn icon(name: &str) -> bool {
    matches!(name, "book" | "spark" | "credit-card" | "receipt")
}

/// Single-line plain text without directional overrides.
pub fn label(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max
        && !value.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

/// Check the entire tuple, so a source cannot be relabelled with a different unit
/// or attached to a component that would trigger an action.
pub fn binding(s: &Section) -> Option<Binding> {
    if s.title.as_ref().is_some_and(|v| !label(v, 64))
        || s.icon.as_deref().is_some_and(|v| !icon(v))
    {
        return None;
    }
    Some(
        match (
            s.component.as_str(),
            s.source.as_deref(),
            s.format.as_deref(),
            s.action.as_deref(),
        ) {
            ("summary-card", Some("account.subscription"), None, None) => Binding::Summary,
            ("usage-meter", Some("account.storage"), Some("bytes"), None) => Binding::Storage,
            ("usage-meter", Some("account.campaigns"), Some("count"), None) => Binding::Campaigns,
            ("usage-meter", Some("account.intelligence"), Some("bytes"), None) => {
                Binding::Intelligence
            }
            ("usage-meter", Some("account.budget"), Some("currency"), None) => Binding::Budget,
            ("comparison-table", Some("catalogue.plans"), None, None) => Binding::Offers,
            ("action", None, None, Some("billing.manage")) => Binding::Manage,
            ("action", None, None, Some("billing.compare")) => Binding::Compare,
            ("summary-card", Some("workspace.overview"), None, None) => Binding::WorkspaceOverview,
            ("usage-meter", Some("workspace.campaigns"), Some("count"), None) => {
                Binding::WorkspaceCampaigns
            }
            ("summary-card", Some("campaign.overview"), None, None) => Binding::CampaignOverview,
            ("usage-meter", Some("campaign.sessions"), Some("count"), None) => {
                Binding::SessionCount
            }
            ("action", None, None, Some("campaign.sessions")) => Binding::Sessions,
            ("action", None, None, Some("campaign.notebook")) => Binding::Notebook,
            _ => return None,
        },
    )
}

/// Validate scope and unique bindings. Only the operator-selected billing provider
/// may declare account dashboards. Each host still checks current user grants.
pub fn dashboard(location: &str, billing: bool, sections: &[Section]) -> bool {
    if !(1..=12).contains(&sections.len()) {
        return false;
    }
    let mut seen = Vec::with_capacity(sections.len());
    for section in sections {
        let Some(kind) = binding(section) else {
            return false;
        };
        let allowed = match kind {
            Binding::WorkspaceOverview | Binding::WorkspaceCampaigns => location == "workspace",
            Binding::CampaignOverview
            | Binding::SessionCount
            | Binding::Sessions
            | Binding::Notebook => location == "campaign",
            _ => billing && location == "account",
        };
        if !allowed || seen.contains(&kind) {
            return false;
        }
        seen.push(kind);
    }
    !seen.contains(&Binding::Compare) || seen.contains(&Binding::Offers)
}

/// How to present an authorised page. Inline retains the original host placement.
#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum Presentation {
    /// Embed in the existing host surface.
    #[default]
    Inline,
    /// A dedicated body with a way back.
    Workspace,
    /// An overlay above the current surface.
    Modal,
}

/// Host-owned shortcut regions. A shortcut never grants access to its target.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "kebab-case")]
pub enum Slot {
    /// Main navigation.
    Navbar,
    /// Knowledge sub-navigation.
    Knowledge,
    /// Signed-in or local profile menu.
    AccountMenu,
}

/// Reject duplicate placement rather than silently shadowing a shortcut.
pub fn valid_slots(slots: &[Slot]) -> bool {
    slots.len() <= 3
        && slots
            .iter()
            .enumerate()
            .all(|(i, s)| !slots[..i].contains(s))
}
