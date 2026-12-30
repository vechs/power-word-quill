//! The external browser pauses Android. Its loopback response can only
//! deliver a pending proof, never exchange it or change the device login.
use super::*;
use crate::signin::WizardBrowser;
use std::sync::atomic::{AtomicBool, Ordering};

// Keep the verifier on the callback thread. The phone can remain suspended
// indefinitely after launching the browser, with no UI tick to clear a queue.
pub(super) struct Proof {
    expires: Instant,
    request: mpsc::Sender<mpsc::Sender<Value>>,
}

impl Proof {
    // Called by the exchange thread, never the UI or the reader.
    pub(super) fn redeem(self) -> Option<Value> {
        let (reply, proof) = mpsc::channel();
        self.request.send(reply).ok()?;
        let value = proof.recv_timeout(Duration::from_secs(2)).ok()?;
        (Instant::now() < self.expires).then_some(value)
    }
}

fn offer(
    proof: &Value,
    reply: &mpsc::Sender<Proof>,
    expires: Instant,
) -> Option<impl FnOnce() + use<>> {
    let (request, approval) = mpsc::channel();
    reply.send(Proof { expires, request }).ok()?;
    let body = proof.clone();
    Some(move || {
        let remaining = expires.saturating_duration_since(Instant::now());
        if let Ok(destination) = approval.recv_timeout(remaining)
            && Instant::now() < expires
        {
            let _ = destination.send(body);
        }
    })
}

enum Stage {
    Launch(Weak<()>, mpsc::Receiver<String>),
    Listening(mpsc::Receiver<Proof>),
    Ready(Proof),
}

/// A one-use GM confirmation. Close the panel to cancel its loopback listener.
pub struct WizardConfirmation {
    scope: Scope,
    stage: Stage,
    cancel: Cancel,
}

impl std::fmt::Debug for WizardConfirmation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WizardConfirmation").finish_non_exhaustive()
    }
}

#[derive(Default)]
struct Cancel(Arc<AtomicBool>);

impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

impl Client {
    /// Prepare the browser on the signed-in server for this campaign only.
    pub fn wizard_browser(&self, state: &ClientState) -> Option<WizardConfirmation> {
        let scope = Scope::current(state).filter(|s| s.role == "gm")?;
        let foreground = self.wizard_foreground()?;
        let (reply, rx) = mpsc::channel();
        self.actions
            .send(Action::Vtt(Box::new(Request {
                scope: scope.clone(),
                operation: Operation::Browser(reply),
            })))
            .ok()?;
        Some(WizardConfirmation {
            scope,
            stage: Stage::Launch(foreground, rx),
            cancel: Cancel::default(),
        })
    }

    /// Exchange a single proof after explicit foreground approval. A stale
    /// account, campaign, role or foreground cannot receive a wizard session.
    pub fn confirm_wizard(
        &self,
        state: &ClientState,
        confirmation: WizardConfirmation,
    ) -> mpsc::Receiver<WizardSession> {
        let (reply, rx) = mpsc::channel();
        if let Some(foreground) = self.wizard_foreground()
            && Scope::current(state).as_ref() == Some(&confirmation.scope)
            && let Stage::Ready(proof) = confirmation.stage
            && proof.expires > Instant::now()
        {
            let _ = self.actions.send(Action::Vtt(Box::new(Request {
                scope: confirmation.scope,
                operation: Operation::Authenticate(Credentials::Browser(proof), foreground, reply),
            })));
        }
        rx
    }
}

impl WizardConfirmation {
    /// Allow only a browser trip, never an existing grant, to survive the loss
    /// of the volatile role while the same campaign reconnects.
    pub fn reconnecting(&self, state: &ClientState) -> bool {
        !matches!(self.stage, Stage::Launch(..))
            && state.paired
            && state.account_id == self.scope.account
            && state
                .workspace
                .as_ref()
                .is_some_and(|w| w.id == self.scope.workspace)
            && state.shared.campaign == self.scope.campaign
            && !state.campaign_paused(&self.scope.campaign)
            && state.shared.role.is_empty()
            && matches!(
                state.status,
                Status::Offline | Status::Connecting | Status::Connected
            )
    }

    /// Show a separate foreground approval action when the callback has arrived.
    pub fn ready(&self) -> bool {
        matches!(&self.stage, Stage::Ready(proof) if proof.expires > Instant::now())
    }

    /// Advance the pending confirmation, returning whether its display changed.
    /// The host opens only the public challenge URL in a system browser.
    ///
    /// # Errors
    /// Cancel on scope changes, failure to open the browser, or timeout.
    pub fn poll(
        &mut self,
        state: &ClientState,
        open: impl FnOnce(&str) -> bool,
    ) -> io::Result<bool> {
        if Scope::current(state).as_ref() != Some(&self.scope) {
            return Err(invalid());
        }
        match &self.stage {
            Stage::Launch(foreground, origin) => {
                if foreground.strong_count() == 0 {
                    return Err(invalid());
                }
                let Some(base) = pending(origin)? else {
                    return Ok(false);
                };
                let (browser, link) = WizardBrowser::new(&base)?;
                if !open(&link) {
                    return Err(invalid());
                }
                let stop = Arc::clone(&self.cancel.0);
                let (reply, rx) = mpsc::channel();
                thread::Builder::new()
                    .name("pwq-wizard-confirm".into())
                    .spawn(move || {
                        if let Ok(serve) = browser.wait(&stop, |proof| {
                            offer(proof, &reply, Instant::now() + Duration::from_secs(60))
                        }) {
                            serve();
                        }
                    })?;
                self.stage = Stage::Listening(rx);
                Ok(false)
            }
            Stage::Listening(rx) => {
                let Some(proof) = pending(rx)? else {
                    return Ok(false);
                };
                if proof.expires <= Instant::now() {
                    return Err(invalid());
                }
                self.stage = Stage::Ready(proof);
                Ok(true)
            }
            Stage::Ready(..) if self.ready() => Ok(false),
            Stage::Ready(..) => Err(invalid()),
        }
    }
}

fn pending<T>(rx: &mpsc::Receiver<T>) -> io::Result<Option<T>> {
    match rx.try_recv() {
        Ok(item) => Ok(Some(item)),
        Err(mpsc::TryRecvError::Empty) => Ok(None),
        Err(mpsc::TryRecvError::Disconnected) => Err(invalid()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn gm() -> ClientState {
        let id = "00112233-4455-6677-8899-aabbccddeeff";
        ClientState {
            paired: true,
            account_id: "scope".into(),
            status: Status::Connected,
            workspace: Some(Workspace {
                id: id.into(),
                user_id: id.into(),
                role: "member".into(),
                username: "gm".into(),
                name: "Test".into(),
                display_name: None,
            }),
            shared: Arc::new(SharedMaterials {
                campaign: id.into(),
                role: "gm".into(),
                user_id: id.into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    #[test]
    fn background_callback_only_queues_a_proof() -> io::Result<()> {
        let (tx, rx) = mpsc::channel();
        let state = gm();
        let client = Client::new(tx, Arc::new(Mutex::new(Arc::new(state.clone()))));
        let mut check = client.wizard_browser(&state).expect("current GM");
        let Ok(Action::Vtt(request)) = rx.try_recv() else {
            panic!("prepare")
        };
        let Operation::Browser(base) = request.operation else {
            panic!("origin")
        };
        base.send("https://example.org/pwq".into()).expect("open");
        let mut link = None;
        check.poll(&state, |url| {
            link = Url::parse(url).ok();
            true
        })?;
        client.set_active(false);
        assert!(matches!(rx.try_recv(), Ok(Action::Active(false))));
        let mut suspended = state.clone();
        suspended.status = Status::Offline;
        Arc::make_mut(&mut suspended.shared).role.clear();
        assert!(check.reconnecting(&suspended));
        let url = link.expect("browser");
        let query = |key: &str| {
            url.query_pairs()
                .find(|(name, _)| name == key)
                .expect("parameter")
                .1
        };
        assert_eq!(query("wizard"), "true");
        let addr = format!("127.0.0.1:{}", query("port"));
        let mut socket = TcpStream::connect(&addr)?;
        socket.set_read_timeout(Some(Duration::from_secs(3)))?;
        write!(
            socket,
            "GET /pwq/callback?state={}&code={} HTTP/1.1\r\nHost: {addr}\r\n\r\n",
            query("state"),
            "d".repeat(64)
        )?;
        let mut response = String::new();
        socket.read_to_string(&mut response)?;
        assert!(response.starts_with("HTTP/1.1 200"));
        assert!(rx.try_recv().is_err());
        assert!(!check.ready());
        client.set_active(true);
        assert!(matches!(rx.try_recv(), Ok(Action::Active(true))));
        assert!(check.poll(&state, |_| panic!("browser reused"))?);
        assert!(check.ready());
        assert!(rx.try_recv().is_err());
        let _session = client.confirm_wizard(&state, check);
        let Ok(Action::Vtt(request)) = rx.try_recv() else {
            panic!("confirmation")
        };
        let Operation::Authenticate(Credentials::Browser(proof), _, _) = request.operation else {
            panic!("wizard exchange")
        };
        assert_eq!(
            proof.redeem().expect("one-time proof")["code"],
            "d".repeat(64)
        );
        Ok(())
    }

    #[test]
    fn unclaimed_proofs_expire_without_a_ui_tick() {
        let (reply, pending) = mpsc::channel();
        let serve = offer(&json!({}), &reply, Instant::now()).expect("delivery");
        serve();
        let expired = pending.try_recv().expect("handle");
        assert!(expired.request.send(mpsc::channel().0).is_err());
    }

    #[test]
    fn reject_stale_approvals_and_cancel_pending_listener() {
        let state = gm();
        let (tx, rx) = mpsc::channel();
        let client = Client::new(tx, Arc::new(Mutex::new(Arc::new(state.clone()))));
        let attempt = |expires| WizardConfirmation {
            scope: Scope::current(&state).expect("gm"),
            stage: Stage::Ready(Proof {
                expires,
                request: mpsc::channel().0,
            }),
            cancel: Cancel::default(),
        };
        let until = Instant::now() + Duration::from_secs(60);
        let pending = attempt(until);
        let cancel = Arc::clone(&pending.cancel.0);
        drop(pending);
        assert!(cancel.load(Ordering::Acquire));
        let mut other = state.clone();
        Arc::make_mut(&mut other.shared).role = "player".into();
        assert!(!attempt(until).reconnecting(&other));
        drop(client.confirm_wizard(&other, attempt(until)));
        other = state.clone();
        other.account_id = "other".into();
        drop(client.confirm_wizard(&other, attempt(until)));
        drop(client.confirm_wizard(&state, attempt(Instant::now())));
        client.set_active(false);
        assert!(matches!(rx.try_recv(), Ok(Action::Active(false))));
        drop(client.confirm_wizard(&state, attempt(until)));
        assert!(rx.try_recv().is_err());
    }
}
