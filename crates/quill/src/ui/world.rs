//! Explicit document browsing is independent of record-time event capture.
//! The paired Foundry user, never the transcript GM flag, determines access.
use super::*;
use quill_core::foundry::library::{AutoSyncStatus, Client, SyncCoverage};
use serde::Deserialize;

mod catalog;
use comparison::Comparison;
mod events;
mod rich;
mod view;
mod wizard;
use catalog::{Access, Catalog, Kind, LinkFile, Page, Publication, Published};

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Response {
    List(Catalog),
    Read {
        doc: Page,
    },
    Published {
        uuid: String,
        revision: String,
    },
    Invalidate {
        #[serde(default)]
        delta: bool,
    },
    Delta(catalog::Delta),
    Pack(catalog::PackIndex),
    Saved {
        uuid: String,
        expires: i64,
    },
    Cleared,
    Error {
        code: String,
    },
}

// Store identifiers only. Returning to a scene always asks the live GM
// browser for a new, permission-checked projection of that level.
struct History {
    id: String,
    level: Option<String>,
}

impl History {
    fn destination(self, catalog: &Catalog) -> Option<(String, Intent)> {
        let doc = catalog.get(&self.id)?;
        let intent = match self.level {
            Some(level) if doc.kind == Kind::Scene && catalog.gm && !catalog.offline => {
                Intent::ReturnLevel(level)
            }
            Some(_) => return None,
            None => Intent::Open,
        };
        Some((self.id, intent))
    }
}

#[derive(Clone, Copy)]
enum SceneDestination {
    Notebook,
    Knowledge,
}

struct SceneCopy {
    destination: SceneDestination,
    revision: String,
}

enum Intent {
    Open,
    Book(usize),
    ReturnLevel(String),
    Compare,
    Link,
    BindActor(Rc<catalog::ActorTarget>, String),
    ObserveItem(Rc<catalog::ItemTarget>),
    Copy(Rc<catalog::JournalTarget>),
    Scene {
        level: Option<String>,
        copy: Option<SceneCopy>,
    },
}

#[derive(Clone, Copy)]
enum Confirmation {
    Save,
    Clear,
    EnableSync,
}

enum Pending {
    List,
    Sync,
    Pack(String),
    Snapshot(String),
    Clear,
    Read(String, Intent),
    Publish(Publication),
}

struct Draft {
    source: library::FoundrySource,
    checking: Option<Uuid>,
    previous: Published,
    audience: BTreeSet<String>,
    // Read from the paired GM for this review only. Never persisted locally.
    current: Option<Comparison>,
}

impl Draft {
    fn target<'a>(&self, catalog: &'a Catalog) -> Option<&'a catalog::Document> {
        catalog.get(&self.previous.uuid).filter(|doc| {
            catalog.gm
                && !catalog.offline
                && doc.tab() == Kind::Journal
                && doc.managed
                && doc.subtype.is_none()
                && doc.revision == self.previous.revision
        })
    }

    fn ready(&self, catalog: &Catalog) -> bool {
        if !catalog.gm || catalog.offline || !catalog.valid_audience(&self.audience) {
            return false;
        }
        if self.previous.uuid.is_empty() {
            return self.previous.revision.is_empty() && self.current.is_none();
        }
        self.current.is_some() && self.target(catalog).is_some()
    }
}

#[derive(Default)]
pub(super) struct World {
    wizard: Option<wizard::Editor>,
    campaign: Option<Uuid>,
    client: Option<Client>,
    registered: bool,
    history: bool,
    archive: Option<(usize, usize, usize, usize)>,
    catalog: Option<Catalog>,
    links: Option<LinkFile>,
    pending: Option<Pending>,
    continuation: String,
    refreshed: Option<jiff::Timestamp>,
    refresh: bool,
    stale_retries: u8,
    confirming: Option<Confirmation>,
    sync_status: AutoSyncStatus,
    coverage: Option<SyncCoverage>,
    show_coverage: bool,
    diagnostics: bool,
    saved_until: Option<i64>,
    notice: Option<&'static str>,
    tab: Kind,
    search: Option<(Field, Subscription)>,
    offset: usize,
    collapsed: BTreeSet<String>,
    expanded_books: BTreeSet<String>,
    search_collapsed: BTreeSet<String>,
    selected: BTreeMap<Kind, String>,
    back: Vec<History>,
    page: Option<Page>,
    importing: bool,
    reveal: bool,
    draft: Option<Draft>,
    events: events::Events,
}

impl World {
    pub(super) fn leave(&mut self) {
        self.wizard = None;
        self.close_document();
    }

    fn close_document(&mut self) {
        self.confirming = None;
        self.saved_until = None;
        self.page = None;
        self.importing = false;
        self.reveal = false;
        self.draft = None;
        if matches!(self.pending, Some(Pending::Read(..))) {
            self.refresh = true;
        }
    }

    fn reset_access(&mut self) {
        // Refreshing a directory must never cancel an independent PWQ draft.
        self.close_document();
        self.catalog = None;
        self.continuation.clear();
        self.refreshed = None;
        self.sync_status = AutoSyncStatus::Off;
        self.coverage = None;
        self.show_coverage = false;
        self.links = None;
        self.back.clear();
        self.selected.clear();
        self.collapsed.clear();
        self.expanded_books.clear();
        self.search_collapsed.clear();
        self.offset = 0;
    }

    fn disconnect(&mut self, reason: Option<&'static str>) {
        self.client = None;
        self.diagnostics = false;
        self.campaign = None;
        self.reset_access();
        self.refresh = false;
        self.stale_retries = 0;
        self.notice = if matches!(self.pending, Some(Pending::Publish(_))) {
            Some(tr(
                "Publication status unknown. Check Foundry before trying again.",
            ))
        } else {
            reason
        };
        self.pending = None;
    }

    fn request(&mut self, op: Pending, request: serde_json::Value) {
        if self.pending.is_none() {
            if self.client.as_ref().is_some_and(|c| c.send(request)) {
                self.pending = Some(op);
            } else {
                self.disconnect(Some(tr("Foundry connection interrupted.")));
            }
        }
    }

    fn document_unavailable(&mut self, revoked: bool) {
        // One pack entry can be missing, unreadable, or too large. Discard
        // the read without terminating the authenticated library socket.
        self.leave();
        self.selected.remove(&self.tab);
        self.notice = Some(tr(
            "This Foundry document is unavailable. Check access or try another entry.",
        ));
        if revoked {
            // A denial can apply to the entire pack. Re-authorise the index
            // instead of retaining names from an earlier grant.
            self.refresh();
        }
    }

    fn more(&mut self, pack: bool, cx: &mut Context<Desktop>) {
        if self.pending.is_some() {
            return;
        }
        let Some(c) = self.catalog.as_ref() else {
            return;
        };
        if c.offline {
            return;
        }
        let (op, next, mut request) = if pack {
            let Some(i) = &c.index else { return };
            (
                Pending::Pack(i.pack.clone()),
                i.next.clone(),
                json!({"op":"pack","pack":i.pack}),
            )
        } else {
            (Pending::List, c.next.clone(), json!({"op":"list"}))
        };
        if next.is_empty() {
            return;
        }
        if pack {
            self.leave();
            if let Some(c) = &mut self.catalog {
                c.index = None;
            }
        } else {
            self.reset_access();
        }
        self.clear_search(cx);
        request["cursor"] = json!(next);
        self.continuation = next;
        self.request(op, request);
        cx.notify();
    }

    fn refresh(&mut self) {
        self.reset_access();
        // A response already in flight belongs to the old grant. Consume
        // it before sending another request on the ordered socket.
        self.refresh = self.pending.is_some();
        if !self.refresh {
            self.request(Pending::List, json!({"op":"list"}));
        }
    }

    fn invalidate(&mut self, delta: bool) {
        if delta
            && self.pending.is_none()
            && self.draft.is_none()
            && let Some(seq) = self
                .catalog
                .as_ref()
                .filter(|c| c.cursor.is_empty() && c.next.is_empty())
                .and_then(|c| c.seq)
        {
            self.request(Pending::Sync, json!({"op":"sync","since":seq}));
        } else {
            self.refresh();
        }
    }

    fn update_directory(&mut self, delta: catalog::Delta) {
        let Some(changed) = self.catalog.as_mut().and_then(|c| c.apply(delta)) else {
            self.refresh();
            return;
        };
        if self
            .page
            .as_ref()
            .is_some_and(|page| rich::affected(page, &changed))
        {
            self.leave();
            self.notice = Some(tr("This document changed. Open it again."));
        }
        if let Some(catalog) = &self.catalog {
            self.selected.retain(|_, id| catalog.get(id).is_some());
            self.back.retain(|target| {
                catalog.get(&target.id).is_some()
                    && (target.level.is_none() || !changed.contains(&target.id))
            });
            if self.offset >= catalog.docs.len()
                && self.tab != Kind::Packs
                && self.tab != Kind::Events
            {
                self.offset = 0;
            }
        }
    }

    fn read(&mut self, id: &str, intent: Intent) {
        if self.pending.is_some() || self.catalog.as_ref().and_then(|c| c.get(id)).is_none() {
            return;
        }
        let mut request = json!({"op":"read", "uuid":id});
        if let Intent::Book(n) = &intent {
            if !self.page.as_ref().is_some_and(|p| {
                p.doc.uuid == id && p.page_count.is_some_and(|total| (1..=total).contains(n))
            }) {
                return;
            }
            request["page"] = json!(n);
        }
        if let Intent::ReturnLevel(level) = &intent {
            request["level"] = json!(level);
        }
        if let Intent::Scene { level, copy } = &intent {
            let Some(page) = &self.page else { return };
            if page.doc.uuid != id
                || page.doc.kind != Kind::Scene
                || !self.catalog.as_ref().is_some_and(|c| c.gm && !c.offline)
                || copy.as_ref().is_some_and(|target| {
                    page.image.is_none()
                        || page.level != *level
                        || target.revision != page.doc.revision
                })
                || (copy.is_none() && level.is_none())
            {
                return;
            }
            if let Some(level) = level {
                if !page.levels.iter().any(|item| item.id == *level) {
                    return;
                }
                request["level"] = json!(level);
            }
        }
        self.confirming = None;
        self.saved_until = None;
        self.page = None;
        self.importing = false;
        self.reveal = false;
        self.notice = None;
        self.request(Pending::Read(id.to_owned(), intent), request);
    }

    fn go_back(&mut self, cx: &mut Context<Desktop>) -> bool {
        if self.pending.is_some() {
            return false;
        }
        let Some(catalog) = &self.catalog else {
            return false;
        };
        while let Some(target) = self.back.pop() {
            if let Some((id, intent)) = target.destination(catalog) {
                self.navigate(&id, false, intent, cx);
                return true;
            }
        }
        false
    }

    fn open(&mut self, id: &str, remember: bool, cx: &mut Context<Desktop>) {
        self.navigate(id, remember, Intent::Open, cx);
    }

    fn navigate(&mut self, id: &str, remember: bool, intent: Intent, cx: &mut Context<Desktop>) {
        if self.pending.is_some() {
            return;
        }
        let Some(doc) = self.catalog.as_ref().and_then(|c| c.get(id)) else {
            return;
        };
        if remember
            && let Some(page) = &self.page
            && page.doc.uuid != id
        {
            if self.back.len() >= 64 {
                self.back.remove(0);
            }
            self.back.push(History {
                id: page.doc.uuid.clone(),
                level: page.level.clone(),
            });
        }
        self.tab = doc.tab();
        self.draft = None;
        self.selected.insert(self.tab, id.to_owned());
        if doc.tab() == Kind::Journal {
            self.expanded_books.insert(doc.group_key().to_owned());
            self.search_collapsed.remove(doc.group_key());
        } else {
            self.collapsed.remove(doc.group_key());
        }
        if remember {
            self.clear_search(cx);
        }
        self.read(id, intent);
    }

    fn clear_search(&mut self, cx: &mut Context<Desktop>) {
        self.offset = 0;
        if let Some((search, _)) = &self.search {
            search.update(cx, |s, cx| s.emplace("", cx));
        }
    }

    fn select_tab(&mut self, tab: Kind, cx: &mut Context<Desktop>) {
        if self.pending.is_some() {
            return;
        }
        self.clear_search(cx);
        self.tab = tab;
        if tab == Kind::Events {
            self.events.start_page();
        }
        self.back.clear();
        self.confirming = None;
        self.saved_until = None;
        self.page = None;
        self.draft = None;
        self.importing = false;
        self.collapsed.clear();
        if let Some(uuid) = self.selected.get(&tab).cloned() {
            self.open(&uuid, false, cx);
        }
    }

    fn sync_preference(&self) -> Option<&catalog::SyncPreference> {
        let catalog = self.catalog.as_ref()?;
        self.links
            .as_ref()?
            .links
            .sync
            .as_ref()
            .filter(|p| catalog.auto_sync && p.gm == catalog.gm)
    }

    fn configure_sync(&mut self) {
        let (Some(catalog), Some(file), Some(client)) = (&self.catalog, &self.links, &self.client)
        else {
            return;
        };
        if catalog.auto_sync {
            let selection = file
                .links
                .sync_packs(catalog)
                .map(|ids| ids.into_iter().collect());
            if !client.set_auto_sync(selection) {
                self.disconnect(Some(tr("Foundry connection interrupted.")));
            }
        }
    }

    fn change_sync(&mut self, packs: Option<BTreeSet<String>>) {
        let (Some(catalog), Some(file)) = (&self.catalog, &mut self.links) else {
            return;
        };
        if !catalog.auto_sync {
            return;
        }
        if packs.as_ref().is_some_and(|ids| ids.len() > 32) {
            self.notice = Some(tr("Select up to 32 compendiums."));
            return;
        }
        let stop = packs.is_none();
        if file
            .change(|links| {
                links.sync = packs.map(|packs| catalog::SyncPreference {
                    gm: catalog.gm,
                    packs,
                });
            })
            .is_err()
        {
            self.notice = Some(tr("Could not save sync settings."));
            if stop {
                self.disconnect(self.notice);
            }
            return;
        }
        self.notice =
            stop.then(|| tr("Sync stopped. Existing copies remain until cleared or expired."));
        self.show_coverage = false;
        self.configure_sync();
    }

    fn toggle_pack_sync(&mut self) {
        let Some(catalog) = &self.catalog else { return };
        let Some(index) = &catalog.index else { return };
        let Some(mut packs) = self
            .links
            .as_ref()
            .and_then(|f| f.links.sync_packs(catalog))
        else {
            return;
        };
        if !packs.remove(&index.pack) {
            packs.insert(index.pack.clone());
        }
        self.change_sync(Some(packs));
    }

    fn remember_publication(&mut self, publication: Publication, result: Published) {
        if !self
            .catalog
            .as_ref()
            .is_some_and(|catalog| publication.accepts(catalog, &result))
        {
            self.notice = Some(tr(
                "Publication status unknown. Check Foundry before trying again.",
            ));
            return;
        }
        self.notice = Some(
            if self.links.as_mut().is_some_and(|file| {
                file.change_checked(|links| publication.record(links, result))
                    .is_ok()
            }) {
                tr("Published in Foundry.")
            } else {
                tr("Published, but the local update link could not be saved.")
            },
        );
    }
}

impl Desktop {
    // Offer a browser handoff only for a linked GM. The browser selects
    // its own campaign and the server authorises every operation afresh.
    // A signed-in GM may open Foundry before ever opening Notebook. Only
    // infer a workspace from one explicit campaign grant, never a display name.
    fn wizard_selection(&self, campaign: Uuid) -> Option<Uuid> {
        self.materials.selection.or_else(|| {
            let mut matches = self.server.material_options().iter().filter(|w| {
                !w.departed_campaigns.contains(&campaign)
                    && w.campaign_roles
                        .get(&campaign)
                        .is_some_and(|role| quill_design::vtt::can_design(role))
            });
            let id = matches.next()?.id;
            matches.next().is_none().then_some(id)
        })
    }

    pub(super) fn wizard_browser(&self) -> Option<String> {
        let campaign = self.active?;
        let (url, workspace, _) = self.server.material_link(
            &self.settings.root,
            campaign,
            self.wizard_selection(campaign),
        )?;
        let role = workspace
            .campaign_roles
            .get(&campaign)
            .unwrap_or(&workspace.role);
        (quill_design::vtt::can_design(role)
            && !workspace.departed_campaigns.contains(&campaign)
            && crate::server::origin(url).as_deref() == Some(url))
        .then(|| format!("{url}/campaign-admin"))
    }

    pub(super) fn world_available(&self) -> bool {
        self.world.registered || self.world.client.is_some() || self.world.history
    }

    fn check_world_availability(&mut self, cx: &mut Context<Self>) {
        let old = self.world_available();
        self.world.registered = self
            .library()
            .is_some_and(|l| l.folder.join(".foundry.json").is_file());
        let stamp = self.transcript.as_ref().map(|t| {
            (
                t.directory().as_ptr() as usize,
                t.directory().len(),
                t.lines.len(),
                t.binned.len(),
            )
        });
        if self.world.archive != stamp {
            self.world.archive = stamp;
            self.world.history = self.transcript.as_ref().is_some_and(|t| {
                t.lines
                    .iter()
                    .any(|l| l.foundry.is_some() && !t.binned.contains(&l.id))
                    || t.directory()
                        .iter()
                        .any(|h| h.foundry && !t.binned.contains(&h.id))
            });
            self.world.events.invalidate();
        }
        if old != self.world_available() {
            cx.notify();
        }
    }

    fn can_import_foundry(&self) -> bool {
        self.workspace == Workspace::Foundry
            && self.world.client.is_some()
            && self
                .world
                .catalog
                .as_ref()
                .is_some_and(|c| c.gm && !c.offline)
            && self
                .current_campaign()
                .is_some_and(|c| Some(c.id) == self.world.campaign)
    }

    fn connect_world(&mut self, offline: bool, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        self.world.disconnect(None);
        if let Some(client) = self.result(
            if offline {
                Client::connect_offline(&library.folder)
            } else {
                Client::connect(&library.folder)
            },
            cx,
        ) {
            self.world.client = Some(client);
            self.world.campaign = self.active;
            self.world.pending = Some(Pending::List);
        }
        cx.notify();
    }

    pub(super) fn poll_world(&mut self, cx: &mut Context<Self>) {
        self.check_world_availability(cx);
        if self.world.catalog.as_ref().is_some_and(|c| {
            c.offline
                && c.expires
                    .is_none_or(|end| end <= jiff::Timestamp::now().as_second())
        }) {
            self.world.disconnect(Some(tr("Offline copies expired.")));
            cx.notify();
        }
        if let Some(client) = &self.world.client {
            let (status, coverage) = client.auto_sync_progress();
            if status != self.world.sync_status || coverage != self.world.coverage {
                self.world.sync_status = status;
                self.world.coverage = coverage;
                if self.workspace == Workspace::Foundry {
                    cx.notify();
                }
            }
        }
        while let Some(client) = &self.world.client {
            let result = match client.poll() {
                Ok(Some(reply)) => serde_json::from_value(reply).ok(),
                Ok(None) => break,
                Err(reason) => {
                    self.world.disconnect(Some(tr(reason)));
                    cx.notify();
                    break;
                }
            };
            if result.is_none_or(|reply| !self.world_reply(reply, cx)) {
                self.world
                    .disconnect(Some(tr("Foundry library changed. Reconnect to continue.")));
            }
            cx.notify();
        }
    }

    fn world_reply(&mut self, reply: Response, cx: &mut Context<Self>) -> bool {
        if let Response::Invalidate { delta } = reply {
            self.world.invalidate(delta);
            return true;
        }
        let pending = self.world.pending.take();
        let cursor = std::mem::take(&mut self.world.continuation);
        if self.world.refresh {
            if matches!(pending, Some(Pending::Publish(_))) {
                self.world.notice = Some(tr(
                    "Publication status unknown. Check Foundry before trying again.",
                ));
            }
            self.world.refresh();
            return true;
        }
        if !matches!(&reply, Response::Error { code } if code=="stale") {
            self.world.stale_retries = 0;
        }
        match (pending, reply) {
            (Some(Pending::Sync), Response::Delta(delta)) => self.world.update_directory(delta),
            (Some(Pending::Pack(id)), Response::Pack(index)) => {
                if !quill_design::vtt::directory_page(
                    &cursor,
                    &index.cursor,
                    &index.next,
                    index.truncated,
                ) || id != index.pack
                    || !self
                        .world
                        .catalog
                        .as_mut()
                        .is_some_and(|c| c.install(index))
                {
                    return false;
                }
                self.world.clear_search(cx);
            }
            (Some(Pending::Snapshot(id)), Response::Saved { uuid, expires }) if uuid == id => {
                if self
                    .world
                    .page
                    .as_ref()
                    .is_some_and(|page| page.doc.uuid == uuid)
                {
                    self.world.saved_until = Some(expires);
                }
            }
            (Some(Pending::Clear), Response::Cleared) => {
                self.world.disconnect(Some(tr("Offline copies cleared.")))
            }
            (Some(Pending::List | Pending::Sync), Response::List(mut catalog)) => {
                self.world.reset_access();
                if !quill_design::vtt::directory_page(
                    &cursor,
                    &catalog.cursor,
                    &catalog.next,
                    catalog.truncated,
                ) || catalog.offline && (!catalog.cursor.is_empty() || !catalog.next.is_empty())
                    || !catalog.validate()
                {
                    return false;
                }
                self.world.refreshed = Some(jiff::Timestamp::now());
                let Some(library) = self.library() else {
                    return false;
                };
                let Some(client) = &self.world.client else {
                    return false;
                };
                if self.world.tab == Kind::Packs && !catalog.has_packs() {
                    self.world.tab = Kind::Journal;
                }
                if catalog.offline {
                    if catalog
                        .expires
                        .is_none_or(|end| end <= jiff::Timestamp::now().as_second())
                    {
                        return false;
                    }
                    if matches!(self.world.tab, Kind::Events | Kind::Scene)
                        && let Some(doc) = catalog.docs.first()
                    {
                        self.world.tab = doc.tab();
                    }
                    self.world.catalog = Some(catalog);
                    return true;
                }
                self.world.links = LinkFile::load(&library.folder, client.scope(), &catalog).ok();
                self.refresh_foundry_cast();
                if self.world.links.is_none() {
                    self.world.notice = Some(tr("Private Foundry links could not be loaded."));
                }
                self.world.catalog = Some(catalog);
                self.world.configure_sync();
            }
            (Some(Pending::Read(id, intent)), Response::Read { mut doc }) => {
                let Some(catalog) = &self.world.catalog else {
                    return false;
                };
                if !catalog.matches(&id, &doc) {
                    self.world.notice = Some(tr("This document changed. Open it again."));
                    self.world.refresh();
                    return true;
                }
                let requested = if let Intent::Book(n) = &intent {
                    Some(*n)
                } else {
                    None
                };
                if !doc.valid_slice(requested)
                    || (doc.page.is_some()
                        && (catalog.offline || !matches!(&intent, Intent::Open | Intent::Book(_))))
                    || matches!(&intent, Intent::Scene { level, .. } if *level != doc.level)
                    || matches!(&intent, Intent::ReturnLevel(level) if Some(level) != doc.level.as_ref())
                    || !rich::validate(&mut doc, catalog)
                {
                    self.world.document_unavailable(false);
                    return true;
                }
                match intent {
                    Intent::Open | Intent::Book(_) | Intent::ReturnLevel(_) => {}
                    Intent::Compare => {
                        let Some(draft) = self.world.draft.as_mut() else {
                            return true;
                        };
                        if self.workspace == Workspace::Foundry
                            && draft.target(catalog) == Some(&doc.doc)
                            && doc.secret.is_empty()
                            && doc.text.chars().count() <= 32768
                        {
                            draft.current = Some(Comparison::new(doc.text, &draft.source.body));
                        } else {
                            self.world.draft = None;
                            self.world.notice = Some(tr(
                                "The Foundry page changed. Review it in Foundry before publishing.",
                            ));
                        }
                        return true;
                    }
                    Intent::ObserveItem(target) => {
                        if self.can_import_foundry()
                            && let Some(file) = &self.world.links
                            && file.item_target(&doc, catalog).as_ref() == Some(&target)
                        {
                            let previous = file
                                .links
                                .copied
                                .iter()
                                .filter_map(|(material, source)| {
                                    (source == &id).then_some(*material)
                                })
                                .collect();
                            if let Some(material) =
                                self.import_foundry_item(&target.observation, &previous, cx)
                            {
                                self.remember_foundry_copy(material, &doc.doc);
                            }
                        } else {
                            self.world.notice = Some(tr("This document changed. Open it again."));
                        }
                    }
                    Intent::BindActor(target, actor) => {
                        let saved = self.workspace == Workspace::Foundry
                            && self.active.is_some()
                            && self.world.campaign == self.active
                            && !catalog.offline
                            && self
                                .world
                                .links
                                .as_mut()
                                .is_some_and(|file| file.bind_actor(&target, &doc.doc, &actor));
                        self.world.notice = Some(if saved {
                            tr("Private Foundry link saved.")
                        } else {
                            tr("Could not save the private link.")
                        });
                    }
                    Intent::Link if doc.doc.kind.destination().is_some() => {
                        self.world.notice = Some(
                            if self.world.links.as_mut().is_some_and(|file| {
                                file.change(|links| {
                                    links.saved.insert(id);
                                })
                                .is_ok()
                            }) {
                                tr("Private Foundry link saved.")
                            } else {
                                tr("Could not save the private link.")
                            },
                        );
                    }
                    Intent::Copy(target) => {
                        if !self.can_import_foundry()
                            || self
                                .world
                                .links
                                .as_ref()
                                .and_then(|file| file.journal_target(&doc, catalog))
                                .as_ref()
                                != Some(&target)
                        {
                            self.world.notice = Some(tr("This document changed. Open it again."));
                        } else if let Some(material) =
                            self.import_foundry_note(doc.doc.name.clone(), doc.text.clone(), cx)
                        {
                            self.remember_foundry_copy(material, &doc.doc);
                        }
                    }
                    Intent::Scene {
                        copy: Some(target), ..
                    } if doc.doc.kind == Kind::Scene && self.can_import_foundry() => {
                        use base64::{Engine, engine::general_purpose::STANDARD};
                        if target.revision != doc.doc.revision {
                            self.world.notice = Some(tr("This document changed. Open it again."));
                        } else if let Some((map, _)) = &doc.image {
                            let title = doc
                                .levels
                                .iter()
                                .find(|l| Some(&l.id) == doc.level.as_ref() && doc.levels.len() > 1)
                                .map(|l| format!("{} · {}", doc.doc.name, l.name))
                                .unwrap_or_else(|| doc.doc.name.clone());
                            let draft = match target.destination {
                                SceneDestination::Notebook => library::SceneDraft::Handout,
                                SceneDestination::Knowledge => {
                                    let Some(file) = &self.world.links else {
                                        self.world.notice =
                                            Some(tr("Private Foundry links could not be loaded."));
                                        return true;
                                    };
                                    library::SceneDraft::Location(
                                        file.links.scene_pins(&doc, catalog),
                                    )
                                }
                            };
                            if let Some(material) = self.import_foundry_scene(
                                title,
                                STANDARD.encode(&map.bytes),
                                draft,
                                cx,
                            ) {
                                self.remember_foundry_copy(material, &doc.doc);
                            }
                        } else {
                            self.world.notice = Some(tr("Unavailable"));
                        }
                    }
                    Intent::Link | Intent::Scene { .. } => {}
                }
                if self.workspace == Workspace::Foundry {
                    self.world.page = Some(doc);
                }
            }
            (Some(Pending::Publish(publication)), Response::Published { uuid, revision }) => {
                self.world
                    .remember_publication(publication, Published { uuid, revision });
                self.world.refresh();
            }
            (
                Some(
                    Pending::List
                    | Pending::Sync
                    | Pending::Read(..)
                    | Pending::Pack(_)
                    | Pending::Snapshot(_),
                ),
                Response::Error { code },
            ) if code == "stale" && self.world.stale_retries < 2 => {
                self.world.stale_retries += 1;
                self.world.refresh();
            }
            (Some(Pending::Pack(_) | Pending::Read(..)), Response::Error { code })
                if matches!(code.as_str(), "denied" | "unavailable" | "stale") =>
            {
                self.world.document_unavailable(code != "unavailable");
            }
            (Some(_), Response::Error { code }) => {
                let text = match code.as_str() {
                    "denied" => tr("Foundry access denied. Check your permissions and reconnect."),
                    "conflict" => {
                        tr("The Foundry page changed. Review it in Foundry before publishing.")
                    }
                    "busy" => tr("Foundry is busy. Try again later."),
                    "rejected" => tr("The Foundry GM declined or did not approve publication."),
                    "invalid" => tr("Foundry could not accept this request."),
                    _ => tr("Foundry is unavailable. Reconnect to continue."),
                };
                if matches!(code.as_str(), "rejected" | "conflict" | "invalid" | "busy")
                    && self.world.catalog.is_some()
                {
                    self.world.notice = Some(text);
                    self.world.refresh();
                } else {
                    self.world.disconnect(Some(text));
                }
            }
            _ => return false,
        }
        true
    }

    pub(super) fn world_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if self.world.wizard.take().is_some() {
            cx.notify();
            return true;
        }
        if self.world.confirming.is_some() {
            self.world.confirming = None;
        } else if self.world.importing {
            self.world.importing = false;
        } else if self.world.draft.take().is_some() {
            self.open_notebook(cx);
        } else if self.world.reveal {
            self.world.reveal = false;
        } else if !self.world.go_back(cx) {
            return false;
        }
        cx.notify();
        true
    }

    pub(super) fn refresh_foundry_cast(&mut self) {
        if let Some(file) = &mut self.world.links {
            file.refresh_cast(
                self.cast
                    .as_ref()
                    .map_or(&[], |cast| cast.actors.as_slice()),
            );
        }
    }

    pub(super) fn update_foundry_cast(&mut self, original: &str, replacement: Option<&str>) {
        if let Some(library) = self.library()
            && LinkFile::update_cast(
                &library.folder,
                self.world.links.as_mut(),
                original,
                replacement,
            )
            .is_err()
        {
            self.error = Some(tr("Could not update private Foundry links.").into());
        }
    }

    pub(super) fn foundry_actor_choices(&self) -> Vec<pickers::Choice> {
        let (Some(file), Some(page), Some(cast), Some(campaign)) =
            (&self.world.links, &self.world.page, &self.cast, self.active)
        else {
            return Vec::new();
        };
        let Some(target) = file.actor_target(&page.doc).map(Rc::new) else {
            return Vec::new();
        };
        let selected = file.cast_name(&page.doc);
        cast.actors
            .iter()
            .map(|name| {
                let actor = name.clone();
                let target = Rc::clone(&target);
                pickers::Choice::new(name, move |app, _, cx| {
                    if app.workspace == Workspace::Foundry
                        && app.active == Some(campaign)
                        && app.world.campaign == Some(campaign)
                        && app.world.importing
                        && let (Some(file), Some(page)) = (&app.world.links, &app.world.page)
                        && target.matches(file, &page.doc)
                    {
                        // Request the actor UUID only. The association stays on this device.
                        app.world
                            .read(&target.id, Intent::BindActor(Rc::clone(&target), actor));
                        cx.notify();
                    }
                })
                .current(selected == Some(name.as_str()))
            })
            .collect()
    }

    fn remember_foundry_copy(&mut self, material: Uuid, doc: &catalog::Document) {
        if !self.world.links.as_mut().is_some_and(|file| {
            file.change(|links| {
                links.remember_copy(material, doc);
            })
            .is_ok()
        }) {
            self.error = Some(tr("Could not save the private link.").into());
        }
    }

    pub(super) fn foundry_copy_source(&self, material: Uuid) -> Option<&str> {
        if self.world.pending.is_some() || self.world.draft.is_some() {
            return None;
        }
        let catalog = self.world.search_catalog(self.active?)?;
        let doc = self.world.links.as_ref()?.links.source(material, catalog)?;
        Some(&doc.uuid)
    }

    pub(super) fn foundry_copy_changed(&self, material: Uuid) -> bool {
        self.world
            .links
            .as_ref()
            .zip(self.active.and_then(|id| self.world.search_catalog(id)))
            .is_some_and(|(file, catalog)| file.links.source_changed(material, catalog))
    }

    pub(super) fn open_foundry_copy_source(&mut self, material: Uuid, cx: &mut Context<Self>) {
        let Some(id) = self.foundry_copy_source(material).map(str::to_owned) else {
            self.error = Some(tr("Source unavailable").into());
            cx.notify();
            return;
        };
        self.open_world(cx);
        self.world.open(&id, true, cx);
    }

    pub(super) fn can_publish_foundry(&self) -> bool {
        self.world
            .catalog
            .as_ref()
            .is_some_and(|c| c.gm && !c.offline)
            && self.world.client.is_some()
            && self
                .current_campaign()
                .is_some_and(|c| Some(c.id) == self.world.campaign)
            && self.world.links.is_some()
            && self.world.pending.is_none()
    }

    pub(super) fn publish_foundry(
        &mut self,
        source: library::FoundrySource,
        cx: &mut Context<Self>,
    ) {
        if !self.can_publish_foundry() {
            return;
        }
        let title = &source.title;
        let body = &source.body;
        let material_id = source.id.to_string();
        if title.trim().is_empty()
            || title.chars().count() > 160
            || body.trim().is_empty()
            || body.chars().count() > 32768
        {
            self.error = Some(
                tr("Use a title up to 160 characters and a body up to 32,768 characters.").into(),
            );
            cx.notify();
            return;
        }
        let mut audience = BTreeSet::new();
        let previous = self
            .world
            .links
            .as_ref()
            .and_then(|f| f.links.published.get(&material_id))
            .cloned()
            .unwrap_or_default();
        if !previous.uuid.is_empty() {
            let Some(current) = self
                .world
                .catalog
                .as_ref()
                .and_then(|c| c.get(&previous.uuid))
                .filter(|doc| doc.managed && doc.revision == previous.revision)
            else {
                self.error = Some(tr("The previously published page changed or is unavailable. Check Foundry before updating.").into());
                cx.notify();
                return;
            };
            audience.extend(current.audience.iter().cloned());
        }
        let target = previous.uuid.clone();
        self.open_world(cx);
        self.world.draft = Some(Draft {
            source,
            checking: None,
            previous,
            audience,
            current: None,
        });
        self.world.notice = None;
        if !target.is_empty() {
            self.world.read(&target, Intent::Compare);
        }
        cx.notify();
    }

    fn send_foundry(&mut self, cx: &mut Context<Self>) {
        if !self.can_publish_foundry() {
            return;
        }
        let Some(d) = &self.world.draft else {
            return;
        };
        if !self.world.catalog.as_ref().is_some_and(|c| d.ready(c)) {
            return;
        }
        if d.checking.is_some() {
            return;
        }
        let Some(check) = d.source.verification(self) else {
            self.cancel_stale_handout(cx);
            return;
        };
        let ticket = Uuid::new_v4();
        let audience = d.audience.clone();
        let Some(review) = self.world.draft.as_mut() else {
            return;
        };
        review.checking = Some(ticket);
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let valid = runtime.spawn_blocking(check).await.unwrap_or(false);
            let _ = this.update(cx, |app, cx| {
                app.finish_handout_check(ticket, &audience, valid, cx)
            });
        })
        .detach();
        cx.notify();
    }

    fn finish_handout_check(
        &mut self,
        ticket: Uuid,
        audience: &BTreeSet<String>,
        valid: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(check) = self
            .world
            .draft
            .as_mut()
            .filter(|d| d.checking == Some(ticket))
        else {
            return;
        };
        check.checking = None;
        cx.notify();
        if &check.audience != audience || !self.can_publish_foundry() {
            return;
        }
        let Some(d) = self.world.draft.as_ref() else {
            return;
        };
        if !valid
            || !d.source.present(self)
            || !self.world.catalog.as_ref().is_some_and(|c| d.ready(c))
        {
            self.cancel_stale_handout(cx);
            return;
        }
        let command = json!({
            "op":"publish", "name":d.source.title, "text":d.source.body,
            "audience":d.audience, "uuid":d.previous.uuid, "revision":d.previous.revision
        });
        self.world.request(
            Pending::Publish(Publication {
                source: d.source.id,
                previous: d.previous.clone(),
            }),
            command,
        );
        self.world.draft = None;
    }

    fn cancel_stale_handout(&mut self, cx: &mut Context<Self>) {
        self.world.draft = None;
        self.world.notice = Some(tr(
            "Could not verify the source. Reopen the saved entry before publishing.",
        ));
        cx.notify();
    }
}

#[derive(Clone)]
pub(super) struct SearchKey {
    world: String,
    user: String,
    id: String,
    revision: String,
    owner: bool,
    gm: bool,
    offline: bool,
}

impl SearchKey {
    fn new(catalog: &Catalog, doc: &catalog::Document) -> Self {
        Self {
            world: catalog.world.clone(),
            user: catalog.user.clone(),
            id: doc.uuid.clone(),
            revision: doc.revision.clone(),
            owner: doc.access == Access::Owner,
            gm: catalog.gm,
            offline: catalog.offline,
        }
    }

    fn visible_in(&self, catalog: &Catalog) -> bool {
        catalog.world == self.world
            && catalog.user == self.user
            && catalog.gm == self.gm
            && catalog.offline == self.offline
            && catalog.get(&self.id).is_some_and(|doc| {
                doc.revision == self.revision && (doc.access == Access::Owner) == self.owner
            })
    }
}

impl World {
    fn search_catalog(&self, campaign: Uuid) -> Option<&Catalog> {
        self.catalog.as_ref().filter(|catalog| {
            self.campaign == Some(campaign)
                && self.client.is_some()
                && !self.refresh
                && (!catalog.offline
                    || catalog
                        .expires
                        .is_some_and(|end| end > jiff::Timestamp::now().as_second()))
        })
    }

    pub(super) fn search_documents(
        &self,
        campaign: Uuid,
        mut visit: impl FnMut(SearchKey, &str, &str),
    ) {
        let Some(catalog) = self.search_catalog(campaign) else {
            return;
        };
        for doc in catalog.search_rows() {
            let key = SearchKey::new(catalog, doc);
            let body = self
                .page
                .as_ref()
                .filter(|p| p.doc == *doc)
                .map_or("", |p| p.text.as_str());
            visit(key, &doc.name, body);
        }
    }

    pub(super) fn permits_result(&self, campaign: Uuid, key: &SearchKey) -> bool {
        self.search_catalog(campaign)
            .is_some_and(|catalog| key.visible_in(catalog))
    }
}

impl Desktop {
    pub(super) fn open_world_result(&mut self, key: &SearchKey, cx: &mut Context<Self>) -> bool {
        if self.world.pending.is_some()
            || self.world.draft.is_some()
            || !self
                .active
                .is_some_and(|id| self.world.permits_result(id, key))
        {
            return false;
        }
        self.open_world(cx);
        self.world.open(&key.id, true, cx);
        true
    }
}

#[cfg(pwq_knowledge_capture)]
impl Desktop {
    pub(in crate::ui) fn capture_journal_book(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        self.workspace = Workspace::Foundry;
        let docs:Vec<_>=[("coast","Coastal gazetteer","Glass Harbour","Harbour districts"),("coast","Coastal gazetteer","Beacon Hill","Harbour districts"),("coast","Coastal gazetteer","The Lantern Guild","Factions"),("coast","Coastal gazetteer","East pier","Harbour districts"),("records","Harbour records","Ferry departures","Records"),("records","Harbour records","The keeper’s ledger","Records")].iter().enumerate().map(|(i,(book,parent,name,category))|json!({"uuid":format!("JournalEntry.{book}.JournalEntryPage.p{i}"),"name":name,"parent":parent,"category":category,"access":"observer","managed":false,"kind":"journal","links":[],"revision":"a".repeat(64)})).collect();
        let mut c:Catalog=serde_json::from_value(json!({"world":"lantern-coast","user":"player","name":"Robin","gm":false,"players":[],"docs":docs,"seq":1,"truncated":false})).expect("directory fixture");
        assert!(c.validate());
        let mut body = docs[1].clone();
        body["text"] = json!("The beacon on the hill");
        body["secret"] = json!("");
        body["blocks"] = json!([
            {"kind":"paragraph","runs":[{"text":"A steep path rises above the quay. "},{"text":"The lighthouse has gone dark.","bold":true}]},
            {"kind":"heading","level":2,"runs":[{"text":"Signals at dusk"}]},
            {"kind":"paragraph","runs":[{"text":"The keepers marked three signals on the wall above the old lamp."}]},
            {"kind":"table","rows":[[{"header":true,"runs":[{"text":"Signal"}]},{"header":true,"runs":[{"text":"Meaning"}]}],[{"runs":[{"text":"One bell"}]},{"runs":[{"text":"Ferry approaching"}]}],[{"runs":[{"text":"Two bells"}]},{"runs":[{"text":"Return to the quay"}]}]]},
            {"kind":"heading","level":2,"runs":[{"text":"What the crew noticed"}]},
            {"kind":"bullet","runs":[{"text":"A fresh wax seal on the keeper’s ledger."}]},
            {"kind":"bullet","runs":[{"text":"Wet footprints leading towards the eastern steps."}]}]);
        let mut page: Page = serde_json::from_value(body).expect("synthetic page");
        assert!(rich::validate(&mut page, &c));
        self.world = World::default();
        self.world
            .expanded_books
            .insert("JournalEntry.coast".to_owned());
        self.world
            .selected
            .insert(Kind::Journal, page.doc.uuid.clone());
        self.world.catalog = Some(c);
        self.world.diagnostics = true;
        self.world.page = Some(page);
        cx.notify();
    }
}
