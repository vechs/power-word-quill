//! One worker owns the socket and cache. UI calls never wait on either.
use super::{cache::*, wire::*, *};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use std::{
    net::{SocketAddr, TcpStream},
    path::Path,
    sync::{Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};
use tungstenite::WebSocket;

#[cfg(feature = "server-client")]
pub(crate) mod remote;

enum Action {
    #[cfg(feature = "server-client")]
    Roster(Box<remote::roster::Request>),
    #[cfg(feature = "server-client")]
    Preferences(Box<remote::preferences::Request>),
    #[cfg(feature = "server-client")]
    Materials(Box<remote::materials::Request>),
    #[cfg(feature = "server-client")]
    VerifyCopy(Box<remote::materials::VerifyCopy>),
    #[cfg(feature = "server-client")]
    JoinReview(Box<remote::materials::peer::Lease>),
    #[cfg(feature = "server-client")]
    LeaveReview(uuid::Uuid),
    #[cfg(feature = "server-client")]
    Intelligence(Box<remote::intelligence::Request>),
    #[cfg(feature = "server-client")]
    Vtt(Box<remote::wizard::Request>),
    #[cfg(feature = "server-client")]
    Audio(remote::audio::Request),
    #[cfg(feature = "server-client")]
    Correct(Box<remote::edits::Request>),
    #[cfg(feature = "server-client")]
    Draft(Box<remote::edits::Request>, bool),
    #[cfg(feature = "server-client")]
    Login(String, String, Option<String>),
    #[cfg(feature = "server-client")]
    Approve(String),
    #[cfg(feature = "server-client")]
    SigningIn,
    #[cfg(feature = "server-client")]
    Workspace(String),
    #[cfg(feature = "server-client")]
    WorkspaceOptions(String, Option<String>),
    #[cfg(feature = "server-client")]
    Campaign(String, String, Option<bool>),
    Pair(String, String),
    Nearby(Vec<String>),
    Active(bool),
    Open(Option<String>),
    Colour(String, u8),
    Forget,
}
/// A read-only LAN companion with encrypted, device-local offline copies.
pub struct Client {
    #[cfg(feature = "server-client")]
    servers: Option<Arc<remote::Destinations>>,
    // Drop synchronously on pause. The reader can still be waiting on HTTP.
    #[cfg(feature = "server-client")]
    foreground: Mutex<Option<Arc<()>>>,
    actions: mpsc::Sender<Action>,
    state: Arc<Mutex<Arc<ClientState>>>,
}
impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Client").finish_non_exhaustive()
    }
}
impl Client {
    fn new(actions: mpsc::Sender<Action>, state: Arc<Mutex<Arc<ClientState>>>) -> Self {
        Self {
            actions,
            state,
            #[cfg(feature = "server-client")]
            servers: None,
            #[cfg(feature = "server-client")]
            foreground: Mutex::new(Some(Arc::new(()))),
        }
    }

    /// Start with the application's private folder and a persistent, random
    /// encryption key protected by the platform keystore.
    /// # Errors
    /// Returns an error for an inaccessible store, invalid key or thread failure.
    pub fn start(directory: &Path, key: [u8; 32]) -> io::Result<Self> {
        let cache = Cache::new(directory, &key)?;
        let pair: Option<Pair> = cache.read("pair")?;
        let index = cache.read::<Index>("index")?.unwrap_or_default();
        let mut ui = ClientState::default();
        if let Some(pair) = &pair {
            ui.paired = true;
            ui.desktop_id = digest(&pair.endpoint.cert);
            ui.fingerprint = digest(&pair.identity.cert)[..8].to_owned();
            ui.catalog = index.catalog.clone();
            if let Some(c) = &ui.catalog {
                ui.cached = cache.retain(c)?;
            }
        }
        let state = Arc::new(Mutex::new(Arc::new(ui.clone())));
        let worker = Worker {
            cache,
            index,
            pair,
            ui,
            output: Arc::clone(&state),
            network: Network::default(),
            saved: Saved::default(),
            update: None,
        };
        let (actions, rx) = mpsc::channel();
        thread::Builder::new()
            .name("pwq-sync".into())
            .spawn(move || worker.run(&rx))?;
        Ok(Self::new(actions, state))
    }
    /// Return a cheap stable snapshot. The pointer changes only on updates.
    pub fn state(&self) -> Arc<ClientState> {
        self.state.lock().map_or_else(
            |_| {
                Arc::new(ClientState {
                    status: Status::StorageError,
                    ..Default::default()
                })
            },
            |state| Arc::clone(&state),
        )
    }
    /// Enroll with a freshly scanned or pasted desktop invitation.
    pub fn pair(&self, code: String, name: String) {
        let _ = self.actions.send(Action::Pair(code, name));
    }
    /// Supply untrusted DNS-SD candidates. Only the pinned desktop can authenticate.
    pub fn discovered(&self, addresses: Vec<String>) {
        let _ = self.actions.send(Action::Nearby(addresses));
    }
    /// Show cached data immediately, then follow authoritative changes.
    pub fn open(&self, session: &str) {
        let _ = self.actions.send(Action::Open(Some(session.into())));
    }
    /// Stop the transcript subscription, retaining the offline copy.
    pub fn close_session(&self) {
        let _ = self.actions.send(Action::Open(None));
    }
    /// Suspend networking on background and retry on foreground.
    pub fn set_active(&self, active: bool) {
        #[cfg(feature = "server-client")]
        if let Ok(mut guard) = self.foreground.lock()
            && active != guard.is_some()
        {
            *guard = active.then(|| Arc::new(()));
        }
        let _ = self.actions.send(Action::Active(active));
    }
    /// Clear the pairing, offline data and phone-only preferences for this host.
    pub fn forget(&self) {
        let _ = self.actions.send(Action::Forget);
    }
    /// Override a highlight on this reader. Use 1–10, or 0 to restore host colour.
    pub fn set_colour(&self, highlight: &str, colour: u8) {
        let _ = self.actions.send(Action::Colour(highlight.into(), colour));
    }
}
type Socket = WebSocket<StreamOwned<ClientConnection, TcpStream>>;
fn connect(host: &Endpoint, addr: SocketAddr, identity: Option<&Identity>) -> io::Result<Socket> {
    if !private(addr) {
        return Err(invalid());
    }
    let mut roots = RootCertStore::empty();
    roots.add(host.cert.clone().into()).map_err(|_| invalid())?;
    let config = ClientConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(io::Error::other)?
        .with_root_certificates(roots);
    let config = match identity {
        Some(id) => config
            .with_client_auth_cert(id.chain(), id.key())
            .map_err(|_| invalid())?,
        None => config.with_no_client_auth(),
    };
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    configure(&stream)?;
    let mut tls = StreamOwned::new(
        ClientConnection::new(
            Arc::new(config),
            SERVER_NAME.try_into().map_err(|_| invalid())?,
        )
        .map_err(|_| invalid())?,
        stream,
    );
    tls.conn.complete_io(&mut tls.sock)?;
    if tls
        .conn
        .peer_certificates()
        .and_then(|c| c.first())
        .map(AsRef::as_ref)
        != Some(&host.cert)
    {
        return Err(invalid());
    }
    let (mut ws, _) =
        tungstenite::client::client_with_config(URL, tls, Some(settings(16 * 1024 * 1024)))
            .map_err(|_| invalid())?;
    ws.get_mut().sock.set_read_timeout(Some(TICK))?;
    Ok(ws)
}
struct Update {
    id: String,
    prefix: usize,
    suffix: usize,
    rows: Vec<Line>,
}
struct Worker {
    cache: Cache,
    index: Index,
    pair: Option<Pair>,
    ui: ClientState,
    output: Arc<Mutex<Arc<ClientState>>>,
    network: Network,
    saved: Saved,
    update: Option<Update>,
}
struct Network {
    active: bool,
    socket: Option<Socket>,
    enrollment: Option<Pair>,
    next: Instant,
    seen: Instant,
    attempt: usize,
}
impl Default for Network {
    fn default() -> Self {
        Self {
            active: true,
            socket: None,
            enrollment: None,
            next: Instant::now(),
            seen: Instant::now(),
            attempt: 0,
        }
    }
}
impl Worker {
    fn run(mut self, rx: &mpsc::Receiver<Action>) {
        loop {
            let action = if self.network.socket.is_some() {
                match rx.try_recv() {
                    Ok(a) => Some(a),
                    Err(mpsc::TryRecvError::Empty) => None,
                    Err(_) => return,
                }
            } else {
                let timeout = if self.network.active && self.pair.is_some() {
                    self.network.next.saturating_duration_since(Instant::now())
                } else {
                    Duration::from_secs(60)
                };
                match rx.recv_timeout(timeout) {
                    Ok(a) => Some(a),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(_) => return,
                }
            };
            let result = if let Some(a) = action {
                self.action(a)
            } else if let Some(ws) = &mut self.network.socket {
                let event = read(ws);
                if matches!(event, Ok(Received::Idle))
                    && self.network.seen.elapsed() < Duration::from_secs(30)
                {
                    continue;
                }
                self.receive(event)
            } else if self.network.active && self.pair.is_some() {
                self.resume()
            } else {
                continue;
            };
            if result.is_err() {
                let pairing = self.network.enrollment.take().is_some();
                self.network.socket = None;
                self.update = None;
                self.network.attempt = self.network.attempt.saturating_add(1);
                let delay = if self.network.attempt <= self.ui.nearby.len() {
                    0
                } else {
                    (1u64 << self.network.attempt.min(4)).min(15)
                };
                self.network.next = Instant::now() + Duration::from_secs(delay);
                self.ui.loading = false;
                if self.ui.status != Status::StorageError {
                    self.ui.status = if pairing {
                        Status::PairingFailed
                    } else {
                        Status::Offline
                    };
                }
            }
            self.publish();
        }
    }
    fn publish(&self) {
        let Ok(mut out) = self.output.lock() else {
            return;
        };
        if !Arc::ptr_eq(&out.lines, &self.ui.lines) || **out != self.ui {
            *out = Arc::new(self.ui.clone());
        }
    }
    fn action(&mut self, a: Action) -> io::Result<()> {
        match a {
            #[cfg(feature = "server-client")]
            Action::Roster(_)
            | Action::Preferences(_)
            | Action::Materials(_)
            | Action::VerifyCopy(_)
            | Action::JoinReview(_)
            | Action::LeaveReview(_)
            | Action::Vtt(_)
            | Action::Intelligence(_)
            | Action::Audio(_)
            | Action::Correct(_)
            | Action::Draft(..)
            | Action::Login(..)
            | Action::Workspace(..)
            | Action::WorkspaceOptions(..)
            | Action::Campaign(..)
            | Action::Approve(..)
            | Action::SigningIn => {}
            Action::Active(active) => {
                self.network.active = active;
                self.network.next = Instant::now();
                if !active {
                    self.network.socket = None;
                    self.network.enrollment = None;
                    self.update = None;
                    self.ui.status = Status::Offline;
                    self.ui.loading = false;
                }
            }
            Action::Nearby(addresses) => {
                let mut nearby: Vec<_> = addresses
                    .into_iter()
                    .filter_map(|s| s.parse::<SocketAddr>().ok())
                    .filter(|a| private(*a))
                    .take(12)
                    .map(|a| a.to_string())
                    .collect();
                nearby.sort();
                nearby.dedup();
                if nearby != self.ui.nearby {
                    self.ui.nearby = nearby;
                    self.network.next = Instant::now();
                }
            }
            Action::Pair(code, name) if !self.ui.paired => {
                self.network = Network::default();
                self.ui.status = Status::Connecting;
                self.publish();
                if self.enroll(&code, name).is_err() {
                    self.ui.status = Status::PairingFailed;
                    self.network.socket = None;
                    self.network.enrollment = None;
                }
            }
            Action::Pair(..) => {}
            Action::Forget => {
                self.network = Network::default();
                self.update = None;
                self.saved = Saved::default();
                self.ui = ClientState {
                    nearby: std::mem::take(&mut self.ui.nearby),
                    ..Default::default()
                };
                self.index = Index::default();
                self.pair = None;
                if self.cache.clear().is_err() {
                    self.ui.status = Status::StorageError;
                }
            }
            Action::Open(id) => {
                if let Some(id) = &id
                    && !self
                        .ui
                        .catalog
                        .as_ref()
                        .is_some_and(|c| c.sessions.iter().any(|s| &s.id == id))
                {
                    return Ok(());
                }
                self.ui.session = id;
                self.update = None;
                self.saved = Saved::default();
                if let Some(id) = &self.ui.session {
                    self.saved = self
                        .cache
                        .read(&digest(id.as_bytes()))
                        .unwrap_or_default()
                        .unwrap_or_default();
                }
                self.render_lines();
                self.subscribe()?;
            }
            Action::Colour(id, colour) => {
                if colour > 10
                    || !self
                        .saved
                        .lines
                        .iter()
                        .flat_map(|l| &l.notes)
                        .any(|note| note.id == id)
                {
                    return Ok(());
                }
                let Some(session) = self.ui.session.as_deref() else {
                    return Ok(());
                };
                let key = format!("{session}/{id}");
                if colour == 0 {
                    self.index.colours.remove(&key);
                } else {
                    self.index.colours.insert(key, colour);
                }
                self.save_index()?;
                self.render_lines();
            }
        }
        Ok(())
    }
    fn save_index(&mut self) -> io::Result<()> {
        self.cache
            .write("index", &self.index)
            .inspect_err(|_| self.ui.status = Status::StorageError)
    }
    fn render_lines(&mut self) {
        let mut lines = self.saved.lines.clone();
        let session = self.ui.session.as_deref().unwrap_or_default();
        for note in lines.iter_mut().flat_map(|l| &mut l.notes) {
            if let Some(colour) = self.index.colours.get(&format!("{session}/{}", note.id)) {
                note.colour = *colour;
            }
        }
        self.ui.lines = Arc::new(lines);
    }
    fn enroll(&mut self, code: &str, name: String) -> io::Result<()> {
        let (endpoint, token) = Endpoint::parse(code)?;
        let identity = Identity::new()?;
        let mut ws = connect(&endpoint, endpoint.addr, None)?;
        send(
            &mut ws,
            &Request::Pair {
                token,
                name,
                cert: identity.cert.clone(),
            },
        )?;
        self.ui.desktop_id = digest(&endpoint.cert);
        self.ui.fingerprint = digest(&identity.cert)[..8].into();
        self.network.enrollment = Some(Pair { endpoint, identity });
        self.network.socket = Some(ws);
        self.network.seen = Instant::now();
        Ok(())
    }
    fn resume(&mut self) -> io::Result<()> {
        let pair = self.pair.as_ref().ok_or_else(invalid)?;
        let mut candidates = vec![pair.endpoint.addr];
        candidates.extend(
            self.ui
                .nearby
                .iter()
                .filter_map(|s| s.parse::<SocketAddr>().ok())
                .filter(|a| a != &pair.endpoint.addr),
        );
        let addr = candidates[self.network.attempt % candidates.len()];
        self.ui.status = Status::Connecting;
        self.publish();
        let socket = connect(&pair.endpoint, addr, Some(&pair.identity))?;
        self.network.socket = Some(socket);
        self.network.attempt = 0;
        self.network.seen = Instant::now();
        self.subscribe()
    }
    fn subscribe(&mut self) -> io::Result<()> {
        if let Some(ws) = &mut self.network.socket
            && self.network.enrollment.is_none()
        {
            self.ui.loading = self.ui.session.is_some() && self.saved.revision.is_empty();
            send(
                ws,
                &Request::Watch {
                    session: self.ui.session.clone(),
                    revision: (!self.saved.revision.is_empty())
                        .then(|| self.saved.revision.clone()),
                },
            )?;
        }
        Ok(())
    }
    fn receive(&mut self, event: io::Result<Received<Event>>) -> io::Result<()> {
        let pairing = self.network.enrollment.is_some();
        let event = match event? {
            Received::Idle => {
                if self.network.seen.elapsed()
                    > if pairing {
                        WAIT
                    } else {
                        Duration::from_secs(35)
                    }
                {
                    return Err(invalid());
                }
                return Ok(());
            }
            Received::Heartbeat => {
                self.network.seen = Instant::now();
                return Ok(());
            }
            Received::Data(e) => e,
        };
        self.network.seen = Instant::now();
        match event {
            Event::Pending if pairing => self.ui.status = Status::AwaitingApproval,
            Event::Approved if pairing => {
                let pair = self.network.enrollment.take().ok_or_else(invalid)?;
                self.network = Network::default();
                self.cache
                    .write("pair", &pair)
                    .inspect_err(|_| self.ui.status = Status::StorageError)?;
                self.pair = Some(pair);
                self.ui.paired = true;
                self.ui.status = Status::Connecting;
            }
            Event::Catalog(c) if !pairing => {
                if self
                    .index
                    .catalog
                    .as_ref()
                    .is_some_and(|old| c.id != old.id)
                {
                    return Err(invalid());
                }
                if self.index.catalog.as_ref() != Some(&c) {
                    self.ui.cached = self
                        .cache
                        .retain(&c)
                        .inspect_err(|_| self.ui.status = Status::StorageError)?;
                    if self
                        .ui
                        .session
                        .as_ref()
                        .is_some_and(|id| !c.sessions.iter().any(|s| &s.id == id))
                    {
                        self.ui.session = None;
                        self.saved = Saved::default();
                        self.update = None;
                        self.ui.lines = Arc::default();
                        self.ui.loading = false;
                    }
                    self.index.catalog = Some(c.clone());
                    self.save_index()?;
                    self.ui.catalog = Some(c);
                }
                self.ui.status = Status::Connected;
            }
            Event::Begin {
                session,
                base,
                prefix,
                suffix,
            } if !pairing => {
                if Some(&session) != self.ui.session.as_ref() {
                    self.update = None;
                    return Ok(());
                }
                if prefix.saturating_add(suffix) > self.saved.lines.len()
                    || base.as_ref().is_some_and(|b| b != &self.saved.revision)
                    || (base.is_none() && (prefix != 0 || suffix != 0))
                {
                    return Err(invalid());
                }
                self.update = Some(Update {
                    id: session,
                    prefix,
                    suffix,
                    rows: Vec::new(),
                });
            }
            Event::Rows(lines) if !pairing => {
                if let Some(update) = &mut self.update {
                    update.rows.extend(lines);
                }
            }
            Event::Commit(revision) if !pairing => {
                if let Some(update) = self.update.take() {
                    let end = self.saved.lines.len() - update.suffix;
                    self.saved.lines.splice(update.prefix..end, update.rows);
                    self.saved.revision = revision;
                    self.render_lines();
                    self.ui.loading = false;
                    self.cache
                        .write(&digest(update.id.as_bytes()), &self.saved)
                        .inspect_err(|_| self.ui.status = Status::StorageError)?;
                    if !self.ui.cached.contains(&update.id) {
                        self.ui.cached.push(update.id);
                    }
                }
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }
}
