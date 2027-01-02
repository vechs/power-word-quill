//! Campaign-scoped Notebook and Knowledge. Ordinary saves are device-private.
//! Server publication is a separate, reviewed action for one item at a time.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
mod board;
mod compare;
mod curation;
pub(super) use curation::KnowledgeBatch;
pub(super) use view::choice;
mod claims;
mod fantasy;
mod files;
mod foundry_copies;
mod worlds;
pub(super) use foundry_copies::Copies;
mod gallery;
mod handouts;
pub(super) use handouts::FoundrySource;
mod inventory;
pub(super) use inventory::FoundryItem;
mod journal;
mod lookup;
mod tool_review;
pub(super) use lookup::{CampaignSearch, PendingLink};
mod transfer;
use board::{collection, collection_color, collection_icon, collection_name, entry_origin};
mod coverage;
mod discussion;
mod document_sync;
pub(super) use coverage::coverage;
mod explore;
mod map;
pub(super) use map::SceneDraft;
mod model;
mod notebook;
use quill_sync::material_protocol::SecretBlock;
pub(crate) mod portable_views;
mod preview;
mod profile;
mod public_link;
mod publication;
mod recovery;
mod relationships;
mod remote;
pub(crate) use recovery::recover_documents;
mod review;
use quill_design::graph::Relation;
use relationships::RelationLabel;
mod sources;
mod view;
pub(super) use model::Audience;
use model::*;
use remote::{Action, Remote, Snapshot};

impl Editor {
    fn online(&self) -> bool {
        self.destination.is_some() || self.item.author.is_some()
    }
}
struct Editor {
    // Bind an unsaved server draft to the current user, without pretending it
    // already has a server revision or adding it to the private book.
    destination: Option<Uuid>,
    item: Material,
    title: Field,
    body: Field,
    date: Field,
    end: Field,
    tags: Field,
    aliases: Field,
    fields: Field,
    details: bool,
    relation: Option<Uuid>,
    pin_target: Option<Uuid>,
    cover: Option<Arc<gpui::Image>>,
    secrets: Vec<(Uuid, Field, Subscription)>,
    descriptions: Vec<(Uuid, Field, Subscription)>,
    file_labels: Vec<(Uuid, Field, Subscription)>,
    preview: bool,
    _changes: [Subscription; 7],
    dirty: bool,
    timer: Option<Task<()>>,
    suggestions: Option<sources::LinkReview>,
    link_scan: Option<Task<()>>,
    source_page: Option<usize>,
    source_tab: sources::Tab,
    search: Field,
    _search: Subscription,
}

#[derive(Default)]
struct Filter {
    tools: bool,
    atlas: bool,
    unread: bool,
    query: Option<(Field, Subscription)>,
    kind: Option<Kind>,
    status: Option<Status>,
    category: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct Materials {
    path: Option<PathBuf>,
    campaign: Option<Uuid>,
    book: Book,
    explore: explore::State,
    calendar_setup: Option<fantasy::Setup>,
    world_open: bool,
    world_preview: Option<worlds::Preview>,
    board: board::Board,
    journal: journal::Journal,
    mentions: Option<sources::Mentions>,
    transfer: transfer::Transfer,
    failed: bool,
    selected: [Option<Key>; 2],
    filters: [Filter; 2],
    edit: Option<Editor>,
    share: Option<Material>,
    preview_recipient: Option<Uuid>,
    verified_citation: Option<Box<preview::Verification>>,
    audience_confirmation: Option<publication::AudienceChange>,
    tool_access_panel: Option<Uuid>,
    public_link: Option<public_link::Panel>,
    secret_confirmation: Option<(Key, u64, Uuid)>,
    confirm: Option<(Key, u64, bool)>,
    pub(super) selection: Option<Uuid>,
    remote: Option<Remote>,
    image: Option<(Key, u64, Arc<gpui::Image>)>,
    gallery: gallery::Gallery,
    file_preview: Option<files::Preview>,
    refresh: Option<Task<()>>,
    discussion: discussion::Panel,
    review: Option<review::Panel>,
}

impl Materials {
    pub(super) fn writing_online(&self, cx: &Context<Desktop>) -> bool {
        self.edit.as_ref().is_some_and(Editor::online)
            || self.share.is_some()
            || self.review.is_some()
            || self.discussion.writing_online(cx)
            || self.remote.as_ref().is_some_and(|r| r.writing)
    }

    pub(super) fn sign_out(&mut self) {
        self.public_link = None;
        self.verified_citation = None;
        self.secret_confirmation = None;
        self.selection = None;
        self.remote = None;
        self.image = None;
        self.gallery = gallery::Gallery::default();
        self.clear_server_filters();
        self.discussion.disconnect();
        self.review = None;
        self.share = None;
        if self.edit.as_ref().is_some_and(Editor::online) {
            self.edit = None;
        }
        self.confirm = None;
    }

    fn clear_server_filters(&mut self) {
        for f in &mut self.filters {
            f.unread = false;
        }
    }
    fn begin_share(&mut self, mut proposal: Material) {
        self.file_preview = None;
        proposal.local_files.clear();
        self.preview_recipient = None;
        self.verified_citation = None;
        self.audience_confirmation = None;
        self.share = Some(proposal);
    }

    fn server(&self) -> Option<&Snapshot> {
        self.remote.as_ref()?.data.as_ref()
    }
    fn all(&self) -> impl Iterator<Item = &Material> {
        self.book
            .items
            .iter()
            .chain(self.server().into_iter().flat_map(|s| s.items.iter()))
    }
    fn find(&self, key: Key) -> Option<&Material> {
        self.all().find(|v| v.key() == key)
    }
    fn editing(&self, knowledge: bool) -> bool {
        self.edit
            .as_ref()
            .is_some_and(|e| (e.item.kind == Kind::Knowledge) == knowledge)
    }
    fn current(&self, cx: &Context<Desktop>) -> Option<Material> {
        let edit = self.edit.as_ref()?;
        let mut item = edit.item.clone();
        item.title = edit.title.read(cx).as_str().trim().into();
        item.text = edit.body.read(cx).as_str().into();
        for (picture, (_, field, _)) in item.images.iter_mut().zip(&edit.descriptions) {
            picture.alt = field.read(cx).as_str().trim().to_owned();
        }
        for link in &mut item.local_files {
            let (_, label, _) = edit.file_labels.iter().find(|(id, _, _)| *id == link.id)?;
            link.description = label.read(cx).as_str().trim().to_owned();
        }
        item.tags = notebook::tags(edit.tags.read(cx).as_str());
        if item.kind == Kind::Knowledge && item.author.is_none() {
            item.profile.aliases = notebook::tags(edit.aliases.read(cx).as_str());
            item.profile.fields = edit.fields.read(cx).as_str().into();
        }
        item.secrets = edit
            .secrets
            .iter()
            .map(|(id, f, _)| {
                let text = f.read(cx).as_str().to_owned();
                let revealed = edit
                    .item
                    .secrets
                    .iter()
                    .any(|s| s.id == *id && s.text == text && s.revealed);
                SecretBlock {
                    id: *id,
                    text,
                    revealed,
                }
            })
            .collect();
        let raw = edit.date.read(cx).as_str().trim();
        item.event_date = (!raw.is_empty()).then(|| fantasy::stored(self.book.fantasy(), raw));
        let raw = edit.end.read(cx).as_str().trim();
        item.event_end = (!raw.is_empty()).then(|| fantasy::stored(self.book.fantasy(), raw));
        Some(item)
    }
    fn save_draft(&mut self, item: Option<Material>, slot: usize) -> StorageResult<()> {
        let path = self
            .path
            .as_deref()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))?;
        self.book.change(path, |book| {
            if slot == 1 && item.is_none() {
                book.pending_origin = None;
            }
            book.drafts[slot] = item;
        })
    }
    fn clear_new_draft(&mut self, slot: usize, id: Uuid) -> StorageResult<()> {
        match &self.book.drafts[slot] {
            None => Ok(()),
            Some(old) if old.id == id => self.save_draft(None, slot),
            Some(_) => Err(io::Error::from(io::ErrorKind::AlreadyExists).into()),
        }
    }

    fn busy(&self) -> bool {
        self.remote.as_ref().is_some_and(|r| r.busy)
    }
    fn notebook_entries(&self, cx: &Context<Desktop>) -> Vec<&Material> {
        let filter = &self.filters[0];
        let needle = filter
            .query
            .as_ref()
            .map(|(field, _)| field.read(cx).as_str().trim().to_lowercase())
            .unwrap_or_default();
        self.all()
            .filter(|item| {
                (!filter.unread || self.server().is_none() || item.unread > 0)
                    && item.kind != Kind::Knowledge
                    && filter.kind.is_none_or(|k| k == item.kind)
                    && item.matches(&needle)
            })
            .collect()
    }
}

impl Desktop {
    fn prepare_materials(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.prepare_local_book(cx) {
            return false;
        }
        self.ensure_connection(cx);
        true
    }

    fn prepare_local_book(&mut self, cx: &mut Context<Self>) -> bool {
        let path = self.library().map(|lib| lib.folder.join("Notebook.json"));
        if self.materials.path != path || self.materials.campaign != self.active {
            if !self.flush_material_draft(cx) {
                return false;
            }
            let book = path.as_deref().map(Book::read).transpose();
            self.materials = Materials {
                path,
                campaign: self.active,
                failed: book.is_err(),
                book: book.ok().flatten().unwrap_or_default(),
                ..Materials::default()
            };
        }
        !self.materials.failed && self.materials.path.is_some()
    }

    pub(super) fn knowledge_workspace(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.explore_knowledge(cx)
    }

    pub(super) fn note_from_line(&mut self, line: &Line, knowledge: bool, cx: &mut Context<Self>) {
        let Some(data) = &self.transcript else {
            return;
        };
        if data.binned.contains(&line.id) || !data.sessions.iter().any(|s| s.id == line.session) {
            return;
        }
        if knowledge && let Some(draft) = Material::foundry_timeline(line) {
            self.new_material(draft, cx);
            return;
        }
        let mut item = if knowledge {
            Material::new(
                Kind::Knowledge,
                line.actor.clone().unwrap_or_default(),
                line.text.clone(),
            )
        } else {
            Material::new(Kind::Note, String::new(), String::new())
        };
        item.cite(line);
        self.new_material(item, cx);
    }

    pub(super) fn import_foundry_scene(
        &mut self,
        name: String,
        png: String,
        draft: SceneDraft,
        cx: &mut Context<Self>,
    ) -> Option<Uuid> {
        if decode_image(&png).is_none() {
            self.error = Some(tr("Choose a static PNG up to 2048 × 2048 and 512 KiB.").into());
            cx.notify();
            return None;
        }
        if !self.prepare_local_book(cx) {
            self.error = Some(tr("Open a writable campaign notebook first.").into());
            cx.notify();
            return None;
        }
        let item = draft.material(name, png, &self.materials.book);
        let id = item.id;
        self.new_material(item, cx).then_some(id)
    }

    pub(super) fn draft_answer(
        &mut self,
        answer: &quill_core::assistant::Answer,
        knowledge: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(mut item) =
            Material::from_answer(answer, knowledge, |s, id| self.answer_entry(s, id))
        else {
            self.error = Some(tr("Source unavailable").into());
            cx.notify();
            return;
        };
        for index in 0..answer.reference_count() {
            let Some(citation) = answer.reference(&self.references, index) else {
                self.error = Some(tr("Source unavailable").into());
                cx.notify();
                return;
            };
            let Some((doc, section)) = self.references.get(&citation) else {
                self.error = Some(tr("Source unavailable").into());
                cx.notify();
                return;
            };
            item.sources.push(Source {
                label: format!("[R{}] {} · {}", index + 1, doc.title, section.heading),
                target: SourceTarget::Reference {
                    document: doc.id,
                    section: citation.section,
                    heading: section.heading.clone(),
                    digest: (!doc.replaceable())
                        .then(|| quill_sync::digest(section.body.as_bytes())),
                },
            });
        }
        if !answer.material_citations.is_empty() {
            if !self.prepare_local_book(cx)
                || answer
                    .material_citations
                    .iter()
                    .any(|(id, rev)| self.materials.book.answer_source(*id, rev).is_none())
            {
                self.error = Some(tr("These sources changed or access was revoked.").into());
                cx.notify();
                return;
            }
            item.links
                .extend(answer.material_citations.iter().map(|(id, _)| *id));
        }
        self.new_material(item, cx);
    }

    pub(super) fn answer_book_generation(&self) -> Option<u64> {
        (self.materials.campaign == self.active && !self.materials.failed)
            .then(|| self.materials.book.generation())
    }

    pub(super) fn answer_material_titles(
        &mut self,
        citations: &[(Uuid, String)],
        cx: &mut Context<Self>,
    ) -> Vec<Option<String>> {
        if citations.is_empty() || !self.prepare_local_book(cx) {
            return vec![];
        }
        citations
            .iter()
            .map(|(id, revision)| {
                self.materials
                    .book
                    .answer_source(*id, revision)
                    .map(|entry| format!("{} · {}", collection_name(entry), entry.title))
            })
            .collect()
    }

    pub(super) fn visit_answer_material(
        &mut self,
        source: Option<&(Uuid, String)>,
        copy: bool,
        cx: &mut Context<Self>,
    ) {
        if self.prepare_local_book(cx)
            && let Some((id, revision)) = source
            && self.materials.book.answer_source(*id, revision).is_some()
        {
            if copy {
                self.copy_material_link(*id, cx);
            } else {
                self.open_knowledge(cx);
                self.knowledge_read((false, *id), cx);
            }
        } else {
            self.error = Some(tr("These sources changed or access was revoked.").into());
            cx.notify();
        }
    }

    pub(super) fn import_foundry_note(
        &mut self,
        title: String,
        body: String,
        cx: &mut Context<Self>,
    ) -> Option<Uuid> {
        let mut item = Material::new(Kind::Note, title, body);
        item.sources.push(Source {
            label: item.title.clone(),
            target: SourceTarget::Foundry,
        });
        let id = item.id;
        self.new_material(item, cx).then_some(id)
    }

    fn new_material(&mut self, item: Material, cx: &mut Context<Self>) -> bool {
        let knowledge = item.kind == Kind::Knowledge;
        let slot = usize::from(knowledge);
        if !self.prepare_materials(cx) {
            self.error = Some(tr("Open a writable campaign notebook first.").into());
        } else if self.materials.edit.is_some()
            || self.materials.share.is_some()
            || self.materials.book.drafts[slot].is_some()
        {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
        } else if (item.title.is_empty()
            && item.text.is_empty()
            && item.sources.is_empty()
            && item.line.is_none())
            || self.materials.save_draft(Some(item.clone()), slot).is_ok()
        {
            if knowledge {
                self.knowledge_journal();
                self.open_knowledge(cx);
            } else {
                self.open_notebook(cx);
            }
            self.edit_material(item, cx);
            return true;
        } else {
            self.error = Some(tr("Could not save the draft. Check the campaign folder.").into());
        }
        cx.notify();
        false
    }

    fn edit_material(&mut self, item: Material, cx: &mut Context<Self>) {
        self.materials.public_link = None;
        let title = field(item.title.clone(), cx);
        let body = field(item.text.clone(), cx);
        let calendar = self
            .materials
            .book
            .fantasy()
            .filter(|_| item.author.is_none());
        let date_input = |raw: Option<&str>| {
            let s = raw.unwrap_or_default();
            s.parse()
                .map_or_else(|_| s.to_owned(), |date| fantasy::editable(calendar, date))
        };
        let date = field(date_input(item.event_date.as_deref()), cx);
        let end = field(date_input(item.event_end.as_deref()), cx);
        let search = field("", cx);
        let subscription = cx.subscribe(&search, |app, _, _: &TextChanged, cx| {
            if let Some(e) = &mut app.materials.edit {
                e.source_page = Some(0);
            }
            cx.notify();
        });
        let tags = field(item.tags.join(", "), cx);
        let aliases = field(item.profile.aliases.join(", "), cx);
        let fields = field(item.profile.fields.clone(), cx);
        let details = !item.profile.empty();
        let secrets = item
            .secrets
            .iter()
            .map(|s| notebook::watched_field(s.id, &s.text, cx))
            .collect();
        let changes = [&title, &body, &date, &end, &tags, &aliases, &fields].map(|f| {
            cx.subscribe(f, |app, _, _: &TextChanged, cx| {
                if let Some(edit) = &mut app.materials.edit {
                    edit.link_scan = None;
                    edit.suggestions = None;
                }
                app.material_changed(cx);
            })
        });
        let cover = if item.kind == Kind::Knowledge && item.author.is_none() {
            item.png.as_deref().and_then(decode_image)
        } else {
            None
        };
        self.materials.file_preview = None;
        self.materials.edit = Some(Editor {
            destination: None,
            file_labels: item
                .local_files
                .iter()
                .map(|f| notebook::watched_field(f.id, &f.description, cx))
                .collect(),
            descriptions: item
                .images
                .iter()
                .map(|img| notebook::watched_field(img.id, &img.alt, cx))
                .collect(),
            pin_target: None,
            cover,
            item,
            title,
            body,
            date,
            end,
            search,
            _search: subscription,
            source_tab: sources::Tab::default(),
            tags,
            aliases,
            fields,
            details,
            relation: None,
            secrets,
            preview: false,
            _changes: changes,
            dirty: false,
            timer: None,
            suggestions: None,
            link_scan: None,
            source_page: None,
        });
        self.materials.share = None;
        self.materials.confirm = None;
        cx.notify();
    }

    pub(super) fn update_default_visibility(&mut self, audience: Audience) {
        if let Some(data) = self.materials.remote.as_mut().and_then(|r| r.data.as_mut()) {
            data.default_visibility = audience;
        }
    }

    fn toggle_note_destination(&mut self, cx: &mut Context<Self>) {
        let m = &mut self.materials;
        let Some(edit) = m.edit.as_ref() else { return };
        if edit.item.author.is_some()
            || m.book.items.iter().any(|i| i.id == edit.item.id)
            || m.share.is_some()
        {
            return;
        }
        let slot = usize::from(edit.item.kind == Kind::Knowledge);
        let target = if edit.destination.is_some() {
            None
        } else {
            let Some(s) = m.server().filter(|s| s.may_edit(&edit.item)) else {
                return;
            };
            let target = (s.user, s.default_visibility.for_role(s.gm()));
            if m.clear_new_draft(slot, edit.item.id).is_err() {
                self.error =
                    Some(tr("Could not save the draft. Check the campaign folder.").into());
                cx.notify();
                return;
            }
            Some(target)
        };
        if let Some(e) = &mut m.edit {
            e.timer = None;
            e.destination = target.map(|v| v.0);
            e.item
                .set_audience(target.map_or(Audience::Private, |v| v.1));
            e.dirty = target.is_none();
        }
        self.flush_material_draft(cx);
        cx.notify();
    }

    pub(super) fn note_audiences(&self) -> Vec<(Audience, bool)> {
        let Some((e, s)) = self.materials.edit.as_ref().zip(self.materials.server()) else {
            return vec![];
        };
        if e.destination != Some(s.user) {
            return vec![];
        }
        Audience::choices(s.gm())
            .map(|a| (a, a == e.item.visibility))
            .collect()
    }

    pub(super) fn select_note_audience(&mut self, a: Audience, cx: &mut Context<Self>) {
        if self.note_audiences().iter().any(|v| v.0 == a)
            && let Some(edit) = &mut self.materials.edit
        {
            edit.item.set_audience(a);
            cx.notify();
        }
    }

    fn material_changed(&mut self, cx: &mut Context<Self>) {
        if let Some(edit) = &mut self.materials.edit {
            edit.dirty = true;
            if !edit.online() {
                edit.timer = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                    let _ = this.update(cx, |app, cx| {
                        app.flush_material_draft(cx);
                    });
                }));
            }
            cx.notify();
        }
    }

    pub(super) fn flush_material_draft(&mut self, cx: &mut Context<Self>) -> bool {
        if self
            .materials
            .edit
            .as_ref()
            .is_none_or(|e| !e.dirty || e.online())
        {
            return true;
        }
        let Some(item) = self.materials.current(cx) else {
            return true;
        };
        let slot = usize::from(item.kind == Kind::Knowledge);
        if self.materials.save_draft(Some(item), slot).is_err() {
            self.error = Some(tr("Could not save the draft. Check the campaign folder.").into());
            cx.notify();
            return false;
        }
        if let Some(e) = &mut self.materials.edit {
            e.dirty = false;
        }
        cx.notify();
        true
    }

    fn finish_material(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(mut item) = self.materials.current(cx) else {
            return;
        };
        let slot = usize::from(item.kind == Kind::Knowledge);
        let m = &mut self.materials;
        let Some(path) = m.path.as_deref() else {
            return;
        };
        let result = if m.edit.as_ref().is_some_and(|e| e.destination.is_some()) {
            if save {
                return;
            }
            Ok(())
        } else if save {
            if item.circular(&m.book.items) {
                self.error = Some(
                    tr("This dependency would form a cycle. Choose a different relationship.")
                        .into(),
                );
                cx.notify();
                return;
            }
            if !item.valid_range() {
                self.error = Some(
                    tr("Use YYYY-MM-DD for both dates. The end cannot precede the start.").into(),
                );
                cx.notify();
                return;
            }
            if !item.profile.valid() {
                self.error = Some(tr("Use up to 32 short aliases and one name: value per line in Private details (16 KB max).").into());
                cx.notify();
                return;
            }
            if !item.valid_files() {
                self.error = Some(tr("Describe each linked file in up to 240 UTF-8 bytes.").into());
                cx.notify();
                return;
            }
            if !item.valid_images() {
                self.error = Some(tr("Describe each image in up to 240 UTF-8 bytes.").into());
                cx.notify();
                return;
            }
            if !item.valid() {
                self.error = Some(
                    tr("Enter a short title and text. Use YYYY-MM-DD for an optional date.").into(),
                );
                cx.notify();
                return;
            }
            if !m.gallery.copy_into(&mut item) {
                self.error = Some(tr("Open the image before saving a private copy.").into());
                cx.notify();
                return;
            }
            if item.has_image && item.png.is_none() {
                let Some((_, _, image)) = m
                    .image
                    .as_ref()
                    .filter(|(key, version, _)| *key == item.key() && *version == item.version)
                else {
                    self.error = Some(tr("Open the image before saving a private copy.").into());
                    cx.notify();
                    return;
                };
                item.png = Some(STANDARD.encode(&image.bytes));
            }
            let copy = item.into_private();
            let key = copy.key();
            m.book.save(path, copy, slot).map(|()| {
                m.board.invalidate(key.1);
                m.journal.maps.invalidate(key.1);
                m.selected[slot] = Some(key);
                m.filters[slot] = Filter::default();
                if slot == 1 {
                    m.journal.notebook = false;
                    m.explore.clear_search(cx);
                }
            })
        } else if item.author.is_none() {
            m.clear_new_draft(slot, item.id)
        } else {
            Ok(())
        };
        if result.is_err() {
            self.error = Some(tr("Could not save the draft. Check the campaign folder.").into());
        } else {
            m.edit = None;
            m.share = None;
            m.confirm = None;
            m.file_preview = None;
            m.image = None;
        }
        cx.notify();
    }

    fn material_confirm(&mut self, cx: &mut Context<Self>) {
        let Some(((server, id), version, unshare)) = self.materials.confirm else {
            return;
        };
        if server {
            self.request_materials(
                if unshare {
                    Action::Unshare(id, version)
                } else {
                    Action::Remove(id, version)
                },
                cx,
            );
        } else if let Some(path) = &self.materials.path {
            if self
                .materials
                .book
                .change(path, |b| {
                    b.items.retain(|v| v.id != id);
                    b.tool_access.remove(&id);
                    b.discussions.remove(&id);
                    b.claims.remove(&id);
                    b.world.forget(id);
                    b.inherited_entries.remove(&id);
                    b.forget_graph_center(id);
                })
                .is_err()
            {
                self.error =
                    Some(tr("Could not remove this note. Check the campaign folder.").into());
            } else {
                self.materials.file_preview = None;
                self.materials.discussion.forget((false, id));
                if let Some(folder) = path.parent() {
                    quill_core::assistant::MaterialProposal::forget(folder, id);
                }
                self.materials.board.invalidate(id);
                self.materials.journal.maps.invalidate(id);
                self.materials.confirm = None;
                self.materials.image = None;
            }
        }
        cx.notify();
    }

    fn attach_handout(&self, inline: bool, cx: &Context<Self>) {
        let Some(edit) = &self.materials.edit else {
            return;
        };
        let title = edit.title.clone();
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(
                if edit.item.kind == Kind::Knowledge {
                    tr("Choose a PNG cover")
                } else {
                    tr("Choose a PNG handout")
                }
                .into(),
            ),
        });
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let result = runtime
                .spawn_blocking(move || {
                    use std::io::Read;
                    let mut file = std::fs::File::open(path).ok()?.take(512 * 1024 + 1);
                    let mut bytes = Vec::new();
                    file.read_to_end(&mut bytes).ok()?;
                    clean_png(bytes)
                })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                let Some(edit) = &mut app.materials.edit else {
                    return;
                };
                if edit.title != title
                    || (edit.item.kind == Kind::Knowledge && edit.item.author.is_some())
                    || app.materials.share.is_some()
                {
                    return;
                }
                if let Some(image) = result {
                    if inline {
                        if edit.item.kind == Kind::Knowledge || edit.item.images.len() >= 4 {
                            return;
                        }
                        let id = Uuid::new_v4();
                        edit.descriptions.push(notebook::watched_field(id, "", cx));
                        edit.item.images.push(gallery::Illustration {
                            id,
                            alt: String::new(),
                            png: Some(STANDARD.encode(&image.bytes).into()),
                        });
                        app.materials
                            .gallery
                            .put(edit.item.key(), edit.item.version, id, image);
                        app.material_changed(cx);
                        return;
                    }
                    edit.item.png = Some(STANDARD.encode(&image.bytes));
                    edit.item.has_image = true;
                    if edit.item.kind == Kind::Knowledge {
                        edit.change_cover(Some(&image));
                    }
                    app.materials.image = Some((edit.item.key(), edit.item.version, image));
                    app.material_changed(cx);
                } else {
                    app.error =
                        Some(tr("Choose a static PNG up to 2048 × 2048 and 512 KiB.").into());
                }
                cx.notify();
            });
        })
        .detach();
    }
}

pub(super) fn decode_image(s: &str) -> Option<Arc<gpui::Image>> {
    if s.len() > 699_052 {
        return None;
    }
    clean_png(STANDARD.decode(s).ok()?)
}

// Re-encode one bounded, static image. Do not publish file names, arbitrary
// trailing data or private textual metadata.
fn clean_png(bytes: Vec<u8>) -> Option<Arc<gpui::Image>> {
    if bytes.len() > 512 * 1024 {
        return None;
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_limits(png::Limits {
        bytes: 24 * 1024 * 1024,
    });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().ok()?;
    let info = reader.info();
    if info.width > 2048 || info.height > 2048 || info.animation_control.is_some() {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let out = reader.next_frame(&mut pixels).ok()?;
    let mut clean = Vec::new();
    let mut encoder = png::Encoder::new(&mut clean, out.width, out.height);
    encoder.set_color(out.color_type);
    encoder.set_depth(out.bit_depth);
    encoder
        .write_header()
        .ok()?
        .write_image_data(&pixels[..out.buffer_size()])
        .ok()?;
    if clean.len() > 512 * 1024 {
        return None;
    }
    Some(Arc::new(gpui::Image::from_bytes(
        gpui::ImageFormat::PNG,
        clean,
    )))
}

pub(super) fn demo_book(
    folder: &std::path::Path,
    sample: &mut serde_json::Value,
) -> StorageResult<()> {
    let invalid = || io::Error::other("Invalid sample notebook");
    let mut book = Book::default();
    let cards = sample["items"].as_array_mut().ok_or_else(invalid)?;
    if cards.len() > 512 {
        return Err(invalid().into());
    }
    // The graph opens on the first linked entry. Match the browser tour's hub.
    cards.sort_by_key(|card| card["cover"] != "beacon");
    for value in cards {
        // Only display fields are allowed. In particular a snapshot cannot
        // supply file links, transfer origins, tool grants or saved drafts.
        value.as_object_mut().ok_or_else(invalid)?.retain(|key, _| {
            matches!(
                key.as_str(),
                "id" | "kind"
                    | "title"
                    | "text"
                    | "category"
                    | "tags"
                    | "secrets"
                    | "related"
                    | "version"
                    | "session"
                    | "line"
                    | "time"
                    | "event_date"
                    | "status"
                    | "has_image"
                    | "png"
                    | "sources"
            )
        });
        value["visibility"] = "private".into();
        value["recipients"] = serde_json::json!([]);
        let card: Material = serde_json::from_value(value.take())?;
        if !card.valid() {
            return Err(invalid().into());
        }
        book.items.push(card);
    }
    // The snapshot uses server relationships. Resolve them only inside this
    // temporary book, never against the host's private or synced entries.
    let ids = book
        .items
        .iter()
        .map(|card| card.id)
        .collect::<BTreeSet<_>>();
    for card in &mut book.items {
        card.links = std::mem::take(&mut card.related);
        let mut seen = BTreeSet::new();
        card.links
            .retain(|id| *id != card.id && ids.contains(id) && seen.insert(*id));
    }
    book.discussions = serde_json::from_value(sample["discussions"].take())?;
    store::write(&folder.join("Notebook.json"), &book)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switching_to_server_removes_only_the_matching_draft() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("Notebook.json");
        let mut materials = Materials {
            path: Some(path.clone()),
            ..Materials::default()
        };
        let item = Material::new(Kind::Note, "Letter".into(), "The ferry".into());
        materials.clear_new_draft(0, item.id)?;
        assert!(!path.exists());
        materials.save_draft(Some(item.clone()), 0)?;
        assert!(materials.clear_new_draft(0, Uuid::new_v4()).is_err());
        assert_eq!(
            Book::read(&path)?.drafts[0].as_ref().map(|v| v.id),
            Some(item.id)
        );
        materials.clear_new_draft(0, item.id)?;
        materials.begin_share(item);
        let book = Book::read(&path)?;
        assert!(book.drafts[0].is_none() && book.items.is_empty());
        assert!(
            materials
                .share
                .is_some_and(|m| m.author.is_none() && m.version == 0)
        );
        Ok(())
    }
    #[test]
    fn only_gms_can_use_the_gm_default() {
        for audience in Audience::ALL {
            assert_eq!(audience.for_role(true), audience);
            assert_ne!(audience.for_role(false), Audience::Gm);
        }
        assert_eq!(Audience::Gm.for_role(false), Audience::Private);
    }
    #[test]
    fn annotations_and_malformed_images_cannot_be_attached() -> StorageResult<()> {
        assert!(clean_png(vec![0; 63]).is_none());
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, 1, 1);
        encoder.add_text_chunk("Description".into(), "private annotation".into())?;
        encoder.write_header()?.write_image_data(&[0])?;
        png.extend_from_slice(b"private trailer");
        let image = clean_png(png).expect("one greyscale pixel");
        assert!(!image.bytes.windows(7).any(|w| w == b"private"));
        Ok(())
    }
}
