//! The relay never receives recordings or transcript data. A connection is
//! scoped to one campaign and one live session and requires a manual start.
use crate::{archive, invalid, StorageResult};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    net::{Shutdown, TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tungstenite::{
    client::IntoClientRequest,
    http::{header::AUTHORIZATION, HeaderValue, Uri},
    protocol::WebSocketConfig,
    Message,
};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub id: String,
    pub kind: String,
    pub user: String,
    /// Visible character name, never the player's authorization credential.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<i32>,
}

impl Event {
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
        matches!(
            self.kind.as_str(),
            "chat"
                | "roll"
                | "attack"
                | "damage"
                | "spell"
                | "check"
                | "save"
                | "initiative"
                | "healing"
                | "action"
                | "hero_point"
        ) && (1..=64).contains(&self.id.len())
            && self
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
            && plain(&self.user, 100)
            && plain(&self.text, 1000)
            && self.token.as_deref().is_none_or(|name| plain(name, 100))
            && (self.kind != "chat" || self.total.is_none())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    url: String,
    secret: String,
}

impl Config {
    fn endpoint(&self) -> StorageResult<Uri> {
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
        let uri: Uri = format!("wss://{base}/v1/events")
            .parse()
            .map_err(|_| bad())?;
        if uri.host().is_none_or(str::is_empty)
            || uri.port_u16() == Some(0)
            || (uri.authority().unwrap().as_str() != uri.host().unwrap()
                && uri.port_u16().is_none())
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
    error: Option<&'static str>,
    events: Vec<Value>,
}

struct Connection {
    folder: PathBuf,
    session: Uuid,
    inbox: Arc<Mutex<Inbox>>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        let mut inbox = self.inbox.lock().unwrap_or_else(|e| e.into_inner());
        inbox.closed = true;
        if let Some(socket) = inbox.socket.take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

static ACTIVE: Mutex<Option<Connection>> = Mutex::new(None);
const REJECTED:&str="Foundry registration rejected. Check your player token and that the GM and player modules are online.";
const UNAVAILABLE: &str =
    "Cannot connect to Foundry. Check the relay URL, TLS certificate and network.";
const LOST: &str = "Foundry disconnected. Check your Foundry login and reconnect.";
const INVALID: &str = "Unexpected Foundry event. Check the module and relay versions.";

fn listen(
    config: Config,
    inbox: &Mutex<Inbox>,
    tls: Option<tungstenite::Connector>,
) -> Result<(), &'static str> {
    let uri = config.endpoint().map_err(|_| UNAVAILABLE)?;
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
            return Ok(());
        }
        state.socket = Some(socket.try_clone().map_err(|_| UNAVAILABLE)?);
    }
    let mut req = uri.into_client_request().map_err(|_| UNAVAILABLE)?;
    let mut header =
        HeaderValue::from_str(&format!("Bearer {}", config.secret)).map_err(|_| UNAVAILABLE)?;
    header.set_sensitive(true);
    req.headers_mut().insert(AUTHORIZATION, header);
    let limits = WebSocketConfig::default()
        .max_message_size(Some(16384))
        .max_frame_size(Some(16384));
    // A single handshake, no redirects which might forward Authorization.
    let (mut ws, _) =
        tungstenite::client_tls_with_config(req, socket, Some(limits), tls).map_err(|error| {
            match error {
                tungstenite::HandshakeError::Failure(tungstenite::Error::Http(response))
                    if matches!(response.status().as_u16(), 401 | 403 | 409 | 503) =>
                {
                    REJECTED
                }
                _ => UNAVAILABLE,
            }
        })?;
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
    }
    let mut seen = HashSet::new();
    let mut order = VecDeque::new();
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
            Err(_) => return Err(LOST),
        };
        pinged = false;
        match message {
            Message::Text(data) => {
                let event: Event = serde_json::from_str(&data).map_err(|_| INVALID)?;
                if !event.valid() || data.contains(&config.secret) {
                    return Err(INVALID);
                }
                if !seen.insert(event.id.clone()) {
                    continue;
                }
                order.push_back(event.id.clone());
                if order.len() > 4096 {
                    seen.remove(&order.pop_front().unwrap());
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
                    return Err("Foundry stopped because its event queue is full.");
                }
                state.events.push(row);
            }
            Message::Ping(_) => ws.flush().map_err(|_| LOST)?,
            Message::Pong(_) => {}
            Message::Close(_) => return Err(LOST),
            _ => return Err(INVALID),
        }
    }
}

pub fn request(input: Value) -> StorageResult<Value> {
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
        archive::line_id(&input, "session").ok_or_else(|| invalid("Choose a live session."))?;
    let mut active = ACTIVE.lock().map_err(|_| invalid(LOST))?;
    let matches = active
        .as_ref()
        .is_some_and(|c| c.folder == folder && c.session == session);
    match action {
        "connect" => {
            let config = load(&folder)?
                .ok_or_else(|| invalid("Register FoundryVTT in Campaign Settings."))?;
            let inbox = Arc::new(Mutex::new(Inbox {
                state: "connecting",
                ..Inbox::default()
            }));
            let worker = inbox.clone();
            active.take();
            std::thread::Builder::new()
                .name("Foundry events".into())
                .spawn(move || {
                    let result = listen(config, &worker, None);
                    if let Ok(mut state) = worker.lock() {
                        state.socket = None;
                        state.state = if result.is_err() {
                            "error"
                        } else {
                            "disconnected"
                        };
                        state.error = result.err();
                    }
                })?;
            *active = Some(Connection {
                folder,
                session,
                inbox,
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
                .unwrap()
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
    // The external loopback fixture has a short-lived test certificate. Trust
    // that one certificate only here, never in the application or system store.
    #[test]
    #[ignore = "run via Tests/Foundry/relay.py with the companion repo"]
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
        };
        let inbox = Mutex::new(Inbox::default());
        assert_eq!(
            listen(
                config,
                &inbox,
                Some(tungstenite::Connector::Rustls(Arc::new(tls)))
            ),
            Err(LOST)
        );
        let rows = inbox.into_inner().unwrap().events;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["kind"], "hero_point");
        assert_eq!(rows[0]["total"], 15);
        assert!(rows[0]["received"].is_f64());
        Ok(())
    }
    #[test]
    fn credentials_are_local_private_and_bound_to_https() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let folder = tmp.path().join("Game/.callnotes");
        let token = request(json!({"action":"generate"}))?;
        assert_ne!(token, request(json!({"action":"generate"}))?);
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
                request(json!({"action":"validate","config":{"url":url,"secret":token}})).is_err(),
                "{url}"
            );
        }
        let config = json!({"url":"https://relay.example.org:8443/prefix/","secret":token});
        let parsed: Config = serde_json::from_value(config.clone())?;
        assert_eq!(
            parsed.endpoint()?.to_string(),
            "wss://relay.example.org:8443/prefix/v1/events"
        );
        request(json!({"action":"save","folder":folder,"config":config}))?;
        assert_eq!(request(json!({"action":"load","folder":folder}))?, config);
        assert!(
            request(json!({"action":"load","folder":tmp.path().join("Other/.callnotes")}))?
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
        request(json!({"action":"save","folder":folder,"config":null}))?;
        assert!(!folder.join(FILE).exists());
        Ok(())
    }
}
