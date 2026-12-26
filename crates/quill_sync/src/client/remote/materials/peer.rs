//! Author-only revision history and peer edits. Answers travel over a single
//! response channel into the active view, never the shared or offline cache.
use super::*;
use std::sync::mpsc;

/// An authorised identity and publication, captured on opening review.
#[derive(Clone, PartialEq, Eq)]
pub struct Anchor {
    account: String,
    campaign: String,
    role: String,
    user: String,
    author: String,
    id: String,
    base: u64,
}

impl Anchor {
    /// Bind operations to this version and server identity. Read-only viewers
    /// cannot participate in private review.
    pub fn new(state: &ClientState, id: &str, version: u64) -> Option<Self> {
        let s = &state.shared;
        let item = s
            .items
            .iter()
            .find(|v| v.id == id && v.version == version)?;
        if state.status != Status::Connected
            || state.account_id.is_empty()
            || !s.writable
            || !matches!(s.role.as_str(), "owner" | "gm" | "editor" | "player")
            || !uuid(&s.user_id)
            || !uuid(&s.campaign)
            || !uuid(&item.author)
            || !s.visible(id, version)
        {
            return None;
        }
        Some(Self {
            account: state.account_id.clone(),
            campaign: s.campaign.clone(),
            role: s.role.clone(),
            user: s.user_id.clone(),
            author: item.author.clone(),
            id: id.into(),
            base: version,
        })
    }

    /// Whether the user can decide contributions and inspect revision history.
    pub fn author(&self) -> bool {
        self.user == self.author
    }

    /// Verify the selected workspace, campaign, role, author and revision again.
    pub fn current<'a>(&self, state: &'a ClientState) -> Option<&'a SharedMaterial> {
        if state.status != Status::Connected || self.account != state.account_id {
            return None;
        }
        self.item(&state.shared)
    }

    fn item<'a>(&self, s: &'a SharedMaterials) -> Option<&'a SharedMaterial> {
        if !s.writable
            || s.campaign != self.campaign
            || s.user_id != self.user
            || s.role != self.role
        {
            return None;
        }
        s.items
            .iter()
            .find(|v| v.id == self.id && v.version == self.base && v.author == self.author)
    }

    /// Publication also depends on role, handout restrictions and GM visibility.
    pub fn can_publish(&self, item: &SharedMaterial) -> bool {
        self.author()
            && item.id == self.id
            && item.version == self.base
            && item.author == self.author
            && (item.visibility != "gm" || self.role == "gm")
            && (matches!(self.role.as_str(), "gm" | "editor" | "owner")
                || (self.role == "player" && item.kind != "handout" && item.status != "confirmed"))
    }

    fn valid(&self, target: Target) -> bool {
        match target {
            Target::Proposal(_) => true,
            Target::Revision(version) => self.author() && version > 0 && version < self.base,
        }
    }

    fn payload(&self, action: &ActionKind, item: &SharedMaterial) -> io::Result<(Value, u64)> {
        let base = self.base;
        let mut publication = false;
        let body = match action {
            ActionKind::Propose { title, text } if !self.author() => {
                let mut body = json!({"action":"propose","base":base});
                let mut modified = false;
                for (name, changed, current, max) in [
                    ("title", title, &item.title, 240),
                    ("text", text, &item.text, 1_048_576),
                ] {
                    if changed == current {
                        continue;
                    }
                    if changed.len() > max || changed.trim().is_empty() || changed.contains('\0') {
                        return Err(invalid());
                    }
                    body[name] = json!(changed);
                    modified = true;
                }
                if !modified {
                    return Err(invalid());
                }
                body
            }
            ActionKind::Decide(target, [title, text]) if self.valid(*target) => {
                publication = *title || *text;
                if publication && !self.can_publish(item) {
                    return Err(invalid());
                }
                match target {
                    Target::Proposal(proposal) if !self.author() => {
                        json!({"action":"withdraw","proposal":proposal,"base":base})
                    }
                    Target::Proposal(proposal) => {
                        json!({"action":"decide","proposal":proposal,"base":base,"title":title,"text":text})
                    }
                    Target::Revision(revision) if publication => {
                        json!({"action":"restore","revision":revision,"base":base,"title":title,"text":text})
                    }
                    _ => return Err(invalid()),
                }
            }
            _ => return Err(invalid()),
        };
        Ok((
            body,
            base.checked_add(u64::from(publication))
                .ok_or_else(invalid)?,
        ))
    }
}

/// One proposal for this version, or an author's earlier revision.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Proposal UUID.
    Proposal(Uuid),
    /// Historical revision number.
    Revision(u64),
}

/// One explicit operation. Proposals contain only plain title and body.
pub enum ActionKind {
    /// Current proposals and up to 25 earlier revisions before the cursor.
    List(Option<u64>),
    /// Fetch one content comparison.
    Inspect(Target),
    /// Send altered fields to the author without publishing.
    Propose {
        /// User-edited title.
        title: String,
        /// User-edited Markdown body.
        text: String,
    },
    /// Confirm title and body selections, in that order. Keeping neither
    /// rejects a proposal for authors and withdraws it for contributors.
    Decide(Target, [bool; 2]),
}

/// A proposal visible to the author or its contributor.
#[derive(Deserialize)]
pub struct Proposal {
    /// Proposal UUID.
    pub id: Uuid,
    /// Contributor name.
    pub name: String,
    /// Creation time.
    pub at: String,
}

/// Author revision metadata. The text is requested separately.
#[derive(Deserialize)]
pub struct Revision {
    /// Prior version.
    pub revision: u64,
    /// Primary contributor, if credited.
    pub name: Option<String>,
    /// Optional second contributor.
    pub also: Option<String>,
    /// Publication time.
    pub at: String,
    /// Earlier version used to restore this revision.
    pub restored_from: Option<u64>,
}

/// Authorised review listing.
#[derive(Deserialize)]
pub struct Listing {
    /// Proposals for this version.
    pub proposals: Vec<Proposal>,
    /// Author-only revision metadata.
    pub history: Vec<Revision>,
}

/// Exactly the fields open to peer editing.
#[derive(Deserialize)]
pub struct Content {
    /// Proposed title, if included.
    pub title: Option<String>,
    /// Proposed body, if included.
    pub text: Option<String>,
}

/// Recheck the anchor before presenting the result to the user.
pub enum Answer {
    /// A review listing.
    List(Listing),
    /// One proposal or prior revision.
    Inspect(Target, Content),
    /// The server confirmed the expected revision.
    Saved,
}

macro_rules! private_debug {
    ($($kind:ty),*) => {$(
        impl std::fmt::Debug for $kind {
            fn fmt(&self, f:&mut std::fmt::Formatter<'_>)->std::fmt::Result {
                f.debug_struct(stringify!($kind)).finish_non_exhaustive()
            }
        }
    )*};
}
private_debug!(
    Anchor, ActionKind, Proposal, Revision, Listing, Content, Answer
);

pub(super) struct Job {
    anchor: Anchor,
    action: ActionKind,
    result: mpsc::Sender<Answer>,
}

impl Client {
    /// Use the authenticated worker to perform a single revision-bound review.
    /// A disconnected receiver indicates stale access or a failed operation.
    pub fn material_review(&self, anchor: &Anchor, action: ActionKind) -> mpsc::Receiver<Answer> {
        let (result, rx) = mpsc::channel();
        let state = self.state();
        if !state.shared.busy && anchor.current(&state).is_some() {
            let _ = self.actions.send(Action::Materials(Box::new(Request {
                account: anchor.account.clone(),
                campaign: anchor.campaign.clone(),
                operation: Operation::Review(Box::new(Job {
                    anchor: anchor.clone(),
                    action,
                    result,
                })),
            })));
        }
        rx
    }
}

impl Job {
    pub(super) fn read_only(&self) -> bool {
        matches!(self.action, ActionKind::List(_) | ActionKind::Inspect(_))
    }
    pub(super) fn run(
        self,
        account: &Account,
        http: &ureq::Agent,
        s: &SharedMaterials,
    ) -> io::Result<()> {
        let a = &self.anchor;
        if a.account != account.scope() {
            return Err(invalid());
        }
        let item = a.item(s).ok_or_else(invalid)?;
        let path = format!("campaigns/{}/materials/{}/review", a.campaign, a.id);
        let query = format!("{path}?base={}", a.base);
        let answer = match self.action {
            ActionKind::List(before) => {
                let before = before.unwrap_or(a.base);
                if before == 0 || before > a.base || (!a.author() && before != a.base) {
                    return Err(invalid());
                }
                let list: Listing = account.read(http, &format!("{query}&before={before}"))?;
                if list.history.len() > 25
                    || (!a.author() && !list.history.is_empty())
                    || list
                        .history
                        .iter()
                        .any(|v| v.revision >= before || v.revision == 0)
                {
                    return Err(invalid());
                }
                Answer::List(list)
            }
            ActionKind::Inspect(target) => {
                if !a.valid(target) {
                    return Err(invalid());
                }
                let query = match target {
                    Target::Proposal(id) => format!("{query}&proposal={id}"),
                    Target::Revision(version) => format!("{query}&revision={version}"),
                };
                Answer::Inspect(target, account.read(http, &query)?)
            }
            _ => {
                let (body, version) = a.payload(&self.action, item)?;
                account.put_material(http, &path, &body, version)?;
                Answer::Saved
            }
        };
        let _ = self.result.send(answer);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(author: bool) -> (ClientState, Anchor) {
        let user = Uuid::new_v4().to_string();
        let item = SharedMaterial {
            id: Uuid::new_v4().to_string(),
            version: 7,
            author: if author {
                user.clone()
            } else {
                Uuid::new_v4().to_string()
            },
            title: "Pier".into(),
            text: "Dawn".into(),
            kind: "note".into(),
            ..Default::default()
        };
        let id = item.id.clone();
        let state = ClientState {
            account_id: "demo".into(),
            status: Status::Connected,
            shared: Arc::new(SharedMaterials {
                user_id: user,
                campaign: Uuid::new_v4().to_string(),
                role: "player".into(),
                writable: true,
                items: vec![item],
                ..Default::default()
            }),
            ..Default::default()
        };
        let anchor = Anchor::new(&state, &id, 7).expect("anchor");
        (state, anchor)
    }
    #[test]
    fn review_scope_and_decisions_are_bound_to_one_identity_and_version() {
        let target = Target::Proposal(Uuid::new_v4());
        let (mut state, anchor) = fixture(false);
        let item = anchor.current(&state).expect("current");
        let (write, version) = anchor
            .payload(
                &ActionKind::Propose {
                    title: "Beacon".into(),
                    text: item.text.clone(),
                },
                item,
            )
            .expect("payload");
        assert_eq!(write, json!({"action":"propose","base":7,"title":"Beacon"}));
        assert_eq!(version, 7);
        assert!(!anchor.valid(Target::Revision(1)));
        assert!(
            anchor
                .payload(&ActionKind::Decide(target, [true, false]), item)
                .is_err()
        );
        assert_eq!(
            anchor
                .payload(&ActionKind::Decide(target, [false, false]), item)
                .expect("withdraw")
                .0["action"],
            "withdraw"
        );
        state.account_id = "elsewhere".into();
        assert!(anchor.current(&state).is_none());
        state.account_id = "demo".into();
        Arc::make_mut(&mut state.shared).items[0].version += 1;
        assert!(anchor.current(&state).is_none());
        Arc::make_mut(&mut state.shared).items[0].version -= 1;
        Arc::make_mut(&mut state.shared).role = "viewer".into();
        assert!(anchor.current(&state).is_none());
        let (state, anchor) = fixture(true);
        let item = anchor.current(&state).expect("current");
        assert_eq!(
            anchor
                .payload(&ActionKind::Decide(target, [false, false]), item)
                .expect("reject")
                .1,
            7
        );
        assert_eq!(
            anchor
                .payload(&ActionKind::Decide(target, [false, true]), item)
                .expect("apply")
                .1,
            8
        );
        assert!(
            anchor
                .payload(
                    &ActionKind::Decide(Target::Revision(3), [false, false]),
                    item
                )
                .is_err()
        );
        assert!(
            anchor
                .payload(
                    &ActionKind::Decide(Target::Revision(7), [true, false]),
                    item
                )
                .is_err()
        );
        assert_eq!(
            anchor
                .payload(
                    &ActionKind::Decide(Target::Revision(3), [false, true]),
                    item
                )
                .expect("restore")
                .0["action"],
            "restore"
        );
    }
}
