//! A draft is a private copy of four editable fields for one exact server row.
//! Neither a phone colour override nor a cached transcript can produce a write.
use super::*;
use serde_json::json;
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
pub(super) struct ServerCatalog {
    #[serde(flatten)]
    pub(super) catalog: Catalog,
    #[serde(default)]
    owned_campaigns: Vec<String>,
    #[serde(default)]
    campaign_roles: HashMap<String, String>,
}

impl ServerCatalog {
    pub(super) fn writable(&self, account: &Account, selected: Option<&str>) -> bool {
        let Some(s) = self
            .catalog
            .sessions
            .iter()
            .find(|s| Some(s.id.as_str()) == selected)
        else {
            return false;
        };
        // Mirror Membership::check as a UI hint only. The server checks the
        // current device, membership and version inside its write transaction.
        let role = self
            .campaign_roles
            .get(&s.campaign_id)
            .unwrap_or(&account.workspace.role);
        !s.live
            && (self.owned_campaigns.contains(&s.campaign_id)
                || matches!(role.as_str(), "owner" | "editor" | "gm"))
    }
}

#[derive(Deserialize)]
pub(super) struct ServerLine {
    #[serde(flatten)]
    pub(super) line: Line,
    foundry: Option<bool>,
    source: Option<serde_json::Value>,
}

/// Edit metadata of a freshly downloaded transcript. Never stored offline.
#[derive(Debug, PartialEq, Eq)]
pub struct TranscriptEdits {
    account: String,
    session: String,
    version: u64,
    protected: HashSet<String>,
}

impl TranscriptEdits {
    pub(super) fn new(ui: &ClientState, session: &str, doc: &Transcript) -> Self {
        Self {
            account: ui.account_id.clone(),
            session: session.into(),
            version: doc.version,
            protected: doc
                .lines
                .iter()
                .filter(|row| {
                    row.foundry == Some(true)
                        || row
                            .source
                            .as_ref()
                            .and_then(|v| v.as_str())
                            .is_some_and(|s| s.eq_ignore_ascii_case("Foundry"))
                })
                .map(|v| v.line.id.clone())
                .collect(),
        }
    }

    /// Whether a row can show the edit action.
    pub fn editable(&self, id: &str) -> bool {
        uuid(id) && !self.protected.contains(id)
    }
}

/// Unsaved correction for one speech row. Contains no sticky notes or credentials.
#[derive(Clone)]
pub struct Correction {
    snapshot: Arc<TranscriptEdits>,
    id: String,
    /// Revised speaker label.
    pub speaker: String,
    /// Revised actor. An empty string removes the assignment.
    pub actor: String,
    /// Revised dialogue.
    pub text: String,
    /// Wire classification, e.g. `ic`.
    pub tag: String,
}

impl std::fmt::Debug for Correction {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Correction").finish_non_exhaustive()
    }
}

impl ClientState {
    /// Stage a speech correction against the server version currently on screen.
    pub fn correction(&self, index: usize) -> Option<Correction> {
        let snapshot = self.edits.as_ref()?;
        let line = self.lines.get(index)?;
        if self.recorded_session()? != snapshot.session || !snapshot.editable(&line.id) {
            return None;
        }
        Some(Correction {
            snapshot: Arc::clone(snapshot),
            id: line.id.clone(),
            speaker: line.speaker.clone(),
            actor: line.actor.clone().unwrap_or_default(),
            text: line.text.clone(),
            tag: line.tag.clone(),
        })
    }
}

impl Correction {
    /// True while this draft still targets the selected, authorised revision.
    pub fn current(&self, ui: &ClientState) -> bool {
        ui.edits
            .as_ref()
            .is_some_and(|e| Arc::ptr_eq(e, &self.snapshot))
            && ui.account_id == self.snapshot.account
            && ui.recorded_session() == Some(&self.snapshot.session)
    }

    /// Whether the fields are complete and have a supported classification.
    pub fn valid(&self) -> bool {
        !self.speaker.trim().is_empty()
            && !self.text.trim().is_empty()
            && [&self.speaker, &self.actor, &self.text]
                .iter()
                .all(|v| !v.contains('\0'))
            && matches!(
                self.tag.as_str(),
                "ic" | "ooc" | "narration" | "rules" | "table" | "unclassified"
            )
    }

    /// True when any of the four fields differs from the original line.
    pub fn changed(&self, ui: &ClientState) -> bool {
        ui.lines
            .iter()
            .find(|l| l.id == self.id)
            .is_some_and(|line| {
                self.text != line.text
                    || self.speaker != line.speaker
                    || self.actor != line.actor.as_deref().unwrap_or_default()
                    || self.tag != line.tag
            })
    }
}

/// Result of explicitly sending one staged correction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CorrectionOutcome {
    /// The server committed the next revision.
    Saved,
    /// A newer snapshot must be reviewed.
    Conflict,
    /// Access is no longer available.
    Denied,
    /// The server could not confirm a save.
    Unavailable,
}

pub(crate) struct Request {
    draft: Correction,
    reply: mpsc::Sender<CorrectionOutcome>,
}

impl Client {
    /// Submit a reviewed edit. The returned receiver can be polled without
    /// waiting on HTTP. The local copy changes only after a server refresh.
    pub fn save_correction(&self, draft: Correction) -> mpsc::Receiver<CorrectionOutcome> {
        let (reply, response) = mpsc::channel();
        let _ = self
            .actions
            .send(Action::Correct(Box::new(Request { draft, reply })));
        response
    }
}

impl Remote {
    pub(super) fn submit_correction(&mut self, request: &Request) -> io::Result<()> {
        use CorrectionOutcome::*;
        let edit = &request.draft;
        let ui = &self.reader.ui;
        if !self.reader.network.active
            || !edit.current(ui)
            || self.reader.saved.revision != edit.snapshot.version.to_string()
            || !edit.snapshot.editable(&edit.id)
            || !edit.valid()
            || !edit.changed(ui)
        {
            let _ = request.reply.send(Conflict);
            return Ok(());
        }
        let account = self.account.as_ref().ok_or_else(invalid)?;
        if account.scope() != edit.snapshot.account {
            let _ = request.reply.send(Denied);
            return Ok(());
        }
        let body = json!({
            "base": edit.snapshot.version, "operation_id": Uuid::new_v4(),
            "changes": [{"id": edit.id, "text": edit.text, "speaker": edit.speaker,
                "actor": (!edit.actor.is_empty()).then_some(&edit.actor), "tag": edit.tag}]
        });
        let result = self
            .http
            .post(format!(
                "{}/api/v1/workspaces/{}/sessions/{}/edit",
                account.origin, account.workspace.id, edit.snapshot.session
            ))
            .header("Authorization", format!("Bearer {}", account.token))
            .header("Content-Type", "application/json")
            .send(serde_json::to_vec(&body)?);
        let outcome = match result {
            Ok(mut res) if res.status() == 200 => {
                let version = res
                    .body_mut()
                    .with_config()
                    .limit(4096)
                    .read_to_vec()
                    .ok()
                    .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
                    .and_then(|reply| reply["version"].as_u64());
                if version.is_some() && version == edit.snapshot.version.checked_add(1) {
                    Saved
                } else {
                    Unavailable
                }
            }
            Err(ureq::Error::StatusCode(401)) => {
                let _ = request.reply.send(Denied);
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            Err(ureq::Error::StatusCode(403 | 404)) => Denied,
            Err(ureq::Error::StatusCode(409)) => Conflict,
            _ => Unavailable,
        };
        if outcome != Unavailable {
            self.reader.ui.edits = None;
        }
        self.refresh = Instant::now();
        let _ = request.reply.send(outcome);
        Ok(())
    }
}
