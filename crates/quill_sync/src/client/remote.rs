//! Server mode has a separate encrypted cache and credentials from Local Sync.
//! Only the user-selected HTTPS origin can receive a device token. Service
//! discovery and desktop pairing are deliberately unavailable on this client.
pub(crate) mod audio;
pub(crate) mod edits;
pub(crate) mod foreground;
pub(crate) mod intelligence;
pub(crate) mod materials;
pub(crate) mod offline;
pub(crate) mod preferences;
pub(crate) mod roster;
pub(crate) mod wizard;
use super::*;
use std::net::ToSocketAddrs;
use tungstenite::Message;
use url::Url;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
struct Account {
    origin: String,
    token: String,
    workspace: Workspace,
}

#[derive(Deserialize)]
struct Transcript {
    campaign_id: String,
    id: String,
    version: u64,
    lines: Vec<edits::ServerLine>,
}

fn uuid(id: &str) -> bool {
    Uuid::try_parse(id).is_ok_and(|u| u.to_string() == id)
}

fn origin(input: &str) -> io::Result<String> {
    crate::signin::origin(input)
        .filter(|base| base.starts_with("https://"))
        .ok_or_else(invalid)
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .max_redirects(0)
        .https_only(true)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(provider())
                .build(),
        )
        .timeout_global(Some(Duration::from_secs(20)))
        .build()
        .into()
}

fn fetch<T: serde::de::DeserializeOwned>(
    http: &ureq::Agent,
    origin: &str,
    token: &str,
    path: &str,
) -> io::Result<T> {
    let limit = if path == "account/settings" {
        1 << 20
    } else if path.contains("/image?base=") {
        700_000
    } else {
        64 << 20
    };
    let mut response = http
        .get(format!("{origin}/api/v1/{path}"))
        .header("Authorization", crate::signin::device_authorization(token)?)
        .call()
        .map_err(|error| match error {
            ureq::Error::StatusCode(404) => io::ErrorKind::NotFound.into(),
            // Only an authenticated 403 may offer a browser-only plan handoff.
            ureq::Error::StatusCode(401) if path == "capabilities" => invalid(),
            ureq::Error::StatusCode(401 | 403) => io::ErrorKind::PermissionDenied.into(),
            _ => invalid(),
        })?;
    if !response.status().is_success() {
        return Err(invalid());
    }
    crate::compatibility::check(response.headers())?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|_| invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| invalid())
}

fn account_scope(origin: &str, workspace: &Workspace) -> String {
    if !uuid(&workspace.user_id) {
        return String::new();
    }
    digest(format!("{origin}/{}/{}", workspace.id, workspace.user_id).as_bytes())
}

impl Account {
    fn scope(&self) -> String {
        account_scope(&self.origin, &self.workspace)
    }

    fn read<T: serde::de::DeserializeOwned>(
        &self,
        http: &ureq::Agent,
        resource: &str,
    ) -> io::Result<T> {
        fetch(
            http,
            &self.origin,
            &self.token,
            &format!("workspaces/{}/{resource}", self.workspace.id),
        )
    }

    fn listen(&self) -> io::Result<Socket> {
        let url = Url::parse(&self.origin).map_err(|_| invalid())?;
        let name = url.host_str().ok_or_else(invalid)?.trim_matches(['[', ']']);
        let stream = (name, url.port_or_known_default().ok_or_else(invalid)?)
            .to_socket_addrs()?
            .take(4)
            .find_map(|addr| TcpStream::connect_timeout(&addr, Duration::from_secs(3)).ok())
            .ok_or_else(invalid)?;
        configure(&stream)?;
        let config = ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .map_err(|_| invalid())?
            .with_root_certificates(RootCertStore::from_iter(
                webpki_roots::TLS_SERVER_ROOTS.iter().cloned(),
            ))
            .with_no_client_auth();
        let tls = StreamOwned::new(
            ClientConnection::new(
                Arc::new(config),
                name.to_owned().try_into().map_err(|_| invalid())?,
            )
            .map_err(|_| invalid())?,
            stream,
        );
        let address = format!("wss://{}/api/v1/events", &self.origin["https://".len()..]);
        let (mut socket, _) =
            tungstenite::client::client_with_config(address, tls, Some(settings(65536)))
                .map_err(|_| invalid())?;
        socket
            .send(Message::text(
                serde_json::json!({
                    "token": self.token, "wid": self.workspace.id
                })
                .to_string(),
            ))
            .map_err(|_| invalid())?;
        socket.get_mut().sock.set_read_timeout(Some(TICK))?;
        Ok(socket)
    }
}

// The saved address list survives sign-out. Keep it separate from account
// data, with its own key and no device tokens or workspace identifiers.
pub(super) struct Destinations {
    cache: Cache,
    list: Mutex<signin::Servers>,
}

impl Destinations {
    fn open(directory: &Path, master: &ring::hmac::Key) -> io::Result<Self> {
        let key = ring::hmac::sign(master, b"pwq-reader-v1/saved-servers");
        let cache = Cache::new(
            &directory.join("destinations"),
            key.as_ref().try_into().map_err(|_| invalid())?,
        )?;
        let list = cache
            .read::<signin::Servers>("servers")
            .ok()
            .flatten()
            .unwrap_or_default()
            .validated();
        Ok(Self {
            cache,
            list: Mutex::new(list),
        })
    }

    fn connected(&self, origin: &str, name: Option<&str>) {
        // Address book failures must not invalidate an authenticated session.
        if let Ok(mut list) = self.list.lock() {
            list.connected(origin, name);
            let _ = self.cache.write("servers", &*list);
        }
    }

    fn change(&self, apply: impl FnOnce(&mut signin::Servers) -> bool) -> io::Result<()> {
        let mut list = self.list.lock().map_err(|_| invalid())?;
        let mut next = list.clone();
        if !apply(&mut next) {
            return Err(invalid());
        }
        self.cache.write("servers", &next)?;
        *list = next;
        Ok(())
    }
}

impl Client {
    /// Device-local server list for the sign-in picker.
    pub fn saved_servers(&self) -> signin::Servers {
        self.servers
            .as_ref()
            .and_then(|s| s.list.lock().ok().map(|v| v.clone()))
            .unwrap_or_default()
    }

    /// Resolve an account management route only for the currently authenticated
    /// workspace. A newer picker selection must never redirect this handoff.
    pub fn management_url(&self, scope: &str, route: &str) -> Option<String> {
        let state = self.state();
        let workspace = state.workspace.as_ref()?;
        if state.status != Status::Connected || scope.is_empty() || scope != state.account_id {
            return None;
        }
        self.saved_servers().previous(None).find_map(|url| {
            (account_scope(url, workspace) == scope)
                .then(|| signin::management_url(url, route))
                .flatten()
        })
    }

    /// Save a local destination, or remove it when the title is absent.
    /// # Errors
    /// Returns an error for invalid destinations, protected choices or storage failure.
    pub fn edit_destination(&self, url: &str, title: Option<&str>) -> io::Result<()> {
        self.servers
            .as_ref()
            .ok_or_else(invalid)?
            .change(|list| match title {
                Some(name) => list.save(url, name).is_some(),
                None => list.remove(url),
            })
    }

    /// Start an independent PWQ Server reader. It never changes the LAN pairing.
    /// # Errors
    /// Returns an error for an inaccessible cache, invalid key or thread failure.
    pub fn start_server(directory: &Path, key: [u8; 32]) -> io::Result<Self> {
        let remote = Remote::restore(directory, &key)?;
        let state = Arc::clone(&remote.reader.output);
        let servers = Arc::clone(&remote.servers);
        let (actions, rx) = mpsc::channel();
        thread::Builder::new()
            .name("pwq-server-reader".into())
            .spawn(move || remote.run(&rx))?;
        let mut client = Self::new(actions, state);
        client.servers = Some(servers);
        Ok(client)
    }

    /// Show the connection progress while a native login is pending.
    pub fn signing_in(&self) {
        let _ = self.actions.send(Action::SigningIn);
    }

    /// Approve a scanned desktop request after the user compares both displays.
    pub fn approve_desktop(&self, payload: String) {
        let _ = self.actions.send(Action::Approve(payload));
    }

    /// Validate the device token and show the workspaces it can read.
    pub fn sign_in(&self, origin: String, token: String) {
        self.sign_in_named(origin, token, None);
    }

    /// Remember a self-hosted title only after the server accepts the supplied credential.
    pub fn sign_in_named(&self, origin: String, token: String, name: Option<String>) {
        let _ = self.actions.send(Action::Login(origin, token, name));
    }

    /// Refresh the menu or select a workspace after checking current membership.
    pub fn workspace_options(&self, scope: &str, target: Option<&str>) {
        let _ = self.actions.send(Action::WorkspaceOptions(
            scope.into(),
            target.map(str::to_owned),
        ));
    }

    /// Select one workspace from the authenticated list and persist its session.
    pub fn select_workspace(&self, id: &str) {
        let _ = self.actions.send(Action::Workspace(id.into()));
    }
}

struct Remote {
    servers: Arc<Destinations>,
    reader: Worker,
    playback: Option<Arc<()>>,
    wizard: Option<wizard::Lease>,
    review: Option<Box<materials::peer::Lease>>,
    http: ureq::Agent,
    account: Option<Account>,
    pending: Option<(String, String)>,
    socket: Option<Socket>,
    refresh: Instant,
    heard: Instant,
}

impl Remote {
    fn restore(directory: &Path, key: &[u8; 32]) -> io::Result<Self> {
        // The same platform key protects both readers. Separate the server
        // encryption domain so a copied index can never be read as a LAN index.
        let master = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
        let servers = Arc::new(Destinations::open(directory, &master)?);
        let server = ring::hmac::sign(&master, b"pwq-reader-v1/server");
        let key = server.as_ref().try_into().map_err(|_| invalid())?;
        let mut cache = Cache::new(&directory.join("server"), &key)?;
        let account: Option<Account> = cache.read("account")?;
        let mut ui = ClientState::default();
        let mut index = Index::default();
        if let Some(saved) = &account {
            if origin(&saved.origin)? != saved.origin || !uuid(&saved.workspace.id) {
                return Err(invalid());
            }
            if !servers
                .list
                .lock()
                .map_err(|_| invalid())?
                .previous(None)
                .any(|url| url == &saved.origin)
            {
                let _ = servers.change(|list| list.restore(&saved.origin));
            }
            ui.account_id = saved.scope();
            cache = cache.scoped(&ui.account_id, &ui.account_id)?;
            ui.offline = cache.read("offline")?.unwrap_or_default();
            if ui.offline.account != ui.account_id {
                ui.offline = Default::default();
            }
            ui.paired = true;
            ui.workspace = Some(saved.workspace.clone());
            index = cache.read("index")?.unwrap_or_default();
            ui.catalog = index.catalog.clone();
            if let Some(c) = &ui.catalog {
                if c.id != saved.workspace.id {
                    return Err(invalid());
                }
                ui.cached = cache.retain(c)?;
            }
        }
        let state = Arc::new(Mutex::new(Arc::new(ui.clone())));
        let worker = Worker {
            cache,
            index,
            pair: None,
            ui,
            output: state,
            network: Network::default(),
            saved: Saved::default(),
            update: None,
        };
        Ok(Self {
            servers,
            reader: worker,
            playback: None,
            wizard: None,
            review: None,
            http: agent(),
            account,
            pending: None,
            socket: None,
            refresh: Instant::now(),
            heard: Instant::now(),
        })
    }

    fn run(mut self, rx: &mpsc::Receiver<Action>) {
        loop {
            let online = self.account.is_some() && self.reader.network.active && !self.paused();
            let timeout = if !online {
                Duration::from_secs(60)
            } else if self.socket.is_some() {
                Duration::ZERO
            } else {
                self.refresh.saturating_duration_since(Instant::now())
            };
            let result = match rx.recv_timeout(timeout) {
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.stop_review(None);
                    break;
                }
                Ok(action) => self.action(action),
                Err(mpsc::RecvTimeoutError::Timeout) if online => self.tick(),
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
            };
            if let Err(error) = result.and_then(|()| self.renew_review(Instant::now())) {
                // A transport error ends presence. Never renew after recovery.
                self.review = None;
                self.playback = None;
                self.reader.ui.edits = None;
                self.socket = None;
                self.refresh = Instant::now() + Duration::from_secs(6);
                self.reader.ui.loading = false;
                self.suspend_materials();
                if self.reader.ui.status != Status::StorageError {
                    if error.kind() == io::ErrorKind::Unsupported {
                        self.reader.ui.status = Status::Incompatible;
                        self.refresh = Instant::now() + Duration::from_secs(60);
                    } else if error.kind() == io::ErrorKind::PermissionDenied
                        && self.account.is_some()
                    {
                        // Do not mistake a transient connection failure for revocation.
                        if self.action(Action::Forget).is_ok()
                            && self.reader.ui.status != Status::StorageError
                        {
                            self.reader.ui.status = Status::PairingFailed;
                        }
                    } else {
                        self.reader.ui.status = if self.account.is_some() {
                            Status::Offline
                        } else {
                            Status::PairingFailed
                        };
                    }
                }
            }
            if self.reader.ui.status != Status::Connected && !self.reader.ui.gm_campaigns.is_empty()
            {
                self.reader.ui.gm_campaigns = Arc::default();
            }
            self.check_wizard();
            self.reader.publish();
        }
    }

    fn action(&mut self, action: Action) -> io::Result<()> {
        if matches!(
            action,
            Action::Active(false) | Action::Forget | Action::Open(_)
        ) {
            self.playback = None;
            self.reader.ui.edits = None;
            self.reader.ui.access = None;
            self.stop_review(None);
        }
        match action {
            Action::Draft(request, discard) => self.draft_action(&request, discard)?,
            Action::Campaign(account, campaign, pause) => {
                self.choose_campaign(&account, &campaign, pause)?
            }
            Action::Roster(_)
            | Action::Preferences(_)
            | Action::JoinReview(_)
            | Action::VerifyCopy(_)
            | Action::Vtt(_)
            | Action::Intelligence(_)
            | Action::Audio(_)
            | Action::Correct(_)
                if self.paused() => {}

            Action::Roster(request) => self.roster(&request),
            Action::Preferences(request) => self.preferences(*request),
            Action::VerifyCopy(check) => self.verify_copy(&check)?,
            Action::JoinReview(lease) => self.join_review(lease)?,
            Action::LeaveReview(id) => self.stop_review(Some(id)),
            Action::Correct(request) => self.submit_correction(&request)?,
            Action::Vtt(request) => self.vtt(*request),
            Action::Intelligence(request) => self.intelligence(&request),
            Action::Audio(request) => self.authorise_playback(&request),
            Action::Materials(request) => self.material_request(*request)?,
            Action::SigningIn if self.account.is_none() => {
                self.reader.ui.status = Status::Connecting;
            }
            Action::Approve(payload) => {
                if let Some(account) = &self.account {
                    self.reader.ui.approved_desktop = None;
                    self.reader.publish();
                    self.reader.ui.approved_desktop =
                        Some(signin::approve(&account.origin, &account.token, &payload).is_ok());
                }
            }
            Action::Login(input, token, name) if self.account.is_none() => {
                self.reader.ui.status = Status::Connecting;
                self.reader.ui.workspaces.clear();
                self.reader.publish();
                self.pending = None;
                let origin = origin(&input)?;
                if token.is_empty()
                    || token.len() > 4096
                    || !token.bytes().all(|b| b.is_ascii_graphic())
                {
                    return Err(invalid());
                }
                let options: Vec<Workspace> = fetch(&self.http, &origin, &token, "workspaces")?;
                if options.is_empty() || options.iter().any(|w| !uuid(&w.id)) {
                    return Err(invalid());
                }
                self.servers.connected(&origin, name.as_deref());
                self.pending = Some((origin, token));
                self.reader.ui.workspaces = options;
                self.reader.ui.status = Status::Connected;
            }
            Action::WorkspaceOptions(scope, target)
                if !scope.is_empty()
                    && scope == self.reader.ui.account_id
                    && self.reader.network.active
                    && !self.paused() =>
            {
                let account = self.account.as_ref().ok_or_else(invalid)?;
                let mut options: Vec<Workspace> =
                    fetch(&self.http, &account.origin, &account.token, "workspaces")?;
                options.retain(|w| uuid(&w.id) && w.user_id == account.workspace.user_id);
                if !options.iter().any(|w| w.id == account.workspace.id) {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                let selected = target.and_then(|id| {
                    options
                        .iter()
                        .find(|w| w.id == id && w.id != account.workspace.id)
                        .cloned()
                });
                self.reader.ui.workspaces = options;
                if let Some(workspace) = selected {
                    let next = Account {
                        origin: account.origin.clone(),
                        token: account.token.clone(),
                        workspace,
                    };
                    // Workspace membership alone does not grant every campaign.
                    // Validate current downloads before exposing a cached catalogue.
                    let catalog = match next.read::<edits::ServerCatalog>(&self.http, "catalog") {
                        Ok(snapshot) => snapshot.into_catalog(),
                        Err(err)
                            if matches!(
                                err.kind(),
                                io::ErrorKind::PermissionDenied | io::ErrorKind::NotFound
                            ) =>
                        {
                            self.reader
                                .ui
                                .workspaces
                                .retain(|w| w.id != next.workspace.id);
                            return Ok(());
                        }
                        Err(err) => return Err(err),
                    };
                    if catalog.id != next.workspace.id {
                        return Err(invalid());
                    }
                    self.switch_workspace(next, catalog)
                        .inspect_err(|_| self.reader.ui.status = Status::StorageError)?;
                }
            }
            Action::Workspace(id) if self.account.is_none() => {
                let workspace = self
                    .reader
                    .ui
                    .workspaces
                    .iter()
                    .find(|w| w.id == id)
                    .ok_or_else(invalid)?
                    .clone();
                let (origin, token) = self.pending.take().ok_or_else(invalid)?;
                let account = Account {
                    origin,
                    token,
                    workspace,
                };
                self.reader.ui.workspaces.clear();
                self.reader
                    .cache
                    .clear()
                    .and_then(|_| self.reader.cache.write("account", &account))
                    .inspect_err(|_| self.reader.ui.status = Status::StorageError)?;
                self.reader.ui.account_id = account.scope();
                self.reader.ui.workspace = Some(account.workspace.clone());
                self.reader.ui.paired = true;
                self.reader.ui.status = Status::Connecting;
                self.account = Some(account);
                self.refresh = Instant::now();
            }
            Action::Forget => {
                self.reader.ui.approved_desktop = None;
                self.http = agent();
                let previous = self
                    .account
                    .take()
                    .map(|a| (a.origin, a.token))
                    .or_else(|| self.pending.take());
                if let Some((base, token)) = previous {
                    thread::spawn(move || {
                        let _ = signin::logout(&base, &token);
                    });
                }
                self.pending = None;
                self.socket = None;
                self.reader.action(Action::Forget)?;
            }
            Action::Active(active) => {
                if !active {
                    self.suspend_materials();
                    self.socket = None;
                }
                self.reader.action(Action::Active(active))?;
                self.refresh = Instant::now();
            }
            Action::Open(id) => {
                if let Some((cid, _)) = id.as_deref().and_then(|s| s.split_once('/')) {
                    self.choose_campaign(&self.reader.ui.account_id.clone(), cid, None)?;
                }
                self.reader.action(Action::Open(id))?;
                self.reader.ui.loading = !self.paused()
                    && self.reader.ui.session.is_some()
                    && (self.reader.network.active || self.reader.saved.revision.is_empty());
                self.refresh = Instant::now();
            }
            Action::Colour(..) => self.reader.action(action)?,
            _ => {}
        }
        Ok(())
    }

    fn switch_workspace(&mut self, next: Account, catalog: Catalog) -> io::Result<()> {
        let account_id = next.scope();
        let cache = self
            .reader
            .cache
            .scoped(&self.reader.ui.account_id, &account_id)?;
        let offline = cache
            .read::<offline::Offline>("offline")?
            .filter(|saved| saved.account == account_id)
            .unwrap_or_default();
        let mut index = cache.read::<Index>("index")?.unwrap_or_default();
        let cached = cache.retain(&catalog)?;
        index.catalog = Some(catalog);
        cache.write("index", &index)?;
        cache.write("account", &next)?;
        self.stop_review(None);
        self.socket = None;
        self.wizard = None;
        self.playback = None;
        self.reader.saved = Saved::default();
        self.reader.update = None;
        self.reader.cache = cache;
        self.reader.ui = ClientState {
            workspace: Some(next.workspace.clone()),
            account_id,
            offline,
            cached,
            catalog: index.catalog.clone(),
            paired: true,
            status: Status::Connecting,
            ..Default::default()
        };
        self.reader.index = index;
        self.account = Some(next);
        self.refresh = Instant::now();
        if self.paused() {
            self.reader.ui.status = Status::Offline;
        }
        Ok(())
    }

    fn tick(&mut self) -> io::Result<()> {
        if self.paused() {
            return Ok(());
        }
        if Instant::now() < self.refresh {
            let Some(ws) = &mut self.socket else {
                return Ok(());
            };
            match read_json::<serde_json::Value>(ws, true)? {
                Received::Idle if self.heard.elapsed() > Duration::from_secs(50) => {
                    return Err(invalid());
                }
                Received::Idle => return Ok(()),
                Received::Heartbeat => {
                    self.heard = Instant::now();
                    return Ok(());
                }
                Received::Data(event) => {
                    self.heard = Instant::now();
                    if event["type"] != "changed" {
                        return Ok(());
                    }
                }
            }
        }
        let account = self.account.as_mut().ok_or_else(invalid)?;
        // Upgrade pre-material logins without tying device-private notes to
        // a workspace shared by multiple accounts.
        if account.workspace.user_id.is_empty() {
            let options: Vec<Workspace> =
                fetch(&self.http, &account.origin, &account.token, "workspaces")?;
            account.workspace = options
                .into_iter()
                .find(|w| w.id == account.workspace.id && uuid(&w.user_id))
                .ok_or(io::ErrorKind::PermissionDenied)?;
            self.reader.cache.write("account", account)?;
            self.reader.ui.account_id = account.scope();
            self.reader.ui.workspace = Some(account.workspace.clone());
        }
        let snapshot: edits::ServerCatalog = match account.read(&self.http, "catalog") {
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                // A hidden workspace and an unavailable catalog can both yield 404.
                // Only forget the cached account on confirmed revocation.
                let options: Vec<Workspace> =
                    fetch(&self.http, &account.origin, &account.token, "workspaces")?;
                if !options.iter().any(|w| w.id == account.workspace.id) {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                return Err(err);
            }
            other => other?,
        };
        self.prune_drafts(&snapshot)?;
        let account = self.account.as_ref().ok_or_else(invalid)?;
        let writable = snapshot.writable(account, self.reader.ui.session.as_deref());
        let policy = snapshot.access(self.reader.ui.session.as_deref());
        if self.reader.ui.access != policy {
            // A policy-only update need not change the saved transcript version.
            // Invalidate the decoder, even if the track still has buffered audio.
            self.playback = None;
            self.reader.ui.edits = None;
            self.reader.ui.access = policy;
        }
        let gm_campaigns = snapshot.gm_campaigns();
        let catalog = snapshot.into_catalog();
        if !writable {
            self.reader.ui.edits = None;
        }
        if catalog.id != account.workspace.id {
            return Err(invalid());
        }
        if self.reader.ui.status != Status::Connected {
            self.servers.connected(&account.origin, None);
        }
        self.reader.ui.gm_campaigns = Arc::new(gm_campaigns);
        self.reader
            .receive(Ok(Received::Data(Event::Catalog(catalog))))?;
        if let Some(id) = self.reader.ui.session.clone()
            && let Some(entry) = self
                .reader
                .ui
                .catalog
                .as_ref()
                .and_then(|c| c.sessions.iter().find(|s| s.id == id))
            && (entry.revision != self.reader.saved.revision
                || (writable && self.reader.ui.edits.is_none()))
        {
            let (cid, sid) = id.split_once('/').ok_or_else(invalid)?;
            if !uuid(cid) || !uuid(sid) || cid != entry.campaign_id {
                return Err(invalid());
            }
            let doc: Transcript = account.read(&self.http, &format!("sessions/{id}"))?;
            if doc.id != sid || doc.campaign_id != cid {
                return Err(invalid());
            }
            let access =
                writable.then(|| Arc::new(TranscriptEdits::new(&self.reader.ui, &id, &doc)));
            self.reader.receive(Ok(Received::Data(Event::Begin {
                session: id,
                base: None,
                prefix: 0,
                suffix: 0,
            })))?;
            self.reader.receive(Ok(Received::Data(Event::Rows(
                doc.lines.into_iter().map(|v| v.line).collect(),
            ))))?;
            self.reader
                .receive(Ok(Received::Data(Event::Commit(doc.version.to_string()))))?;
            if let Some(edit) = &access {
                self.cache_hints(edit)?;
            }
            self.reader.ui.edits = access;
        }
        self.reader.ui.loading = false;
        if self.reader.ui.recorded_session().is_none() {
            self.playback = None;
        }
        self.refresh_materials()?;
        let account = self.account.as_ref().ok_or_else(invalid)?;
        self.reader.publish();
        // HTTP recovery also covers a reverse proxy without WebSocket support.
        if self.socket.is_none() {
            self.socket = account.listen().ok();
            self.heard = Instant::now();
        }
        self.refresh =
            Instant::now() + Duration::from_secs(if self.socket.is_some() { 120 } else { 15 });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        io::{BufRead, BufReader, Write},
        net::TcpListener,
    };

    mod audio;
    mod edits;
    mod shared;

    #[test]
    fn management_link_uses_the_active_workspace_and_preserves_the_server_prefix() {
        let dir = tempfile::tempdir().expect("cache");
        let remote = Remote::restore(dir.path(), &[7; 32]).expect("reader");
        let base = "https://example.org/library";
        let workspace = Workspace {
            id: "00000000-0000-4000-8000-000000000001".into(),
            user_id: "00000000-0000-4000-8000-000000000002".into(),
            role: "owner".into(),
            name: "Lantern".into(),
            username: "Robin".into(),
            display_name: None,
        };
        let scope = account_scope(base, &workspace);
        let mut state = ClientState {
            status: Status::Connected,
            account_id: scope.clone(),
            workspace: Some(workspace),
            ..Default::default()
        };
        let mut client = Client::new(
            mpsc::channel().0,
            Arc::new(Mutex::new(Arc::new(state.clone()))),
        );
        remote.servers.connected(base, None);
        remote.servers.connected("https://example.org/other", None);
        client.servers = Some(remote.servers);
        let route = "campaign-transfers";
        assert_eq!(
            client.management_url(&scope, route),
            Some(format!("{base}/{route}"))
        );
        assert!(client.management_url("previous", route).is_none());
        assert!(client.management_url(&scope, "api").is_none());
        state.workspace.as_mut().expect("scope").id = "00000000-0000-4000-8000-000000000003".into();
        *client.state.lock().expect("state") = Arc::new(state);
        assert!(client.management_url(&scope, route).is_none());
    }

    #[test]
    fn requires_an_https_base() {
        assert_eq!(
            origin("https://EXAMPLE.org:8443/library/").expect("origin"),
            "https://example.org:8443/library"
        );
        for url in [
            "http://example.org",
            "https://token@example.org",
            "https://example.org/private/..",
            "https://example.org?x",
            "https://example.org#x",
        ] {
            assert!(origin(url).is_err(), "{url}");
        }
    }

    pub(super) fn test_https(server: &mut Remote) -> (String, TcpListener, rustls::ServerConfig) {
        let cert = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).expect("fixture");
        let trusted = ureq::tls::Certificate::from_der(cert.cert.der()).to_owned();
        server.http = ureq::Agent::config_builder()
            .proxy(None)
            .timeout_global(Some(Duration::from_secs(5)))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    .unversioned_rustls_crypto_provider(provider())
                    .root_certs(ureq::tls::RootCerts::Specific(Arc::new(vec![trusted])))
                    .build(),
            )
            .build()
            .into();
        let config = rustls::ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.cert.der().clone()],
                rustls::pki_types::PrivatePkcs8KeyDer::from(cert.signing_key.serialize_der())
                    .into(),
            )
            .expect("TLS");
        let listener = TcpListener::bind("127.0.0.1:0").expect("local HTTPS");
        let base = format!("https://{}", listener.local_addr().expect("address"));
        (base, listener, config)
    }

    #[test]
    fn encrypted_download_survives_offline_restart_and_stays_separate_from_lan() {
        use serde_json::json;
        let dir = tempfile::tempdir().expect("cache");
        let key = [23; 32];
        let lan = Cache::new(dir.path(), &key).expect("LAN");
        lan.write("index", &"paired").expect("paired");
        let mut server = Remote::restore(dir.path(), &key).expect("server");
        let (base, listener, config) = test_https(&mut server);
        let wid = "00000000-0000-4000-8000-000000000001";
        let cid = "00000000-0000-4000-8000-000000000002";
        let sid = "00000000-0000-4000-8000-000000000003";
        let session = format!("{cid}/{sid}");
        let catalog = json!({"id":wid,"name":"Example","references":[],"sessions":[{
            "campaign_id":cid,"campaign":"Demo","id":session,"name":"One","revision":"2","live":false
        }]});
        let snapshot = json!({"campaign_id":cid,"id":sid,"version":2,"lines":[{
            "id":"abc","time":"10:33","speaker":"Sky","text":"Private words","tag":"ic",
            "notes":[{"id":"abc","text":"Note","colour":4}]
        }]});
        let other = "00000000-0000-4000-8000-000000000004";
        let workspaces = json!([
            {"id":wid,"name":"Example","role":"player","user_id":cid},
            {"id":other,"name":"Example","role":"owner","user_id":cid},
            {"id":sid,"name":"Another account","role":"owner","user_id":sid}
        ]);
        let mut newer = catalog.clone();
        newer["sessions"][0]["revision"] = json!("3");
        let mut corrected = snapshot.clone();
        corrected["version"] = json!(3);
        corrected["lines"][0]["text"] = json!("Corrected");
        let fixture = thread::spawn(move || {
            let config = Arc::new(config);
            for (path, data) in [
                (
                    "workspaces".into(),
                    json!([{"id":wid,"name":"Example","role":"player","user_id":cid}]),
                ),
                (format!("workspaces/{wid}/catalog"), catalog),
                (format!("workspaces/{wid}/sessions/{cid}/{sid}"), snapshot),
                (String::new(), json!(null)),
                (format!("workspaces/{wid}/catalog"), newer.clone()),
                (format!("workspaces/{wid}/sessions/{cid}/{sid}"), corrected),
                (String::new(), json!(null)),
                ("workspaces".into(), workspaces.clone()),
                (
                    "workspaces".into(),
                    json!([{"id":wid,"name":"Example","role":"player","user_id":cid}]),
                ),
                ("workspaces".into(), workspaces.clone()),
                (
                    format!("workspaces/{other}/catalog"),
                    json!({"id":other,"name":"Example","references":[],"sessions":[]}),
                ),
                ("workspaces".into(), workspaces),
                (format!("workspaces/{wid}/catalog"), newer),
            ] {
                let (tcp, _) = listener.accept().expect("request");
                if path.is_empty() {
                    // Simulate an HTTP reverse proxy without WebSocket upgrades.
                    continue;
                }
                configure(&tcp).expect("timeouts");
                let tls = rustls::ServerConnection::new(Arc::clone(&config)).expect("handshake");
                let mut stream = StreamOwned::new(tls, tcp);
                let mut req = BufReader::new(&mut stream);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert!(req.read_line(&mut head).expect("GET") > 0);
                }
                assert!(head.starts_with(&format!("GET /api/v1/{path} ")));
                assert!(
                    head.to_lowercase()
                        .contains("authorization: bearer fixture-token\r\n")
                );
                let data = data.to_string();
                write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",
                    data.len()
                )
                .expect("respond");
            }
        });
        server
            .action(Action::Login(
                base.clone(),
                "fixture-token".into(),
                Some("Lantern".into()),
            ))
            .expect("login");
        server
            .action(Action::Workspace(wid.into()))
            .expect("select");
        server.reader.ui.session = Some(session.clone());
        server.tick().expect("download");
        let http = server.http.clone();
        server
            .action(Action::Colour("abc".into(), 7))
            .expect("override");
        drop(server);
        let files = dir.path().join("server/pwq-reader-v1");
        for file in fs::read_dir(&files).expect("cache files") {
            let bytes = fs::read(file.expect("file").path()).expect("contents");
            let data = String::from_utf8_lossy(&bytes);
            assert!(!data.contains("Private words") && !data.contains("fixture-token"));
        }
        let mut restored = Remote::restore(dir.path(), &key).expect("offline restart");
        restored.action(Action::Open(Some(session))).expect("open");
        assert_eq!(restored.reader.ui.lines[0].notes[0].colour, 7);
        assert_eq!(restored.reader.ui.lines[0].text, "Private words");
        restored.http = http;
        restored.action(Action::Active(true)).expect("resume");
        restored.tick().expect("refresh");
        assert_eq!(restored.reader.ui.lines[0].text, "Corrected");
        let scope = restored.reader.ui.account_id.clone();
        restored
            .action(Action::WorkspaceOptions("stale".into(), Some(other.into())))
            .expect("stale menu");
        assert!(restored.reader.ui.workspaces.is_empty());
        restored
            .action(Action::WorkspaceOptions(scope.clone(), None))
            .expect("list");
        assert_eq!(restored.reader.ui.workspaces.len(), 2);
        restored
            .action(Action::WorkspaceOptions(scope.clone(), Some(other.into())))
            .expect("lost access");
        assert_eq!(restored.reader.ui.account_id, scope);
        assert_eq!(restored.reader.ui.workspaces.len(), 1);
        restored
            .action(Action::WorkspaceOptions(scope.clone(), Some(other.into())))
            .expect("switch");
        assert_ne!(restored.reader.ui.account_id, scope);
        assert!(restored.reader.ui.lines.is_empty() && restored.reader.ui.session.is_none());
        assert!(restored.reader.ui.cached.is_empty());
        let mut reopened = Remote::restore(dir.path(), &key).expect("restart in other workspace");
        assert_eq!(reopened.reader.ui.account_id, restored.reader.ui.account_id);
        assert!(reopened.reader.ui.cached.is_empty() && reopened.reader.index.colours.is_empty());
        reopened.http = restored.http;
        let mut restored = reopened;
        restored
            .action(Action::WorkspaceOptions(
                restored.reader.ui.account_id.clone(),
                Some(wid.into()),
            ))
            .expect("return");
        fixture.join().expect("local fixture");
        assert_eq!(restored.reader.ui.account_id, scope);
        restored
            .action(Action::Open(Some(format!("{cid}/{sid}"))))
            .expect("reopen first workspace");
        assert_eq!(restored.reader.ui.lines[0].text, "Corrected");
        assert_eq!(restored.reader.ui.lines[0].notes[0].colour, 7);
        restored.action(Action::Forget).expect("forget");
        let remembered = restored
            .servers
            .list
            .lock()
            .expect("list")
            .preferred()
            .expect("server");
        assert_eq!(remembered.url, base);
        assert_eq!(remembered.name, "Lantern");
        assert!(restored.reader.ui.lines.is_empty());
        assert_eq!(fs::read_dir(files).expect("cleared").count(), 0);
        assert_eq!(
            lan.read::<String>("index").expect("LAN").as_deref(),
            Some("paired")
        );
    }
}
