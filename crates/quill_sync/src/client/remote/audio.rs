//! On-demand, foreground-only server playback. The reader issues a revocable
//! session handle. A separate decoder thread does all media I/O.
use super::*;
use std::sync::Weak;

const BLOCK: u64 = 256 * 1024;

#[derive(Deserialize)]
struct Track {
    track: String,
    size: u64,
    upload_id: String,
}

impl Track {
    fn valid(&self) -> bool {
        (1..=80).contains(&self.track.len())
            && self
                .track
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            && (1..=64 << 30).contains(&self.size)
            && uuid(&self.upload_id)
    }
}

pub(crate) struct Request {
    account: String,
    session: String,
    reply: mpsc::Sender<Recordings>,
}

/// Volatile access to immutable recordings of one selected server session.
/// The handle stops working on suspension, session switch or sign-out.
pub struct Recordings {
    scope: Weak<()>,
    http: ureq::Agent,
    origin: String,
    token: String,
    path: String,
    allowed: Option<Vec<String>>,
    tracks: Vec<Track>,
}

impl std::fmt::Debug for Recordings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recordings").finish_non_exhaustive()
    }
}

impl ClientState {
    /// The selected, completed session eligible for a server recording lookup.
    pub fn recorded_session(&self) -> Option<&str> {
        if self
            .access
            .as_ref()
            .is_some_and(|a| !a.audio || a.tracks.as_ref().is_some_and(Vec::is_empty))
        {
            return None;
        }
        self.completed_session()
    }

    pub(super) fn completed_session(&self) -> Option<&str> {
        if !self.paired
            || self.status != Status::Connected
            || self.loading
            || self.account_id.is_empty()
        {
            return None;
        }
        let id = self.session.as_deref()?;
        let (cid, sid) = id.split_once('/')?;
        let catalog = self.catalog.as_ref()?;
        (uuid(cid)
            && uuid(sid)
            && catalog.id == self.workspace.as_ref()?.id
            && catalog
                .sessions
                .iter()
                .any(|s| s.id == id && s.campaign_id == cid && !s.live))
        .then_some(id)
    }
}

impl Remote {
    pub(super) fn authorise_playback(&mut self, request: &Request) {
        let Some(account) = &self.account else { return };
        if !self.reader.network.active
            || self.reader.ui.account_id != request.account
            || account.scope() != request.account
            || self.reader.ui.recorded_session() != Some(request.session.as_str())
        {
            return;
        }
        let scope = Arc::new(());
        let handle = Recordings {
            scope: Arc::downgrade(&scope),
            http: self.http.clone(),
            origin: account.origin.clone(),
            token: account.token.clone(),
            path: format!(
                "workspaces/{}/sessions/{}/audio",
                account.workspace.id, request.session
            ),
            allowed: self
                .reader
                .ui
                .access
                .as_ref()
                .and_then(|a| a.tracks.clone()),
            tracks: vec![],
        };
        if request.reply.send(handle).is_ok() {
            self.playback = Some(scope);
        }
    }
}

impl Client {
    /// Fetch the selected session's recording list on a background thread.
    /// # Errors
    /// Fails on a stale selection, missing access or an invalid server response.
    pub fn recordings(&self, account: String, session: String) -> io::Result<Recordings> {
        let (reply, rx) = mpsc::channel();
        self.actions
            .send(Action::Audio(Request {
                account,
                session,
                reply,
            }))
            .map_err(|_| invalid())?;
        let mut media = rx
            .recv_timeout(Duration::from_secs(10))
            .map_err(|_| invalid())?;
        media.load()?;
        Ok(media)
    }
}

impl Recordings {
    fn load(&mut self) -> io::Result<()> {
        self.check()?;
        self.tracks = fetch(&self.http, &self.origin, &self.token, &self.path)?;
        if let Some(allowed) = &self.allowed {
            self.tracks.retain(|track| allowed.contains(&track.track));
        }
        if !self.tracks.iter().all(Track::valid) {
            return Err(invalid());
        }
        self.check()
    }

    /// Track names and byte lengths, in playback index order.
    pub fn tracks(&self) -> impl Iterator<Item = (&str, u64)> {
        self.tracks.iter().map(|t| (t.track.as_str(), t.size))
    }

    /// Check even before using buffered audio. Server authorisation is checked
    /// again by each authenticated range request.
    pub fn active(&self) -> bool {
        self.scope.strong_count() > 0
    }

    fn check(&self) -> io::Result<()> {
        if self.active() {
            Ok(())
        } else {
            Err(io::ErrorKind::PermissionDenied.into())
        }
    }

    /// Read one bounded block from an arbitrary byte offset on a decoder thread.
    /// # Errors
    /// Fails after revocation, on invalid ranges or if the recording changed.
    pub fn read_at(&self, index: usize, offset: u64) -> io::Result<Vec<u8>> {
        self.check()?;
        let track = self
            .tracks
            .get(index)
            .filter(|t| offset < t.size)
            .ok_or_else(invalid)?;
        let end = (offset + BLOCK).min(track.size) - 1;
        let len = end - offset + 1;
        let etag = format!("\"{}\"", track.upload_id);
        let range = format!("bytes {offset}-{end}/{}", track.size);
        let mut response = self
            .http
            .get(format!(
                "{}/api/v1/{}/{}",
                self.origin, self.path, track.track
            ))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Range", format!("bytes={offset}-{end}"))
            .header("If-Match", &etag)
            .call()
            .map_err(|_| invalid())?;
        if response.status() != 206
            || response
                .headers()
                .get("etag")
                .is_none_or(|v| v != etag.as_str())
            || response
                .headers()
                .get("content-range")
                .is_none_or(|v| v != range.as_str())
        {
            return Err(invalid());
        }
        let block = response
            .body_mut()
            .with_config()
            .limit(len)
            .read_to_vec()
            .map_err(|_| invalid())?;
        self.check()?;
        if block.len() as u64 != len {
            return Err(invalid());
        }
        Ok(block)
    }
}
