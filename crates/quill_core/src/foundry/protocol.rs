//! Shared wire rules for the desktop and mobile relay clients. Keep this
//! module independent of storage, native TLS providers and UI state.
use serde_json::Value;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tungstenite::http::header::AUTHORIZATION;
use tungstenite::{
    client::IntoClientRequest,
    http::{HeaderValue, Request, Uri},
};

// The deployed v1 relay requires this header on both sides of the upgrade.
pub(super) const PROTOCOL: &str = "x-call-notes-protocol";

pub(super) fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

pub(super) fn endpoint(url: &str, secret: &str, path: &str) -> Result<Uri, &'static str> {
    if secret.len() != 64
        || !secret
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return Err("Enter the 64-character Foundry token.");
    }
    const BAD_URL: &str = "Enter the HTTPS relay base URL without credentials, query or fragment.";
    let base = url
        .strip_prefix("https://")
        .ok_or(BAD_URL)?
        .trim_end_matches('/');
    if base.len() > 2048
        || base.contains(['@', '?', '#', '\\', '%'])
        || base.split('/').any(|p| matches!(p, "" | "." | ".."))
        || base.contains(secret)
    {
        return Err(BAD_URL);
    }
    let uri = format!("wss://{base}/{path}")
        .parse::<Uri>()
        .map_err(|_| BAD_URL)?;
    let host = uri.host().ok_or(BAD_URL)?;
    if host.is_empty()
        || uri.port_u16() == Some(0)
        || (uri.authority().ok_or(BAD_URL)?.as_str() != host && uri.port_u16().is_none())
    {
        return Err(BAD_URL);
    }
    Ok(uri)
}

pub(super) fn handshake(
    uri: Uri,
    secret: &str,
    version: &'static str,
    offline: bool,
) -> Option<Request<()>> {
    let mut req = uri.into_client_request().ok()?;
    let mut header = HeaderValue::from_str(&format!("Bearer {secret}")).ok()?;
    header.set_sensitive(true);
    req.headers_mut().insert(AUTHORIZATION, header);
    req.headers_mut()
        .insert(PROTOCOL, HeaderValue::from_static(version));
    if version == "1" {
        req.headers_mut()
            .insert("x-pwq-rolls", HeaderValue::from_static("1"));
        req.headers_mut()
            .insert("x-pwq-die-style", HeaderValue::from_static("1"));
        req.headers_mut()
            .insert("x-pwq-dice", HeaderValue::from_static("1"));
    } else if version == "2" {
        req.headers_mut()
            .insert("x-pwq-library", HeaderValue::from_static("sync1"));
        if offline {
            req.headers_mut()
                .insert("x-pwq-offline", HeaderValue::from_static("1"));
        } else {
            req.headers_mut()
                .insert("x-pwq-documents", HeaderValue::from_static("1"));
            req.headers_mut()
                .insert("x-pwq-book-pages", HeaderValue::from_static("1"));
            req.headers_mut()
                .insert("x-pwq-directory-cursor", HeaderValue::from_static("1"));
            #[cfg(not(target_os = "android"))]
            req.headers_mut()
                .insert("x-pwq-journal-preview", HeaderValue::from_static("1"));
            #[cfg(not(target_os = "android"))]
            req.headers_mut()
                .insert("x-pwq-pf2e-kinds", HeaderValue::from_static("1"));
            // The Android importer shares the protocol but has no scene selector.
            #[cfg(not(target_os = "android"))]
            req.headers_mut()
                .insert("x-pwq-scene-levels", HeaderValue::from_static("1"));
        }
    }
    Some(req)
}

pub(super) fn expected(req: &Value, offline: bool) -> Option<&'static str> {
    match req["op"].as_str()? {
        "list" => Some("list"),
        "read" => Some("read"),
        "clear" => Some("cleared"),
        "sync" if !offline => Some("delta"),
        "pack" if !offline && req.get("snapshot").is_none() => Some("pack"),
        "snapshot" if !offline => Some("saved"),
        "publish" if !offline => Some("published"),
        _ => None,
    }
}

pub(super) fn planned(req: &Value) -> Option<&'static str> {
    match req["op"].as_str()? {
        "autosync" => Some("plan"),
        "snapshot" => Some("saved"),
        "pack" => Some("pack"),
        _ => None,
    }
}

pub(super) fn encode(req: &Value, secret: &str) -> Result<String, &'static str> {
    let text = req.to_string();
    if text.len() > 256 * 1024 || text.contains(secret) {
        return Err("Foundry request rejected locally.");
    }
    Ok(text)
}

pub(super) fn timeout(expected: &str) -> Duration {
    Duration::from_secs(if expected == "published" { 130 } else { 30 })
}

pub(super) fn accepts(expected: &str, op: &str) -> bool {
    expected == op || op == "error" || (expected == "delta" && op == "list")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn credentials_are_only_in_sensitive_headers() {
        let token = "1".repeat(64);
        let url = format!("https://relay.invalid/{token}");
        assert!(endpoint(&url, &token, "v2/library").is_err());
        assert!(encode(&json!({"text":token}), &token).is_err());
        let uri = endpoint("https://relay.invalid", &token, "v2/library").expect("valid endpoint");
        let live = handshake(uri.clone(), &token, "2", false).expect("live headers");
        assert_eq!(
            live.headers().contains_key("x-pwq-pf2e-kinds"),
            !cfg!(target_os = "android")
        );
        assert_eq!(live.headers()["x-pwq-documents"], "1");
        assert_eq!(live.headers()["x-pwq-book-pages"], "1");
        assert_eq!(live.headers()["x-pwq-directory-cursor"], "1");
        assert_eq!(
            live.headers().contains_key("x-pwq-scene-levels"),
            !cfg!(target_os = "android")
        );
        assert!(!live.headers().contains_key("x-pwq-die-style"));
        let events =
            endpoint("https://relay.invalid", &token, "v1/events").expect("event endpoint");
        let event_req = handshake(events, &token, "1", false).expect("event headers");
        assert_eq!(event_req.headers()["x-pwq-rolls"], "1");
        assert_eq!(event_req.headers()["x-pwq-die-style"], "1");
        assert_eq!(event_req.headers()["x-pwq-dice"], "1");
        assert!(!live.headers().contains_key("x-pwq-dice"));
        let req = handshake(uri, &token, "2", true).expect("valid headers");
        assert!(req.headers()[AUTHORIZATION].is_sensitive());
        assert_eq!(req.headers()["x-pwq-offline"], "1");
        assert!(!req.headers().contains_key("x-pwq-pf2e-kinds"));
        assert!(!req.headers().contains_key("x-pwq-documents"));
        assert!(!req.headers().contains_key("x-pwq-book-pages"));
        assert!(!req.headers().contains_key("x-pwq-directory-cursor"));
        assert!(!req.headers().contains_key("x-pwq-scene-levels"));
    }

    #[test]
    fn only_background_sync_can_save_a_pack() {
        let cmd = json!({"op":"pack","snapshot":true});
        assert_eq!(expected(&cmd, false), None);
        assert_eq!(planned(&cmd), Some("pack"));
        assert!(accepts("delta", "list"));
        assert!(!accepts("read", "list"));
    }
}
