//! All requests use the signed-in device and the campaign selected on this desktop.
//! Never derive privileges from the local GM speaker label.
use super::*;
use crate::server::Api;
use discussion::{Change, Cursor, Thread};
use serde::Deserialize;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone)]
pub(super) struct Target {
    pub url: String,
    pub name: String,
    workspace: Uuid,
    account: Option<Uuid>,
    campaign: Uuid,
    pub(super) stop: Arc<AtomicBool>,
}

impl Target {
    pub(super) fn open(app: &Desktop) -> Option<Self> {
        let campaign = app.active?;
        let (url, workspace, stop) =
            app.server
                .material_link(&app.settings.root, campaign, app.materials.selection)?;
        Some(Self {
            url: url.to_owned(),
            name: workspace.name.clone(),
            workspace: workspace.id,
            account: workspace.user_id,
            campaign,
            stop,
        })
    }
    pub(super) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.stop, &other.stop)
            && self.workspace == other.workspace
            && self.account == other.account
            && self.url == other.url
            && self.campaign == other.campaign
    }
    pub(super) fn path(&self) -> String {
        format!(
            "workspaces/{}/campaigns/{}/materials",
            self.workspace, self.campaign
        )
    }
}

#[derive(Deserialize)]
struct Access {
    #[serde(default)]
    default_visibility: Audience,
    id: Uuid,
    user_id: Uuid,
    campaign_id: Option<Uuid>,
    #[serde(default)]
    campaign_roles: BTreeMap<Uuid, String>,
    #[serde(default)]
    departed_campaigns: Vec<Uuid>,
}

impl Access {
    fn includes(&self, campaign: Uuid) -> bool {
        !campaign.is_nil()
            && !self.departed_campaigns.contains(&campaign)
            && (self.campaign_id.is_none_or(|id| id == campaign)
                || self.campaign_roles.contains_key(&campaign))
    }

    // Only the fresh campaign roster knows the effective role. A second
    // invitation can have a narrower role than the original workspace grant.
    fn roster_role(&self, members: &[Member]) -> Option<String> {
        let mut seen = BTreeSet::new();
        if members
            .iter()
            .any(|member| member.user_id.is_nil() || !seen.insert(member.user_id))
        {
            return None;
        }
        members
            .iter()
            .find(|member| member.user_id == self.user_id)?
            .role
            .clone()
    }
}
#[derive(Deserialize)]
pub(super) struct Member {
    #[serde(default)]
    role: Option<String>,
    pub user_id: Uuid,
    pub name: String,
    campaign_id: Option<Uuid>,
}

impl Member {
    pub(super) fn is_gm(&self) -> bool {
        self.role.as_deref() == Some("owner")
    }
}

pub(super) struct Snapshot {
    pub default_visibility: Audience,
    pub items: Vec<Material>,
    pub members: Vec<Member>,
    pub user: Uuid,
    role: String,
}

impl Snapshot {
    #[cfg(any(test, pwq_knowledge_capture))]
    pub(super) fn for_test(user: Uuid, role: &str, items: Vec<Material>) -> Self {
        Self {
            user,
            role: role.into(),
            default_visibility: Audience::Private,
            items,
            members: vec![],
        }
    }
    pub fn gm(&self) -> bool {
        self.role == "owner"
    }
    pub fn editor(&self) -> bool {
        matches!(self.role.as_str(), "owner" | "editor")
    }
    pub fn may_discuss(&self) -> bool {
        self.editor() || self.role == "player"
    }
    pub fn may_edit(&self, item: &Material) -> bool {
        (self.editor()
            || (self.role == "player"
                && item.kind != Kind::Handout
                && item.status != Status::Confirmed))
            && item.author.is_none_or(|author| author == self.user)
    }
    pub fn name(&self, id: Uuid) -> &str {
        self.members
            .iter()
            .find(|m| m.user_id == id)
            .map_or_else(|| tr("Former member"), |m| m.name.as_str())
    }
    pub fn audience(&self, item: &Material) -> String {
        if item.visibility == Audience::Selected && !item.recipients.is_empty() {
            item.recipients
                .iter()
                .map(|&id| self.name(id))
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            tr(item.visibility.label_key()).to_owned()
        }
    }
    pub(super) fn read(api: &Api, target: &Target) -> Option<Self> {
        let access = api
            .get::<Vec<Access>>("workspaces")
            .ok()?
            .into_iter()
            .find(|a| {
                a.id == target.workspace
                    && target.account.is_none_or(|id| id == a.user_id)
                    && a.includes(target.campaign)
            })?;
        let mut members: Vec<Member> = api
            .get(&format!(
                "workspaces/{}/members?campaign_id={}",
                target.workspace, target.campaign
            ))
            .ok()?;
        members.retain(|m| m.campaign_id.is_none_or(|id| id == target.campaign));
        let role = access.roster_role(&members)?;
        let mut items: Vec<Material> = api.get(&target.path()).ok()?;
        // A remote response may never introduce local source pointers or
        // impersonate a private item, including when copied into a local draft.
        for item in &mut items {
            item.author?;
            if !item.local_files.is_empty()
                || !item.valid_images()
                || item.images.iter().any(|image| image.png.is_some())
                || item.png.is_some()
            {
                return None;
            }
            item.links.clear();
            item.relations.clear();
            if item.private_sync {
                if let Some(labels) = item.private_relations.take()
                    && item.visibility == Audience::Private
                    && item.author == Some(access.user_id)
                    && labels
                        .iter()
                        .all(|(id, label)| item.related.contains(id) && *label != Relation::Link)
                {
                    item.relations = labels;
                } else {
                    item.private_sync = false;
                }
            }
            item.pins.clear();
            item.profile = profile::Profile::default();
            item.sources.clear();
            if !item.valid_range()
                || item
                    .event_date
                    .as_deref()
                    .is_some_and(|s| !quill_sync::knowledge::valid_date(s))
            {
                item.private_sync = false;
                item.event_date = None;
                item.event_end = None;
                item.progress = None;
            }
            item.created = None;
            item.digest = None;
        }
        Some(Self {
            items,
            members,
            user: access.user_id,
            default_visibility: access.default_visibility,
            role,
        })
    }
}

pub(super) struct Remote {
    pub target: Target,
    pub batch: Option<document_sync::bulk::Review>,
    pub data: Option<Snapshot>,
    pub busy: bool,
    request: Uuid,
    pub writing: bool,
    pub reviewing: Option<Uuid>,
    pub next: Instant,
}

struct Delivery {
    action: Action,
    ok: bool,
    data: Option<Snapshot>,
    image: Option<Arc<gpui::Image>>,
    discussion: Option<(Cursor, Thread)>,
}

pub(super) enum Action {
    Load,
    Discuss(Cursor, Change),
    Review(Box<review::Job>),
    Verify(Box<preview::Verification>),
    Save(Box<Material>, bool),
    SyncText(document_sync::Pending),
    CreatePrivate(Box<document_sync::bulk::Job>),
    Reveal(Uuid, u64, Uuid, bool),
    Remove(Uuid, u64),
    Unshare(Uuid, u64),
    Image(Uuid, u64, Option<Uuid>),
}

impl Action {
    // Validate a new citation against the published text and let the server
    // enforce that exact revision inside its write transaction.
    fn run(&mut self, api: &Api, target: &Target) -> StorageResult<Option<String>> {
        let path = target.path();
        match self {
            Self::Load => {}
            Self::Review(job) => job.run(api, &path)?,
            Self::Discuss(cursor, change) => change.write(api, &path, *cursor)?,
            Self::Reveal(id, base, block, revealed) => {
                api.put(
                    &format!("{path}/{id}/secrets/{block}"),
                    &json!({"base":base,"revealed":revealed}),
                )?;
            }
            Self::CreatePrivate(job) => job.send(api, target)?,
            Self::SyncText(pending) => pending.send(api, &path)?,
            Self::Save(item, gm) => {
                if !item.local_files.is_empty() {
                    return Err(io::Error::from(io::ErrorKind::InvalidData).into());
                }
                let mut source_version = item.source_version;
                if let (Some(line), Some(session), Some(digest)) =
                    (item.line, item.session, &item.digest)
                {
                    let source: serde_json::Value = api.get(&format!(
                        "workspaces/{}/sessions/{}/{session}",
                        target.workspace, target.campaign
                    ))?;
                    let line = line.to_string();
                    let row = source["lines"]
                        .as_array()
                        .and_then(|rows| rows.iter().find(|r| r["id"] == line))
                        .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?;
                    let current = source_digest(
                        row["speaker"]
                            .as_str()
                            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?,
                        row["text"]
                            .as_str()
                            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?,
                        row["actor"].as_str(),
                        row["tag"]
                            .as_str()
                            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?,
                    );
                    if *digest != current {
                        return Err(io::Error::from(io::ErrorKind::InvalidData).into());
                    }
                    source_version = Some(
                        source["version"]
                            .as_u64()
                            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidData))?,
                    );
                }
                let mut data = json!({
                    "base":item.version, "kind":item.kind, "title":item.title, "text":item.text,
                    "status":item.status, "visibility":item.visibility, "recipients":item.recipients,
                    "source_version":source_version, "session":item.session, "line":item.line,
                    "png": if item.kind!=Kind::Knowledge {item.png.as_deref()} else {None}
                });
                if item.kind != Kind::Knowledge {
                    data["images"] = json!(item.images);
                    data["tags"] = json!(item.tags);
                    data["related"] = json!(item.related);
                    if *gm {
                        data["secrets"] = json!(item.secrets);
                    }
                }
                if item.kind == Kind::Knowledge && !item.category.is_empty() {
                    data["category"] = json!(item.category);
                }
                let suffix = if item.images.is_empty() {
                    ""
                } else {
                    "/illustrated"
                };
                api.put(&format!("{path}/{}{suffix}", item.id), &data)?;
            }
            Self::Verify(check) => check.read(api, &path),
            Self::Remove(id, version) => {
                api.remove_material(&format!("{path}/{id}?base={version}"))?
            }
            Self::Unshare(id, version) => {
                api.put(&format!("{path}/{id}/unshare"), &json!({"base":version}))?;
            }
            Self::Image(id, version, Some(image)) => {
                return Ok(Some(
                    api.get(&format!("{path}/{id}/images/{image}?base={version}"))?,
                ));
            }
            Self::Image(id, version, None) => {
                return Ok(Some(api.get(&format!("{path}/{id}/image?base={version}"))?));
            }
        }
        Ok(None)
    }
}

impl Desktop {
    pub(super) fn ensure_connection(&mut self, cx: &Context<Self>) {
        #[cfg(pwq_knowledge_capture)]
        if self.settings.demo && self.materials.public_link.is_some() {
            return;
        }
        let target = Target::open(self);
        let remote = &mut self.materials.remote;
        if !matches!((&remote,&target),(Some(r),Some(t)) if r.target.same(t)) {
            if remote.is_some() {
                for f in &mut self.materials.filters {
                    f.unread = false;
                }
                self.materials.discussion.disconnect();
                self.materials.review = None;
                self.materials.verified_citation = None;
                self.materials.public_link = None;
                self.materials.secret_confirmation = None;
                self.materials.share = None;
                self.materials.confirm = None;
                if self.materials.edit.as_ref().is_some_and(Editor::online) {
                    self.materials.edit = None;
                }
                self.materials.gallery.retain_visible(None);
                self.materials.image = None;
            }
            *remote = target.map(|target| Remote {
                batch: None,
                target,
                data: None,
                next: Instant::now(),
                busy: false,
                request: Uuid::nil(),
                writing: false,
                reviewing: None,
            });
        }
        if remote
            .as_ref()
            .is_some_and(|r| !r.busy && r.next <= Instant::now())
        {
            self.request_materials(Action::Load, cx);
        }
    }

    pub(super) fn request_materials(&mut self, action: Action, cx: &Context<Self>) {
        let Some(target) = Target::open(self) else {
            return;
        };
        let cursor = self.materials.discussion.cursor(self.materials.server());
        let Some(remote) = self
            .materials
            .remote
            .as_mut()
            .filter(|r| !r.busy && r.target.same(&target))
        else {
            return;
        };
        let Some(api) = self.server.client_for(&target.url, &target.stop) else {
            return;
        };
        let request = Uuid::new_v4();
        remote.request = request;
        remote.writing = matches!(
            action,
            Action::Save(..) | Action::SyncText(..) | Action::CreatePrivate(..)
        );
        remote.reviewing = match &action {
            Action::Review(job) => Some(job.id()),
            _ => None,
        };
        remote.busy = true;
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let work = target.clone();
            let delivery = runtime
                .spawn_blocking(move || {
                    let mut action=action;
                    let result = action.run(&api, &work);
                    let data = if matches!(action, Action::Image(..)) && result.is_ok() {
                        None
                    } else {
                        Snapshot::read(&api, &work)
                    };
                    let discussion = cursor.and_then(|c| {
                        let snapshot = data.as_ref()?;
                        if !c.valid_for(&snapshot.items) { return None; }
                        let latest = result.is_ok() && matches!(&action, Action::Discuss(_, change) if change.writes_comment());
                        c.read(&api, &work.path(), latest).ok()
                    });
                    let image = result
                        .as_ref()
                        .ok()
                        .and_then(|s| s.as_deref())
                        .and_then(decode_image);
                    Some(Delivery {
                        action,
                        ok: result.is_ok(),
                        data,
                        image,
                        discussion,
                    })
                })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                if !target.stop.load(Ordering::Acquire)
                    && Target::open(app).is_some_and(|t| target.same(&t))
                {
                    app.materials_received(request, delivery, cx);
                }
            });
        })
        .detach();
    }

    fn materials_received(
        &mut self,
        request: Uuid,
        delivery: Option<Delivery>,
        cx: &mut Context<Self>,
    ) {
        let m = &mut self.materials;
        let Some(remote) = m.remote.as_mut().filter(|r| r.request == request) else {
            return;
        };
        remote.busy = false;
        m.public_link = None;
        remote.writing = false;
        remote.reviewing = None;
        remote.next = Instant::now() + Duration::from_secs(30);
        // Wake the visible workspace even when the desktop is idle.
        m.refresh = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_secs(30))
                .await;
            let _ = this.update(cx, |_, cx| cx.notify());
        }));
        cx.notify();
        let Some(Delivery {
            action,
            ok,
            data,
            image,
            discussion,
        }) = delivery
        else {
            // A failed refresh must hide fetched content, but the user's new
            // unsent draft can stay in memory while this connection retries.
            if m.edit.as_ref().is_some_and(|e| e.item.author.is_some()) {
                m.edit = None;
            }
            m.share = None;
            m.secret_confirmation = None;
            m.gallery.retain_visible(None);
            remote.batch = None;
            remote.data = None;
            m.verified_citation = None;
            m.discussion.receive(None, None);
            m.review = None;
            m.image = None;
            return;
        };
        if let Action::Image(id, version, illustration) = action
            && ok
        {
            if let Some(image) = image {
                if let Some(picture) = illustration {
                    m.gallery.put((true, id), version, picture, image);
                } else {
                    m.image = Some(((true, id), version, image));
                }
            } else {
                self.error = Some(tr("Could not open this image.").into());
            }
            return;
        }
        let mut completed = None;
        let reconcile = ok && matches!(action, Action::Load | Action::SyncText(..));
        // Do not retain a prior reader check across a snapshot refresh.
        m.verified_citation = None;
        if let Action::Verify(check) = action {
            if data
                .as_ref()
                .is_some_and(|data| check.current(m.share.as_ref(), m.preview_recipient, data))
            {
                m.verified_citation = Some(check);
            }
        } else if let Action::Review(job) = action {
            if ok {
                m.review = data
                    .as_ref()
                    .and_then(|d| review::Panel::receive(*job, d, cx));
            } else {
                self.error = Some(job.failed_message().into());
            }
        } else if let Action::Discuss(cursor, change) = &action {
            if ok {
                m.discussion.acknowledge((true, cursor.id), change, cx);
            } else {
                self.error = Some(tr("Could not update the discussion. Check access and refresh before retrying.").into());
            }
        } else if let Action::CreatePrivate(job) = action {
            completed = Some(job);
        } else if matches!(action, Action::SyncText(..)) {
            if !ok {
                self.error = Some(tr("Document sync needs review. Both copies were kept.").into());
            }
        } else if !matches!(action, Action::Load) {
            if ok {
                m.confirm = None;
                if let Action::Save(item, _) = action {
                    m.share = None;
                    m.edit = None;
                    m.selected[usize::from(item.kind == Kind::Knowledge)] = Some((true, item.id));
                }
            } else if matches!(action, Action::Image(..)) {
                self.error = Some(tr("Could not open this image.").into());
            } else {
                self.error=Some(tr("Could not save. Check access and compare the latest material and source before retrying.").into());
            }
        }
        if remote.data.as_ref().is_some_and(|old| {
            data.as_ref()
                .is_none_or(|d| old.user != d.user || old.role != d.role)
        }) || m.edit.as_ref().is_some_and(|e| {
            e.item.author.is_some()
                && data
                    .as_ref()
                    .is_none_or(|d| !d.items.iter().any(|i| i.id == e.item.id))
        }) {
            if m.edit.as_ref().is_some_and(|e| {
                e.item.author.is_some()
                    || e.destination
                        .is_some_and(|user| data.as_ref().is_some_and(|s| s.user != user))
            }) {
                m.edit = None;
            }
            remote.batch = None;
            m.share = None;
            m.confirm = None;
            for f in &mut m.filters {
                f.unread = false;
            }
            m.discussion.disconnect();
            m.review = None;
        }
        if m.review
            .as_ref()
            .is_some_and(|p| data.as_ref().is_none_or(|d| !p.valid(d)))
        {
            m.review = None;
            self.error =
                Some(tr("Review failed. Check access and compare the latest version.").into());
        }
        m.discussion.receive(data.as_ref(), discussion);
        m.gallery.retain_visible(data.as_ref());
        remote.data = data;
        if let Some(((true, id), version, _)) = &m.image
            && !remote
                .data
                .as_ref()
                .is_some_and(|d| d.items.iter().any(|v| v.id == *id && v.version == *version))
        {
            m.image = None;
        }
        if let Some(job) = completed {
            self.finish_private_uploads(*job, cx);
        } else if reconcile {
            self.reconcile_documents(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_and_shared_rows_remain_distinct_and_legacy_categories_load() -> StorageResult<()> {
        let id = Uuid::new_v4();
        let author = Uuid::new_v4();
        let source = Uuid::new_v4();
        let claim: Material = serde_json::from_value(json!({
            "id":id,"author":author,"version":2,"kind":"knowledge","title":"The ferry",
            "text":"A second boat","visibility":"campaign","recipients":[],
            "session":Uuid::new_v4(),"line":source,"time":"23:38:44",
            "status":"statement","source_version":4
        }))?;
        assert_eq!(claim.category, "Lore");
        assert!(claim.status == Status::Statement);
        assert_eq!(claim.key(), (true, id));
        let local = claim.into_private();
        assert!(local.author.is_none() && local.visibility == Audience::Private);
        assert_eq!(local.line, Some(source));
        assert_ne!(local.id, id);
        Ok(())
    }

    #[test]
    fn second_campaign_uses_its_own_roster_even_for_a_workspace_gm() -> StorageResult<()> {
        let (first, second, user) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        let mut access: Access = serde_json::from_value(json!({
            "id":Uuid::new_v4(),"campaign_id":first,"role":"owner","user_id":user,
            "campaign_roles":{second.to_string():"player"}
        }))?;
        assert!(access.includes(first) && access.includes(second));
        assert!(!access.includes(Uuid::new_v4()));
        let member = json!({"user_id":user,"role":"player","name":"Finch","campaign_id":second});
        let mut roster: Vec<Member> = serde_json::from_value(json!([member]))?;
        assert_eq!(access.roster_role(&roster).as_deref(), Some("player"));
        assert!(access.roster_role(&[]).is_none());
        roster.push(serde_json::from_value(member)?);
        assert!(access.roster_role(&roster).is_none());
        access.departed_campaigns.push(second);
        assert!(!access.includes(second));
        Ok(())
    }

    #[test]
    fn server_membership_controls_authorship_and_confirmation() {
        let mut data = Snapshot {
            default_visibility: Audience::Private,
            user: Uuid::new_v4(),
            members: vec![],
            items: vec![],
            role: "player".into(),
        };
        let mut item = Material::new(Kind::Knowledge, String::new(), String::new());
        assert!(data.may_edit(&item));
        item.status = Status::Confirmed;
        assert!(!data.may_edit(&item));
        data.role = "editor".into();
        assert!(data.may_edit(&item) && !data.gm());
        item.author = Some(Uuid::new_v4());
        data.role = "owner".into();
        assert!(!data.may_edit(&item));
        item.author = Some(data.user);
        assert!(data.may_edit(&item));
        data.role = "viewer".into();
        assert!(!data.may_edit(&item));
    }
}

#[cfg(pwq_knowledge_capture)]
impl Remote {
    pub(super) fn capture_handout(campaign: Uuid, user: Uuid, item: Material) -> Self {
        Self {
            target: Target {
                url: "https://quill.example.invalid".into(),
                name: "Lantern Coast".into(),
                workspace: Uuid::new_v4(),
                account: Some(user),
                campaign,
                stop: Arc::default(),
            },
            data: Some(Snapshot::for_test(user, "owner", vec![item])),
            batch: None,
            busy: false,
            request: Uuid::nil(),
            writing: false,
            reviewing: None,
            next: Instant::now(),
        }
    }
}
