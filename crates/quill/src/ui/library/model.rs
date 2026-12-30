//! Local cards are private. Only an explicit, reviewed save crosses the server boundary.
use super::*;
use serde::{Deserialize, Serialize};

pub(in crate::ui) use quill_design::composer::Audience;
pub(super) use quill_design::composer::Kind;

pub(super) trait KindLabel {
    fn label(self) -> &'static str;
}
impl KindLabel for Kind {
    fn label(self) -> &'static str {
        tr(self.label_key())
    }
}

pub(super) use quill_sync::knowledge::{CATEGORIES, ClaimStatus as Status};
pub(super) trait StatusLabel {
    fn label(self) -> &'static str;
}
impl StatusLabel for Status {
    fn label(self) -> &'static str {
        tr(self.label_key())
    }
}

// Source pointers belong to the private campaign. Sharing sends only the
// reviewed text and (if specified) the server-verifiable transcript citation.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(super) struct Source {
    pub label: String,
    pub target: SourceTarget,
}

#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(super) enum SourceTarget {
    Reference {
        document: Uuid,
        section: usize,
        heading: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        digest: Option<String>,
    },
    Highlight {
        session: Uuid,
        id: Uuid,
    },
    Passage {
        session: Uuid,
        line: Uuid,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        digest: Option<String>,
    },
    Markdown,
    Foundry,
}

// Kept only on the receiving private record. A digest, never a path or a
// document-supplied identifier, identifies a user-selected file.
#[derive(Clone, Deserialize, Serialize, PartialEq, Eq)]
pub(super) enum TransferOrigin {
    Local(Uuid),
    Markdown(String),
    LegendKeeper(String),
    WorldAnvil(String),
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Material {
    pub id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transfer_origin: Option<TransferOrigin>,
    pub title: String,
    pub text: String,
    pub kind: Kind,
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default)]
    pub status: Status,
    pub session: Option<Uuid>,
    pub line: Option<Uuid>,
    pub time: Option<String>,
    pub source_version: Option<u64>,
    // A local comparison only. Never embed an excerpt in a shared citation.
    pub digest: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub relations: BTreeMap<Uuid, Relation>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub pins: BTreeMap<Uuid, map::Pin>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "profile::Profile::empty")]
    pub profile: profile::Profile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<board::Progress>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<Uuid>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets: Vec<SecretBlock>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<Source>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_end: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<i64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<gallery::Illustration>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub local_files: Vec<files::Link>,
    pub png: Option<String>,
    #[serde(default)]
    pub has_image: bool,
    // Missing on older servers. Require an explicit negative before a
    // background text write so that a redacted citation cannot be cleared.
    #[serde(default, skip_serializing)]
    pub has_source: Option<bool>,
    #[serde(default, skip_serializing)]
    pub private_sync: bool,
    #[serde(default, skip_serializing)]
    pub private_relations: Option<BTreeMap<Uuid, Relation>>,
    #[serde(default, skip_serializing)]
    pub private_pull: bool,
    #[serde(default, skip_serializing)]
    pub changed_at: Option<String>,
    #[serde(default, skip_serializing)]
    pub pending_edits: usize,
    #[serde(default, skip_serializing)]
    pub unread: usize,
    #[serde(default, skip_serializing)]
    pub alerts: Vec<discussion::Alert>,
    pub version: u64,
    pub author: Option<Uuid>,
    pub visibility: Audience,
    pub recipients: Vec<Uuid>,
}

fn default_category() -> String {
    "Lore".into()
}

pub(super) type Key = (bool, Uuid);

impl Material {
    pub(super) fn preview_text(&self, limit: usize) -> String {
        quill_sync::knowledge::preview_text(&self.text, limit)
    }

    pub fn new(kind: Kind, title: String, text: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            transfer_origin: None,
            kind,
            title,
            text,
            category: "Lore".into(),
            status: Status::default(),
            session: None,
            line: None,
            time: None,
            source_version: None,
            digest: None,
            links: vec![],
            relations: BTreeMap::new(),
            pins: BTreeMap::new(),
            tags: vec![],
            profile: profile::Profile::default(),
            progress: None,
            related: vec![],
            secrets: vec![],
            sources: vec![],
            event_date: None,
            event_end: None,
            created: Some(jiff::Timestamp::now().as_second()),
            png: None,
            images: Vec::new(),
            local_files: Vec::new(),
            has_image: false,
            has_source: None,
            private_sync: false,
            private_relations: None,
            private_pull: false,
            changed_at: None,
            pending_edits: 0,
            unread: 0,
            alerts: vec![],
            version: 0,
            author: None,
            visibility: Audience::Private,
            recipients: Vec::new(),
        }
    }

    pub fn key(&self) -> Key {
        (self.author.is_some(), self.id)
    }

    pub fn valid_range(&self) -> bool {
        self.event_end.as_deref().is_none_or(|end| {
            quill_sync::knowledge::valid_date(end)
                && self.event_date.as_deref().is_some_and(|start| start <= end)
        })
    }

    pub fn date_range(&self) -> Option<String> {
        let start = self.event_date.as_ref()?;
        Some(
            self.event_end
                .as_ref()
                .map_or_else(|| start.clone(), |end| format!("{start} → {end}")),
        )
    }

    pub fn valid(&self) -> bool {
        !self.title.trim().is_empty()
            && self.title.len() <= 240
            && self.valid_range()
            && self.valid_images()
            && self.valid_files()
            && self.profile.valid()
            && self.tags.len() <= 32
            && self
                .tags
                .iter()
                .all(|v| v.len() <= 64 && !v.contains(char::is_control))
            && self.secrets.len() <= 32
            && self
                .secrets
                .iter()
                .all(|v| !v.text.trim().is_empty() && v.text.len() <= 16384)
            && !self.text.trim().is_empty()
            && self.line.is_some() == self.session.is_some()
            && self
                .event_date
                .as_ref()
                .is_none_or(|date| quill_sync::knowledge::valid_date(date))
    }

    pub(super) fn from_answer<'a>(
        answer: &quill_core::assistant::Answer,
        knowledge: bool,
        mut lookup: impl FnMut(Uuid, Uuid) -> Option<std::borrow::Cow<'a, Line>>,
    ) -> Option<Self> {
        let mut title = answer
            .question
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        title.truncate(title.floor_char_boundary(240));
        let mut item = Self::new(
            if knowledge {
                Kind::Knowledge
            } else {
                Kind::Note
            },
            title,
            answer.answer.clone(),
        );
        item.tags.push("assistant".into());
        for (number, &(session, line)) in answer.citations.iter().enumerate() {
            let row = lookup(session, line).filter(|r| r.session == session && r.id == line)?;
            item.sources.push(Source {
                label: format!(
                    "[{}] {} · {}",
                    number + 1,
                    row.speaker,
                    store::clock(row.time)
                ),
                target: SourceTarget::Passage {
                    session,
                    line,
                    digest: Some(source_digest(
                        &row.speaker,
                        &row.text,
                        row.actor.as_deref(),
                        &row.tag,
                    )),
                },
            });
        }
        Some(item)
    }

    pub(super) fn foundry_timeline(line: &Line) -> Option<Self> {
        let event = line.foundry.as_ref()?;
        let title = format!(
            "{} · {}",
            foundry::event_label(&event.kind),
            store::clock(line.time)
        );
        let who = event.token.as_ref().map_or_else(
            || event.user.clone(),
            |token| format!("{} · {token}", event.user),
        );
        let mut draft = Self::new(Kind::Knowledge, title, format!("{who}\n\n{}", line.text));
        draft.category = "Timeline".into();
        // Recording time belongs to the citation. It is not the story date.
        draft.cite(line);
        Some(draft)
    }

    pub fn cite(&mut self, line: &Line) {
        self.session = Some(line.session);
        self.line = Some(line.id);
        self.time = Some(store::clock(line.time));
        self.digest = Some(source_digest(
            &line.speaker,
            &line.text,
            line.actor.as_deref(),
            &line.tag,
        ));
        self.source_version = None;
    }

    pub fn subject(&self) -> (String, String) {
        (self.category.clone(), self.title.trim().to_lowercase())
    }

    pub fn matches(&self, query: &str) -> bool {
        query.is_empty()
            || self
                .tags
                .iter()
                .any(|tag| tag.to_lowercase().contains(query))
            || self
                .names()
                .any(|value| value.to_lowercase().contains(query))
            || [&self.profile.fields, &self.text, self.kind.label()]
                .iter()
                .any(|s| s.to_lowercase().contains(query))
            || (self.kind == Kind::Knowledge
                && [tr(&self.category), self.status.label()]
                    .iter()
                    .any(|s| s.to_lowercase().contains(query)))
    }

    pub fn set_audience(&mut self, visibility: Audience) {
        self.visibility = visibility;
        if visibility != Audience::Selected {
            self.recipients.clear();
        }
    }

    pub fn into_private(mut self) -> Self {
        if self.author.take().is_some() {
            self.id = Uuid::new_v4();
            self.transfer_origin = None;
            self.secrets.clear();
            self.local_files.clear();
            self.related.clear();
            self.relations.clear();
            self.pins.clear();
            self.profile = profile::Profile::default();
            self.event_date = None;
            self.event_end = None;
            self.progress = None;
            self.source_version = None;
            self.version = 0;
            self.changed_at = None;
            self.pending_edits = 0;
            self.unread = 0;
            self.alerts.clear();
        }
        self.set_audience(Audience::Private);
        self
    }
}

pub(super) fn source_digest(speaker: &str, text: &str, actor: Option<&str>, tag: &str) -> String {
    quill_sync::digest(json!([speaker, text, actor, tag]).to_string().as_bytes())
}

#[derive(Default, Deserialize, Serialize)]
pub(super) struct ToolAccess {
    pub assistant: Option<String>,
    pub mcp: Option<String>,
}

impl Material {
    pub(super) fn tool_revision(&self) -> String {
        let (kind, category, status) = match self.kind {
            Kind::Knowledge => (
                "knowledge",
                self.category.as_str(),
                Status::WIRE[self.status as usize],
            ),
            Kind::Handout => ("handout", "", ""),
            Kind::Note => ("note", "", ""),
        };
        quill_core::assistant::material_revision(
            self.id,
            kind,
            &self.title,
            &self.text,
            category,
            status,
        )
    }
}

// A generation prevents stale writes after another session of PWQ has modified
// this file. Never substitute an empty notebook for a damaged one.
#[derive(Default, Deserialize, Serialize)]
pub(super) struct Book {
    generation: u64,
    pub items: Vec<Material>,
    #[serde(default, skip_serializing_if = "worlds::World::empty")]
    pub world: worlds::World,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub inherited_entries: BTreeMap<Uuid, worlds::Origin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_origin: Option<(Uuid, worlds::Origin)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story_calendar: Option<quill_design::timeline::FantasyCalendar>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph_view: Option<(Uuid, explore::GraphView)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub graph_views: Vec<(Uuid, explore::GraphView, usize)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub arrangements: Vec<explore::Arrangement>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub saved_views: Vec<explore::SavedView>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tool_access: BTreeMap<Uuid, ToolAccess>,
    // Private annotations never form part of a share, draft, or copied item.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub discussions: BTreeMap<Uuid, discussion::Thread>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub claims: BTreeMap<Uuid, Vec<claims::Revision>>,
    pub drafts: [Option<Material>; 2],
}

impl Book {
    pub(super) fn generation(&self) -> u64 {
        self.generation
    }

    pub fn read(path: &std::path::Path) -> StorageResult<Self> {
        match std::fs::read(path) {
            Ok(data) => Ok(serde_json::from_slice(&data)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    pub fn change(
        &mut self,
        path: &std::path::Path,
        apply: impl FnOnce(&mut Self),
    ) -> StorageResult<()> {
        // Lock a stable sibling, not the file replaced by the atomic write.
        let folder = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing notebook folder"))?;
        std::fs::create_dir_all(folder)?;
        let lock = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("lock"))?;
        lock.try_lock()?;
        let result = self.change_locked(path, apply);
        // A child process started concurrently can briefly hold a duplicate
        // descriptor. Release even after a stale revision or failed write.
        let unlocked = lock.unlock();
        result?;
        unlocked?;
        Ok(())
    }

    fn change_locked(
        &mut self,
        path: &std::path::Path,
        apply: impl FnOnce(&mut Self),
    ) -> StorageResult<()> {
        let mut book = Self::read(path)?;
        if self.generation != book.generation {
            return Err(io::Error::other("Notebook changed").into());
        }
        apply(&mut book);
        book.generation = book
            .generation
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Invalid notebook generation"))?;
        store::write(path, &book)?;
        *self = book;
        Ok(())
    }
    pub(super) fn answer_source(&self, id: Uuid, revision: &str) -> Option<&Material> {
        if id.is_nil() || self.tool_access.get(&id)?.assistant.as_deref() != Some(revision) {
            return None;
        }
        let mut candidates = self.items.iter().filter(|item| item.id == id);
        let item = candidates.next()?;
        (candidates.next().is_none()
            && item.author.is_none()
            && item.visibility == Audience::Private
            && item.tool_revision() == revision)
            .then_some(item)
    }

    pub fn set_tool_access(
        &mut self,
        path: &std::path::Path,
        id: Uuid,
        mcp: bool,
        allow: bool,
    ) -> StorageResult<()> {
        let item = self
            .items
            .iter()
            .find(|i| i.id == id && i.author.is_none())
            .ok_or_else(|| io::Error::other("Entry unavailable"))?;
        let value = allow.then(|| item.tool_revision());
        self.change(path, |book| {
            let grants = book.tool_access.entry(id).or_default();
            if mcp {
                grants.mcp = value;
            } else {
                grants.assistant = value;
            }
            if grants.assistant.is_none() && grants.mcp.is_none() {
                book.tool_access.remove(&id);
            }
        })
    }
    pub fn save(
        &mut self,
        path: &std::path::Path,
        item: Material,
        slot: usize,
    ) -> StorageResult<()> {
        self.change(path, |book| {
            let item = item.into_private();
            if slot == 1 {
                book.commit_origin(item.id);
            }
            book.remember_claim(&item);
            book.tool_access.remove(&item.id);
            book.items.retain(|v| v.id != item.id);
            book.items.insert(0, item);
            book.drafts[slot] = None;
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recorded_turns_cite_the_visible_event_without_claiming_a_story_date() -> StorageResult<()> {
        let mut line: Line = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "session": Uuid::new_v4(), "sessionStart": 0., "time": 12.,
            "speaker": "Robin", "actor": "Guard", "source": "Foundry", "text": "Player turn",
            "foundry": {"id":"message", "kind":"turn","user":"Robin","token":"Guard","text":"Player turn"}
        }))?;
        let draft = Material::foundry_timeline(&line).expect("recorded turn");
        assert!(draft.valid());
        assert!(draft.kind == Kind::Knowledge && draft.status == Status::Unverified);
        assert!(draft.visibility == Audience::Private && draft.author.is_none());
        assert_eq!(draft.category, "Timeline");
        assert_eq!(draft.session, Some(line.session));
        assert_eq!(draft.line, Some(line.id));
        assert_eq!(draft.time, Some(store::clock(line.time)));
        assert!(draft.event_date.is_none() && draft.event_end.is_none());
        assert_eq!(draft.text, "Robin · Guard\n\nPlayer turn");
        assert!(draft.digest.is_some());
        line.foundry = None;
        assert!(Material::foundry_timeline(&line).is_none());
        Ok(())
    }

    #[test]
    fn assistant_answers_are_private_unverified_and_keep_all_citations_or_none() -> StorageResult<()>
    {
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        let answer = serde_json::from_value(
            serde_json::json!({"id":Uuid::new_v4(),"question":"Which beacon?","answer":"The old light [1]","citations":[[session,id]],"scope":{},"provenance":[]}),
        )?;
        let mut line: Line = serde_json::from_value(
            serde_json::json!({"session":session,"id":id,"sessionStart":0.,"time":5.,"speaker":"Robin","source":"Microphone","text":"The old light"}),
        )?;
        for knowledge in [true, false] {
            let draft = Material::from_answer(&answer, knowledge, |_, _| {
                Some(std::borrow::Cow::Borrowed(&line))
            })
            .expect("draft");
            assert!(
                draft.visibility == Audience::Private
                    && draft.status == Status::Unverified
                    && draft.author.is_none()
            );
            assert_eq!(draft.kind == Kind::Knowledge, knowledge);
            assert_eq!(draft.sources.len(), 1);
            assert!(
                matches!(draft.sources[0].target,SourceTarget::Passage{session:s,line:l,digest:Some(_)} if s==session && l==id)
            );
        }
        line.session = Uuid::new_v4();
        assert!(
            Material::from_answer(&answer, true, |_, _| Some(std::borrow::Cow::Borrowed(
                &line
            )))
            .is_none()
        );
        assert!(Material::from_answer(&answer, true, |_, _| None).is_none());
        Ok(())
    }
    #[test]
    fn draft_survives_restart_without_publishing_or_overwriting_a_stale_book() -> StorageResult<()>
    {
        let d = tempfile::tempdir()?;
        let file = d.path().join("Notebook.json");
        let mut book = Book::default();
        let mut item = Material::new(Kind::Note, "Letter".into(), "The ferry".into());
        assert!(item.matches("ferry"));
        assert!(item.visibility == Audience::Private);
        item.visibility = Audience::Selected;
        item.recipients.push(Uuid::new_v4());
        item.author = Some(Uuid::new_v4());
        let old_id = item.id;
        book.change(&file, |b| b.drafts[0] = Some(item.into_private()))?;
        let mut restored = Book::read(&file)?;
        let draft = restored.drafts[0].take().expect("recovered draft");
        assert!(
            draft.visibility == Audience::Private
                && draft.recipients.is_empty()
                && draft.author.is_none()
        );
        assert_ne!(old_id, draft.id);
        restored.save(&file, draft, 0)?;
        assert!(book.change(&file, |_| {}).is_err());
        assert_eq!(Book::read(&file)?.items[0].text, "The ferry");
        std::fs::write(&file, b"notebook?")?;
        assert!(Book::read(&file).is_err());
        Ok(())
    }

    #[test]
    fn cited_notes_need_assistant_access_to_the_same_revision() {
        let note = Material::new(Kind::Note, "Beacon".into(), "At dusk".into());
        let id = note.id;
        let revision = note.tool_revision();
        let mut book = Book::default();
        book.items.push(note);
        book.tool_access.entry(id).or_default().mcp = Some(revision.clone());
        assert!(book.answer_source(id, &revision).is_none());
        book.tool_access.entry(id).or_default().assistant = Some(revision.clone());
        assert!(book.answer_source(id, &revision).is_some());
        book.items.push(book.items[0].clone());
        assert!(book.answer_source(id, &revision).is_none());
        book.items.truncate(1);
        book.items[0].text.push('!');
        assert!(book.answer_source(id, &revision).is_none());
    }
    #[test]
    fn grants_require_the_saved_revision_and_are_independent() -> StorageResult<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("Notebook.json");
        let mut book = Book::default();
        let note = Material::new(Kind::Knowledge, "Lantern".into(), "Light".into());
        let id = note.id;
        book.save(&path, note.clone(), 1)?;
        let mut stale = Book::read(&path)?;
        book.set_tool_access(&path, id, true, true)?;
        assert!(stale.set_tool_access(&path, id, false, true).is_err());
        book.set_tool_access(&path, id, false, true)?;
        book.set_tool_access(&path, id, true, false)?;
        assert!(book.tool_access[&id].mcp.is_none());
        assert_eq!(book.tool_access[&id].assistant, Some(note.tool_revision()));
        book.save(&path, note, 1)?;
        assert!(Book::read(&path)?.tool_access.is_empty());
        Ok(())
    }

    #[test]
    fn knowledge_accepts_no_source_or_a_complete_citation_and_separates_subjects() {
        let mut claim = Material::new(Kind::Knowledge, "North".into(), "Hidden".into());
        assert!(claim.status == Status::Unverified);
        assert!(claim.valid());
        claim.event_date = Some("2026-02-29".into());
        assert!(!claim.valid());
        claim.event_date = Some("2028-02-29".into());
        claim.session = Some(Uuid::new_v4());
        assert!(!claim.valid());
        claim.line = Some(Uuid::new_v4());
        assert!(claim.valid());
        let key = claim.subject();
        claim.title = " NORTH ".into();
        assert_eq!(key, claim.subject());
        claim.category = "Location".into();
        assert_ne!(key, claim.subject());
    }
}
