//! Explicit, non-reconnecting Foundry library connection. No event subscription,
//! cookie jar, automatic write retries or local cache of remote document bodies.
mod automatic;
mod packs;

pub use automatic::AutoSyncStatus;

use super::*;
use ring::digest::{digest, SHA256};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::time::Instant;

type Reply = Result<Value, &'static str>;
const BAD_REPLY: &str = "Unexpected Foundry library response. Check the module and relay versions.";

#[derive(Default)]
struct Connection {
    inbox: Mutex<Inbox>,
    automatic: Mutex<automatic::Control>,
    offline: bool,
}

/// A single desktop connection, independent of the live recording. Drop to disconnect.
pub struct Client {
    scope: String,
    connection: Arc<Connection>,
    commands: SyncSender<Value>,
    replies: Receiver<Reply>,
}

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").finish_non_exhaustive()
    }
}

impl Client {
    /// Start a library connection and request its initial index.
    ///
    /// # Errors
    /// Returns an error if registration is missing, unreadable or invalid, or
    /// if the background worker cannot start. Network errors arrive via poll.
    pub fn connect(folder: &Path) -> StorageResult<Self> {
        Self::connect_mode(folder, false, None)
    }

    /// Explicitly request a read-only connection for relay snapshots.
    ///
    /// # Errors
    /// Returns an error under the same conditions as [Self::connect].
    pub fn connect_offline(folder: &Path) -> StorageResult<Self> {
        Self::connect_mode(folder, true, None)
    }

    fn connect_mode(
        folder: &Path,
        offline: bool,
        tls: Option<tungstenite::Connector>,
    ) -> StorageResult<Self> {
        let config = load(folder)?.ok_or_else(|| invalid("Register FoundryVTT first."))?;
        let scope = fingerprint(&config);
        let folder = folder.to_owned();
        let connection = Arc::new(Connection {
            offline,
            ..Connection::default()
        });
        let worker = Arc::clone(&connection);
        let (commands, rx) = mpsc::sync_channel(1);
        let (tx, replies) = mpsc::sync_channel(8);
        commands
            .send(json!({"op": "list"}))
            .map_err(|_| invalid(LOST))?;
        std::thread::Builder::new()
            .name("foundry-library".into())
            .spawn(move || {
                if let Err(Failure::Stop(message) | Failure::Retry(message, _)) =
                    serve(&config, &folder, &worker, &rx, &tx, tls)
                {
                    let _ = tx.try_send(Err(message));
                }
            })?;
        Ok(Self {
            scope,
            connection,
            commands,
            replies,
        })
    }

    /// Opaque registration scope for local UUID links. Rotating a key or changing
    /// relays never resolves old links against the new connection.
    pub fn scope(&self) -> &str {
        &self.scope
    }

    /// Opt into temporary copies of world documents and the named compendiums
    /// on the relay. Pass `None` to stop scheduling new copies. A new full list
    /// requires fresh consent from the matching local registration.
    /// Returns false offline or for an invalid selection.
    pub fn set_auto_sync(&self, packs: Option<Vec<String>>) -> bool {
        !self.connection.offline
            && self
                .connection
                .automatic
                .lock()
                .is_ok_and(|mut c| c.set(packs))
    }

    /// Return the latest background progress without consuming an interactive reply.
    pub fn auto_sync_status(&self) -> AutoSyncStatus {
        self.connection
            .automatic
            .lock()
            .map_or(AutoSyncStatus::Unavailable, |c| c.status)
    }

    /// Submit a single library operation after receiving the previous reply.
    /// Returns false on a closed channel, a full queue or an unknown command.
    pub fn send(&self, request: Value) -> bool {
        expected(&request).is_some() && self.commands.try_send(request).is_ok()
    }

    /// Drain one pending response. Any transport error is terminal.
    ///
    /// # Errors
    /// Returns a non-sensitive diagnostic if this connection has failed or closed.
    pub fn poll(&self) -> Result<Option<Value>, &'static str> {
        match self.replies.try_recv() {
            Ok(result) => result.map(Some),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(LOST),
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        let mut state = self
            .connection
            .inbox
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        state.closed = true;
        if let Some(socket) = state.socket.take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

fn fingerprint(config: &Config) -> String {
    digest(
        &SHA256,
        format!("{}\0{}", config.url.trim_end_matches('/'), config.secret).as_bytes(),
    )
    .as_ref()
    .iter()
    .map(|b| format!("{b:02x}"))
    .collect()
}

fn expected(request: &Value) -> Option<&'static str> {
    match request["op"].as_str()? {
        "list" => Some("list"),
        "read" => Some("read"),
        "sync" => Some("delta"),
        "snapshot" => Some("saved"),
        "clear" => Some("cleared"),
        "pack" => Some("pack"),
        "publish" => Some("published"),
        _ => None,
    }
}

fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn serve(
    config: &Config,
    folder: &Path,
    connection: &Connection,
    commands: &Receiver<Value>,
    replies: &SyncSender<Reply>,
    tls: Option<tungstenite::Connector>,
) -> Result<(), Failure> {
    let Connection {
        inbox,
        automatic,
        offline,
    } = connection;
    let offline = *offline;
    let mut planner = automatic::Planner::default();
    let mut background = None;
    let uri = config.endpoint_for("v2/library").map_err(|_| UNAVAILABLE)?;
    let mut ws = upgrade(config, inbox, tls, uri, "2", 4 * 1024 * 1024, offline)?;
    let mut packs = packs::Cache::default();
    inbox
        .lock()
        .map_err(|_| LOST)?
        .socket
        .as_ref()
        .ok_or(LOST)?
        .set_read_timeout(Some(Duration::from_millis(150)))
        .map_err(|_| LOST)?;

    let mut pending = None;
    let mut deadline = Instant::now();
    let mut check = Instant::now();
    let mut activity = Instant::now();
    let mut ping = Instant::now();
    loop {
        if inbox.lock().map_err(|_| LOST)?.closed {
            return Ok(());
        }
        let next = if pending.is_none() {
            match commands.try_recv() {
                Ok(value) => Some((value, false)),
                Err(TryRecvError::Empty) if !offline => {
                    planner.next(automatic, unix_seconds()).map(|v| (v, true))
                }
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        } else {
            None
        };
        if next.is_some() || check.elapsed() >= Duration::from_secs(2) {
            if load(folder).ok().flatten().as_ref() != Some(config) {
                return Err(Failure::Stop(
                    "Foundry registration changed. Reconnect to continue.",
                ));
            }
            check = Instant::now();
        }
        if let Some((mut command, is_auto)) = next {
            if offline && !matches!(command["op"].as_str(), Some("list" | "read" | "clear")) {
                return Err(Failure::Stop(BAD_REPLY));
            }
            if command["op"] == "pack" && !is_auto {
                packs.prepare(&mut command)?;
            }
            pending = if is_auto && command["op"] == "autosync" {
                Some("plan")
            } else {
                expected(&command)
            };
            deadline = Instant::now()
                + Duration::from_secs(if pending == Some("published") {
                    130
                } else {
                    30
                });
            let text = command.to_string();
            if text.contains(&config.secret) || text.len() > 256 * 1024 {
                return Err(Failure::Stop("Foundry request rejected locally."));
            }
            ws.send(Message::Text(text.into())).map_err(|_| LOST)?;
            if is_auto {
                background = Some(command);
            }
        }
        if pending.is_some() && Instant::now() >= deadline
            || activity.elapsed() > Duration::from_secs(60)
        {
            return Err(LOST.into());
        }
        if ping.elapsed() >= Duration::from_secs(20) {
            ws.send(Message::Ping(Default::default()))
                .map_err(|_| LOST)?;
            ping = Instant::now();
        }
        let message = match ws.read() {
            Ok(message) => message,
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                continue;
            }
            Err(_) => return Err(LOST.into()),
        };
        activity = Instant::now();
        match message {
            Message::Text(data) if !data.contains(&config.secret) => {
                let mut reply: Value =
                    serde_json::from_str(&data).map_err(|_| Failure::Stop(BAD_REPLY))?;
                match reply["op"].as_str() {
                    Some("invalidate") => {}
                    Some(op)
                        if pending == Some(op)
                            || (op == "list" && pending == Some("delta"))
                            || (op == "error" && pending.is_some()) =>
                    {
                        if let Some(request) = background.take() {
                            pending = None;
                            planner.background(&request, &reply, automatic, unix_seconds());
                            continue;
                        }
                        match op {
                            "list" if reply["offline"].as_bool().unwrap_or(false) != offline => {
                                return Err(Failure::Stop(BAD_REPLY));
                            }
                            "list" if !offline => packs.bind(folder, config, &reply),
                            "pack" => packs.accept(&mut reply)?,
                            _ => {}
                        }
                        pending = None
                    }
                    _ => return Err(Failure::Stop(BAD_REPLY)),
                }
                if !offline {
                    planner.foreground(&reply, automatic);
                }
                replies.try_send(Ok(reply)).map_err(|_| LOST)?;
            }
            Message::Ping(_) => ws.flush().map_err(|_| LOST)?,
            Message::Pong(_) => {}
            Message::Close(_) => {
                // The peer initiated shutdown. Tungstenite queues our reply
                // on read, so flush it before dropping the transport.
                ws.flush().map_err(|_| LOST)?;
                return Err(LOST.into());
            }
            _ => return Err(Failure::Stop(BAD_REPLY)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foundry_library_scopes_by_registration_and_preserves_the_event_endpoint() -> StorageResult<()>
    {
        let mut config = Config {
            url: "https://relay.example.org/prefix/".into(),
            secret: "b".repeat(64),
            excluded: Vec::new(),
        };
        assert_eq!(
            config.endpoint_for("v2/library")?.to_string(),
            "wss://relay.example.org/prefix/v2/library"
        );
        assert_eq!(
            config.endpoint()?.to_string(),
            "wss://relay.example.org/prefix/v1/events"
        );
        let first = fingerprint(&config);
        config.url.pop();
        assert_eq!(fingerprint(&config), first);
        config.secret = "c".repeat(64);
        assert_ne!(fingerprint(&config), first);
        config.url = "http://relay.example.org".into();
        assert!(config.endpoint_for("v2/library").is_err());
        assert_eq!(expected(&json!({"op":"publish"})), Some("published"));
        assert_eq!(expected(&json!({"op":"delete"})), None);
        Ok(())
    }

    fn tls_registration() -> StorageResult<(tempfile::TempDir, Config, Arc<rustls::ClientConfig>)> {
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
        let dir = tempfile::tempdir()?;
        let folder = dir.path().to_owned();
        let port = std::env::var("CN_TEST_PORT")?.parse::<u16>()?;
        let config = Config {
            url: format!("https://127.0.0.1:{port}"),
            secret: "b".repeat(64),
            excluded: Vec::new(),
        };
        archive::write_json(&folder.join(FILE), &json!(config))?;
        Ok((dir, config, Arc::new(tls)))
    }

    #[test]
    #[ignore = "run via tests/foundry/relay.py with the companion repo"]
    fn automatic_tls() -> StorageResult<()> {
        let (dir, _, tls) = tls_registration()?;
        let connect = |offline| {
            Client::connect_mode(
                dir.path(),
                offline,
                Some(tungstenite::Connector::Rustls(Arc::clone(&tls))),
            )
        };
        let live = connect(false)?;
        let receive = |client: &Client| {
            client
                .replies
                .recv_timeout(Duration::from_secs(10))
                .expect("response")
                .expect("valid frame")
        };
        let list = receive(&live);
        assert_eq!(list["autoSync"], true);
        let eligible = list["docs"]
            .as_array()
            .expect("world list")
            .iter()
            .filter(|d| d["kind"] != "scene")
            .count();
        assert!(eligible > 1);
        assert_eq!(live.auto_sync_status(), AutoSyncStatus::Off);
        assert!(live.set_auto_sync(Some(vec!["world.guide".into()])));
        let deadline = Instant::now() + Duration::from_secs(20);
        while matches!(live.auto_sync_status(), AutoSyncStatus::Syncing { .. })
            && Instant::now() < deadline
        {
            assert!(matches!(live.poll(), Ok(None)));
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            live.auto_sync_status(),
            AutoSyncStatus::Ready {
                saved: eligible + 1
            }
        );
        drop(live);
        let offline = connect(true)?;
        let saved = receive(&offline);
        assert_eq!(saved["offline"], true);
        assert!(!offline.set_auto_sync(Some(Vec::new())));
        let rows = saved["docs"].as_array().expect("saved rows");
        assert_eq!(rows.len(), eligible + 1);
        for row in rows {
            assert_ne!(row["kind"], "scene");
            assert!(offline.send(json!({"op":"read","uuid":row["uuid"]})));
            let read = receive(&offline);
            let doc = &read["doc"];
            assert_eq!(doc["uuid"], row["uuid"]);
            assert_eq!(doc["secret"], "");
            assert_eq!(doc["managed"], false);
            assert_eq!(doc["links"], json!([]));
            assert!(!doc.to_string().contains("PRIVATE"));
            if doc["uuid"] == "Compendium.world.guide.Item.key" {
                assert!(doc["text"]
                    .as_str()
                    .expect("pack text")
                    .contains("An engraved key."));
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "run via tests/foundry/relay.py with the companion repo"]
    fn library_tls() -> StorageResult<()> {
        let (dir, config, tls) = tls_registration()?;
        let folder = dir.path().to_owned();
        let (tx, rx) = mpsc::sync_channel(1);
        let (out, input) = mpsc::sync_channel(4);
        let worker = std::thread::spawn(move || {
            serve(
                &config,
                &folder,
                &Connection::default(),
                &rx,
                &out,
                Some(tungstenite::Connector::Rustls(tls)),
            )
        });
        let recv = || {
            input
                .recv_timeout(Duration::from_secs(5))
                .expect("response")
                .expect("valid frame")
        };
        tx.send(json!({"op":"list"}))?;
        let list = recv();
        assert_eq!(list["op"], "list");
        assert_eq!(list["gm"], false);
        for (index, subtype, text) in [
            (0, None, "The bridge is open."),
            (1, Some("quest"), "Ask the keeper."),
            (2, None, "Brass key."),
        ] {
            let doc = &list["docs"][index];
            assert_eq!(doc["subtype"].as_str(), subtype);
            tx.send(json!({"op":"read","uuid":doc["uuid"]}))?;
            let read = recv();
            assert_eq!(read["doc"]["uuid"], doc["uuid"]);
            assert_eq!(read["doc"]["subtype"].as_str(), subtype);
            assert_eq!(read["doc"]["text"], text);
            assert_eq!(read["doc"]["secret"], "");
            if index == 1 {
                assert_eq!(read["doc"]["blocks"][0]["runs"][0]["uuid"], "Item.key");
            } else if index == 2 {
                assert_eq!(read["doc"]["details"][0]["value"], "1");
                assert_eq!(read["doc"]["blocks"][0]["runs"][0]["bold"], true);
            }
        }
        assert_eq!(recv()["delta"], true);
        tx.send(json!({"op":"sync","since":1}))?;
        assert_eq!(recv()["remove"][0], "Item.key");
        for _ in 0..2 {
            tx.send(json!({"op":"pack","pack":"world.guide"}))?;
            assert_eq!(recv()["docs"][0]["uuid"], "Compendium.world.guide.Item.key");
        }
        assert_eq!(recv()["op"], "invalidate");
        assert!(worker.join().expect("worker shut down").is_err());
        Ok(())
    }
}
