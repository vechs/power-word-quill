//! Native PWQ authentication, separate from the LAN pairing protocol.
mod servers;
use crate::wire::provider;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ring::rand::{SecureRandom, SystemRandom};
use serde_json::{Value, json};
pub use servers::{SavedServer, Servers};
use std::{
    io::{self, Read, Write},
    net::{TcpListener, TcpStream},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use url::Url;
use uuid::Uuid;

/// How a configured login location is opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// A PWQ API base that supports native authentication.
    Server,
    /// Open the exact page in the system browser, without app credentials.
    Browser,
    /// A disposable, read-only native tour with no account or device token.
    Demo,
}

/// One build-time choice shared by the desktop and Android pickers.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct Location {
    /// Display name from the distribution's configuration.
    pub name: String,
    /// Absolute HTTPS destination.
    pub url: String,
    /// This controls whether the native login form is available.
    pub kind: Kind,
}

const CONFIG: &str = include_str!("../login-locations.json");

fn parse_locations(input: &str) -> Option<Vec<Location>> {
    let entries: Vec<Location> = serde_json::from_str(input).ok()?;
    let mut names = std::collections::HashSet::new();
    for entry in &entries {
        if entry.name.trim().is_empty()
            || entry.name.chars().any(char::is_control)
            || !names.insert(entry.name.to_lowercase())
            || !clean_base(&entry.url)?.starts_with("https://")
        {
            return None;
        }
    }
    Some(entries)
}

/// Ordered build-time presets. A broken configuration leaves only Self-hosted.
pub fn locations() -> &'static [Location] {
    static ENTRIES: std::sync::LazyLock<Vec<Location>> =
        std::sync::LazyLock::new(|| parse_locations(CONFIG).unwrap_or_default());
    &ENTRIES
}

// Preserve retry guidance without retaining URLs, responses or credentials.
fn transport_error(error: &ureq::Error) -> io::Error {
    use io::ErrorKind;
    let kind = match error {
        ureq::Error::StatusCode(401 | 403) => ErrorKind::PermissionDenied,
        ureq::Error::StatusCode(408 | 429 | 500..=599) => ErrorKind::WouldBlock,
        ureq::Error::ConnectionFailed | ureq::Error::HostNotFound | ureq::Error::Io(_) => {
            ErrorKind::NotConnected
        }
        ureq::Error::Timeout(_) => ErrorKind::TimedOut,
        _ => ErrorKind::Other,
    };
    io::Error::new(kind, "Sign-in unsuccessful")
}

fn wait_error(cancel: &AtomicBool) -> io::Error {
    let kind = if cancel.load(Ordering::Acquire) {
        io::ErrorKind::Interrupted
    } else {
        io::ErrorKind::TimedOut
    };
    io::Error::new(kind, "Sign-in unsuccessful")
}

fn failure() -> io::Error {
    io::Error::other("Sign-in unsuccessful")
}

/// Canonical base for native API calls and credential storage. Retain a reverse
/// proxy prefix in the credential scope, including during QR approval.
pub fn origin(input: &str) -> Option<String> {
    let base = clean_base(input)?;
    if locations()
        .iter()
        .any(|entry| entry.kind != Kind::Server && clean_base(&entry.url).as_ref() == Some(&base))
    {
        return None;
    }
    Some(base)
}

/// Open the ordinary web preferences route without credentials, account IDs or
/// a provider-supplied redirect. The browser must authenticate independently.
pub fn plan_url(base: &str) -> Option<String> {
    let base = origin(base)?;
    base.starts_with("https://")
        .then(|| format!("{base}/preferences#plan"))
}

/// Open a management page from a shared navigation route. The browser
/// reauthorises independently and selects its own workspace and campaign.
pub fn management_url(base: &str, route: &str) -> Option<String> {
    let base = origin(base)?;
    matches!(
        route,
        "campaign-admin" | "workspace-admin" | "campaign-transfers" | "wizard"
    )
    .then(|| format!("{base}/{route}"))
}

/// Match only configured demo destinations, including canonical self-hosted input.
pub fn demo_location(input: &str) -> Option<&'static Location> {
    let base = clean_base(input)?;
    locations()
        .iter()
        .find(|entry| entry.kind == Kind::Demo && clean_base(&entry.url).as_ref() == Some(&base))
}

/// Fetch the public native tour with its fixed form values. Never forward user input.
///
/// # Errors
/// Rejects unknown locations, redirects, failed connections and invalid snapshots.
pub fn demo_snapshot(input: &str) -> io::Result<Value> {
    let entry = demo_location(input).ok_or_else(failure)?;
    let base = clean_base(&entry.url).ok_or_else(failure)?;
    let agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(provider())
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(25)))
        .build()
        .new_agent();
    let mut response = agent
        .post(format!("{base}/api/v1/native/snapshot"))
        .header("Content-Type", "application/json")
        .send(br#"{"username":"demo","password":"demo"}"#.as_slice())
        .map_err(|_| failure())?;
    if response.status() != 200 {
        return Err(failure());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(4 * 1024 * 1024)
        .read_to_vec()
        .map_err(|_| failure())?;
    let mut reply: Value = serde_json::from_slice(&bytes)?;
    if reply["format"] != 1 || !reply["sample"].is_object() {
        return Err(failure());
    }
    Ok(reply["sample"].take())
}

fn clean_base(input: &str) -> Option<String> {
    let raw = input.trim();
    // Inspect the original path before the URL parser resolves dot segments.
    let (_, rest) = raw.split_once("://")?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty()
        || authority.contains('@')
        || raw.contains('\\')
        || raw.chars().any(|c| c.is_whitespace() || c.is_control())
        || path.starts_with('/')
    {
        return None;
    }
    let prefix = path.strip_suffix('/').unwrap_or(path);
    if !prefix.is_empty()
        && prefix.split('/').any(|segment| {
            matches!(segment, "" | "." | "..")
                || !segment
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
        })
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let local = !cfg!(target_os = "android")
        && matches!(url.host_str(), Some("127.0.0.1" | "[::1]" | "localhost"));
    if !(url.scheme() == "https" || (local && url.scheme() == "http"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.host().is_none()
    {
        return None;
    }
    Some(url.as_str().trim_end_matches('/').to_owned())
}

/// Mark native device authentication as sensitive before passing it to HTTP.
/// This also covers shared Android requests and desktop audio transfers.
///
/// # Errors
/// Rejects empty tokens, spaces and control characters before sending a request.
pub fn device_authorization(token: &str) -> io::Result<ureq::http::HeaderValue> {
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(failure());
    }
    let mut header =
        ureq::http::HeaderValue::try_from(format!("Bearer {token}")).map_err(|_| failure())?;
    header.set_sensitive(true);
    Ok(header)
}

fn post(base: &str, route: &str, body: &Value, bearer: Option<&str>) -> io::Result<Value> {
    let base = origin(base).ok_or_else(failure)?;
    let http = ureq::Agent::config_builder()
        .max_redirects(0)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(provider())
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(16)))
        .build()
        .new_agent();
    let mut req = http
        .post(format!("{base}/api/v1/{route}"))
        .header("Content-Type", "application/json");
    if let Some(token) = bearer {
        req = req.header("Authorization", device_authorization(token)?);
    }
    let mut res = req
        .send(serde_json::to_vec(body)?)
        .map_err(|error| transport_error(&error))?;
    if !res.status().is_success() {
        return Err(failure());
    }
    if res.status().as_u16() == 204 {
        return Ok(Value::Null);
    }
    let bytes = res
        .body_mut()
        .with_config()
        .limit(8192)
        .read_to_vec()
        .map_err(|_| failure())?;
    serde_json::from_slice(&bytes).map_err(|_| failure())
}

fn token(response: &Value) -> io::Result<String> {
    response["token"]
        .as_str()
        .filter(|s| hex(s))
        .map(str::to_owned)
        .ok_or_else(failure)
}
fn hex(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn random() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| failure())?;
    Ok(B64.encode(bytes))
}
fn challenge(verifier: &str) -> String {
    B64.encode(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref())
}
fn platform() -> &'static str {
    if cfg!(target_os = "android") {
        "android"
    } else {
        "desktop"
    }
}

/// Exchange a password once for a revocable device credential.
/// # Errors
/// Fails for an invalid origin, rejected credentials or unavailable server.
pub fn password(base: &str, username: &str, password: &str, factor: &str) -> io::Result<String> {
    let mut body = json!({"username":username,"password":password,"platform":platform()});
    if !factor.trim().is_empty() {
        body["factor"] = factor.trim().into();
    }
    token(&post(base, "native/password", &body, None)?)
}

/// Discard a temporary device when a new sign-in is abandoned.
/// # Errors
/// Returns an error when the server cannot confirm revocation.
pub fn logout(base: &str, token: &str) -> io::Result<()> {
    post(base, "logout", &Value::Null, Some(token)).map(|_| ())
}

/// One pending system browser authentication. Contains private verifier material.
pub struct Browser {
    listener: TcpListener,
    base: String,
    state: String,
    verifier: String,
}
impl std::fmt::Debug for Browser {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Browser").finish_non_exhaustive()
    }
}
impl Browser {
    /// Reserve a private loopback callback until the user returns or cancels.
    /// # Errors
    /// Fails on invalid addresses, unavailable entropy or network resources.
    pub fn new(input: &str) -> io::Result<(Self, String)> {
        let base = origin(input).ok_or_else(failure)?;
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let state = random()?;
        let verifier = random()?;
        let url = format!(
            "{base}/api/v1/oauth/choose?port={port}&state={state}&challenge={}&platform={}",
            challenge(&verifier),
            platform()
        );
        Ok((
            Self {
                listener,
                base,
                state,
                verifier,
            },
            url,
        ))
    }

    /// Wait on a background thread and exchange a single bound callback.
    /// # Errors
    /// Returns an error on expiry, cancellation, or an unsuccessful exchange.
    pub fn wait(self, cancel: &AtomicBool) -> io::Result<String> {
        self.receive(cancel, |base, code, verifier| {
            post(
                base,
                "native/exchange",
                &json!({"method":"oauth","code":code,"verifier":verifier}),
                None,
            )
            .and_then(|v| token(&v))
        })
    }

    fn receive<T>(
        self,
        cancel: &AtomicBool,
        exchange: impl FnOnce(&str, &str, &str) -> io::Result<T>,
    ) -> io::Result<T> {
        let deadline = Instant::now() + Duration::from_secs(300);
        while !cancel.load(Ordering::Acquire) && Instant::now() < deadline {
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let code = self.callback(&mut stream);
                    let Some(code) = code else {
                        reply(&mut stream, "400 Bad Request", "Invalid sign-in callback.");
                        continue;
                    };
                    if cancel.load(Ordering::Acquire) {
                        break;
                    }
                    let result = exchange(&self.base, &code, &self.verifier);
                    reply(
                        &mut stream,
                        "200 OK",
                        if result.is_ok() {
                            "Return to Power Word Quill to continue."
                        } else {
                            "Sign-in failed. Please try again."
                        },
                    );
                    return result;
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(80))
                }
                Err(_) => return Err(failure()),
            }
        }
        Err(wait_error(cancel))
    }

    fn callback(&self, stream: &mut TcpStream) -> Option<String> {
        // macOS can inherit the listener's nonblocking mode. Wait for the
        // complete header on this connection only, within the read deadline.
        stream.set_nonblocking(false).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
        let mut buf = [0u8; 8192];
        let mut n = 0;
        let deadline = Instant::now() + Duration::from_secs(2);
        while !buf[..n].windows(4).any(|v| v == b"\r\n\r\n") {
            let count = stream.read(&mut buf[n..]).ok()?;
            if count == 0 || Instant::now() > deadline {
                return None;
            }
            n += count;
        }
        let mut lines = std::str::from_utf8(&buf[..n]).ok()?.lines();
        let path = lines
            .next()?
            .strip_prefix("GET /pwq/callback?")?
            .strip_suffix(" HTTP/1.1")?;
        let expected = self.listener.local_addr().ok()?.to_string();
        let mut hosts = lines
            .take_while(|s| !s.is_empty())
            .filter_map(|s| s.split_once(':'))
            .filter(|(k, _)| k.eq_ignore_ascii_case("host"));
        if hosts.next()?.1.trim() != expected || hosts.next().is_some() {
            return None;
        }
        let code = path.strip_prefix(&format!("state={}&code=", self.state))?;
        hex(code).then(|| code.to_owned())
    }
}
fn reply(stream: &mut TcpStream, status: &str, message: &str) {
    let _ = stream.set_write_timeout(Some(Duration::from_secs(1)));
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
        message.len()
    );
}

/// A QR contains only the server and request ID. Redemption requires the verifier.
pub struct DesktopRequest {
    base: String,
    id: Uuid,
    verifier: String,
}
impl std::fmt::Debug for DesktopRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DesktopRequest").finish_non_exhaustive()
    }
}
impl DesktopRequest {
    /// Begin a two-minute request.
    /// # Errors
    /// Fails when the selected server cannot issue a request.
    pub fn new(input: &str) -> io::Result<Self> {
        let base = origin(input).ok_or_else(failure)?;
        let verifier = random()?;
        let res = post(
            &base,
            "native/qr",
            &json!({"challenge":challenge(&verifier)}),
            None,
        )?;
        let id = res["id"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .ok_or_else(failure)?;
        Ok(Self { base, id, verifier })
    }
    /// Public payload for the signed-in phone's scanner.
    pub fn payload(&self) -> String {
        format!("pwq-desktop-v1|{}|{}", self.base, self.id)
    }
    /// Display on both devices for manual comparison.
    pub fn comparison(&self) -> String {
        self.id.to_string()[..8].to_ascii_uppercase()
    }
    /// Poll only while the desktop is showing this request.
    /// # Errors
    /// Fails on expiry, cancellation or rejection.
    pub fn wait(self, cancel: &AtomicBool) -> io::Result<String> {
        let deadline = Instant::now() + Duration::from_secs(120);
        while Instant::now() < deadline && !cancel.load(Ordering::Acquire) {
            let result = post(
                &self.base,
                "native/exchange",
                &json!({"method":"qr","id":self.id,"verifier":self.verifier}),
                None,
            )?;
            if result["pending"] != true {
                return token(&result);
            }
            thread::sleep(Duration::from_secs(2));
        }
        Err(wait_error(cancel))
    }
}

pub(crate) fn approve(base: &str, bearer: &str, payload: &str) -> io::Result<()> {
    let id = payload
        .strip_prefix("pwq-desktop-v1|")
        .and_then(|s| s.strip_prefix(base))
        .and_then(|s| s.strip_prefix('|'))
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(failure)?;
    post(base, "native/approve", &json!({"id":id}), Some(bearer)).map(|_| ())
}

#[cfg(test)]
mod tests {
    #[test]
    fn native_authorization_redacts_debug_output() {
        let token = "synthetic-device-token";
        let header = super::device_authorization(token).expect("valid token");
        assert!(header.is_sensitive());
        assert!(!format!("{header:?}").contains(token));
        assert_eq!(header.as_bytes(), b"Bearer synthetic-device-token");
        for malformed in ["", " a", "a b", "a\r\nb"] {
            assert!(super::device_authorization(malformed).is_err());
        }
    }

    use super::*;
    #[test]
    fn configured_locations_distinguish_web_pages_and_native_servers() {
        let entries = parse_locations(CONFIG).expect("valid login-locations.json");
        assert_eq!(locations(), entries);
        for entry in &entries {
            assert_eq!(origin(&entry.url).is_some(), entry.kind == Kind::Server);
            assert_eq!(
                demo_location(&format!("{}/", entry.url.trim_end_matches('/'))).is_some(),
                entry.kind == Kind::Demo
            );
            assert!(demo_location(&format!("{}/other", entry.url)).is_none());
        }
        assert_eq!(parse_locations("[]"), Some(vec![]));
        for invalid in [
            "http://localhost",
            "file:///private",
            "https://user@host",
            "https://example.org/../other",
            "https://example.org/?token=private",
            "https://example.org/#x",
        ] {
            let config = json!([{"name":"Test","kind":"browser","url":invalid}]);
            assert!(parse_locations(&config.to_string()).is_none());
        }
    }

    #[test]
    fn prefixes_are_canonical_and_never_resolved_as_relative_paths() {
        assert_eq!(
            origin("https://EXAMPLE.org:443/tools/pwq-1/").as_deref(),
            Some("https://example.org/tools/pwq-1")
        );
        for suffix in [
            "/../x",
            "/a/./b",
            "/%2e%2e/x",
            "/a%2fb",
            "//other",
            "/a//b",
            "/a?b",
            "/x#y",
            "/a|b",
            r"/a\b",
        ] {
            assert!(origin(&format!("https://example.org{suffix}")).is_none());
        }
    }

    #[test]
    fn rejects_another_servers_qr_before_connecting() {
        let code = format!(
            "pwq-desktop-v1|https://example.org/other|{}",
            Uuid::new_v4()
        );
        assert!(approve("https://example.org/pwq", "synthetic", &code).is_err());
        assert!(approve("https://example.org/pwq", "synthetic", "pwq-lan-v1").is_err());
    }

    #[test]
    fn callback_is_loopback_only_and_scoped_to_the_attempt() -> io::Result<()> {
        let (browser, link) = Browser::new("https://example.org/pwq/")?;
        assert!(link.starts_with("https://example.org/pwq/api/v1/oauth/choose?"));
        assert!(!link.contains(&browser.verifier));
        let addr = browser.listener.local_addr()?;
        assert!(addr.ip().is_loopback());
        let code = "a".repeat(64);
        let path = format!("/pwq/callback?state={}&code={code}", browser.state);
        // As in Browser::wait, a successful client connect does not guarantee
        // the nonblocking listener has an accepted socket ready immediately.
        let accept_request = || {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                match browser.listener.accept() {
                    Err(e)
                        if e.kind() == io::ErrorKind::WouldBlock && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5));
                    }
                    result => return result,
                }
            }
        };
        // The callback can arrive over multiple TCP reads while the listener
        // remains nonblocking for cancellation.
        let mut partial = TcpStream::connect(addr)?;
        write!(partial, "GET {path} HTTP/1.1\r\n")?;
        let (mut incoming, _) = accept_request()?;
        incoming.set_nonblocking(true)?;
        let finish = thread::spawn(move || {
            thread::sleep(Duration::from_millis(30));
            write!(partial, "Host: {addr}\r\n\r\n")
        });
        let received = browser.callback(&mut incoming);
        finish.join().expect("finish callback headers")?;
        assert_eq!(received.as_deref(), Some(code.as_str()));
        drop(incoming);
        for (host, target, accept) in [
            (addr.to_string(), path.clone(), true),
            ("other.invalid".to_owned(), path.clone(), false),
            (
                addr.to_string(),
                path.replace(&browser.state, "unknown"),
                false,
            ),
            (addr.to_string(), format!("{path}&code=extra"), false),
            (addr.to_string(), "/favicon.ico".to_string(), false),
        ] {
            let mut request = TcpStream::connect(addr)?;
            write!(request, "GET {target} HTTP/1.1\r\nHost: {host}\r\n\r\n")?;
            let (mut stream, _) = accept_request()?;
            assert_eq!(browser.callback(&mut stream).is_some(), accept);
        }
        assert!(browser.wait(&AtomicBool::new(true)).is_err());
        assert!(TcpStream::connect(addr).is_err());
        Ok(())
    }

    #[test]
    fn management_handoff_keeps_the_deployment_path_without_credentials_or_selection() {
        for route in [
            "campaign-transfers",
            "campaign-admin",
            "workspace-admin",
            "wizard",
        ] {
            assert_eq!(
                management_url("https://example.org/games/pwq/", route),
                Some(format!("https://example.org/games/pwq/{route}"))
            );
        }
        for base in [
            "https://user@example.org",
            "https://example.org?token=private",
            "https://pwq.app/demo",
            "http://example.org",
        ] {
            assert!(management_url(base, "campaign-transfers").is_none());
        }
        for route in [
            "/campaign-admin",
            "../other",
            "campaign-admin?campaign=id",
            "wizard?campaign=id",
            "//other.example",
        ] {
            assert!(management_url("https://example.org", route).is_none());
        }
    }

    #[test]
    fn plan_handoff_preserves_only_the_configured_https_base() {
        assert_eq!(
            plan_url("https://example.org/pwq/").as_deref(),
            Some("https://example.org/pwq/preferences#plan")
        );
        for invalid in [
            "https://account@example.org",
            "http://example.org",
            "https://example.org/#other",
            "https://example.org/?token=fixture",
        ] {
            assert!(plan_url(invalid).is_none());
        }
    }
}
