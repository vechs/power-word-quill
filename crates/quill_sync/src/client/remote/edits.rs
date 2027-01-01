//! A draft covers one speech correction or one highlight on an exact server row.
//! Neither a phone colour override nor a cached transcript can produce a write.
pub(super) mod drafts;
use super::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// Server policy for one campaign, scoped to the current session selection.
/// Clients use these limits to hide actions. The server authorises each request.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
pub struct SessionAccess {
    revision: String,
    transcript: bool,
    copy: bool,
    pub(super) audio: bool,
    #[serde(deserialize_with = "Option::deserialize")]
    pub(super) tracks: Option<Vec<String>>,
    edit: bool,
}

impl SessionAccess {
    pub(super) fn can_copy(&self) -> bool {
        self.transcript && self.copy
    }
}

#[derive(Deserialize)]
struct ServerSession {
    #[serde(flatten)]
    session: Session,
    access: Option<SessionAccess>,
}

impl ServerSession {
    fn downloadable(&self) -> bool {
        self.access.as_ref().is_none_or(SessionAccess::can_copy)
    }
}

#[derive(Deserialize)]
pub(super) struct ServerCatalog {
    #[serde(default)]
    role: String,
    id: String,
    name: String,
    references: Vec<Reference>,
    sessions: Vec<ServerSession>,
    #[serde(default)]
    owned_campaigns: Vec<String>,
    #[serde(default)]
    campaign_roles: HashMap<String, String>,
}

impl ServerCatalog {
    fn selected(&self, selected: Option<&str>) -> Option<&ServerSession> {
        self.sessions
            .iter()
            .find(|s| Some(s.session.id.as_str()) == selected && s.downloadable())
    }

    pub(super) fn access(&self, selected: Option<&str>) -> Option<SessionAccess> {
        self.selected(selected)?.access.clone()
    }

    // Designer navigation includes campaign owners and explicit GMs.
    // Intersect server roles with precisely the sessions the phone can open.
    pub(super) fn gm_campaigns(&self) -> HashSet<String> {
        self.sessions
            .iter()
            .filter(|s| s.downloadable())
            .map(|s| &s.session.campaign_id)
            .filter(|id| {
                self.owned_campaigns.contains(id)
                    || (matches!(self.role.as_str(), "owner" | "gm")
                        && !self.campaign_roles.contains_key(*id))
                    || self
                        .campaign_roles
                        .get(*id)
                        .is_some_and(|r| matches!(r.as_str(), "gm" | "owner"))
            })
            .cloned()
            .collect()
    }

    pub(super) fn into_catalog(self) -> Catalog {
        let sessions: Vec<_> = self
            .sessions
            .into_iter()
            .filter(ServerSession::downloadable)
            .map(|s| s.session)
            .collect();
        let campaigns: HashSet<_> = sessions.iter().map(|s| &s.campaign_id).collect();
        let references = self
            .references
            .into_iter()
            .filter(|r| campaigns.contains(&r.campaign_id))
            .collect();
        Catalog {
            id: self.id,
            name: self.name,
            references,
            sessions,
        }
    }

    pub(super) fn writable(&self, account: &Account, selected: Option<&str>) -> bool {
        let Some(row) = self.selected(selected) else {
            return false;
        };
        let s = &row.session;
        // Mirror Membership::check as a UI hint only. The server checks the
        // current device, membership and version inside its write transaction.
        let role = self
            .campaign_roles
            .get(&s.campaign_id)
            .unwrap_or(&account.workspace.role);
        !s.live
            && row.access.as_ref().is_none_or(|access| access.edit)
            && (self.owned_campaigns.contains(&s.campaign_id)
                || matches!(role.as_str(), "owner" | "editor" | "gm"))
    }
}

#[derive(Deserialize)]
#[serde(try_from = "Value")]
pub(super) struct ServerLine {
    pub(super) line: Line,
    protected: bool,
    notes: Vec<Value>,
}

impl TryFrom<Value> for ServerLine {
    type Error = serde_json::Error;
    fn try_from(row: Value) -> Result<Self, Self::Error> {
        let protected = row["foundry"]
            .as_bool()
            .unwrap_or_else(|| !row["foundry"].is_null())
            || row["source"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("Foundry"));
        // Line deliberately omits UTF-16 anchors. Keep the complete original
        // array in the online snapshot so replacing one note is lossless.
        let notes = row["notes"].as_array().cloned().unwrap_or_default();
        // Mirror pwq_search_source without retaining an arbitrary source label.
        let microphone = match row["source"].as_str() {
            Some("Microphone" | "microphone") if !protected => Some(true),
            Some("Discord" | "speaker") if !protected => Some(false),
            _ => None,
        };
        let mut line: Line = serde_json::from_value(row)?;
        line.microphone = microphone;
        Ok(Self {
            line,
            protected,
            notes,
        })
    }
}

/// Edit metadata of a freshly downloaded transcript. Never stored offline.
#[derive(PartialEq, Eq)]
pub struct TranscriptEdits {
    account: String,
    session: String,
    version: u64,
    protected: HashSet<String>,
    notes: HashMap<String, Vec<Value>>,
}

impl std::fmt::Debug for TranscriptEdits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TranscriptEdits").finish_non_exhaustive()
    }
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
                .filter(|row| row.protected)
                .map(|v| v.line.id.clone())
                .collect(),
            notes: doc
                .lines
                .iter()
                .filter(|row| !row.notes.is_empty() && !row.protected)
                .map(|row| (row.line.id.clone(), row.notes.clone()))
                .collect(),
        }
    }

    pub(super) fn version(&self) -> u64 {
        self.version
    }

    /// Whether a row can show the edit action.
    pub fn editable(&self, id: &str) -> bool {
        uuid(id) && !self.protected.contains(id)
    }
}

#[derive(Clone)]
struct Highlight {
    id: String,
    colour: u8,
    new: bool,
}

/// A field a reader can explicitly carry into a fresh private draft.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CorrectionField {
    /// Speaker of a speech row.
    Speaker,
    /// Actor of a speech row, including clearing the actor.
    Actor,
    /// Speech dialogue or highlight note.
    Text,
    /// Classification of a speech row.
    Tag,
    /// Server swatch of an existing highlight.
    Colour,
}

/// Private draft targeting either speech or a single published highlight.
#[derive(Clone)]
pub struct Correction {
    snapshot: Arc<TranscriptEdits>,
    id: String,
    highlight: Option<Highlight>,
    /// Revised speaker label.
    pub speaker: String,
    /// Revised actor. An empty string removes the assignment.
    pub actor: String,
    /// Revised dialogue or highlight note.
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
    /// Stage the current server note. Never read a phone override as a proposed edit.
    pub fn highlight_correction(&self, id: &str) -> Option<Correction> {
        let (index, line) = self
            .lines
            .iter()
            .enumerate()
            .find(|(_, l)| l.notes.iter().any(|n| n.id == id))?;
        let mut draft = self.correction(index)?;
        let original = draft
            .snapshot
            .notes
            .get(&line.id)?
            .iter()
            .find(|n| n["id"] == id)?;
        draft.text = original["text"].as_str()?.into();
        draft.highlight = Some(Highlight {
            id: id.into(),
            colour: u8::try_from(original["colour"].as_u64()?).ok()?,
            new: false,
        });
        Some(draft)
    }

    /// Stage a whole-line highlight without also editing the speech row.
    pub fn new_highlight(&self, index: usize) -> Option<Correction> {
        let mut draft = self.correction(index)?;
        if draft.text.trim().is_empty() {
            return None;
        }
        draft.highlight = Some(Highlight {
            id: Uuid::new_v4().to_string(),
            colour: 0,
            new: true,
        });
        Some(draft)
    }

    /// Stage a speech correction against the server version currently on screen.
    pub fn correction(&self, index: usize) -> Option<Correction> {
        let snapshot = self.edits.as_ref()?;
        let line = self.lines.get(index)?;
        if self.completed_session()? != snapshot.session
            || self.account_id != snapshot.account
            || self
                .access
                .as_ref()
                .is_some_and(|a| !a.edit || !a.transcript || !a.copy)
            || !snapshot.editable(&line.id)
        {
            return None;
        }
        Some(Correction {
            snapshot: Arc::clone(snapshot),
            id: line.id.clone(),
            highlight: None,
            speaker: line.speaker.clone(),
            actor: line.actor.clone().unwrap_or_default(),
            text: line.text.clone(),
            tag: line.tag.clone(),
        })
    }
}

impl Correction {
    /// The chosen colour of the highlight draft, absent for speech edits.
    pub fn colour(&self) -> Option<u8> {
        self.highlight.as_ref().map(|h| h.colour)
    }

    /// Set a server swatch explicitly. Zero restores the theme colour.
    pub fn set_colour(&mut self, colour: u8) {
        if let Some(h) = &mut self.highlight
            && colour <= 10
        {
            h.colour = colour;
        }
    }

    fn change(&self) -> Option<Value> {
        if let Some(h) = &self.highlight {
            let mut notes = self
                .snapshot
                .notes
                .get(&self.id)
                .cloned()
                .unwrap_or_default();
            if h.new {
                notes.push(json!({"id":h.id,"text":self.text,"colour":h.colour}));
            } else {
                let note = notes.iter_mut().find(|n| n["id"] == h.id)?;
                note["text"] = json!(self.text);
                note["colour"] = json!(h.colour);
            }
            return Some(json!({"id":self.id,"notes":notes}));
        }
        Some(
            json!({"id": self.id, "text": self.text, "speaker": self.speaker,
                "actor": (!self.actor.is_empty()).then_some(&self.actor), "tag": self.tag}),
        )
    }

    /// True while this draft still targets the selected, authorised revision.
    pub fn current(&self, ui: &ClientState) -> bool {
        ui.edits
            .as_ref()
            .is_some_and(|e| Arc::ptr_eq(e, &self.snapshot))
            && ui.account_id == self.snapshot.account
            && ui
                .access
                .as_ref()
                .is_none_or(|a| a.edit && a.transcript && a.copy)
            && ui.completed_session() == Some(&self.snapshot.session)
    }

    /// Fetch a comparison target from an authorised refresh only. Never use
    /// a stale row index, recreate a missing note or retry an uncertain insert.
    pub fn latest_for_review(&self, ui: &ClientState) -> Option<Self> {
        let snapshot = ui.edits.as_ref()?;
        if Arc::ptr_eq(snapshot, &self.snapshot)
            || snapshot.account != self.snapshot.account
            || snapshot.session != self.snapshot.session
            || snapshot.version < self.snapshot.version
        {
            return None;
        }
        let mut matches = ui
            .lines
            .iter()
            .enumerate()
            .filter(|(_, row)| row.id == self.id);
        let (index, _) = matches.next()?;
        if matches.next().is_some() {
            return None;
        }
        if let Some(note) = &self.highlight {
            if note.new
                || ui
                    .lines
                    .iter()
                    .flat_map(|row| &row.notes)
                    .filter(|item| item.id == note.id)
                    .take(2)
                    .count()
                    != 1
            {
                return None;
            }
            ui.highlight_correction(&note.id)
                .filter(|latest| latest.id == self.id)
        } else {
            ui.correction(index)
        }
    }

    /// Stage only the explicitly selected draft fields on the exact server
    /// snapshot the reader compared. No requests or persistence occur here.
    pub fn stage_fields(
        &self,
        ui: &ClientState,
        reviewed: &Self,
        selected: &[CorrectionField],
    ) -> Option<Self> {
        if !reviewed.current(ui)
            || reviewed.id != self.id
            || reviewed.highlight.as_ref().map(|n| &n.id) != self.highlight.as_ref().map(|n| &n.id)
            || selected.is_empty()
        {
            return None;
        }
        // Read the current values again, preserving untouched server fields,
        // sibling notes and anchors even if the caller mutated its preview.
        let mut latest = self.latest_for_review(ui)?;
        let speech = self.highlight.is_none();
        for field in selected {
            match field {
                CorrectionField::Text => latest.text.clone_from(&self.text),
                CorrectionField::Speaker if speech => latest.speaker.clone_from(&self.speaker),
                CorrectionField::Actor if speech => latest.actor.clone_from(&self.actor),
                CorrectionField::Tag if speech => latest.tag.clone_from(&self.tag),
                CorrectionField::Colour if !speech => latest.set_colour(self.colour()?),
                _ => return None,
            }
        }
        Some(latest)
    }

    /// Whether the fields are complete and have a supported classification.
    pub fn valid(&self) -> bool {
        if let Some(h) = &self.highlight {
            return h.colour <= 10
                && uuid(&h.id)
                && !self.text.trim().is_empty()
                && !self.text.contains('\0');
        }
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

    /// True when the draft differs from the original server version.
    pub fn changed(&self, ui: &ClientState) -> bool {
        if let Some(h) = &self.highlight {
            return h.new
                || self.snapshot.notes.get(&self.id).is_some_and(|notes| {
                    notes.iter().any(|n| {
                        n["id"] == h.id && (n["text"] != self.text || n["colour"] != h.colour)
                    })
                });
        }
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
            "changes": [edit.change().ok_or_else(invalid)?]
        });
        let result = self
            .http
            .post(format!(
                "{}/api/v1/workspaces/{}/sessions/{}/edit",
                account.origin, account.workspace.id, edit.snapshot.session
            ))
            .header(
                "Authorization",
                crate::signin::device_authorization(&account.token)?,
            )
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
        if outcome == Saved {
            self.forget_draft(edit)?;
        }
        if outcome != Unavailable {
            self.reader.ui.edits = None;
        }
        self.refresh = Instant::now();
        let _ = request.reply.send(outcome);
        Ok(())
    }
}
