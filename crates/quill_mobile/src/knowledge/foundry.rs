//! A single explicit v2 connection. No retries, disk credentials or replay of
//! writes. Automatic copies use the desktop planner on this same ordered socket.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::VecDeque,
    net::{Shutdown, TcpStream, ToSocketAddrs},
    sync::{
        Arc, Mutex,
        atomic::{AtomicI64, Ordering},
        mpsc::{self, Receiver, SyncSender, TryRecvError},
    },
    time::{Duration, Instant},
};
use tungstenite::{Connector, Message, http::Uri, protocol::WebSocketConfig};

#[path = "../../../quill_core/src/foundry/library/automatic.rs"]
mod automatic;
pub(super) use automatic::AutoSyncStatus;

const LOST: &str = "Foundry connection interrupted. Reconnect to continue.";
const INVALID: &str = "Unexpected Foundry response. Check the relay and module versions.";
const EXPIRED: &str = "Offline copies expired.";
#[path = "../../../quill_core/src/foundry/protocol.rs"]
mod protocol;
use protocol::{PROTOCOL, expected, unix_seconds};
type ResultOf<T> = Result<T, &'static str>;

#[derive(Default)]
struct Transport {
    closed: bool,
    socket: Option<TcpStream>,
}

#[derive(Default)]
struct Session {
    transport: Mutex<Transport>,
    automatic: Mutex<automatic::Control>,
    offline: bool,
    expires: AtomicI64,
}

impl Session {
    fn check(&self) -> ResultOf<()> {
        let end = self.expires.load(Ordering::Acquire);
        if end > 0 && end <= unix_seconds() {
            return Err(EXPIRED);
        }
        if self.transport.lock().map_err(|_| LOST)?.closed {
            return Err(LOST);
        }
        Ok(())
    }
}

pub(super) struct Client {
    session: Arc<Session>,
    commands: SyncSender<Value>,
    replies: Receiver<ResultOf<Value>>,
}

impl Client {
    pub(super) fn connect(url: &str, secret: &str, offline: bool) -> ResultOf<Self> {
        let uri = endpoint(url, secret)?;
        let session = Arc::new(Session {
            offline,
            ..Session::default()
        });
        let worker = Arc::clone(&session);
        let (commands, requests) = mpsc::sync_channel(1);
        let (responses, replies) = mpsc::sync_channel(8);
        commands.try_send(json!({"op":"list"})).map_err(|_| LOST)?;
        let token = secret.to_owned();
        std::thread::Builder::new()
            .name("pwq-foundry".into())
            .spawn(move || {
                if let Err(reason) = serve(uri, &token, &worker, &requests, &responses) {
                    let _ = responses.try_send(Err(reason));
                }
            })
            .map_err(|_| LOST)?;
        Ok(Self {
            session,
            commands,
            replies,
        })
    }

    pub(super) fn poll(&self) -> ResultOf<Option<Value>> {
        self.session.check()?;
        match self.replies.try_recv() {
            Ok(value) => value.map(Some),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(LOST),
        }
    }

    pub(super) fn send(&self, value: Value) -> bool {
        expected(&value, self.session.offline).is_some()
            && self.session.check().is_ok()
            && self.commands.try_send(value).is_ok()
    }

    pub(super) fn set_auto_sync(&self, selection: Option<Vec<String>>) -> bool {
        !self.session.offline
            && self
                .session
                .automatic
                .lock()
                .is_ok_and(|mut c| c.set(selection))
    }

    pub(super) fn auto_sync_status(&self) -> AutoSyncStatus {
        self.session
            .automatic
            .lock()
            .map_or(AutoSyncStatus::Unavailable, |s| s.status)
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let mut state = self
            .session
            .transport
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        state.closed = true;
        if let Some(socket) = state.socket.take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

fn endpoint(url: &str, secret: &str) -> ResultOf<Uri> {
    protocol::endpoint(url, secret, "v2/library")
}

type Socket = tungstenite::WebSocket<tungstenite::stream::MaybeTlsStream<TcpStream>>;

fn connect(uri: Uri, secret: &str, session: &Session) -> ResultOf<Socket> {
    let host = uri.host().ok_or(LOST)?.trim_matches(['[', ']']);
    let timeout = Duration::from_secs(6);
    let socket = (host, uri.port_u16().unwrap_or(443))
        .to_socket_addrs()
        .map_err(|_| LOST)?
        .take(6)
        .find_map(|addr| {
            session.check().ok()?;
            TcpStream::connect_timeout(&addr, timeout).ok()
        })
        .ok_or(LOST)?;
    socket.set_read_timeout(Some(timeout)).map_err(|_| LOST)?;
    socket.set_write_timeout(Some(timeout)).map_err(|_| LOST)?;
    {
        let mut state = session.transport.lock().map_err(|_| LOST)?;
        if state.closed {
            return Err(LOST);
        }
        state.socket = Some(socket.try_clone().map_err(|_| LOST)?);
    }
    let req = protocol::handshake(uri, secret, "2", session.offline).ok_or(LOST)?;
    #[expect(
        deprecated,
        reason = "Use the same Android ring provider as quill_sync."
    )]
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| LOST)?
    .with_root_certificates(rustls::RootCertStore::from_iter(
        webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
    ))
    .with_no_client_auth();
    let config = WebSocketConfig::default()
        .max_message_size(Some(4 << 20))
        .max_frame_size(Some(4 << 20));
    // A single verified handshake. Never follow a redirect with the token.
    let (ws, response) = tungstenite::client_tls_with_config(
        req,
        socket,
        Some(config),
        Some(Connector::Rustls(Arc::new(tls))),
    )
    .map_err(|e| match e {
        tungstenite::HandshakeError::Failure(tungstenite::Error::Http(res)) => {
            match res.status().as_u16() {
                401 => "Check the Foundry token.",
                403 if session.offline => "No authorised offline copies available.",
                403 => "Check your Foundry login and relay registration.",
                409 => "This Foundry library is already open on another connection.",
                429 => "Relay rate limit reached. Try again later.",
                502 | 503 => "Open the world and connect the Foundry module.",
                _ => INVALID,
            }
        }
        _ => LOST,
    })?;
    if !response.headers().get(PROTOCOL).is_some_and(|v| v == "2") {
        return Err(INVALID);
    }
    session
        .transport
        .lock()
        .map_err(|_| LOST)?
        .socket
        .as_ref()
        .ok_or(LOST)?
        .set_read_timeout(Some(Duration::from_millis(150)))
        .map_err(|_| LOST)?;
    Ok(ws)
}

fn inert(doc: &Value) -> bool {
    matches!(doc["kind"].as_str(), Some("journal" | "item" | "actor"))
        && doc["access"] == "observer"
        && doc["managed"] == false
        && doc["links"].as_array().is_some_and(Vec::is_empty)
        && doc["audience"].as_array().is_some_and(Vec::is_empty)
        && doc.get("secret").is_none_or(|s| s == "")
        && doc.get("pins").is_none()
}

fn check_list(reply: &Value, session: &Session) -> ResultOf<bool> {
    if reply["offline"].as_bool().unwrap_or(false) != session.offline {
        return Err(INVALID);
    }
    let docs = reply["docs"]
        .as_array()
        .filter(|d| d.len() <= 10_000)
        .ok_or(INVALID)?;
    let gm = reply["gm"].as_bool().ok_or(INVALID)?;
    if session.offline {
        if gm
            || reply["snapshots"] != true
            || !reply["seq"].is_null()
            || !reply["players"].as_array().is_some_and(Vec::is_empty)
            || reply.get("packs").is_some()
            || !docs.iter().all(inert)
        {
            return Err(INVALID);
        }
        let expires = reply["expires"]
            .as_i64()
            .filter(|&x| x > unix_seconds())
            .ok_or(EXPIRED)?;
        session.expires.store(expires, Ordering::Release);
    }
    Ok(gm)
}

fn valid_directory(request: &Value, reply: &Value, offline: bool) -> bool {
    let token = |v: Option<&Value>| match v {
        None => Some(String::new()),
        Some(value) => value.as_str().filter(|s| s.len() == 64).map(str::to_owned),
    };
    let (Some(expected), Some(echo), Some(next)) = (
        token(request.get("cursor")),
        token(reply.get("cursor")),
        token(reply.get("next")),
    ) else {
        return false;
    };
    (!offline || (expected.is_empty() && next.is_empty()))
        && quill_design::vtt::directory_page(&expected, &echo, &next, reply["truncated"] == true)
}

// A streamed book slice must correspond to the requested ordinal and can
// never masquerade as a full import or a private offline document.
fn valid_book(request: &Value, doc: &Value, offline: bool) -> bool {
    let segmented = ["page", "pageCount", "pageName", "pages"]
        .iter()
        .any(|key| doc.get(*key).is_some());
    if !segmented {
        return request.get("page").is_none();
    }
    if offline
        || doc["kind"] != "journal"
        || !doc["uuid"]
            .as_str()
            .is_some_and(|id| id.starts_with("Compendium."))
    {
        return false;
    }
    if let Some(starts) = doc.get("pages") {
        if request.get("page").is_some()
            || ["page", "pageCount", "pageName"]
                .iter()
                .any(|key| doc.get(*key).is_some())
        {
            return false;
        }
        let Some(values) = starts.as_array() else {
            return false;
        };
        let Some(blocks) = doc["blocks"].as_array() else {
            return false;
        };
        return (2..=2048).contains(&values.len())
            && values[0] == 0
            && values.iter().all(|i| {
                i.as_u64()
                    .and_then(|v| usize::try_from(v).ok())
                    .and_then(|v| blocks.get(v))
                    .is_some_and(|b| b["kind"] == "heading")
            })
            && values.windows(2).all(|w| w[0].as_u64() < w[1].as_u64());
    }
    let (Some(page), Some(count), Some(name)) = (
        doc["page"].as_u64(),
        doc["pageCount"].as_u64(),
        doc["pageName"].as_str(),
    ) else {
        return false;
    };
    (1..=10_000).contains(&count)
        && (1..=count).contains(&page)
        && request
            .get("page")
            .map_or(page == 1, |p| p.as_u64() == Some(page))
        && !name.trim().is_empty()
        && name.chars().count() <= 160
        && !name.contains(char::is_control)
}

fn serve(
    uri: Uri,
    secret: &str,
    session: &Session,
    commands: &Receiver<Value>,
    replies: &SyncSender<ResultOf<Value>>,
) -> ResultOf<()> {
    let mut ws = connect(uri, secret, session)?;
    let mut planner = automatic::Planner::default();
    let control = &session.automatic;
    let mut pending = None;
    let mut gm = false;
    let mut ping = Instant::now();
    let mut activity = ping;
    let mut deadline = ping;
    loop {
        session.check()?;
        if pending.is_none() {
            let next = match commands.try_recv() {
                Ok(value) => Some((value, false)),
                Err(TryRecvError::Empty) if !session.offline => {
                    planner.next(control, unix_seconds()).map(|v| (v, true))
                }
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return Ok(()),
            };
            if let Some((request, background)) = next {
                let op = if background {
                    protocol::planned(&request).ok_or(INVALID)?
                } else {
                    expected(&request, session.offline).ok_or(INVALID)?
                };
                if op == "published" && !gm {
                    return Err("Only the paired GM can publish.");
                }
                let text = protocol::encode(&request, secret)?;
                deadline = Instant::now() + protocol::timeout(op);
                ws.send(Message::Text(text.into())).map_err(|_| LOST)?;
                pending = Some((request, background, op));
            }
        }
        if pending.is_some() && Instant::now() >= deadline
            || activity.elapsed() > Duration::from_secs(60)
        {
            return Err(LOST);
        }
        if ping.elapsed() >= Duration::from_secs(20) {
            ws.send(Message::Ping(Default::default()))
                .map_err(|_| LOST)?;
            ping = Instant::now();
        }
        let message = match ws.read() {
            Ok(m) => m,
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(_) => return Err(LOST),
        };
        activity = Instant::now();
        session.check()?;
        match message {
            Message::Ping(_) => ws.flush().map_err(|_| LOST)?,
            Message::Pong(_) => {}
            Message::Close(_) => {
                let _ = ws.flush();
                return Err(LOST);
            }
            Message::Text(text) if !text.contains(secret) => {
                let mut reply: Value = serde_json::from_str(&text).map_err(|_| INVALID)?;
                let op = reply["op"].as_str().ok_or(INVALID)?;
                if op == "invalidate" && !session.offline {
                    if reply["delta"] != true {
                        gm = false;
                    }
                } else {
                    let (request, background, want) = pending.take().ok_or(INVALID)?;
                    if !protocol::accepts(want, op) {
                        return Err(INVALID);
                    }
                    if background {
                        planner.background(&request, &reply, control, unix_seconds());
                        continue;
                    }
                    if matches!(op, "list" | "pack")
                        && !valid_directory(&request, &reply, session.offline)
                    {
                        return Err(INVALID);
                    }
                    match op {
                        "list" => gm = check_list(&reply, session)?,
                        "read" => {
                            if !request["uuid"].is_string()
                                || reply["doc"]["uuid"] != request["uuid"]
                                || !valid_book(&request, &reply["doc"], session.offline)
                                || (session.offline && !inert(&reply["doc"]))
                            {
                                return Err(INVALID);
                            }
                            // The Android importer displays only the public projection.
                            reply["doc"]["secret"] = Value::String(String::new());
                        }
                        "pack"
                            if reply["pack"] != request["pack"]
                                || reply["unchanged"] != false
                                || !reply["docs"].as_array().is_some_and(|d| d.len() <= 10_000) =>
                        {
                            return Err(INVALID);
                        }
                        "saved" if reply["uuid"] != request["uuid"] => return Err(INVALID),
                        _ => {}
                    }
                }
                if !session.offline {
                    planner.foreground(&reply, control);
                }
                replies.try_send(Ok(reply)).map_err(|_| LOST)?;
            }
            _ => return Err(INVALID),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn directory_continuations_are_bound_to_the_live_request() {
        let cursor = "a".repeat(64);
        let request = json!({"op":"pack","cursor":cursor});
        let mut reply = json!({"cursor":cursor, "truncated":true, "next":"b".repeat(64)});
        assert!(valid_directory(&request, &reply, false));
        assert!(!valid_directory(&request, &reply, true));
        assert!(!valid_directory(&json!({"op":"pack"}), &reply, false));
        reply["next"] = json!(cursor);
        assert!(!valid_directory(&request, &reply, false));
        reply["next"] = json!(null);
        assert!(!valid_directory(&request, &reply, false));
    }

    #[test]
    fn book_slices_are_live_and_match_the_requested_page() {
        let read = json!({"op":"read"});
        let turn = json!({"op":"read","page":2});
        let mut doc = json!({"kind":"journal","uuid":"Compendium.tools.guide.JournalEntry.a","page":1,"pageCount":80,"pageName":"Port"});
        assert!(valid_book(&read, &doc, false));
        assert!(!valid_book(&turn, &doc, false));
        assert!(!valid_book(&read, &doc, true));
        doc["page"] = json!(2);
        assert!(valid_book(&turn, &doc, false));
        assert!(!valid_book(&read, &doc, false));
        doc["pageCount"] = json!(1);
        assert!(!valid_book(&turn, &doc, false));
        let mut small = json!({"kind":"journal","uuid":"Compendium.tools.guide.JournalEntry.b","pages":[0,2],"blocks":[{"kind":"heading"},{"kind":"paragraph"},{"kind":"heading"}]});
        assert!(valid_book(&read, &small, false));
        assert!(!valid_book(&turn, &small, false));
        small["pages"] = json!([0, 1]);
        assert!(!valid_book(&read, &small, false));
    }

    #[test]
    fn validate_relay_before_spawning() {
        let key = "a".repeat(64);
        let base = "https://relay.example.org/prefix/";
        assert_eq!(
            endpoint(base, &key).expect("valid").to_string(),
            "wss://relay.example.org/prefix/v2/library"
        );
        for bad in [
            "http://relay.example.org",
            "https://a@b",
            "https://relay.example.org/?k=x",
            "https://relay.example.org/#x",
            "https://relay.example.org:0",
            "https://relay.example.org/../x",
        ] {
            assert!(endpoint(bad, &key).is_err());
        }
        for bad in [
            key.to_uppercase(),
            "a".repeat(63),
            "0".repeat(65),
            "g".repeat(64),
        ] {
            assert!(endpoint(base, &bad).is_err());
        }
    }

    #[test]
    fn offline_requires_explicit_unexpired_inert_grant() {
        let session = Session {
            offline: true,
            ..Session::default()
        };
        let mut list = json!({"op":"list","gm":false,"snapshots":true,"players":[],"docs":[],"expires":unix_seconds()+60});
        assert!(check_list(&list, &session).is_err());
        list["offline"] = json!(true);
        assert_eq!(check_list(&list, &session), Ok(false));
        list["expires"] = json!(unix_seconds() - 1);
        assert_eq!(check_list(&list, &session), Err(EXPIRED));
        list["docs"] = json!([{"kind":"scene"}]);
        assert_eq!(check_list(&list, &session), Err(INVALID));
        for op in ["sync", "pack", "snapshot", "autosync", "publish", "delete"] {
            assert!(expected(&json!({"op":op}), true).is_none());
        }
        assert_eq!(expected(&json!({"op":"read"}), true), Some("read"));
        assert_eq!(expected(&json!({"op":"clear"}), true), Some("cleared"));
    }
}
