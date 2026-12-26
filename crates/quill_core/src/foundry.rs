//! Live events and the separate, opt-in world document transport. Both use
//! a campaign registration, but only event collection is recording-scoped.
pub mod library;
use crate::{archive, invalid, StorageResult};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    net::{Shutdown, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    sync::{Arc, Condvar, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tungstenite::{
    client::IntoClientRequest,
    http::{header::AUTHORIZATION, HeaderValue, Uri},
    protocol::WebSocketConfig,
    Message,
};
use uuid::Uuid;

/// Public timeline event received from the Foundry relay.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Event {
    /// Relay identifier used to suppress duplicate deliveries.
    pub id: String,
    /// Event category or encounter marker.
    pub kind: String,
    /// Visible Foundry user name.
    pub user: String,
    /// Visible character name, never the player's authorization credential.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    /// Player-visible description of the event.
    pub text: String,
    /// Roll result when visible and applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<i32>,
}

const GROUPS: &[&str] = &[
    "chat",
    "roll",
    "attack",
    "damage",
    "spell",
    "check",
    "save",
    "initiative",
    "healing",
    "action",
    "hero_point",
    "encounter",
];

impl Event {
    fn group(&self) -> &str {
        match self.kind.as_str() {
            "encounter_start" | "encounter_end" | "round" | "turn" => "encounter",
            kind => kind,
        }
    }

    pub(crate) fn is_boundary(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "encounter_start" | "encounter_end" | "round"
        )
    }

    fn valid_kind(&self) -> bool {
        if self.is_boundary()
            && (self.user != "Encounter" || self.token.is_some() || self.total.is_some())
        {
            return false;
        }
        match self.kind.as_str() {
            "encounter_start" => self.text == "Encounter started",
            "encounter_end" => self.text == "Encounter ended",
            "round" => self.text.strip_prefix("Round ").is_some_and(|n| {
                (1..=5).contains(&n.len())
                    && !n.starts_with('0')
                    && n.bytes().all(|c| c.is_ascii_digit())
            }),
            "turn" => self.total.is_none() && self.text == "Player turn",
            "chat" => self.total.is_none(),
            "encounter" => false,
            other => GROUPS.contains(&other),
        }
    }

    pub(crate) fn valid(&self) -> bool {
        let plain = |s: &str, n| {
            !s.trim().is_empty()
                && s.chars().count() <= n
                && !s.chars().any(char::is_control)
                && !s.contains(['<', '>'])
                && !s
                    .split(|c: char| !c.is_ascii_hexdigit())
                    .any(|part| part.len() >= 64)
        };
        self.valid_kind()
            && (1..=64).contains(&self.id.len())
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && plain(&self.user, 100)
            && plain(&self.text, 1000)
            && self.token.as_deref().is_none_or(|name| plain(name, 100))
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Config {
    url: String,
    secret: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    excluded: Vec<String>,
}

impl Config {
    fn endpoint(&self) -> StorageResult<Uri> {
        self.endpoint_for("v1/events")
    }

    fn endpoint_for(&self, path: &str) -> StorageResult<Uri> {
        if self
            .excluded
            .iter()
            .any(|group| !GROUPS.contains(&group.as_str()))
        {
            return Err(invalid("Unknown Foundry event filter."));
        }
        if self.secret.len() != 64
            || !self
                .secret
                .bytes()
                .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        {
            return Err(invalid("Regenerate the Foundry player token."));
        }
        let bad =
            || invalid("Enter the HTTPS relay base URL without credentials, query or fragment.");
        let base = self
            .url
            .strip_prefix("https://")
            .ok_or_else(bad)?
            .trim_end_matches('/');
        if base.len() > 2048
            || base.contains(['@', '?', '#', '\\'])
            || base
                .split('/')
                .any(|p| p.is_empty() || p == "." || p == "..")
        {
            return Err(bad());
        }
        let uri: Uri = format!("wss://{base}/{path}").parse().map_err(|_| bad())?;
        let host = uri.host().ok_or_else(bad)?;
        let authority = uri.authority().ok_or_else(bad)?;
        if host.is_empty()
            || uri.port_u16() == Some(0)
            || (authority.as_str() != host && uri.port_u16().is_none())
        {
            return Err(bad());
        }
        Ok(uri)
    }
}

const FILE: &str = ".foundry.json";

fn load(folder: &Path) -> StorageResult<Option<Config>> {
    let path = folder.join(FILE);
    if folder.is_symlink() || path.is_symlink() {
        return Err(invalid("Foundry settings cannot be a symbolic link."));
    }
    if !path.try_exists()? {
        return Ok(None);
    }
    let config: Config = serde_json::from_slice(&fs::read(path)?)
        .map_err(|_| invalid("Could not read Foundry registration."))?;
    config.endpoint()?;
    Ok(Some(config))
}

// The UI drains a bounded local queue. Only the worker performs networking.
// Closing the socket wakes a blocked read, including during a TLS handshake.
#[derive(Default)]
struct Inbox {
    socket: Option<TcpStream>,
    closed: bool,
    state: &'static str,
    error: Option<String>,
    events: Vec<Value>,
}

#[derive(Default)]
struct Worker {
    inbox: Mutex<Inbox>,
    wake: Condvar,
}

struct Connection {
    folder: PathBuf,
    session: Uuid,
    worker: Arc<Worker>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        let mut inbox = self.worker.inbox.lock().unwrap_or_else(|e| e.into_inner());
        inbox.closed = true;
        self.worker.wake.notify_all();
        if let Some(socket) = inbox.socket.take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

static ACTIVE: Mutex<Option<Connection>> = Mutex::new(None);
const VERSION: &str = "1";
// The deployed v1 relay requires this header on both sides of the upgrade.
const PROTOCOL: &str = "x-call-notes-protocol";
const MISMATCH: &str =
    "Foundry protocol mismatch. Update Power Word Quill, the relay and the Foundry module together.";
const INVALID: &str = "Unexpected Foundry event. Check the module and relay versions.";
const LOST: &str = "Foundry connection interrupted.";
const UNAVAILABLE: &str = "Cannot reach the Foundry relay. Check the address and network.";

#[derive(Debug, PartialEq)]
enum Failure {
    Retry(&'static str, u64),
    Stop(&'static str),
}

impl From<&'static str> for Failure {
    fn from(message: &'static str) -> Self {
        Self::Retry(message, 0)
    }
}

fn handshake_error(error: tungstenite::Error, version: &str, offline: bool) -> Failure {
    use Failure::{Retry, Stop};
    match error {
        tungstenite::Error::Http(response) => {
            let headers = response.headers();
            let relay = headers.get(PROTOCOL).is_some_and(|v| v == version);
            match response.status().as_u16() {
                426 => Stop(MISMATCH),
                429 => {
                    let wait = headers.get("retry-after")
                        .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                        .unwrap_or(60).clamp(1, 3600);
                    Retry("Foundry relay rate limit reached.", wait)
                }
                401 => Stop("Foundry authentication failed. Check your token and the proxy Authorization header."),
                403 if relay && offline => Stop("No offline copies are available. Check relay storage, expiry and your registration."),
                409 if relay && version=="2" => Stop("This Foundry library is already open on another connection."),
                403 if relay => Retry("No matching active registration. Check the GM, your Foundry login and campaign token.", 5),
                409 if relay => Retry("Another recorder is connected. Disconnect it to use this one.", 5),
                502 if relay && version == "2" => Stop("Open Foundry, enable the desktop library and reconnect the module."),
                502 if relay => Retry("Your Foundry browser is offline. Open the world and connect the module.", 0),
                503 if relay => Retry("No GM is connected to the relay. Ask the GM to open Foundry.", 0),
                500..=599 | 408 => Retry("Foundry relay or reverse proxy unavailable.", 0),
                _ => Stop("Foundry endpoint rejected the upgrade. Check the HTTPS relay URL and proxy WebSocket settings."),
            }
        }
        tungstenite::Error::Tls(_) => {
            Stop("Foundry TLS verification failed. Check the relay hostname and certificate.")
        }
        _ => Retry(UNAVAILABLE, 0),
    }
}

// Keep the deduplication window across socket replacements in one recording.
#[derive(Default)]
struct Recent {
    seen: HashSet<String>,
    order: VecDeque<String>,
}

impl Recent {
    fn insert(&mut self, id: &str) -> bool {
        if !self.seen.insert(id.to_owned()) {
            return false;
        }
        self.order.push_back(id.to_owned());
        if self.order.len() > 4096 {
            if let Some(oldest) = self.order.pop_front() {
                self.seen.remove(&oldest);
            }
        }
        true
    }
}

fn run(config: &Config, worker: &Worker, tls: impl Fn() -> Option<tungstenite::Connector>) {
    let mut recent = Recent::default();
    let mut backoff = 1;
    loop {
        let result = listen(config, &worker.inbox, &mut recent, tls());
        let Ok(mut state) = worker.inbox.lock() else {
            return;
        };
        state.socket = None;
        if state.closed {
            return;
        }
        if state.state == "connected" {
            backoff = 1;
        }
        match result {
            Err(Failure::Retry(reason, min_wait)) => {
                let delay = backoff.max(min_wait);
                state.state = "reconnecting";
                state.error = Some(format!("{reason} Retrying in {delay}s."));
                let Ok((state, _)) =
                    worker
                        .wake
                        .wait_timeout_while(state, Duration::from_secs(delay), |s| !s.closed)
                else {
                    return;
                };
                if state.closed {
                    return;
                }
                backoff = (backoff * 2).min(30);
            }
            Err(Failure::Stop(reason)) => {
                state.state = "error";
                state.error = Some(reason.to_owned());
                return;
            }
            Ok(()) => return,
        }
    }
}

fn upgrade(
    config: &Config,
    inbox: &Mutex<Inbox>,
    tls: Option<tungstenite::Connector>,
    uri: Uri,
    version: &'static str,
    limit: usize,
    offline: bool,
) -> Result<tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>, Failure> {
    let host = uri.host().ok_or(UNAVAILABLE)?.trim_matches(['[', ']']);
    let port = uri.port_u16().unwrap_or(443);
    let mut addresses = (host, port)
        .to_socket_addrs()
        .map_err(|_| UNAVAILABLE)?
        .take(6);
    let timeout = Duration::from_secs(6);
    let socket = addresses
        .find_map(|addr| {
            if inbox.lock().ok()?.closed {
                return None;
            }
            TcpStream::connect_timeout(&addr, timeout).ok()
        })
        .ok_or(UNAVAILABLE)?;
    socket
        .set_read_timeout(Some(timeout))
        .map_err(|_| UNAVAILABLE)?;
    socket
        .set_write_timeout(Some(timeout))
        .map_err(|_| UNAVAILABLE)?;
    {
        let mut state = inbox.lock().map_err(|_| LOST)?;
        if state.closed {
            return Err(LOST.into());
        }
        state.socket = Some(socket.try_clone().map_err(|_| UNAVAILABLE)?);
    }
    let mut req = uri.into_client_request().map_err(|_| UNAVAILABLE)?;
    let mut header =
        HeaderValue::from_str(&format!("Bearer {}", config.secret)).map_err(|_| UNAVAILABLE)?;
    header.set_sensitive(true);
    req.headers_mut().insert(AUTHORIZATION, header);
    req.headers_mut()
        .insert(PROTOCOL, HeaderValue::from_static(version));
    if version == "2" {
        req.headers_mut()
            .insert("x-pwq-library", HeaderValue::from_static("sync1"));
        if offline {
            req.headers_mut()
                .insert("x-pwq-offline", HeaderValue::from_static("1"));
        }
    }
    let limits = WebSocketConfig::default()
        .max_message_size(Some(limit))
        .max_frame_size(Some(limit));
    // A single handshake, no redirects which might forward Authorization.
    let (ws, response) = tungstenite::client_tls_with_config(req, socket, Some(limits), tls)
        .map_err(|error| match error {
            tungstenite::HandshakeError::Failure(error) => handshake_error(error, version, offline),
            _ => Failure::from(UNAVAILABLE),
        })?;
    if !response
        .headers()
        .get(PROTOCOL)
        .is_some_and(|v| v == version)
    {
        return Err(Failure::Stop(MISMATCH));
    }
    Ok(ws)
}

fn listen(
    config: &Config,
    inbox: &Mutex<Inbox>,
    recent: &mut Recent,
    tls: Option<tungstenite::Connector>,
) -> Result<(), Failure> {
    let mut ws = upgrade(
        config,
        inbox,
        tls,
        config.endpoint().map_err(|_| UNAVAILABLE)?,
        VERSION,
        16_384,
        false,
    )?;
    {
        let mut state = inbox.lock().map_err(|_| LOST)?;
        if state.closed {
            return Ok(());
        }
        state
            .socket
            .as_ref()
            .ok_or(LOST)?
            .set_read_timeout(Some(Duration::from_secs(60)))
            .map_err(|_| LOST)?;
        state.state = "connected";
        state.error = None;
    }
    let mut pinged = false;
    loop {
        let message = match ws.read() {
            Ok(message) => message,
            Err(tungstenite::Error::Io(e))
                if !pinged
                    && matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
            {
                ws.send(Message::Ping(Default::default()))
                    .map_err(|_| LOST)?;
                pinged = true;
                continue;
            }
            Err(_) => return Err(LOST.into()),
        };
        pinged = false;
        match message {
            Message::Text(data) => {
                let event: Event =
                    serde_json::from_str(&data).map_err(|_| Failure::Stop(INVALID))?;
                if !event.valid() || data.contains(&config.secret) {
                    return Err(Failure::Stop(INVALID));
                }
                if config.excluded.iter().any(|g| g == event.group()) || !recent.insert(&event.id) {
                    continue;
                }
                let mut row = json!(event);
                row["received"] = json!(
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map_err(|_| LOST)?
                        .as_secs_f64()
                        - 978307200.
                );
                let mut state = inbox.lock().map_err(|_| LOST)?;
                if state.closed {
                    return Ok(());
                }
                if state.events.len() >= 512 {
                    return Err(Failure::Stop(
                        "Foundry stopped because its event queue is full.",
                    ));
                }
                state.events.push(row);
            }
            Message::Ping(_) => ws.flush().map_err(|_| LOST)?,
            Message::Pong(_) => {}
            Message::Close(_) => {
                // The peer initiated shutdown. Tungstenite queues our reply
                // on read, so flush it before dropping the transport.
                ws.flush().map_err(|_| LOST)?;
                return Err(LOST.into());
            }
            _ => return Err(Failure::Stop(INVALID)),
        }
    }
}

/// Manage a campaign registration or an explicitly requested live subscription.
///
/// # Errors
/// Rejects invalid registration data or session parameters. Storage, worker startup and
/// event queue failures are also reported.
pub fn request(input: &Value) -> StorageResult<Value> {
    let action = input["action"].as_str().unwrap_or_default();
    if action == "generate" {
        let mut token = [0u8; 32];
        SystemRandom::new()
            .fill(&mut token)
            .map_err(|_| invalid("Unable to generate a player token."))?;
        return Ok(json!(token
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>()));
    }
    let parse_config = || -> StorageResult<Config> {
        let config: Config = serde_json::from_value(input["config"].clone())
            .map_err(|_| invalid("Invalid Foundry settings."))?;
        config.endpoint()?;
        Ok(config)
    };
    if action == "validate" {
        parse_config()?;
        return Ok(Value::Null);
    }
    let folder = PathBuf::from(
        input["folder"]
            .as_str()
            .ok_or_else(|| invalid("Select a campaign."))?,
    );
    if !folder.is_absolute() || folder.is_symlink() {
        return Err(invalid("Invalid campaign folder."));
    }
    if action == "load" {
        return Ok(json!(load(&folder)?));
    }
    if action == "save" {
        let path = folder.join(FILE);
        if input.get("config") == Some(&Value::Null) {
            if path.try_exists()? {
                fs::remove_file(path)?;
            }
        } else {
            archive::write_json(&path, &json!(parse_config()?))?;
        }
        return Ok(Value::Null);
    }
    let session =
        archive::line_id(input, "session").ok_or_else(|| invalid("Choose a live session."))?;
    let mut active = ACTIVE.lock().map_err(|_| invalid(LOST))?;
    let matches = active
        .as_ref()
        .is_some_and(|c| c.folder == folder && c.session == session);
    match action {
        "connect" => {
            let config = load(&folder)?
                .ok_or_else(|| invalid("Register FoundryVTT in Campaign Settings."))?;
            let worker = Arc::new(Worker {
                inbox: Mutex::new(Inbox {
                    state: "connecting",
                    ..Inbox::default()
                }),
                ..Worker::default()
            });
            let background = Arc::clone(&worker);
            active.take();
            std::thread::Builder::new()
                .name("Foundry events".into())
                .spawn(move || run(&config, &background, || None))?;
            *active = Some(Connection {
                folder,
                session,
                worker,
            });
        }
        "disconnect" => {
            if matches {
                active.take();
            }
        }
        "drain" => {
            if !matches {
                return Ok(json!({"state":"disconnected","events":[]}));
            }
            let mut batch = active
                .as_ref()
                .ok_or_else(|| invalid(LOST))?
                .worker
                .inbox
                .lock()
                .map_err(|_| invalid(LOST))?;
            return Ok(
                json!({"state":batch.state,"error":batch.error,"events":std::mem::take(&mut batch.events)}),
            );
        }
        _ => return Err(invalid("Unknown Foundry command.")),
    }
    Ok(Value::Null)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relay_errors_are_distinct_from_proxy_errors_and_respect_retry_after() {
        let response = |code: u16, relay: bool| {
            let mut builder = tungstenite::http::Response::builder()
                .status(code)
                .header("Retry-After", "43");
            if relay {
                builder = builder.header(PROTOCOL, VERSION);
            }
            handshake_error(
                tungstenite::Error::Http(Box::new(
                    builder.body(None).expect("valid upgrade request"),
                )),
                VERSION,
                false,
            )
        };
        assert_eq!(response(426, true), Failure::Stop(MISMATCH));
        assert!(matches!(response(429, true), Failure::Retry(_, 43)));
        assert!(matches!(response(401, true), Failure::Stop(_)));
        assert!(matches!(response(302, false), Failure::Stop(_)));
        for code in [403, 409, 502, 503] {
            assert!(matches!(response(code, true), Failure::Retry(_, _)));
            assert_ne!(response(code, false), response(code, true));
        }
    }

    #[test]
    fn only_public_encounter_shapes_share_the_encounter_filter() -> StorageResult<()> {
        let mut event: Event = serde_json::from_value(json!({
            "id":"marker", "user":"Encounter", "kind":"round", "text":"Round 1"
        }))?;
        for (kind, text) in [
            ("encounter_start", "Encounter started"),
            ("encounter_end", "Encounter ended"),
            ("round", "Round 99999"),
            ("turn", "Player turn"),
        ] {
            event.kind = kind.into();
            event.text = text.into();
            assert_eq!(event.group(), "encounter");
            assert!(event.valid());
            event.total = Some(7);
            assert!(!event.valid());
            event.total = None;
        }
        event.kind = "round".into();
        for text in ["Round 0", "Round 001", "Round 100000", "Round 2 (secret)"] {
            event.text = text.into();
            assert!(!event.valid());
        }
        event.text = "Round 2".into();
        event.token = Some("Creature".into());
        assert!(!event.valid());
        Ok(())
    }

    // The external loopback fixture has a short-lived test certificate. Trust
    // that one certificate only here, never in the application or system store.
    #[test]
    #[ignore = "run via tests/foundry/relay.py with the companion repo"]
    fn relay_tls() -> StorageResult<()> {
        use rustls::{
            pki_types::{pem::PemObject, CertificateDer},
            ClientConfig, RootCertStore,
        };
        let mut roots = RootCertStore::empty();
        roots.add(CertificateDer::from_pem_file(std::env::var(
            "CN_TEST_CERT",
        )?)?)?;
        let tls = ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::aws_lc_rs::default_provider(),
        ))
        .with_safe_default_protocol_versions()?
        .with_root_certificates(roots)
        .with_no_client_auth();
        let port = std::env::var("CN_TEST_PORT")?.parse::<u16>()?;
        let config = Config {
            url: format!("https://127.0.0.1:{port}"),
            secret: "b".repeat(64),
            excluded: vec!["chat".to_string()],
        };
        let tls = Arc::new(tls);
        let connection = Connection {
            folder: PathBuf::new(),
            session: Uuid::new_v4(),
            worker: Arc::default(),
        };
        let worker = Arc::clone(&connection.worker);
        let background = Arc::clone(&worker);
        let handle = std::thread::spawn(move || {
            run(&config, &background, || {
                Some(tungstenite::Connector::Rustls(Arc::clone(&tls)))
            })
        });
        let start = std::time::Instant::now();
        while start.elapsed() < Duration::from_secs(10) {
            let done = {
                let state = worker.inbox.lock().expect("unpoisoned mutex");
                state.events.len() >= 2 || state.state == "error"
            };
            if done {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        drop(connection);
        handle.join().expect("worker completed");
        let state = worker.inbox.lock().expect("unpoisoned mutex");
        let rows = &state.events;
        assert_eq!(rows.len(), 2, "{:?}", state.error);
        assert_eq!(rows[1]["kind"], "round");
        assert_eq!(rows[0]["kind"], "hero_point");
        assert_eq!(rows[0]["total"], 15);
        assert!(rows[0]["received"].is_f64());
        Ok(())
    }
    #[test]
    fn credentials_are_local_private_and_bound_to_https() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        let token = request(&json!({"action":"generate"}))?;
        assert_ne!(token, request(&json!({"action":"generate"}))?);
        for url in [
            "http://example.org",
            "https://x@y",
            "https://x?query=1",
            "https://host#fragment",
            "https://host:0",
            "https://host:99999",
            "https://host/a/../b",
            "https:///v1",
        ] {
            assert!(
                request(&json!({"action":"validate","config":{"url":url,"secret":token}})).is_err(),
                "{url}"
            );
        }
        let config = json!({"url":"https://relay.example.org:8443/prefix/","secret":token});
        let parsed: Config = serde_json::from_value(config.clone())?;
        assert_eq!(
            parsed.endpoint()?.to_string(),
            "wss://relay.example.org:8443/prefix/v1/events"
        );
        request(&json!({"action":"save","folder":folder,"config":config}))?;
        assert_eq!(request(&json!({"action":"load","folder":folder}))?, config);
        assert!(
            request(&json!({"action":"load","folder":tmp.path().join("Other/.callnotes")}))?
                .is_null()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(folder.join(FILE))?.permissions().mode() & 0o077,
                0
            );
        }
        request(&json!({"action":"save","folder":folder,"config":null}))?;
        assert!(!folder.join(FILE).exists());
        Ok(())
    }
}
