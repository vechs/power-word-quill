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
    room: Option<String>,
    opened_ms: Option<i64>,
}

impl Track {
    // Only the server reserves these names and establishes the common clock.
    // A similarly named manual upload (or an older server) is independent.
    fn microphone_label(&self) -> Option<&str> {
        let (label, suffix) = self.track.strip_prefix("pwq-mic-")?.rsplit_once('-')?;
        ((1..=24).contains(&label.len())
            && suffix.len() == 32
            && suffix.bytes().all(|b| b.is_ascii_hexdigit()))
        .then_some(label)
    }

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

    /// Display label, byte length and temporary clock group in decoder order.
    /// A zero group always means independent. Positive groups are meaningful
    /// only within this foreground handle and only count permitted rooms.
    pub fn review_tracks(&self) -> impl Iterator<Item = (&str, u64, usize)> {
        review_tracks(&self.tracks)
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
            .header(
                "Authorization",
                crate::signin::device_authorization(&self.token)?,
            )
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

fn review_tracks(tracks: &[Track]) -> impl Iterator<Item = (&str, u64, usize)> {
    let mut clocks = std::collections::HashMap::new();
    tracks.iter().map(move |track| {
        if let Some(label) = track.microphone_label() {
            let Some(clock) = track
                .room
                .as_deref()
                .zip(track.opened_ms)
                .filter(|(room, opened)| uuid(room) && *opened > 0)
            else {
                return (label, track.size, 0);
            };
            let next = clocks.len() + 1;
            let group = *clocks.entry(clock).or_insert(next);
            return (label, track.size, group);
        }
        (track.track.as_str(), track.size, 0)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switch_only_across_takes_on_the_same_confirmed_clock() {
        let room = "10000000-0000-4000-8000-000000000001";
        let other = "10000000-0000-4000-8000-000000000002";
        let take = |label: &str, room: &str, opened| Track {
            track: format!("pwq-mic-{label}-{}", "f".repeat(32)),
            size: 4096,
            upload_id: other.into(),
            room: Some(room.into()),
            opened_ms: opened,
        };
        let tracks = [
            take("Alice-A", room, Some(51)),
            take("Robin", other, Some(51)),
            take("Chris", room, Some(51)),
            take("Sky", room, Some(52)),
            take("Unknown", room, None),
            take("Invalid", "invalid", Some(51)),
            take("Unset", room, Some(0)),
            Track {
                track: "speaker".into(),
                ..take("M", room, Some(51))
            },
        ];
        let groups = review_tracks(&tracks).collect::<Vec<_>>();
        assert_eq!(groups[0], ("Alice-A", 4096, 1));
        assert_eq!(groups[2], ("Chris", 4096, 1));
        assert_eq!(
            groups.iter().map(|g| g.2).collect::<Vec<_>>(),
            [1, 2, 1, 3, 0, 0, 0, 0]
        );
    }
}
