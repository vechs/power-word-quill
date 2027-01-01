//! The opt-in hosted connection is independent of LAN device sharing. Keep
//! bearer credentials out of settings, text fields, errors and diagnostics.
use super::*;
use crate::server::{
    Api, Engine, Profile, Review, SERVER_ACCOUNT, Update, Verification, Workspace, config_file,
    origin, saved_token,
};
use std::sync::atomic::{AtomicBool, Ordering};

use quill_sync::signin;
mod destinations;
pub(super) use destinations::{Servers, load as load_destinations};
mod developer;
pub(super) use developer::Developer;
mod metadata;
mod publications;
mod recovery;
mod scope;
mod session;
pub(super) use session::{AccountPage, Personal};

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum Saved {
    Publishing(Box<Profile>),
    Campaigns { campaigns: Vec<Profile> },
    Account { signed_in: String },
}

#[derive(Clone, Copy)]
enum Method {
    Password,
    Browser,
    Qr,
    Clipboard,
}
enum Login {
    Password(
        String,
        zeroize::Zeroizing<String>,
        zeroize::Zeroizing<String>,
    ),
    Browser(signin::Browser),
    Qr,
    Scan(signin::DesktopRequest),
    Clipboard(String),
    Resume(Api),
}

struct Choices {
    username: String,
    url: String,
    api: Api,
    workspaces: Vec<Workspace>,
}

struct Publication {
    profile: Option<Profile>,
    last_synced: Option<String>,
    progress: Option<String>,
    next: Instant,
    retry_requested: bool,
    blocked: Vec<(&'static str, crate::server::Fault)>,
    engine: Option<Engine>,
    activity: Arc<crate::server::Activity>,
    direction: (bool, bool),
    publication_stop: Arc<AtomicBool>,
    // Separate from the upload generation. Changing the audio selection
    // must never close a shared editor. Going offline invalidates both.
    material_stop: Arc<AtomicBool>,
    outbox: Option<scope::Snapshot>,
    scanning: bool,
    review: Option<Box<Review>>,
    status: &'static str,
}

impl Default for Publication {
    fn default() -> Self {
        Self {
            profile: None,
            last_synced: None,
            progress: None,
            next: Instant::now(),
            retry_requested: false,
            blocked: Vec::new(),
            engine: None,
            activity: Arc::default(),
            direction: (false, false),
            publication_stop: Arc::default(),
            material_stop: Arc::default(),
            outbox: None,
            scanning: false,
            review: None,
            status: "",
        }
    }
}

pub(super) struct Panel {
    current: Publication,
    metadata: Option<metadata::Panel>,
    metadata_read: Option<Arc<()>>,
    developer: Option<(Arc<AtomicBool>, crate::server::developer::Features)>,
    others: Vec<Publication>,
    syncing: bool,
    address: Field,
    server_name: Field,
    username: Field,
    password: Field,
    factor: Field,
    pub(super) location: Option<signin::Location>,
    qr: Option<(Rc<qrcode::QrCode>, String)>,
    account: Option<String>,
    login_changed: bool,
    cancellable: bool,
    choices: Option<Choices>,
    confirm: Option<(Uuid, Uuid)>,
    draft: scope::Draft,
    recovery: recovery::Recovery,
    display_name: String,
    next_check: std::time::Instant,
    appearance: Option<session::Appearance>,
    busy: bool,
    client: Option<Api>,
    stop: Arc<AtomicBool>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

const EXPIRED: &str = "Your server session ended. Sign in again.";

fn sign_out_status(removed: bool, revoked: bool) -> &'static str {
    match (removed, revoked) {
        (true, true) => "",
        (false, true) => "The session ended. The keyring could not remove the saved login.",
        (true, false) => {
            "Signed out locally. Check Devices in the server browser and revoke this device."
        }
        (false, false) => {
            "Could not remove the saved login or confirm revocation. Revoke this device in the server browser."
        }
    }
}

impl Panel {
    pub(super) fn connected_origin(&self) -> Option<&str> {
        self.client.as_ref().and_then(Api::connected_origin)
    }

    fn rejected(&self) -> bool {
        self.client.as_ref().is_some_and(Api::rejected)
    }

    pub(super) fn new(cx: &mut Context<Desktop>) -> Self {
        Self {
            current: Publication::default(),
            metadata: None,
            metadata_read: None,
            developer: None,
            others: Vec::new(),
            syncing: false,
            address: field("", cx),
            server_name: field("", cx),
            username: field("", cx),
            password: fields::password_field(cx),
            factor: fields::password_field(cx),
            location: signin::locations().first().cloned(),
            qr: None,
            account: None,
            login_changed: false,
            cancellable: false,
            choices: None,
            confirm: None,
            draft: scope::Draft::default(),
            recovery: Default::default(),
            display_name: String::new(),
            next_check: std::time::Instant::now(),
            appearance: None,
            busy: false,
            client: None,
            stop: Arc::default(),
        }
    }

    fn demo_base(&self, cx: &Context<Desktop>) -> Option<&'static str> {
        let destination = match &self.location {
            Some(entry) => signin::demo_location(&entry.url),
            None => signin::demo_location(self.address.read(cx).as_str()),
        };
        destination.map(|entry| entry.url.as_str())
    }

    pub(super) fn demo_loading(&mut self, loading: bool) {
        self.busy = loading;
        self.current.status = if loading { "Connecting…" } else { "" };
    }

    pub(super) fn finish_demo(&mut self, base: &str, cx: &Context<Desktop>) -> bool {
        let valid = self.busy && self.account.is_none() && self.demo_base(cx) == Some(base);
        self.demo_loading(false);
        valid
    }

    fn origin(&self, cx: &Context<Desktop>) -> Option<String> {
        match &self.location {
            Some(entry) if entry.kind == signin::Kind::Server => origin(&entry.url),
            Some(_) => None,
            None => origin(self.address.read(cx).as_str()),
        }
    }

    pub(super) fn destination(
        &mut self,
        location: Option<signin::Location>,
        cx: &mut Context<Desktop>,
    ) {
        if !self.busy && self.account.is_none() && self.location != location {
            self.location = location;
            self.address = field("", cx);
            self.server_name = field("", cx);
            self.username = field("", cx);
            self.password = fields::password_field(cx);
            self.factor = fields::password_field(cx);
            self.current.status = "";
            cx.notify();
        }
    }
    fn cancel(&mut self, cx: &mut Context<Desktop>) {
        self.stop.store(true, Ordering::Release);
        self.stop = Arc::default();
        self.busy = false;
        self.cancellable = false;
        self.current.status = "";
        self.qr = None;
        self.password = fields::password_field(cx);
        self.factor = fields::password_field(cx);
    }

    pub(super) fn signed_in(&self) -> bool {
        self.account.is_some() || self.current.profile.is_some()
    }

    pub(super) fn account_name(&self) -> Option<&str> {
        (self.signed_in() && !self.rejected()).then_some(())?;
        if !self.display_name.is_empty() {
            return Some(&self.display_name);
        }
        let name = self
            .choices
            .as_ref()
            .map(|c| c.username.as_str())
            .or_else(|| {
                self.current
                    .profile
                    .as_ref()
                    .map(|p| p.workspace.username.as_str())
            })
            .unwrap_or_default();
        Some(name)
    }

    pub(super) fn publishes(&self, campaign: Option<Uuid>) -> bool {
        self.current
            .profile
            .as_ref()
            .is_some_and(|p| Some(p.campaign) == campaign)
    }

    pub(super) fn shares_session(&self, campaign: Uuid, session: Uuid) -> bool {
        self.publication(campaign)
            .and_then(|p| p.profile.as_ref())
            .is_some_and(|p| p.scope.includes(session))
    }

    pub(super) fn clear_confirmation(&mut self) {
        self.draft = scope::Draft::default();
        self.confirm = None;
    }

    pub(super) fn badge(&self, active: Option<Uuid>, campaigns: &[Campaign]) -> Option<String> {
        let p = self.current.profile.as_ref()?;
        let campaign = campaigns
            .iter()
            .find(|c| c.id == p.campaign)
            .map_or_else(|| tr("Campaign unavailable"), |c| c.name.as_str());
        let status = if self.login_changed {
            tr(LOGIN_CHANGED)
        } else if self.rejected() {
            tr(EXPIRED)
        } else if p.scope.paused {
            tr("Sync paused")
        } else if self.current.review.is_some() {
            tr("Review server edits")
        } else if self.current.status.is_empty() {
            tr("PWQ Server")
        } else {
            tr(self.current.status)
        };
        let scope = if p.uploads_audio() {
            tr("Transcript and audio")
        } else {
            tr("Transcript only")
        };
        let name = if self.publishes(active) {
            p.workspace.name.clone()
        } else {
            format!("{campaign} → {}", p.workspace.name)
        };
        Some(format!("{name} · {scope} · {status}"))
    }
}

impl Saved {
    fn read() -> Option<Self> {
        config_file()
            .and_then(|path| store::read::<Self>(&path))
            .ok()
            .flatten()
    }
}

const LOGIN_CHANGED: &str =
    "The saved login or sharing settings changed. Reopen PWQ to check the current account.";

impl Desktop {
    pub(super) fn resume_server(&mut self, cx: &Context<Self>) {
        let Some(saved) = Saved::read() else {
            return;
        };
        let url = match saved {
            Saved::Account { signed_in } => signed_in,
            Saved::Publishing(profile) => self.server.restore_profiles(vec![*profile], self.active),
            Saved::Campaigns { campaigns } => self.server.restore_profiles(campaigns, self.active),
        };
        if origin(&url).as_ref() != Some(&url) {
            return;
        }
        if self.saved_servers.restore(&url) {
            self.persist_servers();
        }
        self.server.account = Some(url.clone());
        self.restore_server(url, false, cx);
    }

    fn check_saved_login(&mut self, url: &str, cx: &mut Context<Self>) -> bool {
        if self.server.login_changed {
            return false;
        }
        if self.server.still_saved(url) {
            return true;
        }
        // The warning belongs to the account, even after changing campaigns.
        self.restore_appearance(cx);
        self.server.login_changed = true;
        self.server.stop.store(true, Ordering::Release);
        self.server.client = None;
        self.server.choices = None;
        self.materials.sign_out();
        self.chapters.close_intelligence();
        cx.notify();
        false
    }

    fn recheck_server(&mut self, url: &str, login: &Arc<AtomicBool>, cx: &mut Context<Self>) {
        if !Arc::ptr_eq(login, &self.server.stop)
            || login.load(Ordering::Acquire)
            || self.server.busy
            || self.server.rejected()
        {
            return;
        }
        if self.check_saved_login(url, cx) {
            self.restore_server(url.to_owned(), true, cx);
        }
    }

    fn restore_server(&mut self, url: String, interactive: bool, cx: &Context<Self>) {
        self.server.busy = true;
        self.server.current.status = "Waiting for the keyring…";
        let key = crate::server::credential(&url);
        let existing = self.server.client_for(&url, &self.server.stop);
        let prompt = interactive || !cfg!(any(target_os = "macos", target_os = "linux"));
        let read = (existing.is_none() && prompt).then(|| cx.read_credentials(&key));
        #[cfg(target_os = "macos")]
        let silent = (existing.is_none() && !prompt).then(|| {
            self.runtime
                .spawn_blocking(move || crate::server::keychain::silent_read(&key))
        });
        #[cfg(target_os = "linux")]
        let silent = (existing.is_none() && !prompt).then(|| {
            self.runtime.spawn(async move {
                tokio::time::timeout(
                    Duration::from_secs(5),
                    crate::server::keyring::silent_read(&key),
                )
                .await
                .ok()
                .flatten()
            })
        });
        let stop = Arc::clone(&self.server.stop);
        cx.spawn(async move |this, cx| {
            let api = if let Some(api) = existing {
                Some(api)
            } else {
                let record = match read {
                    Some(job) => job.await.ok().flatten(),
                    #[cfg(any(target_os = "macos", target_os = "linux"))]
                    None => match silent {
                        Some(task) => task
                            .await
                            .ok()
                            .flatten()
                            .map(|bytes| (SERVER_ACCOUNT.to_owned(), bytes)),
                        None => None,
                    },
                    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
                    None => None,
                };
                record
                    .and_then(saved_token)
                    .and_then(|token| Api::from_token(&url, token, Arc::clone(&stop)))
            };
            let _ = this.update(cx, |v, cx| {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                v.server.busy = false;
                // The OS may have left an explicit unlock dialog open for a
                // while. A different PWQ process can sign out in that time.
                if !v.check_saved_login(&url, cx) {
                    return;
                }
                if let Some(api) = api {
                    v.server.client = Some(api.clone());
                    if let Some(profile) = v.server.current.profile.clone() {
                        if profile.workspace.username.is_empty() {
                            // Profiles saved before initials were available need a fresh account name.
                            let stop = Arc::clone(&v.server.stop);
                            let runtime = v.runtime.clone();
                            let api = api.clone();
                            cx.spawn(async move |this, cx| {
                                let name = runtime
                                    .spawn_blocking(move || {
                                        api.get::<serde_json::Value>("account").ok()?["username"]
                                            .as_str()
                                            .map(str::to_owned)
                                    })
                                    .await
                                    .ok()
                                    .flatten();
                                if !stop.load(Ordering::Acquire)
                                    && let Some(name) = name
                                {
                                    let _ = this.update(cx, |app, cx| {
                                        if let Some(p) = &mut app.server.current.profile {
                                            p.workspace.username = name;
                                            cx.notify();
                                        }
                                    });
                                }
                            })
                            .detach();
                        }
                        v.start_server(profile, &api, cx);
                        v.refresh_workspaces(cx);
                    } else {
                        v.load_server_account(url, Login::Resume(api), cx);
                    }
                } else {
                    v.server.current.status =
                        "Saved login unavailable. Choose Recheck to allow keyring access.";
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn showing_server(&self) -> bool {
        matches!(self.dialog, Some(Dialog::SignIn)) || self.showing_devices()
    }

    pub(super) fn open_sign_in(&mut self, cx: &mut Context<Self>) {
        if self.settings.demo || self.demo.is_some() || self.server.account_name().is_some() {
            return;
        }
        self.server.clear_confirmation();
        self.server.destination(self.saved_servers.preferred(), cx);
        self.dialog = Some(Dialog::SignIn);
        if self.server.rejected() {
            self.sign_out_server(cx);
        }
        cx.notify();
    }

    fn sign_in_server(&mut self, method: Method, window: &Window, cx: &mut Context<Self>) {
        if self.server.busy || self.server.account.is_some() {
            return;
        }
        if let Some(base) = self.server.demo_base(cx) {
            self.start_demo(base, window, cx);
            return;
        }
        let Some(url) = self.server.origin(cx) else {
            self.error = Some(tr("Enter a valid HTTPS server URL.").into());
            cx.notify();
            return;
        };
        let factor =
            zeroize::Zeroizing::new(self.server.factor.read(cx).as_str().trim().to_owned());
        let password = zeroize::Zeroizing::new(self.server.password.read(cx).as_str().to_owned());
        self.server.password = fields::password_field(cx);
        self.server.factor = fields::password_field(cx);
        let login = match method {
            Method::Password => Login::Password(
                self.server.username.read(cx).as_str().trim().to_owned(),
                password,
                factor,
            ),
            Method::Browser => {
                let Ok((listener, link)) = signin::Browser::new(&url) else {
                    self.error = Some(tr("Could not open the sign-in callback.").into());
                    cx.notify();
                    return;
                };
                cx.open_url(&link);
                Login::Browser(listener)
            }
            Method::Qr => Login::Qr,
            Method::Clipboard => Login::Clipboard(
                cx.read_from_clipboard()
                    .and_then(|v| v.text())
                    .unwrap_or_default()
                    .trim()
                    .to_owned(),
            ),
        };
        self.load_server_account(url, login, cx);
    }

    fn load_server_account(&mut self, url: String, method: Login, cx: &mut Context<Self>) {
        self.server.busy = true;
        self.server.current.status = if matches!(method, Login::Browser(_)) {
            "Complete sign-in in your browser."
        } else {
            "Connecting…"
        };
        self.error = None;
        let resume = matches!(method, Login::Resume(_));
        let fresh = !matches!(method, Login::Resume(_) | Login::Clipboard(_));
        let stop = Arc::clone(&self.server.stop);
        self.server.cancellable = !resume;
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let method = if matches!(method, Login::Qr) {
                let base = url.clone();
                let request = runtime
                    .spawn_blocking(move || signin::DesktopRequest::new(&base))
                    .await
                    .ok()
                    .and_then(Result::ok);
                if stop.load(Ordering::Acquire) {
                    return;
                }
                if let Some(request) = request {
                    let payload = request.payload();
                    let code = request.comparison();
                    let shown = this
                        .update(cx, |v, cx| {
                            let Ok(qr) = qrcode::QrCode::new(payload.as_bytes()) else {
                                return false;
                            };
                            v.server.qr = Some((Rc::new(qr), code));
                            v.server.current.status =
                                "Scan in PWQ Server on your phone and compare the code.";
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    shown.then_some(Login::Scan(request))
                } else {
                    None
                }
            } else {
                Some(method)
            };
            let cancel = Arc::clone(&stop);
            let base = url.clone();
            let mismatch = Arc::new(AtomicBool::new(false));
            let incompatible = Arc::clone(&mismatch);
            let job = runtime.spawn_blocking(move || {
                let api = match method? {
                    Login::Resume(api) => api,
                    method => {
                        let token = match method {
                            Login::Clipboard(token) => token,
                            Login::Password(user, password, factor) => {
                                signin::password(&base, &user, &password, &factor).ok()?
                            }
                            Login::Browser(browser) => browser.wait(&cancel).ok()?,
                            Login::Scan(request) => request.wait(&cancel).ok()?,
                            Login::Qr | Login::Resume(_) => return None,
                        };
                        Api::new(&base, token, Arc::clone(&cancel))?
                    }
                };
                let choices = api.workspaces().inspect_err(|error| {
                    if error.downcast_ref::<io::Error>()
                        .is_some_and(|e| e.kind() == io::ErrorKind::Unsupported)
                    {
                        incompatible.store(true, Ordering::Release);
                    }
                }).ok();
                if choices.is_none() || cancel.load(Ordering::Acquire) {
                    if fresh {
                        let _ = api.revoke();
                    }
                    return None;
                }
                let workspaces = choices?;
                let username = workspaces
                    .iter()
                    .find(|w| !w.username.is_empty())
                    .map(|w| w.username.clone())
                    .or_else(|| {
                        let account = api.get::<serde_json::Value>("account").ok()?;
                        account["username"].as_str().map(str::to_owned)
                    })
                    .unwrap_or_default();
                Some(Choices {
                    username,
                    url: base,
                    api,
                    workspaces,
                })
            });
            let result = job.await.ok().flatten();
            if stop.load(Ordering::Acquire) {
                if fresh && let Some(c) = result {
                    runtime.spawn_blocking(move || c.api.revoke());
                }
                return;
            }
            let _ = this.update(cx, |v, cx| {
                v.server.qr = None;
                v.server.cancellable = false;
                v.server.busy = false;
                match result {
                    Some(choices) if resume => {
                        v.saved_servers.connected(&choices.url,None);
                        v.persist_servers();
                        v.server.confirm = None;
                        v.server.choices = Some(choices);
                        v.server.current.status = "";
                    }
                    Some(choices) => v.remember_account(choices, fresh, cx),
                    None if mismatch.load(Ordering::Acquire) => {
                        v.server.current.status = "This desktop and server use different API versions. Check for a compatible release.";
                    }
                    None => {
                        v.server.current.status =
                            "Sign-in failed or expired. Check your server and try again."
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn remember_account(&mut self, choices: Choices, fresh: bool, cx: &Context<Self>) {
        self.server.busy = true;
        self.server.current.status = "Waiting for the keyring…";
        let key = crate::server::credential(&choices.url);
        let job = cx.write_credentials(&key, SERVER_ACCOUNT, choices.api.credential_bytes());
        cx.spawn(async move |this, cx| {
            let saved = job.await.is_ok();
            let _ = this.update(cx, |v, cx| {
                v.server.busy = false;
                if saved
                    && v.result(
                        config_file().and_then(|p| {
                            store::write(
                                &p,
                                &Saved::Account {
                                    signed_in: choices.url.clone(),
                                },
                            )
                        }),
                        cx,
                    )
                    .is_some()
                {
                    v.server.client = Some(choices.api.clone());
                    let title = v
                        .server
                        .location
                        .is_none()
                        .then(|| v.server.server_name.read(cx).as_str().to_owned());
                    v.saved_servers.connected(&choices.url, title.as_deref());
                    v.persist_servers();
                    v.server.account = Some(choices.url.clone());
                    v.server.confirm = None;
                    v.server.choices = Some(choices);
                    v.server.current.status = "";
                    if matches!(v.dialog, Some(Dialog::SignIn)) {
                        v.dismiss_dialog();
                    }
                } else {
                    if saved {
                        cx.delete_credentials(&key).detach();
                    }
                    if fresh {
                        v.runtime.spawn_blocking(move || choices.api.revoke());
                    }
                    v.server.current.status = "Unlock your desktop keyring and try again.";
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn select_workspace(&mut self, campaign: Uuid, workspace: Uuid, cx: &mut Context<Self>) {
        if self.server.busy
            || self.server.publication(campaign).is_some()
            || self.server.draft.editing
            || self.active != Some(campaign)
            || self.server.confirm.take() != Some((campaign, workspace))
        {
            return;
        }
        let Some(choices) = &self.server.choices else {
            return;
        };
        let Some(workspace) = choices
            .workspaces
            .iter()
            .find(|w| w.id == workspace && w.owns(campaign))
            .cloned()
        else {
            return;
        };
        let mut profile = Profile {
            url: choices.url.clone(),
            workspace,
            campaign,
            root: self.settings.root.clone(),
            recordings: false,
            scope: Default::default(),
        };
        profile.apply_choices(&self.server.draft.policy, self.server.draft.recordings);
        let Some(api) = self.server.client_for(&profile.url, &self.server.stop) else {
            return;
        };
        if !self.check_saved_login(&profile.url, cx) {
            return;
        }
        let Some(engine) = self.result(Engine::new(profile.clone(), api), cx) else {
            return;
        };
        if self
            .result(self.server.save_profiles(&profile), cx)
            .is_none()
        {
            return;
        }
        let publication = Publication {
            profile: Some(profile),
            engine: Some(engine),
            status: "Connecting…",
            ..Default::default()
        };
        if self.server.current.profile.is_none() {
            self.server.current = publication;
        } else {
            self.server.others.push(publication);
            self.server.focus_publication(self.active);
        }
        self.server.clear_confirmation();
        self.poll_server(cx);
        cx.notify();
    }

    fn start_server(&mut self, profile: Profile, api: &Api, cx: &mut Context<Self>) {
        self.server.current.profile = Some(profile);
        self.server.connect_publications(api);
        self.poll_server(cx);
    }

    pub(super) fn confirm_sign_out(&mut self, cx: &mut Context<Self>) {
        if !self.server.busy && !matches!(self.dialog, Some(Dialog::SignOut(_))) {
            self.dialog = Some(Dialog::SignOut(self.dialog.take().map(Box::new)));
            cx.notify();
        }
    }

    pub(super) fn sign_out_server(&mut self, cx: &mut Context<Self>) {
        let Some(url) = self
            .server
            .account
            .clone()
            .or_else(|| self.server.current.profile.as_ref().map(|p| p.url.clone()))
        else {
            return;
        };
        if self.server.busy || !self.check_saved_login(&url, cx) {
            return;
        }
        let key = crate::server::credential(&url);
        let client = self.server.client_for(&url, &self.server.stop);
        // A user-initiated logout may still need the saved credential if the
        // OS refused automatic access on launch. Never re-read a live session.
        let rejected = self.server.rejected();
        let read = (client.is_none() && !rejected).then(|| cx.read_credentials(&key));
        let runtime = self.runtime.clone();
        let result = config_file().and_then(|path| store::write(&path, &Option::<Profile>::None));
        self.restore_appearance(cx);
        self.server = Panel::new(cx);
        self.server.location = self.saved_servers.preferred();
        self.materials.sign_out();
        self.chapters.close_intelligence();
        self.result(result, cx);
        self.server.busy = true;
        self.server.current.status = "Signing out…";
        cx.spawn(async move |this, cx| {
            let revoke = if let Some(api) = client {
                Some(runtime.spawn_blocking(move || api.revoke()))
            } else if let Some(read) = read
                && let Some(token) = read.await.ok().flatten().and_then(saved_token)
            {
                Some(runtime.spawn_blocking(move || signin::logout(&url, &token)))
            } else {
                None
            };
            // Forget locally in parallel with the bounded HTTP request. A slow
            // or unreachable server must not leave a usable credential behind.
            let removed = cx.update(|app| app.delete_credentials(&key)).await.is_ok();
            let revoked = match revoke {
                Some(job) => matches!(job.await, Ok(Ok(()))),
                None => rejected,
            };
            let _ = this.update(cx, |v, cx| {
                v.server.busy = false;
                v.server.current.status = sign_out_status(removed, revoked);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn can_receive_sessions(&self, campaign: Uuid) -> bool {
        self.live.is_none()
            && !self.importing_zip
            && self.archive_load.is_none()
            && (self.active != Some(campaign)
                || (self.dialog.is_none()
                    && self.review_queue.is_none()
                    && self.playback.as_ref().is_none_or(|p| p.started.is_none())))
    }

    pub(super) fn poll_server(&mut self, cx: &mut Context<Self>) {
        self.restore_settings_draft(cx);
        if self.server.rejected() {
            if !self.server.stop.swap(true, Ordering::AcqRel) {
                self.restore_appearance(cx);
                self.materials.sign_out();
                self.chapters.close_intelligence();
                self.server.syncing = false;
                self.server.busy = false;
                self.server.choices = None;
                self.server.metadata_read = None;
                self.server.metadata = None;
                self.server.current.status = EXPIRED;
                if matches!(self.dialog, Some(Dialog::Personal(_))) {
                    self.dismiss_dialog();
                }
                if self.dialog.is_none() && self.live.is_none() {
                    self.settings_at(SettingsPage::Devices, cx);
                } else if !self.showing_server() {
                    self.error = Some(tr(EXPIRED).into());
                }
                cx.notify();
            }
            return;
        }
        self.apply_appearance(cx);
        let link = &mut self.server.current;
        let direction = link.activity.state();
        if direction != link.direction {
            link.direction = direction;
            cx.notify();
        }
        if self.server.can_manage()
            && !self.server.busy
            && std::time::Instant::now() >= self.server.next_check
        {
            self.load_personal(None, cx);
        }
        if !self.showing_server() && self.server.current.profile.is_none() {
            if self.server.cancellable {
                self.server.cancel(cx);
            }
            if !self.server.password.read(cx).as_str().is_empty()
                || !self.server.factor.read(cx).as_str().is_empty()
            {
                self.server.password = fields::password_field(cx);
                self.server.factor = fields::password_field(cx);
            }
            self.server.draft = scope::Draft::default();
        }
        if self.server.syncing
            || self.server.current.profile.is_none()
            || self.server.client.is_none()
        {
            return;
        }
        self.server.focus_publication(self.active);
        self.poll_document_sync(cx);
        let Some((campaign, mut engine)) = self
            .server
            .next_upload(&self.settings.root, &self.campaigns)
        else {
            return;
        };
        self.server.syncing = true;
        let live = self
            .live
            .as_ref()
            .filter(|l| l.started)
            .and_then(|l| self.active.map(|id| (id, l.id)));
        let stop = Arc::clone(&self.server.stop);
        let allow_pull = self.can_receive_sessions(campaign);
        let task = self.runtime.spawn_blocking(move || {
            let update = engine.sync(live, allow_pull);
            (engine, update)
        });
        cx.spawn(async move |this, cx| {
            let response = task.await.ok();
            let _ = this.update(cx, |v, cx| {
                if stop.load(Ordering::Acquire) {
                    return;
                }
                v.server.syncing = false;
                let can_receive = v.can_receive_sessions(campaign);
                let Some(link) = v.server.publication_mut(campaign) else {
                    return;
                };
                let old = link.status;
                let mut installed = false;
                if let Some((engine, update)) = response {
                    let scope_changed = engine.scope_changed();
                    if !scope_changed && link.blocked != engine.blocked() {
                        link.blocked = engine.blocked().to_vec();
                        cx.notify();
                    }
                    link.engine = Some(engine);
                    // Keep checkpoints for requests already sent, but do not
                    // install progress, reviews or delays from the old scope.
                    if scope_changed {
                        return;
                    }
                    let prior_progress = link.progress.take();
                    let (message, delay) = match update {
                        Ok(Update::Audio(track, sent, size)) => {
                            let name = match track {
                                "microphone" => tr("Microphone"),
                                "speaker" => tr("Speaker audio"),
                                _ => tr("Legacy mixed audio"),
                            };
                            link.progress = Some(format!(
                                "{name} · {}%",
                                (u128::from(sent) * 100) / u128::from(size.max(1))
                            ));
                            ("Synchronising…", 0)
                        }
                        Ok(Update::AudioConflict) => ("Recording changed on server", 15),
                        Ok(Update::Missing) => ("Session missing on server", 5),
                        Ok(Update::Partial) => ("Partial sync", 5),
                        Ok(Update::MetadataReview) => ("Review campaign data", 5),
                        Ok(Update::AccountMismatch) => ("Account or campaign ownership changed. Check the linked account before syncing.", 60),
                        Ok(Update::Idle) => {
                            if link.status != "Up to date" {
                                link.last_synced = Some(
                                    jiff::ZonedDateTime::now()
                                        .strftime("%Y-%m-%d %H:%M")
                                        .to_string(),
                                );
                            }
                            ("Up to date", 3)
                        }
                        Ok(Update::Uploaded) => ("Synchronising…", 0),
                        Ok(Update::Incoming(staged)) => {
                            if !can_receive {
                                ("Synchronising…", 5)
                            } else if let Some(folder) = v.campaigns.iter().find(|c| c.id==campaign)
                                && let Some(engine) = link.engine.as_mut()
                                && engine.install_session(*staged,&v.settings.root,folder).is_ok() {
                                installed=true;
                                ("Session downloaded", 0)
                            } else {
                                ("Could not download session", 15)
                            }
                        }
                        Ok(Update::Review(review)) => {
                            link.review = Some(review);
                            ("Review server edits", 0)
                        }
                        Err(issue) => issue.status(),
                    };
                    if prior_progress != link.progress {
                        cx.notify();
                    }
                    link.status = message;
                    link.next = Instant::now() + Duration::from_secs(delay);
                } else {
                    link.status = "Check the URL, token and workspace access.";
                }
                if old != link.status { cx.notify(); }
                if installed && v.active == Some(campaign) {
                    v.load_archive(cx);
                }
            });
        })
        .detach();
    }

    fn resolve_server(&mut self, key: Uuid, cx: &mut Context<Self>) {
        let Some(campaign) = self.active else { return };
        let link = &mut self.server.current;
        if self.live.is_some()
            || !link
                .profile
                .as_ref()
                .is_some_and(|p| p.campaign == campaign && p.root == self.settings.root)
        {
            return;
        }
        let (Some(review), Some(engine)) = (link.review.as_mut(), link.engine.as_ref()) else {
            return;
        };
        if review.checking || review.key != key || !review.ready() {
            return;
        }
        review.checking = true;
        let stop = Arc::clone(&self.server.stop);
        let task = self.runtime.spawn_blocking(review.recheck(engine));
        cx.spawn(async move |this, cx| {
            let response = task.await.unwrap_or(Verification::Offline);
            let _ = this.update(cx, |v, cx| {
                if !stop.load(Ordering::Acquire) {
                    v.finish_server_review(campaign, key, response, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_server_review(
        &mut self,
        campaign: Uuid,
        key: Uuid,
        response: Verification,
        cx: &mut Context<Self>,
    ) {
        let Some(link) = self.server.publication_mut(campaign) else {
            return;
        };
        let Some(review) = link.review.as_mut().filter(|r| r.key == key && r.checking) else {
            return;
        };
        review.checking = false;
        cx.notify();
        let confirmation = match response {
            Verification::Changed => {
                link.review = None;
                link.status = "Synchronising…";
                self.error = Some(tr("The session changed. Review the latest edits.").into());
                self.poll_server(cx);
                return;
            }
            Verification::Offline => {
                self.error = Some(tr("Check the URL, token and workspace access.").into());
                return;
            }
            Verification::Current(confirmation) => confirmation,
        };
        // The user may have switched campaigns or started a recording while
        // waiting. Keep the choices without applying to a different writer.
        if self.live.is_some()
            || Some(campaign) != self.active
            || !self
                .server
                .current
                .profile
                .as_ref()
                .is_some_and(|p| p.campaign == campaign && p.root == self.settings.root)
        {
            return;
        }
        let Some(library) = self.library() else {
            return;
        };
        let (Some(mut review), Some(engine)) = (
            self.server.current.review.take(),
            self.server.current.engine.as_mut(),
        ) else {
            return;
        };
        let id = review.session();
        if review.apply(confirmation, engine, &library).is_err() {
            self.error = Some(tr("The session changed. Review the latest edits.").into());
        }
        self.refresh_sessions([id], cx);
        self.server.current.status = "Synchronising…";
        self.poll_server(cx);
    }

    fn server_comparison(&self, mut group: Div, review: &Review, cx: &Context<Self>) -> Div {
        const PAGE: usize = 8;
        let key = review.key;
        let page = review.page;
        let pages = review.changes.len().div_ceil(PAGE);
        let outstanding = review
            .changes
            .iter()
            .filter(|c| c.use_server.is_none())
            .count();
        let mut header = div()
            .flex()
            .items_center()
            .gap_2()
            .flex_wrap()
            .child(
                div()
                    .child(review.name().to_owned())
                    .font_weight(gpui::FontWeight::SEMIBOLD),
            )
            .child(label(format!("{} · {outstanding}", tr("Unresolved"))));
        if pages > 1 {
            header = header.child(label(format!("{} / {pages}", page + 1)));
            for (target, name) in [
                (page.checked_sub(1), "Previous"),
                ((page + 1 < pages).then_some(page + 1), "Next"),
            ] {
                if let Some(target) = target {
                    header = header.child(button(("review-page", target), tr(name)).on_click(
                        cx.listener(move |v, _, _, cx| {
                            if let Some(r) =
                                v.server.current.review.as_mut().filter(|r| r.key == key)
                            {
                                r.page = target;
                                cx.notify();
                            }
                        }),
                    ));
                }
            }
        }
        group = group.child(header);
        if review.structural {
            group = group.child(label(tr(
                "Session structure changed. Publishing this copy replaces the server version.",
            )).whitespace_normal().text_color(color(DANGER)))
                .child(label(format!("{} · {}    {} · {}    {} · {}    {} · {}",
                    tr("Only on server"),review.added,tr("Only on desktop"),review.removed,
                    tr("Reordered entries"),review.reordered,
                    tr("Timing, source or event changes"),review.changed_structure)).whitespace_normal());
            if let Some((local, remote)) = review.differences.get(review.difference) {
                let page = review.difference;
                let count = review.differences.len();
                let mut nav = div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(label(format!("{} / {count}", page + 1)));
                for (target, name) in [
                    (page.checked_sub(1), "Previous entry"),
                    ((page + 1 < count).then_some(page + 1), "Next entry"),
                ] {
                    if let Some(target) = target {
                        nav = nav.child(button(("compare-structure", target), tr(name)).on_click(
                            cx.listener(move |app, _, _, cx| {
                                if let Some(r) = app
                                    .server
                                    .current
                                    .review
                                    .as_mut()
                                    .filter(|r| r.key == key && !r.checking)
                                {
                                    r.difference = target;
                                    cx.notify();
                                }
                            }),
                        ));
                    }
                }
                group = group
                    .child(nav)
                    .child(label(tr("Start / duration / audio offset (ms)")).whitespace_normal())
                    .child(label(format!("{} · {local}", tr("Desktop"))).whitespace_normal())
                    .child(label(format!("{} · {remote}", tr("Server"))).whitespace_normal());
            }
            group = group.child(
                button(
                    "keep-structure",
                    tr("Keep desktop order, entries and timing"),
                )
                .when(review.keep_structure, |b| {
                    b.bg(color(ACCENT)).text_color(color(BACKGROUND))
                })
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(r) = v
                        .server
                        .current
                        .review
                        .as_mut()
                        .filter(|r| r.key == key && !r.checking)
                    {
                        r.keep_structure = !r.keep_structure;
                        cx.notify();
                    }
                })),
            );
        }
        for (index, change) in review
            .changes
            .iter()
            .enumerate()
            .skip(page * PAGE)
            .take(PAGE)
        {
            let heading = label(format!("{} · {}", change.label, tr(change.field_label()))).when(
                change.conflict,
                |l| {
                    l.text_color(color(DANGER))
                        .child(format!(" · {}", tr("Conflict")))
                },
            );
            let mut row = div().flex().flex_col().gap_1().child(heading);
            for (server, name, value) in [
                (false, "Desktop", &change.before),
                (true, "Server", &change.after),
            ] {
                let selected = change.use_server == Some(server);
                let pick = button((name, index), tr(name))
                    .when(selected, |b| {
                        b.bg(color(ACCENT))
                            .text_color(color(BACKGROUND))
                            .child(" ✓")
                    })
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(r) = v
                            .server
                            .current
                            .review
                            .as_mut()
                            .filter(|r| r.key == key && !r.checking)
                        {
                            r.select(index, server);
                            cx.notify();
                        }
                    }));
                row = row.child(
                    div()
                        .flex()
                        .gap_2()
                        .child(pick)
                        .child(div().min_w_0().whitespace_normal().child(value.clone())),
                );
            }
            group = group.child(row);
        }
        let apply = button("use-server", tr("Apply choices"))
            .text_color(color(ACCENT))
            .on_click(cx.listener(move |v, _, _, cx| v.resolve_server(key, cx)));
        let keep = button("keep-local", tr("Select all desktop values")).on_click(cx.listener(
            move |v, _, _, cx| {
                if let Some(r) = v
                    .server
                    .current
                    .review
                    .as_mut()
                    .filter(|r| r.key == key && !r.checking)
                {
                    for change in &mut r.changes {
                        change.use_server = Some(false);
                    }
                    cx.notify();
                }
            },
        ));
        let refresh =
            button("refresh-pull", tr("Recheck")).on_click(cx.listener(move |v, _, _, cx| {
                if v.server
                    .current
                    .review
                    .as_ref()
                    .is_some_and(|r| r.key == key && !r.checking)
                {
                    v.server.current.review = None;
                    v.server.current.status = "Synchronising…";
                    v.poll_server(cx);
                    cx.notify();
                }
            }));
        group.child(
            div()
                .flex()
                .gap_2()
                .flex_wrap()
                .when(review.ready(), |g| g.child(apply))
                .when(!review.changes.is_empty(), |g| g.child(keep))
                .child(refresh),
        )
    }

    fn workspace_form(&self, group: Div, cx: &Context<Self>) -> Div {
        let panel = &self.server;
        let Some(choices) = &panel.choices else {
            return group;
        };
        if !choices.workspaces.iter().any(|w| {
            self.active.map_or_else(
                || w.role == "owner" || !w.owned_campaigns.is_empty(),
                |cid| w.owns(cid),
            )
        }) {
            return group
                .child(
                    label(tr("Only workspace owners can publish campaigns.")).whitespace_normal(),
                )
                .children(choices.workspaces.iter().map(|w| label(w.name.clone())));
        }
        let Some(campaign) = self.current_campaign() else {
            return group.child(label(tr("Create or choose a campaign first.")));
        };
        let cid = campaign.id;
        let warning = label(tr(
            "Recordings can include ignored voices. Confirm everyone agrees to sharing.",
        ))
        .whitespace_normal()
        .text_color(color(DANGER));
        if let Some((_, target)) = panel.confirm.filter(|(id, _)| *id == cid)
            && let Some(destination) = choices
                .workspaces
                .iter()
                .find(|w| w.id == target && w.owns(cid))
        {
            return group
                    .child(heading(tr("Confirm campaign sharing")))
                    .child(div().whitespace_normal().child(format!("{} → {}",campaign.name,destination.name)))
                    .child(label(tr("Workspace members can read the selected sessions, including dialogue, names, tags, Foundry events, highlights and reference titles.")).whitespace_normal())
                    .child(self.scope_summary())
                    .child(label(if panel.draft.recordings && panel.draft.policy.has_audio(){tr("Transcript and audio")}else{tr("Transcript only")}).text_color(color(ACCENT)))
                    .when(panel.draft.recordings && panel.draft.policy.has_audio(),|g|g.child(warning))
                    .child(div().flex().gap_2()
                        .child(button("cancel-publish",tr("Cancel")).on_click(cx.listener(|v,_,_,cx|{v.server.confirm=None;cx.notify();})))
                        .child(button("commit-publish",tr("Publish campaign")).bg(color(ACCENT)).text_color(color(BACKGROUND))
                            .on_click(cx.listener(move|v,_,_,cx|v.select_workspace(cid,target,cx)))));
        }
        let targets = choices
            .workspaces
            .iter()
            .filter(|w| w.owns(cid))
            .enumerate()
            .map(|(i, w)| {
                let id = w.id;
                button(
                    ("publish-workspace", i),
                    format!("{} · {}", tr("Sync with"), w.name),
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.server.confirm = Some((cid, id));
                    cx.notify();
                }))
            });
        self.scope_form(
            group.child(
                div()
                    .child(campaign.name.clone())
                    .font_weight(gpui::FontWeight::SEMIBOLD),
            ),
            cx,
        )
        .children(targets)
    }

    pub(super) fn server_settings(&self, cx: &Context<Self>) -> Div {
        let panel = &self.server;
        let mut group = setting_group(tr("PWQ Server"));
        if panel.login_changed {
            return group.child(
                label(tr(LOGIN_CHANGED))
                    .whitespace_normal()
                    .text_color(color(ACCENT)),
            );
        }
        if panel.rejected() {
            return group
                .child(
                    label(tr(EXPIRED))
                        .whitespace_normal()
                        .text_color(color(ACCENT)),
                )
                .child(
                    button("expired-login", tr("Sign in"))
                        .on_click(cx.listener(|v, _, _, cx| v.sign_out_server(cx))),
                );
        }
        if panel
            .current
            .profile
            .as_ref()
            .is_some_and(|p| p.scope.paused)
            && panel.client.is_some()
        {
            group = group.child(label(tr("Sync paused")).text_color(color(ACCENT)));
        } else if !panel.current.status.is_empty() {
            group = group.child(
                label(tr(panel.current.status))
                    .whitespace_normal()
                    .text_color(color(ACCENT)),
            );
        }
        group = self.session_controls(group);
        group = self.developer_button(group, cx);
        // Keep the recovery action above publication controls and distinct
        // from removing the account, including on narrow translated layouts.
        if let Some(url) = &panel.account
            && (panel.client.is_none()
                || (panel.current.profile.is_none() && panel.choices.is_none()))
        {
            let login = Arc::clone(&panel.stop);
            let displayed = url.clone();
            return group
                .child(label(url.clone()).whitespace_normal())
                .when(!panel.busy, |g| {
                    g.child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                button("retry-login", tr("Recheck"))
                                    .bg(color(ACCENT))
                                    .text_color(color(BACKGROUND))
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.recheck_server(&displayed, &login, cx)
                                    })),
                            )
                            .child(
                                button("sign-out-account", tr("Sign out"))
                                    .on_click(cx.listener(|v, _, _, cx| v.confirm_sign_out(cx))),
                            ),
                    )
                });
        }
        if let Some(profile) = &panel.current.profile {
            let campaign = self
                .campaigns
                .iter()
                .find(|c| c.id == profile.campaign)
                .map_or("", |c| c.name.as_str());
            group = group
                .child(
                    label(format!(
                        "{} · {} · {campaign}",
                        profile.url, profile.workspace.name
                    ))
                    .whitespace_normal(),
                )
                .when_some(panel.current.last_synced.as_ref(), |g, at| {
                    g.child(label(format!("{} · {at}", tr("Last synced"))))
                })
                .when(profile.uploads_audio(), |g| {
                    g.child(label(tr("Recording uploads enabled")))
                })
                .child(
                    button("server-logout", tr("Sign out"))
                        .on_click(cx.listener(|v, _, _, cx| v.confirm_sign_out(cx))),
                );
            group = self.recovery_form(self.workspace_refresh(group, cx), cx);
            group = self.publication_list(group, cx);
            if self.active != Some(profile.campaign) && panel.client.is_some() && !panel.busy {
                if profile.root != self.settings.root || self.active.is_none() {
                    return group;
                }
                return self.workspace_form(group.child(heading(tr("Share another campaign"))), cx);
            }
            group = self.publication_settings(group, profile, cx);
            if let Some(review) = &panel.current.review {
                if review.checking {
                    return group.child(label(tr("Synchronising…")));
                }
                if self.live.is_some() {
                    return group.child(label(tr("Stop recording before reviewing edits.")));
                }
                if self.active != Some(profile.campaign) {
                    return group.child(label(tr("Open the linked campaign to review edits.")));
                }
                return self.server_comparison(group, review, cx);
            }
            return group;
        }
        if panel.busy {
            if let Some((qr, code)) = &panel.qr {
                group = group.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(connected::pairing_qr(qr))
                        .child(
                            label(code.clone())
                                .text_size(ui_px(18.))
                                .text_color(color(ACCENT)),
                        ),
                );
            }
            return group.when(panel.cancellable, |g| {
                g.child(button("cancel-login", tr("Cancel")).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.server.cancel(cx);
                        cx.notify();
                    },
                )))
            });
        }
        if let Some(url) = &panel.account {
            group = group.child(label(url.clone())).child(
                button("sign-out-account", tr("Sign out"))
                    .on_click(cx.listener(|v, _, _, cx| v.confirm_sign_out(cx))),
            );
            group = self.recovery_form(self.workspace_refresh(group, cx), cx);
            return self.workspace_form(group, cx);
        }
        let destination = panel.location.as_ref().map_or_else(
            || tr("Self-hosted").to_owned(),
            |entry| {
                if entry.name == entry.url {
                    entry.url.clone()
                } else {
                    format!("{} · {}", entry.name, entry.url)
                }
            },
        );
        let server = self.picker(
            Menu::ServerDestination,
            picker_button("server-type", destination)
                .w_full()
                .justify_between(),
            cx,
        );
        let group =
            group
                .child(setting_row(tr("Server"), server))
                .when(panel.location.is_none(), |g| {
                    g.child(setting_row(
                        tr("Server Name"),
                        input("hosted-name", &panel.server_name, tr("Optional")),
                    ))
                    .child(setting_row(
                        tr("Server URL"),
                        input("hosted-url", &panel.address, "https://quill.example.org"),
                    ))
                    .child(
                        button("save-hosted-server", tr("Save server"))
                            .on_click(cx.listener(|v, _, _, cx| v.save_destination(cx))),
                    )
                });
        if let Some(base) = panel.demo_base(cx) {
            return group.child(
                button("demo-login", tr("Sign in to Demo Instance"))
                    .bg(color(ACCENT))
                    .text_color(color(BACKGROUND))
                    .on_click(cx.listener(move |v, _, window, cx| v.start_demo(base, window, cx))),
            );
        }
        if let Some(entry) = panel
            .location
            .clone()
            .filter(|entry| entry.kind == signin::Kind::Browser)
        {
            return group.child(
                button("open-login-page", tr("Open in Browser"))
                    .bg(color(ACCENT))
                    .text_color(color(BACKGROUND))
                    .on_click(move |_, _, cx| cx.open_url(&entry.url)),
            );
        }
        let actions = div().flex().gap_2().flex_wrap().children(
            [
                ("password-login", "Sign in", Method::Password),
                ("oauth-login", "Sign in with browser", Method::Browser),
                ("qr-login", "Sign in with QR code", Method::Qr),
            ]
            .map(|(id, title, method)| {
                button(id, tr(title))
                    .when(matches!(method, Method::Password), |b| {
                        b.bg(color(ACCENT)).text_color(color(BACKGROUND))
                    })
                    .on_click(
                        cx.listener(move |v, _, window, cx| v.sign_in_server(method, window, cx)),
                    )
            }),
        );
        group
            .child(setting_row(
                tr("Username"),
                input("server-user", &panel.username, tr("Username")),
            ))
            .child(setting_row(
                tr("Password"),
                input("server-password", &panel.password, tr("Password")).on_key_down(cx.listener(
                    |v, e: &gpui::KeyDownEvent, window, cx| {
                        if e.keystroke.key == "enter" {
                            v.sign_in_server(Method::Password, window, cx);
                            cx.stop_propagation();
                        }
                    },
                )),
            ))
            .child(setting_row(
                tr("Authenticator or recovery code"),
                input("server-factor", &panel.factor, tr("Optional")).on_key_down(cx.listener(
                    |v, e: &gpui::KeyDownEvent, window, cx| {
                        if e.keystroke.key == "enter" {
                            v.sign_in_server(Method::Password, window, cx);
                            cx.stop_propagation();
                        }
                    },
                )),
            ))
            .child(actions)
            .child(
                button("device-token", tr("Load workspaces with clipboard token")).on_click(
                    cx.listener(|v, _, window, cx| v.sign_in_server(Method::Clipboard, window, cx)),
                ),
            )
    }
}

impl Panel {
    pub(super) fn client_for(&self, url: &str, stop: &Arc<AtomicBool>) -> Option<Api> {
        let api = self
            .client
            .as_ref()
            .filter(|api| api.active_for(url, &self.stop))?;
        if Arc::ptr_eq(&self.stop, stop) {
            return Some(api.clone());
        }
        let link = self.links().find(|link| {
            Arc::ptr_eq(&link.material_stop, stop)
                && link
                    .profile
                    .as_ref()
                    .is_some_and(|p| !p.scope.paused && p.url == url)
        })?;
        let mut api = api.campaign_client(stop)?;
        api.activity = Arc::clone(&link.activity);
        Some(api)
    }

    // Reading campaign materials is independent of becoming its publisher.
    pub(super) fn material_options(&self) -> &[Workspace] {
        // A linked campaign is pinned to a single workspace. The directory
        // remains available for new links and recovery, never for retargeting.
        if self.current.profile.is_some() {
            return &[];
        }
        self.choices
            .as_ref()
            .map_or(&[], |c| c.workspaces.as_slice())
    }

    pub(super) fn material_link(
        &self,
        root: &std::path::Path,
        campaign: Uuid,
        selection: Option<Uuid>,
    ) -> Option<(&str, &Workspace, Arc<AtomicBool>)> {
        if self.stop.load(Ordering::Acquire) {
            return None;
        }
        let (url, workspace, stop) = if self.current.profile.is_some() {
            let link = self.publication(campaign)?;
            let profile = link.profile.as_ref()?;
            if profile.root != root || profile.scope.paused {
                return None;
            }
            (&profile.url, &profile.workspace, &link.material_stop)
        } else {
            let choices = self.choices.as_ref()?;
            (
                &choices.url,
                choices.workspaces.iter().find(|w| {
                    Some(w.id) == selection && !w.departed_campaigns.contains(&campaign)
                })?,
                &self.stop,
            )
        };
        self.client_for(url, stop)?;
        Some((url, workspace, Arc::clone(stop)))
    }
}

#[cfg(test)]
mod account_tests {
    use super::*;
    #[test]
    fn logout_reports_remote_and_local_cleanup_independently() {
        assert_eq!(sign_out_status(true, true), "");
        assert!(sign_out_status(false, true).contains("keyring"));
        assert!(sign_out_status(true, false).contains("locally"));
        for removed in [true, false] {
            assert!(sign_out_status(removed, false).contains("server browser"));
        }
    }

    #[test]
    fn ownership_follows_the_current_campaign() -> Result<(), serde_json::Error> {
        let cid = Uuid::new_v4();
        let mut w: Workspace = serde_json::from_value(
            serde_json::json!({"id":Uuid::new_v4(),"name":"Harbour","role":"owner"}),
        )?;
        assert!(w.owns(cid));
        w.departed_campaigns.push(cid);
        assert!(!w.owns(cid));
        w.departed_campaigns.clear();
        w.campaign_roles.insert(cid, "player".to_owned());
        assert!(!w.owns(cid));
        w.owned_campaigns.push(cid);
        assert!(w.owns(cid));
        Ok(())
    }
}
