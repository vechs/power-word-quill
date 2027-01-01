//! Campaign shares are volatile. LAN pairings and transcript caches never
//! grant access to saved server discussions.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
mod attachment;
mod citation;
mod private_copy;
pub use citation::MaterialCitation;
pub(crate) use private_copy::VerifyCopy;
pub mod peer;
pub use attachment::MaterialImage;
use serde_json::{Value, json};

#[path = "../../../../quill_server/src/material_protocol.rs"]
pub mod material_protocol;
pub use material_protocol::REACTIONS;
use material_protocol::{COMMENT_PAGE, valid_comment};

/// One currently authorised campaign publication.
#[derive(Clone, Default, PartialEq, Eq, Deserialize)]
pub struct SharedMaterial {
    /// Material UUID, unique within its campaign.
    pub id: String,
    /// Server confirms that no hidden links, secrets or citations prevent private sync.
    #[serde(default)]
    pub private_sync: bool,
    /// Effective campaign and document permissions allow copying off the server.
    #[serde(default)]
    pub private_pull: bool,
    /// Unread discussion alerts for the authenticated account.
    #[serde(default)]
    pub unread: u64,
    /// First unread positions, supplied only for this audience and account.
    #[serde(default)]
    pub alerts: Vec<DiscussionAlert>,
    /// Pending suggestions for this author on this exact version.
    #[serde(default)]
    pub pending_edits: u64,
    /// User-facing title.
    pub title: String,
    /// Body without the author's private links or attachments.
    pub text: String,
    /// Wire kind: note, knowledge or handout.
    pub kind: String,
    /// Knowledge category, omitted by legacy clients.
    #[serde(default)]
    pub category: String,
    /// Knowledge status, absent for ordinary notes.
    #[serde(default)]
    pub status: String,
    /// Audience of this revision.
    pub visibility: String,
    /// Server user UUID.
    pub author: String,
    /// Server supplies selected recipients to the author only.
    #[serde(default)]
    pub recipients: Vec<String>,
    /// Exact version required to read or write its discussion.
    pub version: u64,
    /// Bare session UUID, scoped to this campaign.
    pub session: Option<String>,
    /// Optional published line UUID.
    pub line: Option<String>,
    /// Revision of the session whose line was cited.
    #[serde(default)]
    pub source_version: Option<u64>,
    /// Verified source timestamp.
    pub time: Option<String>,
    /// Notebook labels authorised with this publication.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Links to other visible Notebook or Knowledge documents in this campaign.
    #[serde(default)]
    pub related: Vec<String>,
    /// Server revision timestamp, distinct from the date of the event.
    #[serde(default)]
    pub changed_at: Option<String>,
    /// Authorised inline image descriptors for this version.
    #[serde(default)]
    pub images: Vec<MaterialImage>,
    /// Explicit author action to replace the descriptors. False retains them.
    #[serde(skip)]
    pub replace_images: bool,
    /// Indicates a separate handout attachment.
    #[serde(default)]
    pub has_image: bool,
    /// A separately reviewed attachment, absent unless requested this visit.
    #[serde(skip)]
    pub image: Option<Arc<Vec<u8>>>,
    /// Explicit replacement for a note or handout. Empty clears the image.
    #[serde(skip)]
    pub replace_png: Option<String>,
    /// Authorised server-only blocks, kept outside searchable or transferable text.
    #[serde(default)]
    pub secrets: Vec<material_protocol::SecretBlock>,
    /// Explicitly edit the authorised GM's blocks. Otherwise omit the field
    /// entirely, preserving any blocks the current member cannot see.
    #[serde(skip)]
    pub replace_secrets: bool,
}

impl std::fmt::Debug for SharedMaterial {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SharedMaterial").finish_non_exhaustive()
    }
}

/// Reviewed visibility change. Binds the selected account, campaign, material,
/// version and block without copying secret text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretChange {
    account: String,
    campaign: String,
    id: String,
    version: u64,
    block: Uuid,
    reveal: bool,
}

impl ClientState {
    /// Offer a visibility change only to this block's author with a current GM role.
    pub fn secret_change(
        &self,
        id: &str,
        version: u64,
        block: Uuid,
        reveal: bool,
    ) -> Option<SecretChange> {
        let change = SecretChange {
            account: self.account_id.clone(),
            campaign: self.shared.campaign.clone(),
            id: id.into(),
            version,
            block,
            reveal,
        };
        (self.status == Status::Connected
            && !self.account_id.is_empty()
            && !self.shared.busy
            && self.shared.allows_change(&change))
        .then_some(change)
    }
}

/// A potential sharing recipient in this campaign.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SharedMember {
    /// Server account UUID.
    pub user_id: String,
    /// Display name.
    pub name: String,
    campaign_id: Option<String>,
    role: String,
}

impl SharedMember {
    /// The campaign roster must explicitly grant GM access, including for owners.
    #[must_use]
    pub fn is_campaign_gm(&self) -> bool {
        self.role == "owner"
    }
}

/// Visible publication state for one selected server campaign.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SharedMaterials {
    /// Campaign UUID, empty when nothing is watched.
    pub campaign: String,
    /// Currently visible notes, handouts and knowledge.
    pub items: Vec<SharedMaterial>,
    /// Active page of a visible discussion.
    pub discussion: Option<Discussion>,
    /// An explicit operation is in flight.
    pub busy: bool,
    /// Public feedback without server diagnostics or private text.
    pub message: Option<String>,
    /// Current role allows posting comments and reactions.
    pub writable: bool,
    /// Verified membership role.
    pub role: String,
    /// Current server account UUID.
    pub user_id: String,
    /// Names and identities scoped to the current campaign.
    pub members: Vec<SharedMember>,
}

/// Volatile pointer into the current user's discussion. Contains no comment text.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct DiscussionAlert {
    /// Immutable comment ID. Sequences can be reused after audience changes.
    pub id: String,
    /// Position within the discussion.
    pub seq: u64,
    /// Whether the signed-in user was mentioned.
    pub mention: bool,
}

/// One comment and its optional parent.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SharedComment {
    /// Unread for this account.
    #[serde(default)]
    pub unread: bool,
    /// The alert directly addressed this account.
    #[serde(default)]
    pub mentioned: bool,
    /// Comment UUID for replies.
    pub id: String,
    /// Thread-local display number.
    pub seq: u64,
    /// Server user UUID.
    pub author: String,
    /// Server timestamp.
    pub created_at: String,
    /// Comment content.
    pub text: String,
    /// Parent comment number, including replies to previous pages.
    pub reply_to_seq: Option<u64>,
}

/// A nonempty reaction group.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct SharedReaction {
    /// Emoji from the fixed reaction palette.
    pub emoji: String,
    /// Number of participating members.
    pub count: u64,
    /// Current account has reacted.
    pub mine: bool,
}

/// One page of at most fifty comments, plus reaction totals for the material.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Discussion {
    /// Subscription status, absent on older servers.
    #[serde(default)]
    pub following: Option<bool>,
    /// Material UUID.
    #[serde(skip)]
    pub id: String,
    /// Material revision shown to the user.
    #[serde(skip)]
    pub version: u64,
    /// Sequence number before this page.
    #[serde(skip)]
    pub after: u64,
    /// Comments in ascending sequence order.
    pub comments: Vec<SharedComment>,
    /// Current reaction counts.
    pub reactions: Vec<SharedReaction>,
    /// Another page is available.
    pub more: bool,
    /// Number of comments in all pages.
    pub total: u64,
}

pub(crate) struct Request {
    account: String,
    campaign: String,
    operation: Operation,
}

enum Operation {
    Watch,
    Open(String, u64, u64),
    Image(String, u64, Option<String>),
    Comment(String, u64, String, Option<String>, Option<String>),
    React(String, u64, String, bool),
    Share(Box<SharedMaterial>, Option<MaterialCitation>),
    Update(Box<SharedMaterial>),
    PrivateCopy(Box<private_copy::Write>),
    Visibility(SecretChange),
    Preference(String, u64, Preference),
    Review(Box<peer::Job>),
}

enum Preference {
    Follow(bool),
    Through(String),
}

impl Client {
    fn material_action(&self, campaign: Option<&str>, operation: Operation) {
        let state = self.state();
        if state.account_id.is_empty() {
            return;
        }
        let _ = self.actions.send(Action::Materials(Box::new(Request {
            account: state.account_id.clone(),
            campaign: campaign.unwrap_or(&state.shared.campaign).to_owned(),
            operation,
        })));
    }

    /// Follow one published campaign or drop its in-memory shares with None.
    pub fn watch_materials(&self, campaign: Option<&str>) {
        self.material_action(Some(campaign.unwrap_or_default()), Operation::Watch);
    }

    /// Fetch a separately authorised image only for this version.
    pub fn material_image(&self, id: &str, version: u64) {
        self.material_action(None, Operation::Image(id.into(), version, None));
    }

    /// Load one visible illustration against its parent document version.
    pub fn material_illustration(&self, id: &str, version: u64, image: &str) {
        self.material_action(
            None,
            Operation::Image(id.into(), version, Some(image.into())),
        );
    }

    /// Read a page starting after the specified comment number, zero for the first page.
    pub fn discussion(&self, id: &str, version: u64, after: u64) {
        self.material_action(None, Operation::Open(id.into(), version, after));
    }

    /// Set this account's subscription, even when read-only. Only the currently
    /// displayed discussion and account can receive this request.
    pub fn follow_discussion(&self, state: &ClientState, following: bool) {
        self.preference(state, Preference::Follow(following));
    }

    /// Acknowledge alerts through one comment in the currently displayed page.
    pub fn mark_discussion_read(&self, state: &ClientState, through: &str) {
        self.preference(state, Preference::Through(through.into()));
    }

    fn preference(&self, state: &ClientState, preference: Preference) {
        let Some(d) = &state.shared.discussion else {
            return;
        };
        if state.status != Status::Connected
            || state.account_id.is_empty()
            || state
                .shared
                .preference(&d.id, d.version, &preference)
                .is_err()
        {
            return;
        }
        let _ = self.actions.send(Action::Materials(Box::new(Request {
            account: state.account_id.clone(),
            campaign: state.shared.campaign.clone(),
            operation: Operation::Preference(d.id.clone(), d.version, preference),
        })));
    }

    /// Add a comment or reply to the exact reviewed version.
    pub fn comment(&self, id: &str, version: u64, text: String, reply_to: Option<String>) {
        self.material_action(
            None,
            Operation::Comment(id.into(), version, text, reply_to, None),
        );
    }

    /// Address a single campaign member on a comment. Retain the reviewed
    /// account, campaign and page while the network worker checks membership.
    pub fn mention(
        &self,
        state: &ClientState,
        member: &str,
        text: String,
        reply_to: Option<String>,
    ) {
        let Some(d) = &state.shared.discussion else {
            return;
        };
        if state.status != Status::Connected
            || state.account_id.is_empty()
            || !state.shared.can_mention(member)
        {
            return;
        }
        let _ = self.actions.send(Action::Materials(Box::new(Request {
            account: state.account_id.clone(),
            campaign: state.shared.campaign.clone(),
            operation: Operation::Comment(
                d.id.clone(),
                d.version,
                text,
                reply_to,
                Some(member.into()),
            ),
        })));
    }

    /// Set one reaction to an explicit desired state.
    pub fn react(&self, id: &str, version: u64, emoji: &str, active: bool) {
        self.material_action(
            None,
            Operation::React(id.into(), version, emoji.into(), active),
        );
    }

    /// Apply the explicitly confirmed visibility change to its original server scope.
    pub fn apply_secret_change(&self, change: SecretChange) {
        let _ = self.actions.send(Action::Materials(Box::new(Request {
            account: change.account.clone(),
            campaign: change.campaign.clone(),
            operation: Operation::Visibility(change),
        })));
    }

    /// Update only the author’s reviewed server note or handout, pinned to
    /// its existing version. No automatic fallback to a fresh publication.
    pub fn update_material(&self, reviewed: &ClientState, item: SharedMaterial) -> bool {
        item.version > 0 && self.reviewed_write(reviewed, Operation::Update(Box::new(item)))
    }

    /// Create a reviewed copy in the watched campaign. Only an explicitly
    /// selected citation may include identifiers from an open transcript.
    pub fn share_material(
        &self,
        reviewed: &ClientState,
        item: SharedMaterial,
        source: Option<MaterialCitation>,
    ) -> bool {
        item.version == 0
            && source
                .as_ref()
                .is_none_or(|s| s.current(reviewed).is_some() && s.current(&self.state()).is_some())
            && self.reviewed_write(reviewed, Operation::Share(Box::new(item), source))
    }

    // Do not bind a reviewed copy (especially hidden text) to whichever
    // account happens to be active when the network worker receives it.
    fn reviewed_write(&self, reviewed: &ClientState, operation: Operation) -> bool {
        let current = self.state();
        if reviewed.status != Status::Connected
            || current.status != Status::Connected
            || reviewed.account_id.is_empty()
            || current.account_id != reviewed.account_id
            || !reviewed.shared.writable
            || !current.shared.writable
            || current.shared.busy
            || current.shared.campaign != reviewed.shared.campaign
            || current.shared.user_id != reviewed.shared.user_id
            || current.shared.role != reviewed.shared.role
        {
            return false;
        }
        self.actions
            .send(Action::Materials(Box::new(Request {
                account: reviewed.account_id.clone(),
                campaign: reviewed.shared.campaign.clone(),
                operation,
            })))
            .is_ok()
    }
}

impl SharedMaterials {
    fn allows_change(&self, change: &SecretChange) -> bool {
        self.campaign == change.campaign
            && self.role == "owner"
            && self.writable
            && uuid(&change.id)
            && change.version > 0
            && self.items.iter().any(|item| {
                item.id == change.id
                    && item.version == change.version
                    && item.author == self.user_id
                    && matches!(item.kind.as_str(), "note" | "handout")
                    && item
                        .secrets
                        .iter()
                        .any(|s| s.id == change.block && s.revealed != change.reveal)
            })
    }

    fn visible(&self, id: &str, version: u64) -> bool {
        uuid(id)
            && version > 0
            && self
                .items
                .iter()
                .any(|item| item.id == id && item.version == version)
    }

    /// Whether the current member can offer edits for this Notebook copy.
    pub fn can_update(&self, id: &str, version: u64) -> bool {
        self.writable
            && uuid(id)
            && version > 0
            && uuid(&self.user_id)
            && self.items.iter().any(|v| {
                v.id == id
                    && v.version == version
                    && v.author == self.user_id
                    && (v.kind == "note"
                        || (v.kind == "handout"
                            && matches!(self.role.as_str(), "editor" | "owner")))
                    && (v.session.is_none() || v.source_version.is_some_and(|v| v > 0))
            })
    }

    /// Authoritative baseline for a GM's server draft. An unpublished
    /// Notebook copy always starts empty. Other roles can never replace
    /// blocks based on a filtered view of the document.
    pub fn secret_baseline(
        &self,
        item: &SharedMaterial,
    ) -> Option<&[material_protocol::SecretBlock]> {
        if !self.writable
            || self.role != "owner"
            || !matches!(item.kind.as_str(), "note" | "handout")
        {
            return None;
        }
        if item.version == 0 {
            return Some(&[]);
        }
        if !self.can_update(&item.id, item.version) {
            return None;
        }
        self.items
            .iter()
            .find(|i| {
                i.id == item.id
                    && i.kind == item.kind
                    && i.version == item.version
                    && i.author == self.user_id
            })
            .map(|i| i.secrets.as_slice())
    }

    pub(super) fn revision(&self, item: &SharedMaterial) -> io::Result<Value> {
        if !self.can_update(&item.id, item.version) {
            return Err(invalid());
        }
        let original = self
            .items
            .iter()
            .find(|v| v.id == item.id && v.kind == item.kind)
            .ok_or_else(invalid)?;
        let mut body = self.publication(item)?;
        body["base"] = json!(item.version);
        if let Some(session) = &original.session {
            body["session"] = json!(session);
            body["line"] = json!(original.line);
            body["source_version"] = json!(original.source_version);
        }
        // Omit tags and relations. Secrets and attachments are included
        // only on explicit replacement, never from a filtered snapshot.
        Ok(body)
    }

    pub(super) fn publication(&self, item: &SharedMaterial) -> io::Result<Value> {
        let privileged = matches!(self.role.as_str(), "editor" | "owner");
        if !self.writable
            || item.title.trim().is_empty()
            || item.title.len() > 240
            || item.text.trim().is_empty()
            || item.text.len() > 1024 * 1024
            || !matches!(item.kind.as_str(), "note" | "knowledge" | "handout")
            || (item.kind == "handout" && !privileged)
            || (!privileged && item.status == "confirmed")
            || !matches!(
                item.visibility.as_str(),
                "private" | "selected" | "campaign" | "gm"
            )
            || (item.visibility == "gm" && self.role != "owner")
            || (item.visibility == "selected") == item.recipients.is_empty()
            || item
                .recipients
                .iter()
                .any(|id| !self.members.iter().any(|m| &m.user_id == id))
        {
            return Err(invalid());
        }
        // Construct a fresh document, never serialise the selected material.
        let mut body = json!({"base":0,"kind":item.kind,"title":item.title,"text":item.text,
            "visibility":item.visibility,"recipients":item.recipients});
        if item.replace_secrets {
            self.secret_baseline(item).ok_or_else(invalid)?;
            let mut ids = std::collections::HashSet::new();
            if item.secrets.len() > 32
                || item.secrets.iter().any(|v| {
                    v.id.is_nil()
                        || !ids.insert(v.id)
                        || v.text.trim().is_empty()
                        || v.text.len() > 16_384
                        || v.text.contains('\0')
                })
            {
                return Err(invalid());
            }
            // Visibility is always decided separately by the server. It
            // preserves unchanged reveals and hides new or changed blocks.
            body["secrets"] = Value::Array(
                item.secrets
                    .iter()
                    .map(|v| json!({"id":v.id,"text":v.text}))
                    .collect(),
            );
        }
        if item.replace_images {
            let original = self
                .items
                .iter()
                .find(|m| m.id == item.id && m.version == item.version);
            body["images"] = attachment::payload(item, original)?;
        }
        if let Some(encoded) = &item.replace_png {
            if item.kind == "knowledge" {
                return Err(invalid());
            }
            if !encoded.is_empty() {
                attachment::decode(encoded)?;
            }
            body["png"] = json!(encoded);
        }
        if item.kind == "knowledge" {
            if !item.status.is_empty() {
                body["status"] = json!(item.status);
            }
            if !item.category.is_empty() {
                body["category"] = json!(item.category);
            }
        }
        Ok(body)
    }

    fn preference(&self, id: &str, version: u64, preference: &Preference) -> io::Result<Value> {
        let thread = self
            .discussion
            .as_ref()
            .filter(|d| {
                d.id == id
                    && d.version == version
                    && d.following.is_some()
                    && self.visible(id, version)
            })
            .ok_or_else(invalid)?;
        match preference {
            Preference::Follow(following) => Ok(json!({"base":version,"following":following})),
            Preference::Through(through)
                if thread
                    .comments
                    .iter()
                    .any(|c| &c.id == through && uuid(through)) =>
            {
                Ok(json!({"base":version,"through":through}))
            }
            _ => Err(invalid()),
        }
    }

    /// Mentions address another current member. Only the server decides
    /// whether that member can read and be notified about the material.
    pub fn can_mention(&self, member: &str) -> bool {
        uuid(member)
            && member != self.user_id
            && self
                .discussion
                .as_ref()
                .is_some_and(|d| d.following.is_some() && self.reviewed(&d.id, d.version).is_ok())
            && self.members.iter().any(|m| m.user_id == member)
    }

    fn reviewed(&self, id: &str, version: u64) -> io::Result<&Discussion> {
        self.discussion
            .as_ref()
            .filter(|p| {
                self.writable && p.id == id && p.version == version && self.visible(id, version)
            })
            .ok_or_else(invalid)
    }
}

impl Account {
    fn put_material(
        &self,
        http: &ureq::Agent,
        path: &str,
        body: &Value,
        expected_version: u64,
    ) -> io::Result<()> {
        // Older servers could silently ignore an unknown field. Only send new
        // illustrations to the route that guarantees their handling.
        let suffix = if body
            .get("images")
            .and_then(Value::as_array)
            .is_some_and(|a| !a.is_empty())
        {
            "/illustrated"
        } else {
            ""
        };
        let result = self.send_material(http, &format!("{path}{suffix}"), body, None)?;
        let version = result["version"].as_u64().ok_or_else(invalid)?;
        if version == 0 || version != expected_version {
            return Err(invalid());
        }
        Ok(())
    }

    fn send_material(
        &self,
        http: &ureq::Agent,
        path: &str,
        body: &Value,
        timeout: Option<Duration>,
    ) -> io::Result<Value> {
        let mut request = http.put(format!(
            "{}/api/v1/workspaces/{}/{}",
            self.origin, self.workspace.id, path
        ));
        if let Some(limit) = timeout {
            request = request.config().timeout_global(Some(limit)).build();
        }
        let mut response = request
            .header(
                "Authorization",
                crate::signin::device_authorization(&self.token)?,
            )
            .header("Content-Type", "application/json")
            .send(serde_json::to_vec(body)?)
            .map_err(|err| match err {
                ureq::Error::StatusCode(401) => io::ErrorKind::PermissionDenied.into(),
                ureq::Error::StatusCode(409) => io::ErrorKind::AlreadyExists.into(),
                _ => invalid(),
            })?;
        if !response.status().is_success() {
            return Err(invalid());
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(8192)
            .read_to_vec()
            .map_err(|_| invalid())?;
        Ok(serde_json::from_slice(&bytes)?)
    }

    fn read_discussion(
        &self,
        http: &ureq::Agent,
        shared: &SharedMaterials,
        id: &str,
        version: u64,
        after: u64,
    ) -> io::Result<Discussion> {
        if !shared.visible(id, version) {
            return Err(invalid());
        }
        let mut page: Discussion = self.read(
            http,
            &format!(
                "campaigns/{}/materials/{id}/discussion?base={version}&after={after}",
                shared.campaign
            ),
        )?;
        if page.comments.len() > COMMENT_PAGE
            || page.comments.iter().any(|c| {
                !uuid(&c.id) || c.seq <= after || c.seq > page.total || !valid_comment(&c.text)
            })
            || page
                .reactions
                .iter()
                .any(|r| !REACTIONS.contains(&r.emoji.as_str()))
        {
            return Err(invalid());
        }
        page.id = id.to_owned();
        page.version = version;
        page.after = after;
        Ok(page)
    }

    fn load_materials(
        &self,
        http: &ureq::Agent,
        previous: &SharedMaterials,
    ) -> io::Result<SharedMaterials> {
        let campaign = &previous.campaign;
        let mut members: Vec<SharedMember> =
            self.read(http, &format!("members?campaign_id={campaign}"))?;
        members.retain(|m| {
            uuid(&m.user_id) && m.campaign_id.as_ref().is_none_or(|cid| cid == campaign)
        });
        let role = members
            .iter()
            .find(|m| m.user_id == self.workspace.user_id)
            .ok_or_else(invalid)?
            .role
            .clone();
        let mut items: Vec<SharedMaterial> =
            self.read(http, &format!("campaigns/{campaign}/materials"))?;
        if items.iter().any(|m| {
            !uuid(&m.id)
                || !uuid(&m.author)
                || !attachment::valid_images(&m.images)
                || m.version == 0
                || m.session.is_some() != m.line.is_some()
                || m.session.as_deref().is_some_and(|id| !uuid(id))
                || m.line.as_deref().is_some_and(|id| !uuid(id))
        }) {
            return Err(invalid());
        }
        // The server projects these by role. Also discard unexpected blocks
        // before constructing any reader snapshot.
        let visible: std::collections::HashSet<_> = items.iter().map(|v| v.id.clone()).collect();
        for item in &mut items {
            item.alerts.retain(|a| uuid(&a.id) && a.seq > 0);
            item.alerts.truncate(12);
            item.related
                .retain(|id| id != &item.id && visible.contains(id));
            item.related.sort_unstable();
            item.related.dedup();
            if !matches!(item.kind.as_str(), "note" | "handout") {
                item.secrets.clear();
                item.images.clear();
                item.tags.clear();
                item.related.clear();
            } else if role != "owner" {
                item.secrets.retain(|block| block.revealed);
            }
        }
        if let Some(loaded) = previous
            .items
            .iter()
            .find(|item| item.image.is_some() || item.images.iter().any(|i| i.data.is_some()))
            && let Some(current) = items
                .iter_mut()
                .find(|item| item.id == loaded.id && item.version == loaded.version)
        {
            if current.has_image {
                current.image = loaded.image.clone();
            }
            for image in &mut current.images {
                image.data = loaded
                    .images
                    .iter()
                    .find(|i| i.id == image.id && i.alt == image.alt)
                    .and_then(|i| i.data.clone());
            }
        }
        let mut shared = SharedMaterials {
            user_id: self.workspace.user_id.clone(),
            campaign: campaign.clone(),
            items,
            members,
            writable: matches!(role.as_str(), "owner" | "editor" | "player"),
            role,
            ..SharedMaterials::default()
        };
        if let Some(p) = &previous.discussion {
            if shared.visible(&p.id, p.version) {
                shared.discussion =
                    Some(self.read_discussion(http, &shared, &p.id, p.version, p.after)?);
            } else {
                shared.message = Some("This entry changed. Review the current version.".into());
            }
        }
        Ok(shared)
    }

    fn apply_operation(
        &self,
        http: &ureq::Agent,
        shared: &mut SharedMaterials,
        op: Operation,
    ) -> io::Result<()> {
        let path = format!("campaigns/{}/materials", shared.campaign);
        match op {
            Operation::Watch => {}
            Operation::Review(job) => job.run(self, http, shared)?,
            Operation::Image(id, version, requested) => {
                let entry = shared
                    .items
                    .iter()
                    .find(|v| v.id == id && v.version == version)
                    .ok_or_else(invalid)?;
                let segment = match &requested {
                    Some(key) if uuid(key) && entry.images.iter().any(|i| i.id == *key) => {
                        format!("images/{key}")
                    }
                    None if entry.has_image => "image".into(),
                    _ => return Err(invalid()),
                };
                let encoded: String =
                    self.read(http, &format!("{path}/{id}/{segment}?base={version}"))?;
                let image = Arc::new(attachment::decode(&encoded)?);
                for entry in &mut shared.items {
                    if entry.id != id || entry.version != version {
                        entry.drop_images();
                    } else if let Some(key) = &requested {
                        let target = entry
                            .images
                            .iter_mut()
                            .find(|i| i.id == *key)
                            .ok_or_else(invalid)?;
                        target.data = Some(Arc::clone(&image));
                    } else {
                        entry.image = Some(Arc::clone(&image));
                    }
                }
            }
            Operation::Open(id, version, after) => {
                for entry in &mut shared.items {
                    if entry.id != id || entry.version != version {
                        entry.drop_images();
                    }
                }
                shared.discussion = Some(self.read_discussion(http, shared, &id, version, after)?);
            }
            Operation::Comment(id, version, text, reply_to, mention) => {
                let page = shared.reviewed(&id, version)?;
                if !valid_comment(&text)
                    || reply_to
                        .as_ref()
                        .is_some_and(|parent| !page.comments.iter().any(|c| &c.id == parent))
                {
                    return Err(invalid());
                }
                let mut payload = json!({"base":version,"text":text,"reply_to":reply_to});
                if let Some(target) = mention {
                    if !shared.can_mention(&target) {
                        return Err(invalid());
                    }
                    payload["mention"] = json!(target);
                }
                let cid = Uuid::new_v4();
                self.put_material(
                    http,
                    &format!("{path}/{id}/discussion/comments/{cid}"),
                    &payload,
                    version,
                )?;
                shared.message = Some("Comment posted.".into());
            }
            Operation::Preference(id, version, pref) => {
                let body = shared.preference(&id, version, &pref)?;
                self.put_material(
                    http,
                    &format!("{path}/{id}/discussion/preferences"),
                    &body,
                    version,
                )?;
            }
            Operation::React(id, version, emoji, active) => {
                shared.reviewed(&id, version)?;
                if !REACTIONS.contains(&emoji.as_str()) {
                    return Err(invalid());
                }
                self.put_material(
                    http,
                    &format!("{path}/{id}/discussion/reactions"),
                    &json!({"base":version,"emoji":emoji,"active":active}),
                    version,
                )?;
            }
            Operation::Visibility(change) => {
                if !shared.allows_change(&change) {
                    return Err(invalid());
                }
                self.put_material(
                    http,
                    &format!("{path}/{}/secrets/{}", change.id, change.block),
                    &json!({"base":change.version, "revealed":change.reveal}),
                    change.version.checked_add(1).ok_or_else(invalid)?,
                )?;
                shared.discussion = None;
            }
            Operation::PrivateCopy(copy) => {
                if copy.account != self.scope() || copy.author != self.workspace.user_id {
                    return Err(invalid());
                }
                self.put_material(
                    http,
                    &format!("{path}/{}/private-sync", copy.id),
                    &copy.payload(shared)?,
                    copy.base.checked_add(1).ok_or_else(invalid)?,
                )?;
                shared.message = Some("Only Me copy saved on PWQ Server.".into());
            }
            Operation::Update(item) => {
                let body = shared.revision(&item)?;
                self.put_material(
                    http,
                    &format!("{path}/{}", item.id),
                    &body,
                    item.version.checked_add(1).ok_or_else(invalid)?,
                )?;
                shared.discussion = None;
                shared.message = Some("Server copy updated.".into());
            }
            Operation::Share(item, source) => {
                if item.version != 0 {
                    return Err(invalid());
                }
                let mut body = shared.publication(&item)?;
                if let Some(citation) = source {
                    citation.append(&mut body, &shared.campaign)?;
                }
                self.put_material(http, &format!("{path}/{}", Uuid::new_v4()), &body, 1)?;
                shared.message = Some("Copy shared on PWQ Server.".into());
            }
        }
        Ok(())
    }
}

impl Remote {
    pub(super) fn suspend_materials(&mut self) {
        self.reader.ui.shared = Arc::new(SharedMaterials {
            campaign: self.reader.ui.shared.campaign.clone(),
            ..SharedMaterials::default()
        });
    }

    fn campaign_visible(&self, id: &str) -> bool {
        uuid(id)
            && self
                .reader
                .ui
                .catalog
                .as_ref()
                .is_some_and(|c| c.sessions.iter().any(|s| s.campaign_id == id))
    }

    pub(super) fn refresh_materials(&mut self) -> io::Result<()> {
        let current = &self.reader.ui.shared;
        if current.campaign.is_empty() {
            return Ok(());
        }
        if !self.campaign_visible(&current.campaign) {
            self.reader.ui.shared = Arc::default();
            return Ok(());
        }
        let account = self.account.as_ref().ok_or_else(invalid)?;
        match account.load_materials(&self.http, current) {
            Ok(updated) => self.reader.ui.shared = Arc::new(updated),
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return Err(error),
            Err(_) => {
                self.suspend_materials();
                Arc::make_mut(&mut self.reader.ui.shared).message =
                    Some("Could not refresh shared entries.".into());
            }
        }
        Ok(())
    }

    pub(super) fn material_request(&mut self, request: Request) -> io::Result<()> {
        if (self.reader.ui.campaign_paused(&request.campaign) && !self.paused())
            || request.account.is_empty()
            || request.account != self.reader.ui.account_id
        {
            return Ok(());
        }
        let watch = matches!(request.operation, Operation::Watch);
        if watch {
            if !self.campaign_visible(&request.campaign) {
                self.reader.ui.shared = Arc::default();
                return Ok(());
            }
            if request.campaign != self.reader.ui.shared.campaign {
                self.reader.ui.shared = Arc::new(SharedMaterials {
                    campaign: request.campaign,
                    ..SharedMaterials::default()
                });
            }
        } else if request.campaign != self.reader.ui.shared.campaign
            || !self.campaign_visible(&request.campaign)
        {
            return Ok(());
        }
        if !self.reader.network.active || self.reader.ui.status != Status::Connected {
            self.suspend_materials();
            return Ok(());
        }
        if let Operation::Share(_, Some(source)) = &request.operation
            && (source.current(&self.reader.ui).is_none()
                || self.reader.saved.revision != source.version().to_string())
        {
            Arc::make_mut(&mut self.reader.ui.shared).message =
                Some("The session changed. Review the latest edits.".into());
            return Ok(());
        }
        let activity = Arc::make_mut(&mut self.reader.ui.shared);
        activity.busy = true;
        activity.message = None;
        self.reader.publish();
        if watch {
            return self.refresh_materials();
        }
        let account = self.account.as_ref().ok_or_else(invalid)?;
        let open = matches!(&request.operation, Operation::Review(job) if job.read_only())
            || matches!(
                request.operation,
                Operation::Open(..) | Operation::Image(..)
            );
        let shared = Arc::make_mut(&mut self.reader.ui.shared);
        let result = account.apply_operation(&self.http, shared, request.operation);
        shared.busy = false;
        let message = match result {
            Ok(()) if open => return Ok(()),
            Ok(()) => shared.message.take(),
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => return Err(e),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
                Some("This entry changed. Review the current version.".into())
            }
            Err(_) => Some(
                "Could not confirm the request. Check the shared entry before retrying.".into(),
            ),
        };
        self.refresh_materials()?;
        if self.reader.ui.shared.message.is_none() {
            Arc::make_mut(&mut self.reader.ui.shared).message = message;
        }
        Ok(())
    }
}
