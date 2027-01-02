//! Opt-in replication to a named workspace. All network calls and projections
//! run on a blocking worker. Only the GPUI writer may apply a reviewed pull.
use crate::{
    store::{self, Feed, Settings},
    sync_archive,
};
use quill_core::{StorageResult, archive, campaigns, storage};
use quill_sync::{Catalog, Session, digest};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use uuid::Uuid;

mod activity;
pub(crate) use activity::Activity;
mod audio;
mod fault;
pub(crate) use fault::{Fault, Startup};
pub(crate) mod developer;
#[cfg(target_os = "macos")]
pub(crate) mod keychain;
#[cfg(target_os = "linux")]
pub(crate) mod keyring;
pub(crate) mod metadata;
mod outbox;
pub(crate) mod recovery;
mod review;
pub(crate) use review::{Review, Verification};

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct Workspace {
    pub id: Uuid,
    pub name: String,
    pub role: String,
    #[serde(default)]
    pub user_id: Option<Uuid>,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub campaign_id: Option<Uuid>,
    #[serde(default)]
    pub owned_campaigns: Vec<Uuid>,
    #[serde(default)]
    pub departed_campaigns: Vec<Uuid>,
    #[serde(default)]
    pub campaign_roles: std::collections::BTreeMap<Uuid, String>,
}
impl Workspace {
    pub fn explicit_designer(&self, campaign: Uuid) -> bool {
        (self.campaign_id == Some(campaign)
            || self.owned_campaigns.contains(&campaign)
            || self.campaign_roles.contains_key(&campaign))
            && self.designer_role(campaign).is_some()
    }

    pub fn designer_role(&self, campaign: Uuid) -> Option<&'static str> {
        let role = self.campaign_roles.get(&campaign);
        if self.departed_campaigns.contains(&campaign)
            || (role.is_none() && self.campaign_id.is_some_and(|id| id != campaign))
        {
            return None;
        }
        self.owns(campaign).then_some("owner")
    }

    pub fn owns(&self, campaign: Uuid) -> bool {
        !self.departed_campaigns.contains(&campaign)
            && (self.owned_campaigns.contains(&campaign)
                || self.role == "owner" && !self.campaign_roles.contains_key(&campaign))
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Profile {
    pub url: String,
    pub workspace: Workspace,
    pub campaign: Uuid,
    pub root: PathBuf,
    pub recordings: bool,
    #[serde(default)]
    pub scope: Scope,
}

/// Opt-in applies to a single already published private document. Never
/// persist the body, credentials or access grants alongside this checkpoint.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct DocumentLink {
    pub kind: quill_design::composer::Kind,
    pub version: u64,
    pub digest: String,
}

#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Scope {
    // None preserves all-session publication for existing profiles. An empty
    // explicit set is deliberately different and never widens on restart.
    pub sessions: Option<std::collections::BTreeSet<Uuid>>,
    // An explicit selection never enables the legacy all-recordings flag.
    // Older desktops reading this profile must skip audio on downgrade.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_recordings: Option<std::collections::BTreeSet<Uuid>>,
    pub paused: bool,
    #[serde(default)]
    pub receive_sessions: bool,
    #[serde(default)]
    pub metadata: bool,
    #[serde(default)]
    pub identities: bool,
    #[serde(default)]
    pub vocabulary: bool,
    #[serde(default)]
    pub attribution: bool,
    #[serde(default)]
    pub searches: bool,
    #[serde(default)]
    pub views: bool,
    #[serde(default)]
    pub atlas: bool,
    #[serde(default)]
    pub pin_preferences: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub documents: BTreeMap<Uuid, DocumentLink>,
    pub omit_microphone: bool,
    pub omit_speaker: bool,
    pub omit_mixed: bool,
}

impl Scope {
    pub(crate) fn has_private(&self) -> bool {
        self.metadata
            || self.identities
            || self.vocabulary
            || self.attribution
            || self.searches
            || self.views
            || self.atlas
            || self.pin_preferences
    }

    fn private_enabled(&self, kind: &str) -> bool {
        match kind {
            "roster" | "actors" | "chapters" | "references" => self.metadata,
            "identities" => self.identities,
            "vocabulary" => self.vocabulary,
            "attribution" => self.attribution,
            "searches" => self.searches,
            "views" => self.views,
            "atlas" => self.atlas,
            "pins" => self.pin_preferences,
            _ => false,
        }
    }

    pub fn includes(&self, session: Uuid) -> bool {
        self.sessions
            .as_ref()
            .is_none_or(|ids| ids.contains(&session))
    }

    pub fn has_audio(&self) -> bool {
        (!self.omit_microphone || !self.omit_speaker || !self.omit_mixed)
            && self.selected_recordings.as_ref().map_or_else(
                || self.sessions.as_ref().is_none_or(|ids| !ids.is_empty()),
                |ids| ids.iter().any(|&id| self.includes(id)),
            )
    }

    pub fn track(&self, name: &str) -> bool {
        match name {
            "microphone" => !self.omit_microphone,
            "speaker" => !self.omit_speaker,
            "mixed" => !self.omit_mixed,
            _ => false,
        }
    }
}

impl Profile {
    pub fn audio_enabled(&self) -> bool {
        self.recordings || self.scope.selected_recordings.is_some()
    }

    pub fn uploads_audio(&self) -> bool {
        self.audio_enabled() && self.scope.has_audio()
    }

    pub fn shares_recording(&self, session: Uuid) -> bool {
        self.scope.includes(session)
            && self
                .scope
                .selected_recordings
                .as_ref()
                .map_or(self.recordings, |allowed| allowed.contains(&session))
    }

    pub fn apply_choices(&mut self, policy: &Scope, enabled: bool) {
        self.scope = policy.clone();
        if !enabled {
            self.scope.selected_recordings = None;
        }
        self.recordings = enabled && self.scope.selected_recordings.is_none();
    }

    fn directory(&self) -> StorageResult<PathBuf> {
        let mut directory = Settings::path()?
            .with_file_name("server-sync")
            .join(digest(self.url.as_bytes()));
        // Earlier profiles lack account IDs. Keep their existing checkpoints
        // for those links only. New accounts never reuse another user's queue.
        if let Some(account) = self.workspace.user_id {
            directory = directory.join("accounts").join(account.to_string());
        }
        Ok(directory
            .join(self.workspace.id.to_string())
            .join(self.campaign.to_string()))
    }
}

pub(crate) fn config_file() -> StorageResult<PathBuf> {
    Ok(Settings::path()?.with_file_name("server.json"))
}

pub(crate) use quill_sync::signin::origin;
pub(crate) const SERVER_ACCOUNT: &str = "PWQ Server";

fn valid_device_token(bytes: &[u8]) -> bool {
    bytes.len() == 64 && bytes.iter().all(u8::is_ascii_hexdigit)
}

// GPUI looks up interactive credentials by service alone. Never use an
// unrelated account's password for either a server request or revocation.
pub(crate) fn saved_token(
    (account, mut bytes): (String, Vec<u8>),
) -> Option<zeroize::Zeroizing<String>> {
    use zeroize::Zeroize;
    if account != SERVER_ACCOUNT || !valid_device_token(&bytes) {
        bytes.zeroize();
        return None;
    }
    String::from_utf8(bytes).ok().map(zeroize::Zeroizing::new)
}

pub(crate) fn credential(url: &str) -> String {
    format!("powerwordquill://server/{}", digest(url.as_bytes()))
}

// Clones share the in-memory device credential and its revocation flag. Do
// not derive Debug or Serialize, or make another keyring request per view.
#[derive(Clone)]
pub(crate) struct Api {
    pub(crate) activity: Arc<Activity>,
    agent: ureq::Agent,
    url: String,
    token: Arc<zeroize::Zeroizing<String>>,
    rejected: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    publication_stop: Arc<AtomicBool>,
}

fn invalid() -> io::Error {
    io::Error::other("Sync unavailable")
}

impl Api {
    pub fn new(url: &str, token: String, stop: Arc<AtomicBool>) -> Option<Self> {
        Self::from_token(url, zeroize::Zeroizing::new(token), stop)
    }

    pub(crate) fn from_token(
        url: &str,
        token: zeroize::Zeroizing<String>,
        stop: Arc<AtomicBool>,
    ) -> Option<Self> {
        // Reject unrelated clipboard text before sending anything to this origin.
        if !valid_device_token(token.as_bytes()) {
            return None;
        }
        Some(Self {
            url: origin(url)?,
            token: Arc::new(token),
            rejected: Arc::default(),
            stop,
            publication_stop: Arc::default(),
            activity: Arc::default(),
            agent: ureq::Agent::config_builder()
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(45)))
                .build()
                .new_agent(),
        })
    }

    pub(crate) fn campaign_client(&self, stop: &Arc<AtomicBool>) -> Option<Self> {
        let mut scoped = self.clone();
        scoped.publication_stop = Arc::clone(stop);
        scoped.check_active().ok().map(|()| scoped)
    }

    pub(crate) fn active_for(&self, url: &str, stop: &Arc<AtomicBool>) -> bool {
        !self.rejected()
            && self.url == url
            && Arc::ptr_eq(&self.stop, stop)
            && !stop.load(Ordering::Acquire)
    }

    pub(crate) fn connected_origin(&self) -> Option<&str> {
        self.check_active().ok().map(|()| self.url.as_str())
    }

    pub(crate) fn rejected(&self) -> bool {
        self.rejected.load(Ordering::Acquire)
    }

    // A workspace denial or a network outage says nothing about this login.
    // A 401 from our own origin ends retries across all copies of this client.
    fn observe_error(&self, error: &ureq::Error) {
        if matches!(error, ureq::Error::StatusCode(401)) {
            self.rejected.store(true, Ordering::Release);
        }
    }

    pub(crate) fn credential_bytes(&self) -> &[u8] {
        self.token.as_bytes()
    }

    pub(crate) fn revoke(&self) -> io::Result<()> {
        quill_sync::signin::logout(&self.url, &self.token)
    }

    fn check_active(&self) -> io::Result<()> {
        if self.rejected()
            || self.stop.load(Ordering::Acquire)
            || self.publication_stop.load(Ordering::Acquire)
        {
            return Err(invalid());
        }
        Ok(())
    }

    fn request(&self, path: &str) -> io::Result<String> {
        self.check_active()?;
        Ok(format!("{}/api/v1/{path}", self.url))
    }

    fn bearer(&self) -> io::Result<ureq::http::HeaderValue> {
        quill_sync::signin::device_authorization(&self.token)
    }

    fn decode<T: DeserializeOwned>(response: ureq::http::Response<ureq::Body>) -> StorageResult<T> {
        Ok(serde_json::from_slice(&Self::payload(response)?)?)
    }

    fn payload(mut response: ureq::http::Response<ureq::Body>) -> StorageResult<Vec<u8>> {
        if !response.status().is_success() {
            return Err(invalid().into());
        }
        quill_sync::compatibility::check(response.headers())?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_to_vec()?;
        Ok(bytes)
    }

    pub(crate) fn get<T: DeserializeOwned>(&self, path: &str) -> StorageResult<T> {
        Ok(serde_json::from_slice(&self.get_payload(path)?)?)
    }

    // Keep the typed reason for a sync refusal. ureq normally discards
    // headers when mapping a failed response to a status code.
    fn checked_response(
        &self,
        response: ureq::http::Response<ureq::Body>,
    ) -> StorageResult<ureq::http::Response<ureq::Body>> {
        let status = response.status();
        if status == 403
            && response
                .headers()
                .get("pwq-sync-denied")
                .is_some_and(|h| h == "credential")
        {
            return Err(fault::CredentialDenied.into());
        }
        if status.is_client_error() || status.is_server_error() {
            let error = ureq::Error::StatusCode(status.as_u16());
            self.observe_error(&error);
            return Err(error.into());
        }
        Ok(response)
    }

    fn get_payload(&self, path: &str) -> StorageResult<Vec<u8>> {
        // Keep idle revision and upload offset polling visually quiet.
        let _read = (!path.contains("/catalog?revisions=") && !path.contains("/uploads/"))
            .then(|| self.activity.download());
        let response = self
            .agent
            .get(self.request(path)?)
            .header("Authorization", self.bearer()?)
            .config()
            .http_status_as_error(false)
            .build()
            .call()?;
        Self::payload(self.checked_response(response)?)
    }

    pub(crate) fn intelligence(
        &self,
        workspace: Uuid,
        campaign: Uuid,
        session: Uuid,
        command: &quill_sync::intelligence::Command,
    ) -> io::Result<quill_sync::intelligence::History> {
        self.check_active()?;
        let history = command
            .execute(
                &self.agent,
                &self.url,
                &self.token,
                workspace,
                campaign,
                session,
            )
            .inspect_err(|error| {
                if error.kind() == io::ErrorKind::PermissionDenied {
                    self.rejected.store(true, Ordering::Release);
                }
            })?;
        self.check_active()?;
        Ok(history)
    }

    pub fn workspaces(&self) -> StorageResult<Vec<Workspace>> {
        self.get("workspaces")
    }

    pub(crate) fn put(&self, path: &str, data: &Value) -> StorageResult<u64> {
        Ok(self.put_json::<Committed>(path, data)?.version)
    }

    pub(crate) fn put_json<T: DeserializeOwned>(
        &self,
        path: &str,
        data: &Value,
    ) -> StorageResult<T> {
        let _write = self.activity.upload();
        let payload = serde_json::to_vec(data)?;
        if payload.len() > 64 * 1024 * 1024 {
            return Err(invalid().into());
        }
        let request = self
            .agent
            .put(self.request(path)?)
            .header("Authorization", self.bearer()?)
            .header("Content-Type", "application/json")
            .config()
            .http_status_as_error(false)
            .build();
        self.check_active()?;
        Self::decode(self.checked_response(request.send(&payload)?)?)
    }

    pub(crate) fn post_json<T: DeserializeOwned>(
        &self,
        path: &str,
        data: &Value,
    ) -> StorageResult<T> {
        self.send_json(path, data, 2048)
    }

    pub(crate) fn send_json<T: DeserializeOwned>(
        &self,
        path: &str,
        data: &Value,
        max_bytes: usize,
    ) -> StorageResult<T> {
        let _write = self.activity.upload();
        let payload = serde_json::to_vec(data)?;
        if payload.len() > max_bytes {
            return Err(invalid().into());
        }
        let request = self
            .agent
            .post(self.request(path)?)
            .header("Authorization", self.bearer()?)
            .header("Content-Type", "application/json");
        self.check_active()?;
        let response = request
            .send(&payload)
            .inspect_err(|e| self.observe_error(e))?;
        Self::decode(response)
    }

    pub(crate) fn remove_material(&self, path: &str) -> StorageResult<()> {
        let _write = self.activity.upload();
        let response = self
            .agent
            .delete(self.request(path)?)
            .header("Authorization", self.bearer()?)
            .call()
            .inspect_err(|e| self.observe_error(e))?;
        if response.status() != ureq::http::StatusCode::NO_CONTENT {
            return Err(invalid().into());
        }
        Ok(())
    }

    pub(crate) fn wizard_artwork(&self, path: &str, png: &[u8]) -> StorageResult<Value> {
        let _write = self.activity.upload();
        let request = self
            .agent
            .put(self.request(path)?)
            .header("Authorization", self.bearer()?)
            .header("Content-Type", "image/png");
        self.check_active()?;
        let response = request.send(png).inspect_err(|e| self.observe_error(e))?;
        Self::decode(response)
    }
    pub(crate) fn wizard(&self, path: &str, method: &str, body: &Value) -> StorageResult<Value> {
        match method {
            "GET" => self.get(path),
            "POST" if path.ends_with("/wizard/catalogue") => {
                let grant = self.send_json(path, body, 64 * 1024)?;
                self.check_active()?;
                Ok(quill_sync::WizardSession::catalogue(&self.url, body, grant))
            }
            "POST" => self.send_json(path, body, 64 * 1024),
            "PUT" => self.put_json(path, body),
            "DELETE" => self.delete_json(path),
            _ => Err(invalid().into()),
        }
    }
    fn delete(&self, path: &str) -> StorageResult<u64> {
        Ok(self.delete_json::<Committed>(path)?.version)
    }
    fn delete_json<T: DeserializeOwned>(&self, path: &str) -> StorageResult<T> {
        let _write = self.activity.upload();
        let request = self
            .agent
            .delete(self.request(path)?)
            .header("Authorization", self.bearer()?);
        self.check_active()?;
        let response = request.call().inspect_err(|e| self.observe_error(e))?;
        Self::decode(response)
    }
}

#[derive(Deserialize)]
struct Committed {
    version: u64,
}

#[derive(Deserialize)]
struct Remote {
    version: u64,
    campaign_id: Uuid,
    id: Uuid,
    lines: Vec<Value>,
}

#[derive(Default, Serialize, Deserialize)]
struct Head {
    version: u64,
    revision: String,
    // Only the metadata included in a publication. Archive stamps can also
    // change when a desktop-only note is edited.
    #[serde(default)]
    public_summary: String,
    deleted: bool,
}

// Per-session, outside the archive. Persist only fingerprints and operation
// identities. The authoritative desktop journal itself is the offline queue.
#[derive(Default, Serialize, Deserialize)]
struct Baseline {
    rows: Vec<review::Row>,
    pending: Option<(String, Uuid)>,
}

fn stamp(value: &impl Serialize) -> StorageResult<String> {
    Ok(digest(&serde_json::to_vec(value)?))
}

fn splice(previous: &[review::Row], current: &[review::Row]) -> (usize, usize) {
    let prefix = previous
        .iter()
        .zip(current)
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = previous[prefix..]
        .iter()
        .rev()
        .zip(current[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    (prefix, suffix)
}

// Older servers ignore the revisions query and return a full catalog.
// Read the common fields and retain the campaign filter for both formats.
#[derive(Deserialize)]
struct Revisions {
    sessions: Vec<PublishedRevision>,
}

#[derive(Deserialize)]
struct PublishedRevision {
    id: String,
    campaign_id: String,
    revision: String,
}

impl Revisions {
    fn versions(&self, campaign: &str) -> StorageResult<HashMap<&str, u64>> {
        let mut versions = HashMap::new();
        for entry in self.sessions.iter().filter(|s| s.campaign_id == campaign) {
            let version = entry.revision.parse::<u64>()?;
            if version == 0
                || !entry.id.split_once('/').is_some_and(|(cid, sid)| {
                    cid == campaign && Uuid::parse_str(sid).is_ok_and(|id| !id.is_nil())
                })
                || versions.insert(entry.id.as_str(), version).is_some()
            {
                return Err(invalid().into());
            }
        }
        Ok(versions)
    }
}

pub(crate) struct Engine {
    profile: Profile,
    api: Api,
    source: Arc<dyn quill_sync::Library>,
    live: Arc<Mutex<Option<(Uuid, Uuid)>>>,
    heads: BTreeMap<Uuid, Head>,
    verified_account: bool,
    metadata_checked: Option<(std::time::Instant, metadata::Report)>,
    metadata_denials: metadata::Denials,
    transient: HashMap<String, String>,
    dir: PathBuf,
    workspace: String,
}

pub(crate) enum Update {
    Idle,
    Missing,
    AccountMismatch,
    MetadataReview,
    Partial,
    AudioConflict,
    Uploaded,
    Incoming(Box<recovery::Incoming>),
    Audio(&'static str, u64, u64),
    Review(Box<Review>),
}

fn read_checkpoint(dir: &Path) -> Result<BTreeMap<Uuid, Head>, Startup> {
    let file = match std::fs::File::open(dir.join("heads.json")) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(_) => return Err(Startup::Storage),
    };
    serde_json::from_reader(io::BufReader::new(file)).map_err(|e| {
        if e.is_io() {
            Startup::Storage
        } else {
            Startup::Checkpoint
        }
    })
}

impl Engine {
    pub fn new(profile: Profile, api: Api) -> Result<Self, Startup> {
        if profile.url != api.url || !profile.workspace.owns(profile.campaign) {
            return Err(Startup::Identity);
        }
        let dir = profile.directory().map_err(|_| Startup::Storage)?;
        let heads = read_checkpoint(&dir)?;
        let live = Arc::new(Mutex::new(None));
        let source = sync_archive::scoped_library(
            profile.root.clone(),
            Arc::clone(&live),
            Some(profile.campaign),
        );
        let workspace = format!("workspaces/{}", profile.workspace.id);
        Ok(Self {
            profile,
            api,
            source,
            live,
            heads,
            verified_account: false,
            metadata_checked: None,
            metadata_denials: Default::default(),
            transient: HashMap::new(),
            dir,
            workspace,
        })
    }

    pub fn apply_scope(&mut self, profile: &Profile, publication_stop: Arc<AtomicBool>) {
        if !Arc::ptr_eq(&self.api.publication_stop, &publication_stop) {
            self.retry_now();
        }
        self.profile.recordings = profile.recordings;
        self.profile.scope = profile.scope.clone();
        self.api.publication_stop = publication_stop;
    }

    pub(crate) fn retry_now(&mut self) {
        self.metadata_denials = Default::default();
        self.verified_account = false;
        self.metadata_checked = None;
    }

    pub(crate) fn sync(
        &mut self,
        live: Option<(Uuid, Uuid)>,
        allow_pull: bool,
    ) -> Result<Update, Fault> {
        self.cycle(live, allow_pull).map_err(|error| {
            // Recheck account and ownership before resuming a failed write.
            self.verified_account = false;
            Fault::classify(error.as_ref())
        })
    }

    pub(crate) fn blocked(&self) -> &[(&'static str, Fault)] {
        self.metadata_checked
            .as_ref()
            .map_or(&[], |(_, report)| &report.blocked)
    }

    pub fn observe(&mut self, activity: &Arc<Activity>) {
        self.api.activity = Arc::clone(activity);
    }

    pub fn scope_changed(&self) -> bool {
        self.api.publication_stop.load(Ordering::Acquire)
    }

    fn owner_matches(&self) -> StorageResult<bool> {
        let expected = &self.profile.workspace;
        Ok(self.api.workspaces()?.iter().any(|current| {
            current.id == expected.id
                && current.owns(self.profile.campaign)
                && expected.user_id.map_or_else(
                    || !expected.username.is_empty() && expected.username == current.username,
                    |owner| !owner.is_nil() && Some(owner) == current.user_id,
                )
        }))
    }

    pub fn cycle(&mut self, live: Option<(Uuid, Uuid)>, allow_pull: bool) -> StorageResult<Update> {
        if self.profile.scope.paused {
            return Ok(Update::Idle);
        }
        if !self.verified_account {
            if !self.owner_matches()? {
                return Ok(Update::AccountMismatch);
            }
            self.verified_account = true;
        }
        *self.live.lock().map_err(|_| invalid())? = live;
        let campaign = self.profile.campaign;
        let folder = campaigns::load(&self.profile.root)?
            .into_iter()
            .find(|c| c.id == campaign)
            .ok_or_else(invalid)?;
        let storage = store::Library {
            folder: self.profile.root.join(&folder.name).join(".callnotes"),
        };
        let mut local = self.source.catalog()?;
        let cid = campaign.to_string();
        local.sessions.retain(|s| {
            s.campaign_id == cid
                && s.id
                    .split_once('/')
                    .and_then(|(_, sid)| Uuid::parse_str(sid).ok())
                    .is_some_and(|id| self.profile.scope.includes(id))
        });
        local.references.retain(|r| r.campaign_id == cid);
        let remote: Revisions = self
            .api
            .get(&format!("{}/catalog?revisions={campaign}", self.workspace))?;
        let versions = remote.versions(&cid)?;
        let mut sessions = BTreeMap::new();
        for session in &local.sessions {
            let sid = Uuid::parse_str(session.id.split_once('/').ok_or_else(invalid)?.1)?;
            sessions.insert(sid, session);
        }
        // A disconnected drive or missing directory must never delete a library.
        // Only mirror a positive Bin marker for our own acknowledged publications.
        for (&sid, head) in &self.heads {
            if !head.deleted
                && self.profile.scope.includes(sid)
                && !sessions.contains_key(&sid)
                && archive::package(&storage.folder.join("Bin"), sid).is_dir()
            {
                let path = format!(
                    "{}/sessions/{campaign}/{sid}?base={}",
                    self.workspace, head.version
                );
                let version = self.api.delete(&path)?;
                self.checkpoint(
                    sid,
                    Head {
                        version,
                        deleted: true,
                        ..Default::default()
                    },
                    &Baseline::default(),
                )?;
                return Ok(Update::Uploaded);
            }
        }
        let mut missing = false;
        let refs = stamp(&local.references)?;
        for session in &local.sessions {
            let sid = Uuid::parse_str(session.id.split_once('/').ok_or_else(invalid)?.1)?;
            let revision = stamp(&(session, &refs))?;
            let known = self.heads.get(&sid);
            let base = known.map_or(0, |h| h.version);
            let version = versions.get(session.id.as_str()).copied();
            // A remotely deleted or newly restricted session must not reappear
            // due to an unrelated local edit or a changed network address.
            if version.is_none() && known.is_some_and(|h| !h.deleted) {
                missing = true;
                continue;
            }
            if known.is_some_and(|h| h.revision == revision) && version == Some(base) {
                continue;
            }
            let path = self.dir.join(format!("{sid}.json"));
            let stored = store::read::<Baseline>(&path)?;
            let have_baseline = stored.is_some();
            let mut baseline = stored.unwrap_or_default();
            let snapshot = review::Snapshot::read(&storage, sid, session)?;
            let rows = review::rows(&snapshot.lines)?;
            if version.is_some_and(|v| v != base) {
                let remote: Remote = self
                    .api
                    .get(&format!("{}/sessions/{campaign}/{sid}", self.workspace))?;
                if remote.id != sid
                    || remote.campaign_id != campaign
                    || Some(remote.version) != version
                {
                    return Err(invalid().into());
                }
                let original = review::rows(&remote.lines)?;
                if original != rows {
                    let proposal = Review::new(snapshot, &remote, &baseline.rows)?;
                    if !proposal.changes.is_empty() || proposal.structural {
                        return Ok(Update::Review(Box::new(proposal)));
                    }
                }
                // Lost acknowledgement or changes already merged locally.
                self.acknowledge(sid, remote.version, original)?;
                return Ok(Update::Uploaded);
            }
            let public_summary = stamp(&(
                campaign,
                &session.campaign,
                sid,
                &session.name,
                snapshot.start(),
                session.live,
                &refs,
            ))?;
            let accepted = known.is_some_and(|h| h.revision.is_empty() && !h.deleted);
            if version == Some(base)
                && have_baseline
                && (accepted
                    || known.is_some_and(|h| !h.deleted && h.public_summary == public_summary))
                && baseline.pending.is_none()
                && rows == baseline.rows
            {
                // A private edit can change the archive stamp without changing
                // a single public field. Also map newly accepted server edits
                // to their existing version instead of sending them back.
                snapshot.verify(&storage)?;
                self.checkpoint(
                    sid,
                    Head {
                        version: base,
                        revision,
                        public_summary,
                        deleted: false,
                    },
                    &baseline,
                )?;
                if accepted {
                    return Ok(Update::Uploaded);
                }
                continue;
            }
            let (prefix, suffix) = splice(&baseline.rows, &rows);
            let mut payload = json!({
                "campaign_id":campaign,"campaign":session.campaign,"id":sid,
                "name":session.name,"session_start":snapshot.start(),"live":session.live,"revision":revision,"base":base,
                "lines":snapshot.lines[prefix..rows.len()-suffix],"references":local.references
            });
            if prefix + suffix != 0 {
                payload["prefix"] = json!(prefix);
                payload["suffix"] = json!(suffix);
            }
            let hash = stamp(&payload)?;
            let operation = baseline
                .pending
                .as_ref()
                .filter(|(h, _)| *h == hash)
                .map_or_else(Uuid::new_v4, |(_, id)| *id);
            baseline.pending = Some((hash, operation));
            store::write(&path, &baseline)?;
            payload["operation_id"] = json!(operation);
            snapshot.verify(&storage)?;
            let version = self
                .api
                .put(&format!("{}/publish", self.workspace), &payload)?;
            self.checkpoint(
                sid,
                Head {
                    version,
                    revision,
                    public_summary,
                    deleted: false,
                },
                &Baseline {
                    rows,
                    pending: None,
                },
            )?;
            return Ok(Update::Uploaded);
        }
        if allow_pull
            && self.profile.scope.receive_sessions
            && live.is_none()
            && let Some(staged) = self.incoming(&storage.folder, &remote, &sessions)?
        {
            return Ok(Update::Incoming(Box::new(staged)));
        }
        if self.profile.uploads_audio()
            && let update = audio::step(self, &storage, &sessions, &versions)?
            && !matches!(update, Update::Idle)
        {
            return Ok(update);
        }
        if live.is_none()
            && self.profile.scope.has_private()
            && self
                .metadata_checked
                .as_ref()
                .is_none_or(|(t, report)| t.elapsed() >= report.poll_interval())
        {
            // An owner can start with writing before publishing a transcript.
            // A local-only campaign has no remote resource namespace yet.
            let exists = !versions.is_empty()
                || self
                    .api
                    .get::<Vec<Value>>(&format!("{}/campaigns", self.workspace))?
                    .iter()
                    .any(|row| row["id"] == cid);
            let report = if exists {
                self.replicate_metadata(&folder, &storage)?
            } else {
                metadata::Report::default()
            };
            self.metadata_checked = Some((std::time::Instant::now(), report));
        }
        // Idle transcript polls must not clear a metadata warning or mark
        // the campaign up to date before the next actual metadata check.
        if let Some((_, report)) = &self.metadata_checked {
            if report.review {
                return Ok(Update::MetadataReview);
            }
            if !report.blocked.is_empty() {
                return Ok(Update::Partial);
            }
        }
        Ok(if missing {
            Update::Missing
        } else {
            Update::Idle
        })
    }

    fn acknowledge(
        &mut self,
        sid: Uuid,
        version: u64,
        rows: Vec<review::Row>,
    ) -> StorageResult<()> {
        self.checkpoint(
            sid,
            Head {
                version,
                ..Default::default()
            },
            &Baseline {
                rows,
                pending: None,
            },
        )
    }

    fn checkpoint(&mut self, sid: Uuid, head: Head, baseline: &Baseline) -> StorageResult<()> {
        store::write(&self.dir.join(format!("{sid}.json")), baseline)?;
        self.heads.insert(sid, head);
        store::write(&self.dir.join("heads.json"), &self.heads)
    }
}

#[cfg(test)]
mod tests;
