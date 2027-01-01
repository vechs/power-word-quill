//! A campaign-specific relay preset and separate foreground GM authority.
//! Device credentials never enter the form. All requests are single-shot.
use super::*;
use serde_json::{Value, json};
use std::sync::Weak;

#[derive(Clone, PartialEq)]
struct Scope {
    account: String,
    workspace: String,
    campaign: String,
    role: String,
}

impl Scope {
    fn current(state: &ClientState) -> Option<Self> {
        let workspace = state.workspace.as_ref()?;
        (state.status == Status::Connected
            && !state.account_id.is_empty()
            && uuid(&workspace.id)
            && uuid(&workspace.user_id)
            && workspace.user_id == state.shared.user_id
            && uuid(&state.shared.campaign))
        .then(|| Self {
            account: state.account_id.clone(),
            workspace: workspace.id.clone(),
            campaign: state.shared.campaign.clone(),
            role: state.shared.role.clone(),
        })
    }

    fn root(&self) -> String {
        format!(
            "/workspaces/{}/campaigns/{}/wizard",
            self.workspace, self.campaign
        )
    }
}

/// A visible, non-secret preset. The user must still explicitly approve a relay.
pub struct CampaignVtt {
    scope: Scope,
    /// Active provider, including "none" for an unconfigured campaign.
    pub provider: String,
    /// World name when visible.
    pub world: String,
    /// The visible relay endpoint. Never supply a credential automatically.
    pub relay_url: String,
}
impl CampaignVtt {
    /// Reject stale account, campaign and role projections.
    pub fn current(&self, state: &ClientState) -> bool {
        Scope::current(state).as_ref() == Some(&self.scope)
    }
}

mod browser;
pub use browser::WizardConfirmation;

enum Credentials {
    Password(Value),
    Browser(browser::Proof),
}

enum Operation {
    Browser(mpsc::Sender<String>),
    Read(mpsc::Sender<CampaignVtt>),
    Authenticate(Credentials, Weak<()>, mpsc::Sender<WizardSession>),
}
pub(crate) struct Request {
    scope: Scope,
    operation: Operation,
}

impl Client {
    fn wizard_foreground(&self) -> Option<Weak<()>> {
        self.foreground.lock().ok()?.as_ref().map(Arc::downgrade)
    }

    /// Look up this campaign's authorised provider without connecting to it.
    pub fn campaign_vtt(&self, state: &ClientState) -> mpsc::Receiver<CampaignVtt> {
        let (reply, rx) = mpsc::channel();
        if let Some(scope) = Scope::current(state) {
            let _ = self.actions.send(Action::Vtt(Box::new(Request {
                scope,
                operation: Operation::Read(reply),
            })));
        }
        rx
    }
    /// Reauthenticate only the current GM using a separate, short-lived grant.
    /// Dropping the receiver abandons the request and revokes any returned grant.
    pub fn open_wizard(
        &self,
        state: &ClientState,
        username: String,
        password: String,
        factor: String,
    ) -> mpsc::Receiver<WizardSession> {
        let (reply, rx) = mpsc::channel();
        if let Some(scope) = Scope::current(state).filter(|s| s.role == "gm")
            && let Some(foreground) = self.wizard_foreground()
        {
            let mut credentials = json!({});
            credentials["username"] = Value::String(username);
            credentials["password"] = Value::String(password);
            if !factor.is_empty() {
                credentials["factor"] = Value::String(factor);
            }
            let _ = self.actions.send(Action::Vtt(Box::new(Request {
                scope,
                operation: Operation::Authenticate(
                    Credentials::Password(credentials),
                    foreground,
                    reply,
                ),
            })));
        }
        rx
    }
}

pub(super) struct Lease {
    scope: Scope,
    active: Arc<()>,
}

impl Remote {
    pub(super) fn check_wizard(&mut self) {
        if let Some(lease) = &self.wizard
            && (!self.reader.network.active
                || self.paused()
                || Arc::weak_count(&lease.active) == 0
                || Scope::current(&self.reader.ui).as_ref() != Some(&lease.scope))
        {
            self.wizard = None;
        }
    }
    pub(super) fn vtt(&mut self, request: Request) {
        let Some(account) = &self.account else { return };
        let scope = request.scope;
        if !self.reader.network.active
            || account.scope() != scope.account
            || Scope::current(&self.reader.ui).as_ref() != Some(&scope)
        {
            return;
        }
        let Ok(preset) =
            account.read::<Value>(&self.http, &format!("campaigns/{}/vtt", scope.campaign))
        else {
            return;
        };
        let Some(provider) = preset["provider"].as_str() else {
            return;
        };
        match request.operation {
            Operation::Browser(reply) => {
                if scope.role == "gm" {
                    let _ = reply.send(account.origin.clone());
                }
            }
            Operation::Read(reply) => {
                let _ = reply.send(CampaignVtt {
                    scope,
                    provider: provider.to_owned(),
                    world: preset["world"].as_str().unwrap_or_default().to_owned(),
                    relay_url: preset["relay_url"].as_str().unwrap_or_default().to_owned(),
                });
            }
            Operation::Authenticate(credentials, foreground, reply)
                if scope.role == "gm" && matches!(provider, "none" | "foundry") =>
            {
                let Ok(header) = crate::signin::device_authorization(&account.token) else {
                    return;
                };
                let active = Arc::new(());
                let live = Arc::downgrade(&active);
                self.wizard = Some(Lease {
                    scope: scope.clone(),
                    active,
                });
                let http = self.http.clone();
                let origin = account.origin.clone();
                std::thread::spawn(move || {
                    if foreground.strong_count() == 0 || live.strong_count() == 0 {
                        return;
                    }
                    let endpoint = format!("{origin}/api/v1/native/wizard");
                    let (path, credentials) = match credentials {
                        Credentials::Password(body) => (endpoint.clone(), body),
                        Credentials::Browser(proof) => {
                            let Some(body) = proof.redeem() else {
                                return;
                            };
                            if foreground.strong_count() == 0 || live.strong_count() == 0 {
                                return;
                            }
                            (format!("{endpoint}/exchange"), body)
                        }
                    };
                    let start = Instant::now();
                    let response = http
                        .post(&path)
                        .header("Authorization", header)
                        .header("Content-Type", "application/json")
                        .send(credentials.to_string().as_bytes());
                    drop(credentials);
                    let Ok(mut response) = response else { return };
                    if !response.status().is_success() {
                        return;
                    }
                    let Ok(bytes) = response.body_mut().with_config().limit(4096).read_to_vec()
                    else {
                        return;
                    };
                    let Ok(mut grant) = serde_json::from_slice::<Value>(&bytes) else {
                        return;
                    };
                    drop(bytes);
                    let Value::String(token) = grant["token"].take() else {
                        return;
                    };
                    let Ok(header) = crate::signin::device_authorization(&token) else {
                        return;
                    };
                    drop(token);
                    if let Some(seconds) =
                        grant["expires_in"].as_u64().filter(|s| *s > 0 && *s <= 900)
                    {
                        let expires = start + Duration::from_secs(seconds);
                        let (send, receive) = mpsc::sync_channel(1);
                        let session = WizardSession {
                            scope: scope.clone(),
                            live: Weak::clone(&live),
                            foreground: Weak::clone(&foreground),
                            expires,
                            send,
                        };
                        if foreground.strong_count() != 0
                            && live.strong_count() != 0
                            && expires > Instant::now()
                            && reply.send(session).is_ok()
                        {
                            // Suspension must revoke even while GPUI is no longer ticking.
                            loop {
                                let next = receive.recv_timeout(Duration::from_secs(1));
                                if foreground.strong_count() == 0
                                    || live.strong_count() == 0
                                    || Instant::now() >= expires
                                {
                                    break;
                                }
                                let (op, result) = match next {
                                    Ok(command) => command,
                                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                                };
                                let Some(value) = exchange(&http, &origin, &header, &scope, &op)
                                else {
                                    break;
                                };
                                if result.send(value).is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    // This also covers cancellation during login or a pending read.
                    let _ = http
                        .delete(&endpoint)
                        .header("Authorization", header)
                        .call();
                });
            }
            Operation::Authenticate(..) => {}
        }
    }
}

/// A volatile private channel to one foreground wizard. Dropping it requests revocation.
pub struct WizardSession {
    scope: Scope,
    live: Weak<()>,
    foreground: Weak<()>,
    expires: Instant,
    send: mpsc::SyncSender<(Value, mpsc::Sender<Value>)>,
}
impl WizardSession {
    /// Check again before displaying data or accepting a keyboard callback.
    pub fn current(&self, state: &ClientState) -> bool {
        self.foreground.strong_count() != 0
            && self.live.strong_count() != 0
            && Instant::now() < self.expires
            && Scope::current(state).as_ref() == Some(&self.scope)
    }
    /// Execute one authenticated, campaign-relative operation. A closed reply
    /// channel requires reopening the wizard, never a blind retry.
    pub fn request(&self, state: &ClientState, op: Value) -> mpsc::Receiver<Value> {
        let (reply, rx) = mpsc::channel();
        if self.current(state) {
            let _ = self.send.try_send((op, reply));
        }
        rx
    }
}

// Wizard searches contain only alphanumerics and percent-encoded UTF-8 bytes.
// Check the original string so a duplicate query key or fragment cannot pass
// through a parser which normalizes the URL before validating it.
fn search_value(query: &str, max: usize) -> bool {
    if query.len() > max {
        return false;
    }
    let mut bytes = query.bytes();
    while let Some(b) = bytes.next() {
        if !b.is_ascii_alphanumeric()
            && !(b == b'%' && (0..2).all(|_| bytes.next().is_some_and(|v| v.is_ascii_hexdigit())))
        {
            return false;
        }
    }
    true
}

fn monster_query(params: &str) -> bool {
    let params = params.strip_suffix("&remaster=true").unwrap_or(params);
    let Some((scope, rest)) = params.split_once("&q=") else {
        return false;
    };
    let Some((query, page)) = rest.split_once("&page=") else {
        return false;
    };
    // Consume scopes in canonical order, rejecting duplicates and empty slots.
    let mut allowed = ["personal", "workspace", "campaign", "index"].into_iter();
    (scope == "all" || scope.split(',').all(|s| allowed.any(|a| a == s)))
        && search_value(query, 450)
        && (page == "0" || !page.starts_with('0'))
        && page.bytes().all(|b| b.is_ascii_digit())
        && matches!(page.parse::<u16>(), Ok(0..=1999))
}

impl WizardSession {
    /// Exchange a one-use read grant with exactly the approved relay. Never send
    /// the PWQ Authorization header or follow a redirect to another endpoint.
    pub fn catalogue(origin: &str, body: &Value, grant: Value) -> Value {
        if body["request"]["op"] == "check" {
            return grant;
        }
        read_catalogue(origin, body, &grant).unwrap_or_else(|| json!({"unavailable":true}))
    }
    /// Validate the method and suffix after stripping the exact campaign wizard root.
    /// A native design lease cannot review sources, publish or issue credentials.
    #[must_use]
    pub fn permits(method: &str, suffix: &str) -> bool {
        match (method, suffix) {
            ("GET" | "POST" | "PUT", "")
            | ("GET", "/destinations")
            | (
                "POST",
                "/catalogue" | "/artwork" | "/copy" | "/rules" | "/rules/check" | "/monsters",
            ) => true,
            ("GET" | "PUT", s) if s.contains("/artwork?base=") => s
                .strip_prefix('/')
                .and_then(|s| s.split_once("/artwork?base="))
                .is_some_and(|(id, base)| {
                    uuid(id)
                        && base.parse::<u64>().is_ok()
                        && base.bytes().all(|b| b.is_ascii_digit())
                }),
            ("GET", s) if s.starts_with("/monsters?scope=") => s
                .strip_prefix("/monsters?scope=")
                .is_some_and(monster_query),
            ("GET", s) if s.starts_with("/choices?kind=") => s
                .strip_prefix("/choices?kind=")
                .and_then(|s| s.split_once("&q="))
                .is_some_and(|(kind, q)| {
                    matches!(
                        kind,
                        "actions"
                            | "items"
                            | "passives"
                            | "attacks"
                            | "effects"
                            | "skills"
                            | "traits"
                            | "languages"
                    ) && search_value(q, 960)
                }),
            ("GET", s) => s
                .strip_prefix("/templates?kind=")
                .and_then(|s| s.split_once("&q="))
                .is_some_and(|(kind, q)| {
                    // Require the canonical option order, including the optional page.
                    let q = match q.split_once("&page=") {
                        Some((query, page))
                            if !page.starts_with('0')
                                && page.bytes().all(|b| b.is_ascii_digit())
                                && matches!(page.parse::<u16>(), Ok(1..=1999)) =>
                        {
                            query
                        }
                        Some(_) => return false,
                        None => q,
                    };
                    let q = if kind == "monster" {
                        q.strip_suffix("&remaster=true").unwrap_or(q)
                    } else {
                        q
                    };
                    matches!(kind, "item" | "monster" | "encounter" | "reference")
                        && search_value(q, 450)
                }),
            ("DELETE", s) => s
                .strip_prefix('/')
                .and_then(|s| s.split_once("?base="))
                .is_some_and(|(id, base)| uuid(id) && base.parse::<u64>().is_ok()),
            _ => false,
        }
    }
}

fn read_catalogue(origin: &str, body: &Value, grant: &Value) -> Option<Value> {
    use std::net::{TcpStream, ToSocketAddrs};
    use std::time::Duration;
    use tungstenite::{client::IntoClientRequest, protocol::WebSocketConfig};
    let relay = grant["relay_url"].as_str()?;
    let dest = &body["destination"];
    let wire = grant["wire"].as_str()?;
    let ticket = &grant["ticket"];
    let url = url::Url::parse(relay).ok()?;
    if url.scheme() != "https"
        || url.origin().ascii_serialization() != relay
        || dest["relay_url"] != relay
        || ticket["world"] != dest["world"]
        || wire.len() > 2048
        || ticket["proof"].as_str()?.len() != 64
    {
        return None;
    }
    let mut request = format!(
        "wss://{}/v2/browser-catalogue",
        relay.strip_prefix("https://")?
    )
    .into_client_request()
    .ok()?;
    let origin = url::Url::parse(origin).ok()?.origin().ascii_serialization();
    request.headers_mut().insert("Origin", origin.parse().ok()?);
    let timeout = Duration::from_secs(5);
    let socket = (url.host_str()?, url.port_or_known_default()?)
        .to_socket_addrs()
        .ok()?
        .take(4)
        .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())?;
    socket.set_write_timeout(Some(timeout)).ok()?;
    socket
        .set_read_timeout(Some(Duration::from_secs(95)))
        .ok()?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(131072))
        .max_frame_size(Some(131072));
    let (mut ws, _) =
        tungstenite::client_tls_with_config(request, socket, Some(config), None).ok()?;
    ws.send(Message::text(ticket.to_string())).ok()?;
    ws.send(Message::text(wire.to_owned())).ok()?;
    for _ in 0..8 {
        match ws.read().ok()? {
            Message::Text(data) => return serde_json::from_str(&data).ok(),
            Message::Ping(_) | Message::Pong(_) => {}
            _ => return None,
        }
    }
    None
}

fn exchange(
    http: &ureq::Agent,
    origin: &str,
    header: &ureq::http::HeaderValue,
    scope: &Scope,
    op: &Value,
) -> Option<Value> {
    let path = op["path"].as_str()?;
    let method = op["method"].as_str()?;
    if !WizardSession::permits(method, path.strip_prefix(&scope.root())?) {
        return None;
    }
    let url = format!("{origin}/api/v1{path}");
    let mut response = match method {
        "GET" => http.get(url).header("Authorization", header.clone()).call(),
        "DELETE" => http
            .delete(url)
            .header("Authorization", header.clone())
            .call(),
        "POST" | "PUT" => {
            let req = if method == "POST" {
                http.post(url)
            } else {
                http.put(url)
            };
            req.header("Authorization", header.clone())
                .header("Content-Type", "application/json")
                .send(op["body"].to_string().as_bytes())
        }
        _ => return None,
    }
    .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(4 << 20)
        .read_to_vec()
        .ok()?;
    let result = serde_json::from_slice(&bytes).ok()?;
    if path.ends_with("/wizard/catalogue") {
        return Some(WizardSession::catalogue(origin, &op["body"], result));
    }
    Some(result)
}

impl std::fmt::Debug for WizardSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WizardSession").finish_non_exhaustive()
    }
}
impl std::fmt::Debug for CampaignVtt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CampaignVtt").finish_non_exhaustive()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_draft_operations_reach_the_native_grant() {
        assert!(WizardSession::permits("POST", "/copy"));
        assert!(WizardSession::permits("POST", "/catalogue"));
        assert!(WizardSession::permits("POST", "/artwork"));
        let art = "/00112233-4455-6677-8899-aabbccddeeff/artwork?base=3";
        for method in ["GET", "PUT"] {
            assert!(WizardSession::permits(method, art));
            assert!(!WizardSession::permits(method, &format!("{art}&x=1")));
            assert!(!WizardSession::permits(method, "/../artwork?base=3"));
        }
        assert!(!WizardSession::permits("POST", art));
        assert!(WizardSession::permits(
            "GET",
            "/templates?kind=item&q=Glass%20Harbour"
        ));
        assert!(WizardSession::permits(
            "DELETE",
            "/00112233-4455-6677-8899-aabbccddeeff?base=4"
        ));
        assert!(WizardSession::permits(
            "GET",
            "/choices?kind=actions&q=Flare"
        ));
        for suffix in [
            "/sources",
            "/mcp",
            "/review",
            "/../wizard",
            "/choices?kind=other&q=bad",
            "/choices?kind=actions&q=bad&secret=1",
            "/templates?kind=item&q=ok&secret=1",
            "/copy#x",
            "//other",
        ] {
            for method in ["GET", "POST", "PUT", "DELETE"] {
                assert!(!WizardSession::permits(method, suffix));
            }
        }
    }
    #[test]
    fn monster_library_requires_canonical_scopes_and_distinct_write_route() {
        assert!(WizardSession::permits("POST", "/monsters"));
        for method in ["GET", "DELETE", "PUT"] {
            assert!(!WizardSession::permits(method, "/monsters"));
        }
        for scope in [
            "all",
            "personal",
            "workspace",
            "campaign",
            "index",
            "workspace,index",
            "personal,workspace,campaign,index",
        ] {
            for tail in ["&q=&page=0", "&q=Sea%20Drake&page=1999&remaster=true"] {
                let path = format!("/monsters?scope={scope}{tail}");
                assert!(WizardSession::permits("GET", &path), "{path}");
                for method in ["POST", "PUT", "DELETE"] {
                    assert!(!WizardSession::permits(method, &path));
                }
            }
        }
        for scope in [
            "",
            "personal,",
            ",index",
            "index,personal",
            "campaign,campaign",
            "personal%2Cworkspace",
            "other",
            "all,index",
            "all&scope=index",
        ] {
            let path = format!("/monsters?scope={scope}&q=&page=0");
            assert!(!WizardSession::permits("GET", &path), "{path}");
        }
        for tail in [
            "&q=",
            "&q=%&page=0",
            "&q=%ZZ&page=1",
            "&q=test&page=01",
            "&q=test&page=-1",
            "&q=&page=2000",
            "&q=&page=0&other=1",
            "&q=&page=0#x",
            "&q=&page=0&remaster=false",
            "&q=&remaster=true&page=0",
            "&q=&page=0&remaster=true&remaster=true",
        ] {
            let path = format!("/monsters?scope=all{tail}");
            assert!(!WizardSession::permits("GET", &path), "{path}");
        }
        assert!(!WizardSession::permits(
            "GET",
            &format!("/monsters?scope=all&q={}&page=0", "x".repeat(451))
        ));
    }

    #[test]
    fn native_template_pages_are_bounded_and_read_only() {
        let root = "/templates?kind=monster&q=Glass%20Harbour";
        for path in [
            format!("{root}&remaster=true&remaster=true"),
            format!("{root}&remaster=false"),
            format!("{root}&page=1&remaster=true"),
            "/templates?kind=item&q=&remaster=true".into(),
        ] {
            assert!(!WizardSession::permits("GET", &path));
        }
        for suffix in [
            "",
            "&page=1",
            "&page=1999",
            "&remaster=true",
            "&remaster=true&page=1999",
        ] {
            let path = format!("{root}{suffix}");
            assert!(WizardSession::permits("GET", &path));
            for method in ["POST", "PUT", "DELETE"] {
                assert!(!WizardSession::permits(method, &path));
            }
        }
        for page in [
            "",
            "0",
            "01",
            "+1",
            "-1",
            "2000",
            "999999",
            "1#x",
            "1&extra=0",
            "1&page=2",
        ] {
            assert!(!WizardSession::permits(
                "GET",
                &format!("{root}&page={page}")
            ));
        }
        assert!(WizardSession::permits(
            "GET",
            "/templates?kind=monster&q=&page=1"
        ));
        assert!(!WizardSession::permits(
            "GET",
            "/choices?kind=actions&q=Flare&page=1"
        ));
        assert!(!WizardSession::permits(
            "GET",
            "/templates?kind=monster&page=1&q=Glass"
        ));
    }

    #[test]
    fn wizard_disappears_on_role_account_campaign_or_connectivity_changes() {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        let mut state = ClientState {
            account_id: "active".into(),
            status: Status::Connected,
            workspace: Some(Workspace {
                id: id.into(),
                user_id: id.into(),
                name: "Test".into(),
                display_name: None,
                username: "Test".into(),
                role: "owner".into(),
            }),
            shared: Arc::new(SharedMaterials {
                campaign: id.into(),
                user_id: id.into(),
                role: "gm".into(),
                ..Default::default()
            }),
            ..Default::default()
        };
        let active = Arc::new(());
        let client = Client::new(
            mpsc::channel().0,
            Arc::new(Mutex::new(Arc::new(state.clone()))),
        );
        let session = WizardSession {
            foreground: client.wizard_foreground().expect("active"),
            live: Arc::downgrade(&active),
            scope: Scope::current(&state).expect("current"),
            expires: Instant::now() + Duration::from_secs(5),
            send: mpsc::sync_channel(1).0,
        };
        assert!(session.current(&state));
        Arc::make_mut(&mut state.shared).role = "owner".into();
        assert!(!session.current(&state));
        Arc::make_mut(&mut state.shared).role = "gm".into();
        state.account_id = "different".into();
        assert!(!session.current(&state));
        state.account_id = "active".into();
        state.status = Status::Offline;
        assert!(!session.current(&state));
        state.status = Status::Connected;
        assert!(session.current(&state));
        Arc::make_mut(&mut state.shared)
            .campaign
            .replace_range(0..1, "1");
        assert!(!session.current(&state));
        id.clone_into(&mut Arc::make_mut(&mut state.shared).campaign);
        assert!(session.current(&state));
        // No reader worker is running here. An in-flight network operation
        // cannot keep access alive or restore it on a fast resume.
        client.set_active(false);
        assert!(!session.current(&state));
        assert!(client.wizard_foreground().is_none());
        client.set_active(true);
        assert!(!session.current(&state));
        assert!(client.wizard_foreground().is_some());
    }
}
