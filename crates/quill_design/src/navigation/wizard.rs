//! Navigation advice only. Hosts still verify each request and discard stale scopes.

/// Next step on a missing or changed campaign association.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WizardAccess {
    /// No active authenticated link.
    Connect,
    /// No campaign selected.
    Select,
    /// The current role cannot design.
    OwnerOnly,
    /// The host may offer its authorisation check.
    Open,
}

impl WizardAccess {
    /// Derive from live host state, never from a previously open draft.
    pub const fn check(connected: bool, selected: bool, owner: bool) -> Self {
        if !connected {
            Self::Connect
        } else if !selected {
            Self::Select
        } else if !owner {
            Self::OwnerOnly
        } else {
            Self::Open
        }
    }

    /// Recovery copy when a shortcut or handoff goes stale.
    pub const fn guidance(self) -> &'static str {
        match self {
            Self::Connect => "Reconnect to the campaign server to check wizard access.",
            Self::Select => "Select a linked campaign you own.",
            Self::OwnerOnly => {
                "Only the campaign owner can use the wizard. Ask them to manage this campaign’s creations."
            }
            Self::Open => "Campaign access changed. Reopen the wizard.",
        }
    }
}

/// Snapshot of the authorised editor. No campaign identifiers or relay details.
#[derive(Debug, Clone, Copy)]
pub struct WizardReview {
    /// System supports the Foundry workflow.
    pub pf2e: bool,
    /// The selected sources allow export.
    pub exportable: bool,
    /// The configured provider supports creation.
    pub provider: bool,
    /// All cited sources were reviewed.
    pub reviewed: bool,
    /// An attachment needs a paired destination.
    pub artwork: bool,
    /// The configured relay has a paired GM destination.
    pub paired: bool,
}

impl WizardReview {
    /// Browser transport is absent on native editors. Only the browser can send.
    pub const fn guidance(self, secure_browser: Option<bool>) -> &'static str {
        if !self.pf2e {
            "5e drafts stay in PWQ. Save, edit or copy to another 5e campaign."
        } else if !self.exportable {
            "Source terms prevent copying or exporting this entry."
        } else if matches!(secure_browser, Some(false)) {
            "Use HTTPS to request Foundry review. You can still save drafts."
        } else if !self.reviewed && secure_browser.is_none() {
            "Review cited sources in the browser Campaign wizard before copying this entry."
        } else if !self.provider {
            "No review destination. Check the campaign relay and GM access, then refresh."
        } else if !self.reviewed {
            "Review the cited sources before copying or sending."
        } else if self.artwork && !self.paired {
            "Pair a supported Foundry relay before sending artwork."
        } else if secure_browser.is_none() {
            "Open Campaign wizard in the browser to send this entry for GM approval."
        } else if self.paired {
            "The active GM approves each copy in Foundry. Your original stays in PWQ."
        } else {
            "Your creations stay in PWQ. Sending a copy to Foundry requires a separate review."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_ownership_never_offers_an_offline_or_unscoped_reopen() {
        assert_eq!(WizardAccess::check(true, true, true), WizardAccess::Open);
        assert_eq!(
            WizardAccess::check(true, true, false),
            WizardAccess::OwnerOnly
        );
        assert_eq!(WizardAccess::check(true, false, true), WizardAccess::Select);
        assert_eq!(
            WizardAccess::check(false, true, true),
            WizardAccess::Connect
        );
    }

    #[test]
    fn review_prerequisites_precede_native_handoff() {
        let mut view = WizardReview {
            pf2e: true,
            exportable: true,
            provider: true,
            reviewed: true,
            artwork: true,
            paired: true,
        };
        assert!(view.guidance(None).contains("browser"));
        assert!(view.guidance(Some(true)).contains("active GM"));
        view.paired = false;
        assert!(view.guidance(None).contains("artwork"));
        view.reviewed = false;
        assert!(view.guidance(None).contains("cited sources"));
        view.exportable = false;
        assert!(view.guidance(None).contains("Source terms"));
    }
}
