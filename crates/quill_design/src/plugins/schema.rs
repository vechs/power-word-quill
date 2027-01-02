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

/// Expand a plugin's private component presets before applying normal host validation.
/// Presets can initialise any registered page, section or control. Instances can
/// change presentation and identity, never the preset's data source or action.
pub fn expand_pages(ui: &serde_json::Value) -> Option<Vec<serde_json::Value>> {
    use serde_json::Value;
    let ui = ui.as_object()?;
    if ui
        .keys()
        .any(|key| !matches!(key.as_str(), "pages" | "components"))
    {
        return None;
    }
    let empty = serde_json::Map::new();
    let presets = match ui.get("components") {
        Some(raw) => raw.as_object()?,
        None => &empty,
    };
    if presets.len() > 32
        || presets.iter().any(|(name, preset)| {
            !(1..=48).contains(&name.len())
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                || !preset.is_object()
                || preset.get("extends").is_some()
                || [
                    ("title", 64),
                    ("text", 512),
                    ("label", 64),
                    ("tab", 32),
                    ("id", 48),
                    ("key", 48),
                ]
                .iter()
                .any(|(key, limit)| {
                    preset
                        .get(key)
                        .is_some_and(|v| !v.as_str().is_some_and(|s| label(s, *limit)))
                })
                || preset
                    .get("icon")
                    .is_some_and(|v| !v.as_str().is_some_and(icon))
                || preset.get("navigation").is_some_and(|v| {
                    !serde_json::from_value::<Vec<Slot>>(v.clone())
                        .is_ok_and(|slots| valid_slots(&slots))
                })
                || preset
                    .get("presentation")
                    .is_some_and(|v| serde_json::from_value::<Presentation>(v.clone()).is_err())
                || !matches!(
                    (preset.get("component"), preset.get("type")),
                    (Some(Value::String(_)), None) | (None, Some(Value::String(_)))
                )
        })
    {
        return None;
    }
    let pages = match ui.get("pages") {
        Some(raw) => raw.as_array()?.as_slice(),
        None => &[],
    };
    if pages.len() > 8 {
        return None;
    }
    let mut used = std::collections::BTreeSet::new();
    let mut budget = 128 * 1024_usize;
    let mut expand = |item: &mut Value| -> Option<()> {
        let instance = item.as_object_mut()?;
        if let Some(name) = instance.remove("extends") {
            let (name, preset) = presets.get_key_value(name.as_str()?)?;
            used.insert(name);
            budget = budget.checked_sub(serde_json::to_vec(preset).ok()?.len())?;
            if instance.keys().any(|key| {
                !matches!(
                    key.as_str(),
                    "id" | "key"
                        | "title"
                        | "text"
                        | "icon"
                        | "label"
                        | "tab"
                        | "presentation"
                        | "navigation"
                        | "location"
                        | "sections"
                        | "controls"
                ) || (preset.get(key).is_some()
                    && matches!(key.as_str(), "location" | "sections" | "controls"))
            }) {
                return None;
            }
            for (key, value) in preset.as_object()? {
                instance.entry(key).or_insert_with(|| value.clone());
            }
        }
        Some(())
    };
    let mut result = pages.to_vec();
    for page in &mut result {
        expand(page)?;
        for field in ["sections", "controls"] {
            if let Some(children) = page.get_mut(field) {
                let children = children.as_array_mut()?;
                if children.len() > 12 {
                    return None;
                }
                for child in children {
                    expand(child)?;
                }
            }
        }
    }
    (used.len() == presets.len()).then_some(result)
}
