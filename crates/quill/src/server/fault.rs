//! Only fixed, content-free outcomes may leave the publication worker.
//! A local file error or HTTP refusal is not evidence of lost connectivity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    Offline,
    Expired,
    Access,
    Credential,
    Conflict,
    TooLarge,
    Busy,
    Rejected,
    Data,
}

// Do not retain an untrusted server response body or present it as UI text.
#[derive(Debug)]
pub(super) struct CredentialDenied;

impl std::fmt::Display for CredentialDenied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(Fault::Credential.status().0)
    }
}
impl std::error::Error for CredentialDenied {}

impl Fault {
    pub(crate) fn classify(error: &(dyn std::error::Error + 'static)) -> Self {
        use ureq::Error::{ConnectionFailed, HostNotFound, Io, StatusCode, Timeout};
        if error.is::<CredentialDenied>() {
            return Self::Credential;
        }
        match error.downcast_ref::<ureq::Error>() {
            Some(ConnectionFailed | HostNotFound | Io(_) | Timeout(_)) => Self::Offline,
            Some(StatusCode(401)) => Self::Expired,
            Some(StatusCode(403)) => Self::Access,
            Some(StatusCode(409 | 412)) => Self::Conflict,
            Some(StatusCode(413)) => Self::TooLarge,
            Some(StatusCode(408 | 429 | 500..=599)) => Self::Busy,
            Some(_) => Self::Rejected,
            None if error
                .downcast_ref::<std::io::Error>()
                .is_some_and(|e| e.kind() == std::io::ErrorKind::Unsupported) =>
            {
                Self::Rejected
            }
            None => Self::Data,
        }
    }

    pub(crate) fn status(self) -> (&'static str, u64) {
        match self {
            Self::Offline => ("Offline · retrying", 10),
            Self::Expired => ("Your server session ended. Sign in again.", 60),
            Self::Access => ("Sync denied. Check campaign permissions.", 60),
            Self::Credential => ("Sign in again to sync campaign data.", 60),
            Self::Conflict => ("Sync conflict. Check the latest revision.", 10),
            Self::TooLarge => ("Sync upload exceeds the server limit.", 60),
            Self::Busy => ("Server busy · retrying", 30),
            Self::Rejected => ("Check the server version and sync settings.", 60),
            Self::Data => ("Check campaign data and local storage.", 30),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Fault;

    #[test]
    fn only_connection_failures_display_offline() {
        use ureq::Error::{ConnectionFailed, StatusCode};
        for (code, expected) in [
            (401, Fault::Expired),
            (403, Fault::Access),
            (409, Fault::Conflict),
            (413, Fault::TooLarge),
            (422, Fault::Rejected),
            (429, Fault::Busy),
            (503, Fault::Busy),
        ] {
            assert_eq!(Fault::classify(&StatusCode(code)), expected);
        }
        let private = std::io::Error::other("synthetic path");
        assert_eq!(Fault::classify(&private), Fault::Data);
        assert_eq!(Fault::classify(&ConnectionFailed), Fault::Offline);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Startup {
    Identity,
    Storage,
    Checkpoint,
}

impl Startup {
    pub(crate) fn status(self) -> &'static str {
        match self {
            Self::Identity => "Check the selected server and campaign ownership.",
            Self::Storage => {
                "Cannot read local sync storage. Check file access, then choose Sync now."
            }
            Self::Checkpoint => {
                "Local sync history is damaged. Restore the campaign checkpoint from backup, then choose Sync now."
            }
        }
    }
}

impl std::fmt::Display for Startup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.status())
    }
}
impl std::error::Error for Startup {}
