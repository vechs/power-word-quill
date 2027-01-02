//! Shared, memory-only review contract. The clients send selection criteria,
//! never local dialogue, attachments, highlights or microphone recordings.
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    io,
    time::{Duration, Instant},
};
use uuid::Uuid;

/// Classification wire names and translation keys, in transcript order.
pub const TAGS: [(&str, &str); 6] = [
    ("ic", "In Character"),
    ("ooc", "Out of Character"),
    ("narration", "Narration"),
    ("rules", "Rules"),
    ("table", "Table Talk"),
    ("unclassified", "Unclassified"),
];

/// Authorised destination for one review.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Location {
    /// Use a worker authorised by this workspace.
    #[default]
    Workspace,
    /// Use the signed-in user's allowance.
    Managed,
    /// Use a workspace-sponsored allowance.
    Sponsored,
}
impl Location {
    /// Translation key for this processing destination.
    pub fn label(self) -> &'static str {
        match self {
            Self::Workspace => "Workspace worker",
            Self::Managed => "My allowance",
            Self::Sponsored => "Workspace allowance",
        }
    }
}

/// Task configuration. No transcript bytes enter the request.
#[derive(Clone, Debug)]
pub struct Options {
    /// Selected dialogue classifications.
    pub included: [bool; 6],
    /// Explicit choice of who runs and funds this task.
    pub location: Location,
    /// Include allowed prior sessions in a question, never in a recap.
    pub previous: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            included: [true; 6],
            location: Location::Workspace,
            previous: false,
        }
    }
}

/// One private proposal. No generated text is logged.
#[derive(Deserialize, PartialEq, Eq)]
pub struct Draft {
    /// Title of the suggested entry.
    pub title: String,
    /// Journal section.
    pub category: String,
    /// Generated content.
    pub text: String,
    /// How the source presents the claim.
    #[serde(default)]
    status: String,
    /// Optional proposed classification for a correction.
    tag: Option<String>,
    /// Optional actor suggestion.
    actor: Option<String>,
    /// Swatch number, independent of palette.
    colour: Option<u8>,
    #[serde(skip)]
    edited: bool,
    /// Evidence IDs, resolved against visible transcript rows only.
    pub sources: Vec<Uuid>,
    /// Current server decision.
    pub decision: String,
}

/// A run can be resumed from any client with the same account.
#[derive(Deserialize, PartialEq, Eq)]
pub struct Run {
    /// Stable server run.
    pub id: Uuid,
    /// Base transcript revision.
    pub version: u64,
    /// Execution status.
    pub status: String,
    /// Number of finished tasks.
    pub completed: u64,
    /// Planned task count.
    pub total: u64,
    /// Original question or an empty string for a recap.
    pub question: String,
    /// Worker destination.
    pub location: Location,
    /// Authorised historical dialogue snippets for cited lines only.
    #[serde(default)]
    pub prior_excerpts: std::collections::HashMap<Uuid, String>,
    /// Ordered proposals.
    pub drafts: Vec<Draft>,
}

impl Run {
    /// Status label, always drawn from trusted app copy.
    pub fn label(&self) -> &'static str {
        match self.status.as_str() {
            "queued" => "Queued",
            "running" => "Running",
            "completed" => "Completed",
            "failed" => "Failed",
            "cancelled" => "Cancelled",
            "stale" => "The session changed. Review the latest edits.",
            _ => "Unavailable",
        }
    }
}

/// Authoritative server state. Keep only while viewing this session online.
#[derive(Deserialize, PartialEq, Eq)]
pub struct History {
    /// Current transcript version.
    pub version: u64,
    /// Most recent runs first.
    pub runs: Vec<Run>,
    managed: bool,
    sponsored: bool,
    remaining_bytes: Option<u64>,
    sponsored_remaining_bytes: Option<u64>,
}

/// Explicit intent. A retry is never automatic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    /// Create a private, unverified Knowledge entry.
    Approve(usize),
    /// Discard one suggestion.
    Reject(usize),
    /// Stop unfinished work.
    Cancel,
    /// Resume an interrupted job.
    Retry,
}

/// The only writable requests come from a reviewed snapshot.
pub struct Command {
    run: Option<Uuid>,
    data: Option<Value>,
}
impl Command {
    /// Read the latest server state without starting work.
    pub fn refresh() -> Self {
        Self {
            run: None,
            data: None,
        }
    }

    /// Perform one explicit action, then refresh the authoritative history.
    /// Use the signed-in client's redirect-disabled HTTP agent on a background thread.
    ///
    /// # Errors
    /// Returns a generic failure for stale access, invalid data or a failed request.
    pub fn execute(
        &self,
        http: &ureq::Agent,
        origin: &str,
        token: &str,
        workspace: Uuid,
        campaign: Uuid,
        session: Uuid,
    ) -> io::Result<History> {
        let unavailable = || io::Error::other("Review unavailable");
        let base = crate::signin::origin(origin).ok_or_else(unavailable)?;
        let path = format!(
            "{base}/api/v1/workspaces/{workspace}/sessions/{campaign}/{session}/intelligence"
        );
        let error = |e: ureq::Error| {
            if matches!(e, ureq::Error::StatusCode(401)) {
                io::Error::from(io::ErrorKind::PermissionDenied)
            } else {
                unavailable()
            }
        };
        if let Some(data) = &self.data {
            let target = self
                .run
                .map_or_else(|| path.clone(), |id| format!("{path}/{id}"));
            let response = http
                .post(target)
                .header("Authorization", crate::signin::device_authorization(token)?)
                .header("Content-Type", "application/json")
                .send(serde_json::to_vec(data)?)
                .map_err(error)?;
            if !response.status().is_success() {
                return Err(unavailable());
            }
        }
        let mut response = http
            .get(&path)
            .header("Authorization", crate::signin::device_authorization(token)?)
            .call()
            .map_err(error)?;
        if !response.status().is_success() {
            return Err(unavailable());
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(8 << 20)
            .read_to_vec()
            .map_err(error)?;
        serde_json::from_slice(&bytes).map_err(|_| unavailable())
    }
}
impl History {
    /// Enabled worker choices with remaining dialogue bytes if metered.
    pub fn destinations(&self) -> impl Iterator<Item = (Location, Option<u64>)> {
        [
            Some((Location::Workspace, None)),
            self.managed
                .then_some((Location::Managed, self.remaining_bytes)),
            self.sponsored
                .then_some((Location::Sponsored, self.sponsored_remaining_bytes)),
        ]
        .into_iter()
        .flatten()
    }

    /// Create a fresh request only for an offered destination and nonempty filter.
    pub fn start(&self, options: &Options, question: &str) -> Option<Command> {
        let question = question.trim();
        let tags: Vec<_> = TAGS
            .iter()
            .zip(options.included)
            .filter_map(|((tag, _), yes)| yes.then_some(tag))
            .collect();
        if self.version == 0
            || tags.is_empty()
            || !self.destinations().any(|(loc, _)| loc == options.location)
        {
            return None;
        }
        let location = match options.location {
            Location::Workspace => "workspace",
            Location::Managed => "managed",
            Location::Sponsored => "sponsored",
        };
        Some(Command {
            run: None,
            data: Some(
                json!({"operation_id":Uuid::new_v4(),"version":self.version,"tags":tags,"location":location,"question":question,"include_previous":!question.is_empty() && options.previous}),
            ),
        })
    }
    /// Stage a private edit to a pending proposal. No network access.
    pub fn edit(
        &mut self,
        id: Uuid,
        index: usize,
        title: Option<&str>,
        text: Option<&str>,
    ) -> bool {
        if self.decide(id, Decision::Approve(index)).is_none() {
            return false;
        }
        let Some(draft) = self
            .runs
            .iter_mut()
            .find(|r| r.id == id)
            .and_then(|run| run.drafts.get_mut(index))
        else {
            return false;
        };
        let title = title.unwrap_or(&draft.title).trim();
        let text = text.unwrap_or(&draft.text).trim();
        if title.is_empty() || text.is_empty() || title.len() > 240 || text.len() > 4096 {
            return false;
        }
        draft.edited = true;
        draft.title = title.into();
        draft.text = text.into();
        true
    }

    /// Build a decision against an exact run and pending proposal only.
    pub fn decide(&self, id: Uuid, decision: Decision) -> Option<Command> {
        let run = self
            .runs
            .iter()
            .find(|r| r.id == id && r.version == self.version)?;
        let data = match decision {
            Decision::Retry if run.status == "failed" => json!({"action":"retry"}),
            Decision::Cancel if matches!(run.status.as_str(), "queued" | "running") => {
                json!({"action":"cancel"})
            }
            Decision::Approve(index) | Decision::Reject(index)
                if run.status == "completed" && run.drafts.get(index)?.reviewable() =>
            {
                let action = if matches!(decision, Decision::Approve(_)) {
                    "approve"
                } else {
                    "reject"
                };
                let draft = &run.drafts[index];
                if draft.edited && matches!(decision, Decision::Approve(_)) {
                    json!({"action":action,"index":index,"title":draft.title,"text":draft.text})
                } else {
                    json!({"action":action,"index":index})
                }
            }
            _ => return None,
        };
        Some(Command {
            run: Some(id),
            data: Some(data),
        })
    }
}

/// Navigation stays bound to a run, even if new work was queued elsewhere.
#[derive(Default, Debug)]
pub struct Review {
    /// Selection for the next task. This has no effect on previous work.
    pub options: Options,
    /// The latest authorised state. Clear on request failure.
    pub history: Option<History>,
    /// Run shown in detail.
    pub selected: Option<Uuid>,
    /// Zero-based index in the selected run.
    pub index: usize,
    received_at: Option<Instant>,
}

impl Review {
    /// Keep the selected proposal when refreshing pending work.
    pub fn received(&mut self, history: History) {
        if !history
            .destinations()
            .any(|(loc, _)| loc == self.options.location)
        {
            self.options.location = Location::Workspace;
        }
        if !history.runs.iter().any(|r| Some(r.id) == self.selected) {
            self.select(history.runs.first().map(|r| r.id));
        }
        self.received_at = Some(Instant::now());
        self.history = Some(history);
    }

    /// A silent progress read only needs a repaint when authorised data changed.
    pub fn progress_changed(&mut self, history: History) -> bool {
        if self.history.as_ref() == Some(&history) {
            self.received_at = Some(Instant::now());
            return false;
        }
        self.received(history);
        true
    }

    /// A foreground client may read progress for the selected active job.
    /// Never replace locally edited proposals, even on another run.
    pub fn progress_due(&self, now: Instant) -> bool {
        self.received_at
            .is_some_and(|at| now.saturating_duration_since(at) >= Duration::from_secs(5))
            && self
                .run()
                .is_some_and(|r| matches!(r.status.as_str(), "queued" | "running"))
            && self.history.as_ref().is_some_and(|history| {
                !history
                    .runs
                    .iter()
                    .flat_map(|r| &r.drafts)
                    .any(|d| d.edited)
            })
    }
    /// Select a run from the history.
    pub fn select(&mut self, id: Option<Uuid>) {
        self.selected = id;
        self.index = 0;
    }
    /// Active run, if it is still accessible.
    pub fn run(&self) -> Option<&Run> {
        self.history
            .as_ref()?
            .runs
            .iter()
            .find(|r| Some(r.id) == self.selected)
    }
}

impl Draft {
    /// Localise static metadata only. Keep actor names out of the message catalogue.
    pub fn details(&self, tr: impl Fn(&'static str) -> &'static str) -> String {
        let category = match self.category.as_str() {
            "Event" => "Timeline",
            "Session" => "Session",
            "Character" => "Character",
            "Monster" => "Monster",
            "Location" => "Location",
            "Item" => "Item",
            "Quest" => "Quest",
            "Faction" => "Faction",
            "Lore" => "Lore",
            "Highlight" => "Highlight",
            "Correction" => "Edit suggestion",
            _ => "Knowledge",
        };
        let status = match self.status.as_str() {
            "statement" => "Character statement",
            "theory" => "Player theory",
            "contradictory" => "Contradiction",
            _ => "Unverified",
        };
        let mut parts = vec![tr(category).to_owned(), tr(status).to_owned()];
        if let Some((_, label)) = TAGS
            .iter()
            .find(|(key, _)| Some(*key) == self.tag.as_deref())
        {
            parts.push(tr(label).into());
        }
        if let Some(actor) = &self.actor {
            parts.push(actor.to_owned());
        }
        if let Some(colour) = self.colour {
            parts.push(format!("{} {colour}", tr("Highlight colour")));
        }
        parts.join(" · ")
    }

    /// Only the server can authorise a multi-session proposal.
    pub fn reviewable(&self) -> bool {
        matches!(self.decision.as_str(), "pending" | "reconcile")
    }

    /// Describe additional private cards before one approval creates them.
    pub fn save_label(&self) -> &'static str {
        if self.decision == "reconcile" {
            "Save private Knowledge with linked evidence for additional sessions?"
        } else {
            "Save as private Knowledge"
        }
    }

    /// Decision label for a reviewed or read-only draft.
    pub fn label(&self) -> &'static str {
        match self.decision.as_str() {
            "approved" => "Approved",
            "rejected" => "Rejected",
            "read_only" => "Read only",
            "pending" | "reconcile" => "Pending",
            _ => "Unavailable",
        }
    }
}

// Never leak a question, draft or its sources through diagnostics.
macro_rules! redacted {
    ($($t:ty),+) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self,f:&mut std::fmt::Formatter<'_>)->std::fmt::Result{
                f.debug_struct(stringify!($t)).finish_non_exhaustive()
            }
        }
    )+}
}
redacted!(History, Run, Draft, Command);

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn progress_only_polls_active_work_and_never_replaces_edits() {
        let id = Uuid::new_v4();
        let mut review = Review::default();
        let response = json!({"managed":false,"sponsored":true,"version":7,"runs":[
            {"id":id,"version":7,"location":"workspace","status":"queued","completed":0,"total":1,"question":"","drafts":[]},
            {"id":Uuid::new_v4(),"version":7,"location":"workspace","status":"completed","completed":1,"total":1,"question":"","drafts":[{"category":"Quest","text":"A clue","title":"Clue","sources":[Uuid::new_v4()],"decision":"pending"}]}
        ]});
        let snapshot = || serde_json::from_value(response.clone()).expect("history");
        assert!(review.progress_changed(snapshot()));
        assert!(!review.progress_changed(snapshot()));
        let now = review.received_at.expect("received");
        let due = now + Duration::from_secs(5);
        assert!(!review.progress_due(now));
        assert!(review.progress_due(due));
        for (state, expected) in [
            ("running", true),
            ("completed", false),
            ("failed", false),
            ("cancelled", false),
            ("stale", false),
            ("unknown", false),
        ] {
            review.history.as_mut().expect("history").runs[0].status = state.into();
            assert_eq!(review.progress_due(due), expected);
        }
        let h = review.history.as_mut().expect("history");
        h.runs[0].status = "running".into();
        assert!(h.edit(h.runs[1].id, 0, None, Some("Local changes")));
        assert!(!review.progress_due(due));
        review.history = None;
        assert!(!review.progress_due(due));
    }

    #[test]
    fn selection_is_explicit_and_never_includes_local_data() {
        let id = Uuid::new_v4();
        let h:History=serde_json::from_value(json!({"managed":false,"sponsored":true,"version":7,"runs":[{"id":id,"version":7,"location":"workspace","status":"completed","completed":1,"total":1,"question":"","drafts":[{"category":"Quest","text":"A clue","title":"Clue","sources":[Uuid::new_v4()],"decision":"pending"}]}]})).expect("fixture");
        let mut filters = Options {
            previous: true,
            ..Default::default()
        };
        let req = h
            .start(&filters, "")
            .expect("full review")
            .data
            .expect("body");
        assert_eq!(req["tags"].as_array().map(Vec::len), Some(6));
        assert_eq!(req["location"], "workspace");
        assert_eq!(req["include_previous"], false);
        filters.location = Location::Managed;
        assert!(h.start(&filters, "why").is_none());
        filters.location = Location::Sponsored;
        filters.included = [false; 6];
        assert!(h.start(&filters, "why").is_none());
        filters.included[0] = true;
        let req = h
            .start(&filters, " why ")
            .expect("question")
            .data
            .expect("request");
        assert_eq!(req["tags"], json!(["ic"]));
        assert_eq!(req["include_previous"], true);
        assert!(h.decide(id, Decision::Approve(0)).is_some());
        assert!(h.decide(id, Decision::Reject(1)).is_none());
        assert!(h.decide(id, Decision::Retry).is_none());
        let mut h = h;
        assert!(!h.edit(id, 1, Some("Wrong"), None));
        assert!(!h.edit(id, 0, Some("  "), None));
        assert!(h.edit(id, 0, None, Some("Updated clue")));
        assert_eq!(
            h.decide(id, Decision::Approve(0))
                .expect("approval")
                .data
                .expect("body")["text"],
            "Updated clue"
        );
        assert!(
            h.decide(id, Decision::Reject(0))
                .expect("reject")
                .data
                .expect("body")
                .get("text")
                .is_none()
        );
        h.runs[0].drafts[0].decision = "read_only".into();
        assert!(!h.edit(id, 0, None, Some("Do not send")));
        assert!(h.decide(id, Decision::Approve(0)).is_none());
        h.runs[0].drafts[0].decision = "reconcile".into();
        assert!(h.edit(id, 0, None, Some("Checked account")));
        assert!(h.decide(id, Decision::Approve(0)).is_some());
        assert!(h.decide(id, Decision::Reject(0)).is_some());
        h.version += 1;
        assert!(h.decide(id, Decision::Reject(0)).is_none());
    }
}
