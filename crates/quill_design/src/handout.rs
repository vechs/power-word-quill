//! Shared public handout controls. Never put a bearer code in a view value.
/// Lifetime of a link issued from the reader.
pub const MINUTES: u16 = 60;

/// Actions offered for an eligible campaign handout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Read status without issuing a link.
    Check,
    /// Confirm creation and copy the URL once.
    Issue,
    /// Review the active link before revoking.
    ReviewRevoke,
    /// Revoke the reviewed grant.
    Revoke,
}

impl Action {
    /// Visible control label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Check => "Public link",
            Self::Issue => "Create and copy 1-hour link",
            Self::ReviewRevoke => "Revoke link",
            Self::Revoke => "Confirm revocation",
        }
    }
}

/// Confirmation shown before disclosure.
pub const WARNING: &str = "Anyone with the link can read and copy this title and text for one hour without signing in. Images, secret blocks and discussion stay private. Editing this handout ends access.";
/// Confirmation shown before revocation.
pub const REVOKE: &str = "Stop access for everyone with this link? Readers may have kept copies.";
