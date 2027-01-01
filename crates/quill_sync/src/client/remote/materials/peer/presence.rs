//! A single, explicit review count for the foreground Android reader. Pulses
//! and leaves use the same authenticated worker, in order, outside the cache,
//! edits and normal material refreshes. Nothing is sent by opening a review.
use super::*;
use std::sync::Weak;

const INTERVAL: Duration = Duration::from_secs(15);

/// Volatile number of other participants. Drop the handle to leave.
pub struct ReviewCount {
    id: Uuid,
    actions: mpsc::Sender<Action>,
    _open: Arc<()>,
    rx: mpsc::Receiver<u64>,
    latest: Option<u64>,
}

private_debug!(ReviewCount);

/// A snapshot of the opt-in count. No participant identities are requested.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Count {
    /// Waiting for the first acknowledgement.
    Joining,
    /// Other people reviewing this document, excluding this user.
    Others(u64),
    /// The review is no longer available. Rejoining requires a fresh opt-in.
    Ended,
}

impl ReviewCount {
    /// Poll the most recent count without waiting for the server.
    pub fn poll(&mut self) -> Count {
        loop {
            match self.rx.try_recv() {
                Ok(n) => self.latest = Some(n),
                Err(mpsc::TryRecvError::Empty) => {
                    return self.latest.map_or(Count::Joining, Count::Others);
                }
                Err(mpsc::TryRecvError::Disconnected) => return Count::Ended,
            }
        }
    }
}

impl Drop for ReviewCount {
    fn drop(&mut self) {
        let _ = self.actions.send(Action::LeaveReview(self.id));
    }
}

pub(crate) struct Lease {
    anchor: Anchor,
    id: Uuid,
    open: Weak<()>,
    updates: mpsc::Sender<u64>,
    next: Instant,
}

impl Anchor {
    /// Only shared entries support a count, never the author's private copy.
    pub fn allows_count(&self, state: &ClientState) -> bool {
        self.current(state)
            .is_some_and(|item| match item.visibility.as_str() {
                "campaign" | "selected" => true,
                "gm" => self.role == "owner",
                _ => false,
            })
    }
}

impl Client {
    /// Join the author or contributors reviewing this exact publication.
    /// Returns nothing if the review is private, offline or no longer visible.
    pub fn join_review(&self, anchor: &Anchor) -> Option<ReviewCount> {
        if !anchor.allows_count(&self.state()) {
            return None;
        }
        let id = Uuid::new_v4();
        let open = Arc::new(());
        let (updates, rx) = mpsc::channel();
        self.actions
            .send(Action::JoinReview(Box::new(Lease {
                anchor: anchor.clone(),
                id,
                open: Arc::downgrade(&open),
                updates,
                next: Instant::now(),
            })))
            .ok()?;
        Some(ReviewCount {
            id,
            actions: self.actions.clone(),
            _open: open,
            rx,
            latest: None,
        })
    }
}

impl Lease {
    fn request(&self, account: &Account, http: &ureq::Agent, active: bool) -> io::Result<Value> {
        let a = &self.anchor;
        if account.scope() != a.account {
            return Err(invalid());
        }
        let path = format!(
            "campaigns/{}/materials/{}/review/presence",
            a.campaign, a.id
        );
        let body = json!({"base":a.base,"lease":self.id,"active":active});
        account.send_material(http, &path, &body, Some(Duration::from_secs(3)))
    }
}

impl Remote {
    pub(in crate::client::remote) fn join_review(&mut self, lease: Box<Lease>) -> io::Result<()> {
        if !self.reader.network.active
            || lease.open.upgrade().is_none()
            || !lease.anchor.allows_count(&self.reader.ui)
        {
            return Ok(());
        }
        self.stop_review(None);
        self.review = Some(lease);
        self.renew_review(Instant::now())
    }

    pub(in crate::client::remote) fn stop_review(&mut self, id: Option<Uuid>) {
        if self
            .review
            .as_ref()
            .is_some_and(|old| id.is_none_or(|i| old.id == i))
            && let Some(previous) = self.review.take()
            && let Some(account) = &self.account
        {
            // A stale version or lost connection can prevent leaving. The
            // server expires this specific lease after 45 seconds regardless.
            let _ = previous.request(account, &self.http, false);
        }
    }

    pub(in crate::client::remote) fn renew_review(&mut self, now: Instant) -> io::Result<()> {
        let Some(lease) = self.review.as_mut() else {
            return Ok(());
        };
        if !self.reader.network.active
            || lease.open.upgrade().is_none()
            || !lease.anchor.allows_count(&self.reader.ui)
        {
            self.stop_review(None);
            return Ok(());
        }
        if now < lease.next {
            return Ok(());
        }
        let Some(account) = &self.account else {
            self.review = None;
            return Ok(());
        };
        match lease.request(account, &self.http, true) {
            Ok(reply)
                if reply["others"]
                    .as_u64()
                    .is_some_and(|n| lease.updates.send(n).is_ok()) =>
            {
                lease.next = now + INTERVAL;
            }
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                self.review = None;
                return Err(e);
            }
            _ => self.stop_review(None),
        }
        Ok(())
    }
}
