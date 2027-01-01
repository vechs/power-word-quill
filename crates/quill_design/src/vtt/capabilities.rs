//! Operator selection and transport capabilities. A capability never grants access.
use super::Provider;

/// Functions the selected adapter can provide after the host checks grants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    /// Read authorised documents.
    Library,
    /// Receive live public events.
    Events,
    /// Send a proposal for separate GM approval.
    Publish,
    /// Inspect an explicitly reviewed character selection.
    CharacterSelection,
}

impl Provider {
    /// Stable display order in campaign settings.
    pub const ALL: [Self; 2] = [Self::Foundry, Self::Owlbear];

    /// Recognise a configured provider, rejecting unknown IDs.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    /// Stable API identifier.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::Foundry => "foundry",
            Self::Owlbear => "owlbear",
        }
    }

    /// Campaign picker label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Foundry => "Foundry VTT",
            Self::Owlbear => "Owlbear Rodeo · read only",
        }
    }

    /// Check transport capabilities, independently of the current role.
    #[must_use]
    pub const fn supports(self, capability: Capability) -> bool {
        match self {
            Self::Foundry => matches!(
                capability,
                Capability::Library | Capability::Events | Capability::Publish
            ),
            Self::Owlbear => matches!(capability, Capability::CharacterSelection),
        }
    }
}

/// Drafting belongs to a campaign. No active world or selected tabletop is required.
#[must_use]
pub fn can_design(role: &str) -> bool {
    matches!(role, "gm" | "owner")
}

/// Unknown and disconnected providers have no transport capabilities.
#[must_use]
pub fn supports(id: &str, capability: Capability) -> bool {
    Provider::from_id(id).is_some_and(|provider| provider.supports(capability))
}

#[test]
fn select_only_advertised_functions() {
    assert!(can_design("gm"));
    assert!(can_design("owner"));
    for role in ["", "player", "editor"] {
        assert!(!can_design(role));
    }
    for capability in [Capability::Library, Capability::Events, Capability::Publish] {
        assert!(supports("foundry", capability));
        for id in ["owlbear", "none", "", "other"] {
            assert!(!supports(id, capability));
        }
    }
    assert!(supports("owlbear", Capability::CharacterSelection));
    assert!(!supports("foundry", Capability::CharacterSelection));
}
