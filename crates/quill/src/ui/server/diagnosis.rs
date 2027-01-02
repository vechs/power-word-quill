//! Fixed failure categories only. Never return the provider's error body.
use super::*;
use crate::server::Fault;
use std::io::ErrorKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LoginIssue {
    Network,
    Busy,
    Interrupted,
    Expired,
    Denied,
    Incompatible,
    Unknown,
}

impl From<std::io::Error> for LoginIssue {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            ErrorKind::NotConnected => Self::Network,
            ErrorKind::Interrupted => Self::Interrupted,
            ErrorKind::TimedOut => Self::Expired,
            ErrorKind::PermissionDenied => Self::Denied,
            ErrorKind::WouldBlock => Self::Busy,
            _ => Self::Unknown,
        }
    }
}

impl LoginIssue {
    pub(super) fn status(self) -> &'static str {
        match self {
            Self::Network => "Could not reach the server. Check the connection and try again.",
            Self::Busy => "Server busy. Wait a moment and try again.",
            Self::Interrupted => "Sign-in interrupted. Try again.",
            Self::Expired => "Sign-in timed out. Start again.",
            Self::Denied => "Sign-in was not approved. Check your sign-in method and try again.",
            Self::Incompatible => {
                "This desktop and server use different API versions. Check for a compatible release."
            }
            Self::Unknown => "Sign-in failed or expired. Check your server and try again.",
        }
    }
}

pub(super) fn workspaces(api: &Api) -> Result<Vec<Workspace>, LoginIssue> {
    api.workspaces().map_err(|error| {
        if error
            .downcast_ref::<std::io::Error>()
            .is_some_and(|e| e.kind() == ErrorKind::Unsupported)
        {
            return LoginIssue::Incompatible;
        }
        match Fault::classify(error.as_ref()) {
            Fault::Offline => LoginIssue::Network,
            Fault::Busy => LoginIssue::Busy,
            Fault::Expired | Fault::Credential | Fault::Access => LoginIssue::Denied,
            _ => LoginIssue::Unknown,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failures_retain_actions_without_details() {
        for (kind, issue) in [
            (ErrorKind::NotConnected, LoginIssue::Network),
            (ErrorKind::Interrupted, LoginIssue::Interrupted),
            (ErrorKind::PermissionDenied, LoginIssue::Denied),
            (ErrorKind::WouldBlock, LoginIssue::Busy),
        ] {
            let result = LoginIssue::from(std::io::Error::new(kind, "synthetic-private"));
            assert_eq!(result, issue);
            assert!(!result.status().contains("synthetic-private"));
        }
    }
}
