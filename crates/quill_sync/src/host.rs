//! Opt-in computer-wide host. No raw filesystem or RPC surface.
use super::{wire::*, *};
use mdns_sd::{IfKind, ServiceDaemon, ServiceInfo};
use rustls::{
    RootCertStore, ServerConfig, ServerConnection, StreamOwned, server::WebPkiClientVerifier,
};
use std::{
    fs,
    net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, UdpSocket},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tungstenite::{
    Message, WebSocket,
    handshake::server::{Request as Upgrade, Response as UpgradeResponse},
};

#[derive(Serialize, Deserialize)]
struct Reader {
    name: String,
    cert: Vec<u8>,
}
impl Reader {
    fn device(&self) -> Device {
        Device {
            id: digest(&self.cert),
            name: self.name.clone(),
        }
    }
}
#[derive(Serialize, Deserialize)]
struct Trust {
    identity: Identity,
    port: u16,
    readers: Vec<Reader>,
}
impl Trust {
    fn load(dir: &Path) -> io::Result<Option<Self>> {
        match fs::read(dir.join("trust.json")) {
            Ok(bytes) => Ok(Some(serde_json::from_slice(&bytes)?)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn save(&self, dir: &Path) -> io::Result<()> {
        atomic(&dir.join("trust.json"), &serde_json::to_vec(self)?)
    }
    fn devices(&self) -> Vec<Device> {
        self.readers.iter().map(Reader::device).collect()
    }
    fn remove(&mut self, dir: &Path, id: &str) -> io::Result<()> {
        if let Some(pos) = self.readers.iter().position(|d| digest(&d.cert) == id) {
            let old = self.readers.remove(pos);
            if let Err(err) = self.save(dir) {
                self.readers.insert(pos, old);
                return Err(err);
            }
        }
        Ok(())
    }
    fn tls(&self, enrolling: bool) -> io::Result<ServerConfig> {
        let mut roots = RootCertStore::empty();
        for reader in &self.readers {
            roots
                .add(reader.cert.clone().into())
                .map_err(io::Error::other)?;
        }
        let auth = if roots.is_empty() {
            if !enrolling {
                return Err(invalid());
            }
            WebPkiClientVerifier::no_client_auth()
        } else {
            let builder = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider());
            (if enrolling {
                builder.allow_unauthenticated()
            } else {
                builder
            })
            .build()
            .map_err(io::Error::other)?
        };
        ServerConfig::builder_with_provider(provider())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(io::Error::other)?
            .with_client_cert_verifier(auth)
            .with_single_cert(self.identity.chain(), self.identity.key())
            .map_err(io::Error::other)
    }
}

/// Show previously approved readers while the host is stopped.
/// # Errors
/// Returns an error if trust data cannot be read.
pub fn trust_devices(directory: &Path) -> io::Result<Vec<Device>> {
    Ok(Trust::load(directory)?
        .map(|t| t.devices())
        .unwrap_or_default())
}
/// Remove a reader while stopped. On a running host use [Host::revoke].
/// # Errors
/// Returns an error if the protected trust file cannot be updated.
pub fn revoke_device(directory: &Path, id: &str) -> io::Result<()> {
    if let Some(mut trust) = Trust::load(directory)? {
        trust.remove(directory, id)?;
    }
    Ok(())
}

struct Invitation {
    expires: Instant,
    token: Option<String>,
    pending: Option<Reader>,
}
struct Access {
    trust: Trust,
    invite: Option<Invitation>,
}
impl Access {
    fn invitation(&mut self) -> Option<&mut Invitation> {
        if self
            .invite
            .as_ref()
            .is_some_and(|i| i.expires <= Instant::now())
        {
            self.invite = None;
        }
        self.invite.as_mut()
    }
    fn approved(&self, id: &str) -> bool {
        self.trust.readers.iter().any(|r| digest(&r.cert) == id)
    }
}
struct Shared {
    access: Mutex<Access>,
    stopped: AtomicBool,
    sockets: Mutex<Vec<Connection>>,
    library: Arc<dyn Library>,
}
const ADMISSION_TIMEOUT: Duration = Duration::from_secs(10);

struct Connection {
    key: usize,
    device: Option<String>,
    socket: TcpStream,
    deadline: Option<Instant>,
}

impl Shared {
    // Never recover partially changed grants. A fresh Host loads the last
    // durable trust snapshot. The socket list is used only to close handles.
    fn access(&self) -> io::Result<std::sync::MutexGuard<'_, Access>> {
        self.access.lock().map_err(|_| {
            self.stopped.store(true, Ordering::Release);
            self.disconnect(None);
            io::Error::other("Restart Local Sync to reload device access.")
        })
    }

    fn connections(&self) -> io::Result<std::sync::MutexGuard<'_, Vec<Connection>>> {
        self.sockets.lock().map_err(|poisoned| {
            self.stopped.store(true, Ordering::Release);
            for connection in poisoned.into_inner().iter() {
                let _ = connection.socket.shutdown(Shutdown::Both);
            }
            io::Error::other("Restart Local Sync to reconnect devices.")
        })
    }

    fn disconnect(&self, id: Option<&str>) {
        let Ok(sockets) = self.connections() else {
            return;
        };
        for connection in sockets.iter() {
            if id.is_none() || connection.device.as_deref() == id {
                let _ = connection.socket.shutdown(Shutdown::Both);
            }
        }
    }
    fn finish_admission(&self, key: usize, device: Option<String>) -> io::Result<()> {
        let mut sockets = self.connections()?;
        let connection = sockets
            .iter_mut()
            .find(|s| s.key == key)
            .ok_or_else(invalid)?;
        if !self.running() || connection.deadline.is_some_and(|end| end <= Instant::now()) {
            return Err(invalid());
        }
        connection.deadline = None;
        connection.device = device;
        Ok(())
    }
    fn running(&self) -> bool {
        !self.stopped.load(Ordering::Acquire)
    }
}
/// The listener and its connections are scoped to this handle's lifetime.
pub struct Host {
    addr: SocketAddr,
    dir: PathBuf,
    shared: Arc<Shared>,
}
impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Host")
            .field("addr", &self.addr)
            .finish_non_exhaustive()
    }
}
impl Drop for Host {
    fn drop(&mut self) {
        self.shared.stopped.store(true, Ordering::Release);
        self.shared.disconnect(None);
    }
}
fn local_ip() -> io::Result<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    // Route lookup only, no datagram is sent.
    if socket.connect(("192.0.2.1", 9)).is_ok()
        && let std::net::IpAddr::V4(ip) = socket.local_addr()?.ip()
        && ip.is_private()
    {
        return Ok(ip);
    }
    if_addrs::get_if_addrs()?
        .into_iter()
        .find_map(|iface| match iface.ip() {
            std::net::IpAddr::V4(ip) if ip.is_private() => Some(ip),
            _ => None,
        })
        .ok_or_else(|| io::Error::other("No private IPv4 address"))
}
impl Host {
    /// Listen on a private network interface with a persistent host identity.
    /// # Errors
    /// Fails if there is no private address, available port or writable trust store.
    pub fn start(directory: &Path, library: Arc<dyn Library>) -> io::Result<Self> {
        Self::listen(directory, library, local_ip()?)
    }
    fn listen(directory: &Path, library: Arc<dyn Library>, ip: Ipv4Addr) -> io::Result<Self> {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(directory)?;
        let mut trust = match Trust::load(directory)? {
            Some(t) => t,
            None => Trust {
                identity: Identity::new()?,
                readers: Vec::new(),
                port: 49152 | u16::from_ne_bytes(random()?),
            },
        };
        let first = trust.port.max(49152);
        let mut port = first;
        let listener = loop {
            match TcpListener::bind((ip, port)) {
                Ok(l) => break l,
                Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
                    port = port.wrapping_add(1).max(49152);
                    if port == first {
                        return Err(e);
                    }
                }
                Err(e) => return Err(e),
            }
        };
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        trust.port = addr.port();
        trust.tls(true)?;
        trust.save(directory)?;
        let shared = Arc::new(Shared {
            access: Mutex::new(Access {
                trust,
                invite: None,
            }),
            stopped: AtomicBool::new(false),
            sockets: Mutex::default(),
            library,
        });
        let worker = Arc::clone(&shared);
        thread::Builder::new()
            .name("pwq-listener".into())
            .spawn(move || serve(&worker, &listener, addr))?;
        Ok(Self {
            addr,
            dir: directory.to_owned(),
            shared,
        })
    }
    /// The selected private network address.
    pub fn address(&self) -> SocketAddr {
        self.addr
    }
    /// Start a one-use three-minute enrollment. Do not log the returned value.
    /// # Errors
    /// Returns an error if secure randomness is unavailable.
    pub fn pair(&self) -> io::Result<String> {
        let token = secret()?;
        let mut a = self.shared.access()?;
        let code = Endpoint {
            addr: self.addr,
            cert: a.trust.identity.cert.clone(),
        }
        .invitation(&token);
        a.invite = Some(Invitation {
            expires: Instant::now() + WAIT,
            token: Some(token),
            pending: None,
        });
        Ok(code)
    }
    /// Invalidate both a displayed code and any outstanding approval.
    pub fn cancel_pairing(&self) {
        if let Ok(mut access) = self.shared.access() {
            access.invite = None;
        }
    }
    /// Device waiting for local approval.
    pub fn pending(&self) -> Option<Device> {
        self.shared
            .access()
            .ok()?
            .invitation()?
            .pending
            .as_ref()
            .map(Reader::device)
    }
    /// Accept only the exact certificate reviewed in the UI.
    /// # Errors
    /// Fails for stale requests or if writing the allowlist fails.
    pub fn decide(&self, id: &str, approve: bool) -> io::Result<()> {
        let mut access = self.shared.access()?;
        let pending = access
            .invitation()
            .and_then(|i| i.pending.as_ref())
            .ok_or_else(invalid)?;
        if digest(&pending.cert) != id {
            return Err(invalid());
        }
        let pending = access
            .invite
            .take()
            .and_then(|i| i.pending)
            .ok_or_else(invalid)?;
        if approve && !access.approved(id) {
            access.trust.readers.push(pending);
            if let Err(err) = access.trust.save(&self.dir) {
                access.trust.readers.pop();
                return Err(err);
            }
        }
        Ok(())
    }
    /// Approved devices.
    pub fn devices(&self) -> Vec<Device> {
        self.shared
            .access()
            .map(|a| a.trust.devices())
            .unwrap_or_default()
    }
    /// Remove a device and abort all its active connections.
    /// # Errors
    /// Fails if persisting the new allowlist fails.
    pub fn revoke(&self, id: &str) -> io::Result<()> {
        let mut a = self.shared.access()?;
        a.trust.remove(&self.dir, id)?;
        self.shared.disconnect(Some(id));
        Ok(())
    }
}
fn announce(addr: SocketAddr) -> Option<ServiceDaemon> {
    if addr.ip().is_loopback() {
        return None;
    }
    let name = format!("PWQ-{}", addr.port());
    let info = ServiceInfo::new(
        "_pwq._tcp.local.",
        &name,
        &format!("{name}.local."),
        addr.ip(),
        addr.port(),
        None,
    )
    .ok()?;
    let daemon = ServiceDaemon::new().ok()?;
    daemon.disable_interface(IfKind::All).ok()?;
    daemon.enable_interface(addr.ip()).ok()?;
    daemon.register(info).ok()?;
    Some(daemon)
}
fn serve(shared: &Arc<Shared>, listener: &TcpListener, addr: SocketAddr) {
    let mdns = announce(addr);
    let counter = AtomicUsize::new(0);
    while shared.running() {
        if shared.access.is_poisoned() {
            shared.stopped.store(true, Ordering::Release);
            shared.disconnect(None);
            break;
        }
        // Shut down expired sockets even when a worker is blocked inside TLS or
        // WebSocket I/O. The worker removes its reservation when it exits.
        {
            let Ok(sockets) = shared.connections() else {
                break;
            };
            let now = Instant::now();
            for connection in sockets.iter() {
                if connection.deadline.is_some_and(|end| end <= now) {
                    let _ = connection.socket.shutdown(Shutdown::Both);
                }
            }
        }
        let Ok((stream, remote)) = listener.accept() else {
            thread::sleep(Duration::from_millis(80));
            continue;
        };
        let deadline = Instant::now() + ADMISSION_TIMEOUT;
        if !matches!(remote.ip(),std::net::IpAddr::V4(ip) if ip.is_private()||ip.is_loopback()) {
            continue;
        }
        let worker = Arc::clone(shared);
        let Ok(mut sockets) = shared.connections() else {
            break;
        };
        if sockets.len() >= 12 || !shared.running() {
            continue;
        }
        let Ok(handle) = stream.try_clone() else {
            continue;
        };
        let key = counter.fetch_add(1, Ordering::Relaxed);
        sockets.push(Connection {
            key,
            device: None,
            socket: handle,
            deadline: Some(deadline),
        });
        if thread::Builder::new()
            .name("pwq-reader".into())
            .spawn(move || {
                let _ = connection(&worker, stream, key);
                if let Ok(mut sockets) = worker.connections() {
                    sockets.retain(|s| s.key != key);
                }
            })
            .is_err()
        {
            sockets.pop();
        }
    }
    if let Some(daemon) = mdns {
        let _ = daemon.shutdown();
    }
}
type Socket = WebSocket<StreamOwned<ServerConnection, TcpStream>>;
fn connection(shared: &Shared, stream: TcpStream, key: usize) -> io::Result<()> {
    // BSD sockets inherit the listener’s nonblocking mode. TLS and the WS
    // handshake run on dedicated workers with bounded blocking I/O.
    stream.set_nonblocking(false)?;
    configure(&stream)?;
    let config = {
        let mut access = shared.access()?;
        let enrolling = access.invitation().is_some_and(|i| i.token.is_some());
        access.trust.tls(enrolling)?
    };
    let tls = StreamOwned::new(
        ServerConnection::new(Arc::new(config)).map_err(io::Error::other)?,
        stream,
    );
    let mut ws = tungstenite::accept_hdr_with_config(
        tls,
        |request: &Upgrade, reply: UpgradeResponse| {
            if request.uri() == "/v1" && !request.headers().contains_key("origin") {
                Ok(reply)
            } else {
                Err(tungstenite::http::Response::builder()
                    .status(404)
                    .body(None)
                    .expect("valid status"))
            }
        },
        Some(settings(8192)),
    )
    .map_err(|_| invalid())?;
    let Some(cert) = ws
        .get_ref()
        .conn
        .peer_certificates()
        .and_then(|chain| chain.first())
    else {
        return enroll(shared, &mut ws, key);
    };
    let id = digest(cert);
    {
        let access = shared.access()?;
        if !access.approved(&id) {
            return Err(invalid());
        }
        shared.finish_admission(key, Some(id))?;
    }
    ws.get_mut().sock.set_read_timeout(Some(TICK))?;
    watch(shared, &mut ws)
}
fn enroll(shared: &Shared, ws: &mut Socket, key: usize) -> io::Result<()> {
    let Received::Data(Request::Pair { token, name, cert }) = read(ws)? else {
        return Err(invalid());
    };
    let id = digest(&cert);
    {
        let mut a = shared.access()?;
        let invitation = a.invitation().ok_or_else(invalid)?;
        if !invitation
            .token
            .as_ref()
            .is_some_and(|expected| expected == &token)
        {
            return Err(invalid());
        }
        RootCertStore::empty()
            .add(cert.clone().into())
            .map_err(|_| invalid())?;
        let name: String = name.chars().filter(|c| !c.is_control()).take(48).collect();
        shared.finish_admission(key, None)?;
        invitation.token = None;
        invitation.pending = Some(Reader { name, cert });
    }
    let result = await_decision(shared, ws, &id);
    // A dismissed mobile dialog or dropped network leaves no stale approval.
    let mut access = shared.access()?;
    if access
        .invitation()
        .and_then(|i| i.pending.as_ref())
        .is_some_and(|r| digest(&r.cert) == id)
    {
        access.invite = None;
    }
    result
}

fn await_decision(shared: &Shared, ws: &mut Socket, id: &str) -> io::Result<()> {
    ws.get_mut().sock.set_read_timeout(Some(TICK))?;
    send(ws, &Event::Pending)?;
    while shared.running() {
        let event = {
            let mut a = shared.access()?;
            if a.approved(id) {
                Some(Event::Approved)
            } else if a
                .invitation()
                .and_then(|i| i.pending.as_ref())
                .is_none_or(|r| digest(&r.cert) != id)
            {
                Some(Event::Rejected)
            } else {
                None
            }
        };
        if let Some(e) = event {
            return send(ws, &e);
        }
        if let Received::Data(_) = read::<Request>(ws)? {
            return Err(invalid());
        }
    }
    Ok(())
}

#[derive(Default)]
struct Subscription {
    session: Option<String>,
    revision: Option<String>,
    sent: Option<Arc<Vec<Line>>>,
    catalog: Option<Catalog>,
}

impl Subscription {
    fn sync(&mut self, library: &dyn Library, ws: &mut Socket) -> io::Result<()> {
        let catalog = library.catalog()?;
        let current = self
            .session
            .as_ref()
            .and_then(|id| catalog.sessions.iter().find(|s| s.id == *id))
            .cloned();
        if Some(&catalog) != self.catalog.as_ref() {
            send(ws, &Event::Catalog(catalog.clone()))?;
            self.catalog = Some(catalog);
        }
        let Some(current) = current else {
            self.session = None;
            self.sent = None;
            return Ok(());
        };
        if self.revision.as_deref() == Some(&current.revision) {
            return Ok(());
        }
        let lines = library.transcript(&current.id)?;
        if !library.catalog()?.sessions.contains(&current) {
            return Ok(());
        }
        let (prefix, suffix) = match &self.sent {
            Some(old) => common(old, &lines),
            None => (0, 0),
        };
        let base = self.sent.as_ref().and_then(|_| self.revision.take());
        send(
            ws,
            &Event::Begin {
                session: current.id,
                base,
                prefix,
                suffix,
            },
        )?;
        for chunk in lines[prefix..lines.len() - suffix].chunks(128) {
            send(ws, &Event::Rows(chunk.to_vec()))?;
        }
        send(ws, &Event::Commit(current.revision.clone()))?;
        self.revision = Some(current.revision);
        self.sent = Some(lines);
        Ok(())
    }
}
fn common(old: &[Line], new: &[Line]) -> (usize, usize) {
    let prefix = old.iter().zip(new).take_while(|(a, b)| a == b).count();
    let suffix = old[prefix..]
        .iter()
        .rev()
        .zip(new[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    (prefix, suffix)
}
fn watch(shared: &Shared, ws: &mut Socket) -> io::Result<()> {
    let mut sub = Subscription::default();
    let mut next = Instant::now();
    let mut ping = next;
    let mut seen = next;
    while shared.running() && seen.elapsed() < Duration::from_secs(35) {
        if next <= Instant::now() {
            match sub.sync(shared.library.as_ref(), ws) {
                Ok(()) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
            next = Instant::now() + Duration::from_secs(1);
        }
        if ping.elapsed() >= Duration::from_secs(10) {
            ws.send(Message::Ping(Default::default()))
                .map_err(|_| invalid())?;
            ping = Instant::now();
        }
        match read(ws)? {
            Received::Data(Request::Watch { session, revision }) => {
                sub.session = session;
                sub.revision = revision;
                sub.sent = None;
                seen = Instant::now();
                // Coalesce rapid tab changes. Never scan the archive per packet.
                next = next.min(seen + TICK);
            }
            Received::Data(Request::Pair { .. }) => return Err(invalid()),
            Received::Heartbeat => seen = Instant::now(),
            Received::Idle => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
