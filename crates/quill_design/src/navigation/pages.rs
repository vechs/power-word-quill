//! Destination identity is stable across renderers, translated labels and bookmarks.
//! Hosts still check the actual document and account before dispatching an action.
use crate::Glyph;

/// Renderer which owns the final action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    /// Native GPUI.
    Desktop,
    /// Browser, including narrow layouts.
    Browser,
    /// Native mobile.
    Android,
}

/// Minimum capability to present a destination. The host supplies fresh grants.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Access {
    /// Always available on a supported host.
    Public,
    /// Signed-in account.
    Account,
    /// Selected workspace.
    Workspace,
    /// Readable campaign, possibly local.
    Campaign,
    /// Campaign owner tools.
    Owner,
    /// Readable session.
    Transcript,
    /// A recording grant.
    Audio,
    /// Editable and copyable transcript.
    Jobs,
    /// Available VTT integration.
    Foundry,
    /// Authorised transfer provider.
    Transfer,
}

macro_rules! pages {
    ($($key:ident, $title:literal, $icon:ident, $route:literal, $tab:literal, $access:ident, [$($host:ident),+];)+) => {
        /// Canonical destinations. Parent actions may resolve to a remembered child.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Page { $(#[doc=$title] $key,)+ }
        impl Page {
            /// Every destination, including platform-specific ones.
            pub const ALL: &'static [Self] = &[$(Self::$key,)+];
            /// Label key, translated by the host.
            pub const fn title(self) -> &'static str {match self {$(Self::$key=>$title,)+}}
            /// Semantic glyph for this destination.
            pub const fn icon(self) -> Glyph {match self {$(Self::$key=>Glyph::$icon,)+}}
            /// Public route segment, without a deployment prefix.
            pub const fn route(self) -> &'static str {match self {$(Self::$key=>$route,)+}}
            /// Internal controller key, independent of localisation.
            pub const fn tab(self) -> &'static str {match self {$(Self::$key=>$tab,)+}}
            /// Minimal capability used for presentation.
            pub const fn access(self) -> Access {match self {$(Self::$key=>Access::$access,)+}}
            /// Whether the host has an implementation or handoff for this destination.
            pub const fn supports(self, platform: Platform) -> bool {
                match self {$(Self::$key=>matches!(platform,$(Platform::$host)|+),)+}
            }
        }
    }
}

pages! {
    Home, "Home", Home, "campaigns", "Home", Workspace, [Desktop,Browser,Android];
    Sessions, "Sessions", Headphones, "sessions", "Transcript", Transcript, [Desktop,Browser,Android];
    Notebook, "Notebook", Book, "notebook", "Notebook", Campaign, [Desktop,Browser,Android];
    Knowledge, "Knowledge", Graph, "knowledge", "KnowledgeHome", Campaign, [Desktop,Browser,Android];
    Journal, "Journal", Book, "journal", "Knowledge", Campaign, [Desktop,Browser,Android];
    Board, "Board", Board, "board", "Board", Campaign, [Desktop,Browser,Android];
    Graph, "Graph", Graph, "graph", "Graph", Campaign, [Desktop,Browser,Android];
    Timeline, "Timeline", Clock, "timeline", "Timeline", Campaign, [Desktop,Browser,Android];
    Prepare, "Prepare", Spark, "prepare", "Prepare", Campaign, [Desktop,Browser,Android];
    Transfer, "Transfer", Transfer, "transfer", "Transfer", Transfer, [Desktop,Browser,Android];
    Personal, "My knowledge", Book, "personal", "Personal", Account, [Browser];
    Workspace, "Workspace", Group, "workspace", "Workspace", Workspace, [Browser];
    Foundry, "Foundry", Anvil, "foundry", "Foundry", Foundry, [Desktop,Browser];
    Wizard, "Campaign wizard", WandMagic, "wizard", "Wizard", Owner, [Desktop,Browser,Android];
    Audio, "Audio", AudioBars, "audio", "Audio", Audio, [Desktop,Browser,Android];
    Jobs, "Jobs", Checklist, "jobs", "Jobs", Jobs, [Browser];
    Settings, "Settings", Settings, "settings", "Settings", Public, [Desktop,Browser,Android];
    CampaignAdmin, "Campaign settings", Edit, "campaign-admin", "CampaignAdmin", Campaign, [Desktop,Browser,Android];
    Handoffs, "Campaign transfers", Transfer, "campaign-transfers", "Handoffs", Account, [Desktop,Browser,Android];
    WorkspaceAdmin, "Workspace settings", Folder, "workspace-admin", "WorkspaceAdmin", Workspace, [Desktop,Browser,Android];
    Preferences, "Preferences", Settings, "preferences", "Preferences", Public, [Desktop,Browser,Android];
    LocalSync, "Local Sync", CloudExchange, "local-sync", "LocalSync", Public, [Desktop,Android];
    Server, "PWQ Server", Cloud, "server", "Server", Public, [Desktop,Android];
}

impl Page {
    /// Require both host support and a positive host capability decision.
    pub fn available(self, platform: Platform, grants: impl FnOnce(Access) -> bool) -> bool {
        self.supports(platform) && grants(self.access())
    }

    /// Match a controller key.
    pub fn from_tab(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|page| page.tab() == key)
    }

    /// Browser controller tokens predate the public Sessions and Home URL aliases.
    pub const fn token(self) -> &'static str {
        match self {
            Self::Sessions => "transcript",
            Self::Home => "home",
            _ => self.route(),
        }
    }

    /// Only explicit browser pages can be restored from browser history.
    pub fn from_token(key: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|page| {
            *page != Self::Knowledge && page.supports(Platform::Browser) && page.token() == key
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unique_routes_and_explicit_host_grants() {
        let mut routes = std::collections::HashSet::new();
        for &page in Page::ALL {
            assert!(routes.insert(page.route()));
            assert_eq!(Page::from_tab(page.tab()), Some(page));
            assert!(!page.available(Platform::Browser, |_| false));
            if page.supports(Platform::Browser) && page != Page::Knowledge {
                assert_eq!(Page::from_token(page.token()), Some(page));
            }
        }
        assert!(!Page::LocalSync.available(Platform::Browser, |_| true));
        assert!(!Page::Wizard.available(Platform::Android, |access| access != Access::Owner));
        assert_eq!(Page::from_token("local-sync"), None);
        assert_eq!(Page::from_token("knowledge"), None);
    }
}
