//! Native clients negotiate wire support independently of release numbers.
mod update;
use std::io;
pub use update::{Issue, update_warnings};

/// API major spoken by the current native clients.
pub const API: u64 = 1;

/// Check what an endpoint actually advertises before reading account data.
/// Older deployments already serving /api/v1 lack the optional header.
///
/// # Errors
/// Returns Unsupported on an explicit protocol mismatch, without revoking the login.
pub fn check(headers: &ureq::http::HeaderMap) -> io::Result<()> {
    let Some(value) = headers.get("pwq-api-versions") else {
        return Ok(());
    };
    if value
        .to_str()
        .is_ok_and(|v| v.split(',').any(|item| item.trim().parse() == Ok(API)))
    {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "This app and server require different API versions.",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn missing_is_legacy_and_new_servers_can_serve_multiple_majors() {
        let mut headers = ureq::http::HeaderMap::new();
        assert!(check(&headers).is_ok());
        for (v, compatible) in [
            ("1", true),
            ("2, 1", true),
            ("11", false),
            ("invalid", false),
        ] {
            headers.insert("pwq-api-versions", ureq::http::HeaderValue::from_static(v));
            assert_eq!(check(&headers).is_ok(), compatible);
        }
    }
}
