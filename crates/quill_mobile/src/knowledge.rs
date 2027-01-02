//! A campaign-scoped journal. Local drafts and links never join a network payload.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::AnyElement;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
mod discussion;
mod edit;
mod foundry;
mod illustrations;
mod journal;
mod mentions;
mod pages;
mod peer;
mod prepare;
mod private_copy;
mod secrets;
mod transfer;
mod wizard;
mod world;
use edit::Input;
use pages::Pages;
use transfer::Transfer;

use quill_sync::knowledge::{self as rules, COLLECTIONS as CATEGORIES, ClaimStatus};
const STATUSES: [&str; 5] = ClaimStatus::LABELS;
const WIRE: [&str; 5] = ClaimStatus::WIRE;

use quill_design::navigation::KnowledgePage as Tab;
use quill_design::tools::Tool;

fn journal_tool(
    id: &'static str,
    tool: Tool,
    active: bool,
    cx: &Context<Reader>,
    action: impl Fn(&mut Reader) + 'static,
) -> gpui::Stateful<Div> {
    let (name, glyph) = tool.presentation();
    action_base(id, tr(name), active, cx, action).child(Controls::new(colours(), 1.).glyph(
        glyph.path(),
        20.,
        if active {
            colours().paper
        } else {
            colours().text
        },
    ))
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Comment {
    text: String,
    reply: Option<usize>,
    date: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Source {
    key: String,
    label: String,
    date: String,
    session: String,
    line: String,
}
#[derive(Clone, Default, Serialize, Deserialize)]
struct Entry {
    id: String,
    title: String,
    text: String,
    category: String,
    status: String,
    date: String,
    created: String,
    links: Vec<String>,
    sources: Vec<Source>,
    comments: Vec<Comment>,
    reactions: Vec<String>,
    png: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    session_plan: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    binding: Option<private_copy::Binding>,
    #[serde(skip)]
    shared: bool,
    #[serde(skip)]
    handout_copy: bool,
    #[serde(skip)]
    audience_label: Option<&'static str>,
    #[serde(skip)]
    changed_at: String,
    #[serde(skip)]
    unread: u64,
    #[serde(skip)]
    server_tags: Vec<String>,
    #[serde(skip)]
    version: u64,
}
impl Entry {
    fn new(category: &str, status: &str) -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            category: category.into(),
            status: status.into(),
            created: today(),
            ..Default::default()
        }
    }
    fn preview(&self) -> String {
        rules::preview_text(&self.text, 150)
    }
    fn tint(&self) -> u32 {
        rules::collection_tint(rules::collection_index(&self.category))
    }
    fn server(item: &quill_sync::SharedMaterial, campaign: &str) -> Self {
        let category = if item.kind != "knowledge" {
            "Notebook"
        } else if CATEGORIES.contains(&item.category.as_str()) {
            &item.category
        } else {
            "Lore"
        };
        let mut entry = Self {
            id: format!("shared:{}", item.id),
            version: item.version,
            links: item
                .related
                .iter()
                .map(|id| format!("shared:{id}"))
                .collect(),
            server_tags: item.tags.clone(),
            unread: item.unread,
            changed_at: item.changed_at.clone().unwrap_or_default(),
            shared: true,
            handout_copy: item.kind == "handout",
            audience_label: discussion::AUDIENCES
                .iter()
                .find(|(_, value)| *value == item.visibility)
                .map(|(name, _)| *name),
            title: item.title.clone(),
            text: item.text.clone(),
            category: category.into(),
            status: STATUSES[WIRE
                .iter()
                .position(|v| *v == item.status)
                .unwrap_or_default()]
            .into(),
            ..Default::default()
        };
        if let (Some(session), Some(line)) = (&item.session, &item.line) {
            let session = format!("{campaign}/{session}");
            entry.sources.push(Source {
                key: format!("{session}/{line}"),
                label: format!("Transcript · {}", item.time.as_deref().unwrap_or_default()),
                session,
                line: line.clone(),
                ..Default::default()
            });
        }
        entry
    }
}
fn today() -> String {
    time::OffsetDateTime::now_utc().date().to_string()
}

#[derive(Default)]
pub(super) struct Knowledge {
    scope: String,
    entries: Vec<Entry>,
    selected: Option<String>,
    query: String,
    tab: Tab,
    notebook: bool,
    preparing: bool,
    handouts_only: bool,
    return_tab: Tab,
    return_graph_node: Option<String>,
    return_preparing: bool,
    pages: Pages,
    review: Option<peer::Panel>,
    private_review: Option<private_copy::Review>,
    draft: Option<Entry>,
    suggestions: Option<mentions::Links>,
    mentions: Option<mentions::Reverse>,
    picking: bool,
    confirm_discard: bool,
    draft_options: Option<edit::Options>,
    source_query: String,
    source_offset: usize,
    collection: Option<usize>,
    status: Option<usize>,
    filters: bool,
    server_entries_only: bool,
    unread_only: bool,
    alert: Option<discussion::Jump>,
    mention: Option<discussion::Mention>,
    body_page: usize,
    comment_after: usize,
    notice: String,
    failed: bool,
    offset: usize,
    deleting: bool,
    sharing: bool,
    include_cover: bool,
    citation: Option<quill_sync::MaterialCitation>,
    handout: bool,
    update: Option<quill_sync::SharedMaterial>,
    secret_confirmation: Option<quill_sync::SecretChange>,
    audience: usize,
    confirming_audience: bool,
    recipients: Vec<String>,
    recipient_query: String,
    recipient_page: usize,
    input: Option<(u64, Input)>,
    transfer: Transfer,
    world: world::World,
    wizard: Option<wizard::Panel>,
    covers: std::cell::RefCell<std::collections::HashMap<String, Arc<gpui::Image>>>,
    pending_line: Option<(String, String)>,
}

// Reserve enough room for a row of wrapped controls and a readable entry.
// On short or narrow windows the entire Journal must scroll together.
pub(super) fn scroll_header(width: gpui::Pixels, height: gpui::Pixels) -> bool {
    width < px(360.) || height < px(540.)
}

fn stack() -> Div {
    div().flex().flex_col().gap_2().flex_none().min_w_0()
}
pub(super) fn row() -> Div {
    div().flex().flex_wrap().items_center().gap_1()
}
pub(super) fn action(
    id: impl Into<gpui::ElementId>,
    text: impl Into<String>,
    active: bool,
    cx: &Context<Reader>,
    f: impl Fn(&mut Reader) + 'static,
) -> gpui::Stateful<Div> {
    let text = text.into();
    action_base(id, text.clone(), active, cx, f).child(text)
}

fn action_base(
    id: impl Into<gpui::ElementId>,
    text: impl Into<String>,
    active: bool,
    cx: &Context<Reader>,
    f: impl Fn(&mut Reader) + 'static,
) -> gpui::Stateful<Div> {
    let text = text.into();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(text)
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(48.))
        .min_w(px(48.))
        .rounded_lg()
        .px_2()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .bg(rgb(if active {
            colours().accent
        } else {
            colours().border
        }))
        .text_color(rgb(if active {
            colours().paper
        } else {
            colours().text
        }))
        .on_click(cx.listener(move |r, _, _, cx| {
            f(r);
            cx.notify();
        }))
}

impl Reader {
    fn scope(&self) -> String {
        let Some(c) = self.campaign.as_deref() else {
            return "personal".into();
        };
        let (mode, id) = if self.remote {
            ("server", &self.state.account_id)
        } else {
            ("desktop", &self.state.desktop_id)
        };
        if id.is_empty() || !self.state.paired {
            return String::new();
        }
        format!("{mode}/{id}/{c}")
    }
    pub(super) fn knowledge_dirty(&self) -> bool {
        (self.knowledge.draft.is_some()
            || self.knowledge.update.is_some()
            || self.knowledge.review.is_some())
            && self.knowledge.scope == self.scope()
    }
    pub(super) fn knowledge_navigation(&mut self, page: Page) {
        if self.page == Page::Wizard && page != Page::Wizard {
            self.knowledge.wizard = None;
        }
        if matches!(self.page, Page::Knowledge | Page::Wizard)
            && !matches!(page, Page::Knowledge | Page::Wizard)
        {
            self.knowledge.private_review = None;
            self.knowledge.secret_confirmation = None;
            self.knowledge.input = None;
            self.knowledge.world = Default::default();
            self.knowledge.mentions = None;
            self.knowledge.alert = None;
            self.knowledge.mention = None;
            self.knowledge.unread_only = false;
            self.knowledge.pending_line = None;
            self.knowledge.transfer = Transfer::default();
            if self.remote
                && let Some(c) = &self.client
            {
                c.watch_materials(None);
            }
            self.knowledge.entries.retain(|e| !e.shared);
            self.knowledge
                .covers
                .borrow_mut()
                .retain(|k, _| !k.starts_with("shared:"));
        }
        if self.knowledge.scope != self.scope() {
            self.knowledge = Default::default();
        }
        if page == Page::Wizard {
            self.knowledge.world = Default::default();
            self.knowledge.input = None;
            self.knowledge.notice.clear();
        }
        if !matches!(page, Page::Knowledge | Page::Wizard) {
            return;
        }
        if self.knowledge.scope.is_empty() || self.knowledge.failed {
            let scope = self.scope();
            let mut k = Knowledge {
                scope,
                ..Default::default()
            };
            match self
                .journal_store
                .as_ref()
                .filter(|_| !k.scope.is_empty())
                .and_then(|s| s.load::<Vec<Entry>>(&k.scope).ok())
            {
                Some(entries) => k.entries = entries.unwrap_or_default(),
                None => k.failed = true,
            }
            self.knowledge = k;
        }
        if self.remote
            && let Some(c) = &self.client
        {
            c.watch_materials(self.campaign.as_deref());
        }
    }
    pub(super) fn update_knowledge(&mut self, old: &ClientState) {
        if self.knowledge.scope.is_empty() {
            return;
        }
        if self.knowledge.scope != self.scope() {
            self.knowledge = Default::default();
            if matches!(self.page, Page::Knowledge | Page::Wizard) {
                self.goto(Page::Campaigns);
            }
            return;
        }
        if self.knowledge.confirming_audience
            && (old.shared.members != self.state.shared.members
                || self.state.status != Status::Connected)
        {
            self.knowledge.confirming_audience = false;
        }
        self.poll_wizard();
        self.validate_peer();
        if let Some(review) = &self.knowledge.private_review
            && !self.current_private_review(review)
        {
            self.knowledge.private_review = None;
            self.knowledge.notice = "The destination changed. Review the current copy.".into();
        }
        if matches!(self.page, Page::Knowledge | Page::Wizard)
            && self.remote
            && !Arc::ptr_eq(&old.shared, &self.state.shared)
        {
            let s = &self.state.shared;
            let k = &mut self.knowledge;
            if k.mention.as_ref().is_some_and(|m| !m.current(s)) {
                k.mention = None;
            }
            if let Some(alert) = &k.alert
                && !k.entries.iter().any(|e| alert.valid(e, s))
            {
                k.alert = None;
            }
            k.secret_confirmation = None;
            // Android pauses the Activity while its native file picker is open.
            // Hide the draft until the same version and author are verified again.
            let suspended = self.state.status == Status::Offline && k.update.is_some();
            if !suspended
                && k.update.as_ref().is_some_and(|item| {
                    (item.version > 0 && !s.can_update(&item.id, item.version))
                        || (item.replace_secrets && s.secret_baseline(item).is_none())
                })
            {
                k.update = None;
                k.citation = None;
                k.input = None;
                k.sharing = false;
                if s.message.is_none() {
                    k.notice = tr("This entry changed. Review the current version.").into();
                }
            }
            k.entries.retain(|e| !e.shared);
            k.covers.borrow_mut().retain(|key, _| {
                !key.starts_with("shared:")
                    || s.items.iter().any(|item| {
                        item.image.is_some()
                            && format!("shared:{}:{}", item.id, item.version) == *key
                            || item.images.iter().any(|i| {
                                i.data.is_some()
                                    && illustrations::image_key(&item.id, item.version, &i.id)
                                        == *key
                            })
                    })
            });
            if self.campaign.as_ref() == Some(&s.campaign) {
                k.entries
                    .extend(s.items.iter().map(|v| Entry::server(v, &s.campaign)));
            }
            if !suspended
                && k.selected
                    .as_ref()
                    .is_some_and(|id| !k.entries.iter().any(|e| &e.id == id))
            {
                k.selected = None;
                k.sharing = false;
            }
        }
        if let Some((sid, line)) = &self.knowledge.pending_line
            && !self.state.loading
            && self.state.session.as_ref() == Some(sid)
        {
            let index = self.state.lines.iter().position(|l| &l.id == line);
            self.knowledge.pending_line = None;
            if let Some(i) = index {
                self.reveal(i)
            } else {
                self.knowledge.notice = "This source is no longer available.".into()
            }
        }
    }
    pub(super) fn poll_reader(&mut self) -> bool {
        let mut dirty = false;
        #[cfg(target_os = "android")]
        let input = {
            if android::take_back() {
                if !self.back() {
                    android::background();
                }
                dirty = true;
            }
            android::take_input()
        };
        #[cfg(not(target_os = "android"))]
        type NativeInput = (u64, Result<(String, Vec<u8>), String>);
        #[cfg(not(target_os = "android"))]
        let input: Option<NativeInput> = None;
        dirty |= self.poll_intelligence();
        if let Some((token, result)) = input.as_ref()
            && {
                let value = result.as_ref().ok().map(|(text, _)| text.as_str());
                self.accept_plugin_input(*token, value)
                    || self.accept_wizard(*token, value)
                    || self.accept_review_search(*token, value)
                    || self.accept_question(*token, value)
            }
        {
            dirty = true;
        } else if let Some((token, result)) = input.as_ref()
            && let Some(Dialog::Correction(editor)) = &mut self.dialog
            && editor.receive(*token, result.as_ref().ok().map(|(s, _)| s.as_str()))
        {
            dirty = true;
        } else if let Some((token, result)) = input
            && self
                .knowledge
                .input
                .as_ref()
                .is_some_and(|(expected, _)| *expected == token)
            && let Some((_, op)) = self.knowledge.input.take()
        {
            match result {
                Ok((s, b)) => self.accept_input(op, s, b),
                Err(reason) => self.knowledge.notice = reason,
            }
            dirty = true;
        }
        if self.page == Page::Wizard {
            dirty |= self.poll_wizard();
        } else if self.page == Page::Knowledge {
            dirty |= self.poll_world();
            dirty |= self.poll_mentions();
            dirty |= self.poll_peer();
            dirty |= self.poll_private_copy();
        }
        dirty |= self.poll_correction();
        dirty
    }
    pub(super) fn knowledge_back(&mut self) -> bool {
        if self.knowledge.review.is_some() {
            self.leave_peer();
            return true;
        }
        let k = &mut self.knowledge;
        if k.private_review.take().is_some() || k.alert.take().is_some() {
            return true;
        }
        if k.secret_confirmation.take().is_some() {
            return true;
        }
        if k.confirm_discard {
            k.confirm_discard = false
        } else if k.picking {
            k.picking = false
        } else if k.draft.is_some() && k.draft_options.take().is_some() {
            return true;
        } else if k.update.is_some() {
            k.notice = "Save your changes or choose Cancel.".into();
        } else if k.deleting || k.sharing {
            k.deleting = false;
            k.sharing = false
        } else if k.draft.is_some() {
            k.notice = "Save your changes or choose Discard.".into();
        } else if k.preparing && k.selected.is_none() {
            k.preparing = false;
        } else if k.tab == Tab::Graph && k.pages.previous(&k.entries) {
            return true;
        } else if k.tab != Tab::Journal {
            self.set_tab(Tab::Journal);
        } else if k.selected.take().is_none() {
            return false;
        }
        true
    }
    fn save_entries(&mut self, items: Vec<Entry>) -> bool {
        if self.scope() != self.knowledge.scope {
            return false;
        }
        let k = &mut self.knowledge;
        if k.failed
            || k.scope.is_empty()
            || self.journal_store.as_ref().is_none_or(|s| {
                s.save(
                    &k.scope,
                    &items.iter().filter(|e| !e.shared).collect::<Vec<_>>(),
                )
                .is_err()
            })
        {
            k.notice = "Could not save. Check available storage and retry.".into();
            return false;
        }
        k.mentions = None;
        k.entries = items;
        k.covers.borrow_mut().clear();
        k.notice.clear();
        true
    }
    fn filtered(&self) -> Vec<&Entry> {
        let q = self.knowledge.query.trim().to_lowercase();
        self.knowledge
            .entries
            .iter()
            .filter(|e| {
                q.is_empty()
                    || [&e.title, &e.text, &e.category, &e.status]
                        .iter()
                        .any(|v| v.to_lowercase().contains(&q))
                    || e.server_tags
                        .iter()
                        .any(|tag| tag.to_lowercase().contains(&q))
                    || e.sources
                        .iter()
                        .any(|s| s.label.to_lowercase().contains(&q))
            })
            .collect()
    }
    fn selected_entry(&self) -> Option<&Entry> {
        self.knowledge
            .entries
            .iter()
            .find(|e| Some(&e.id) == self.knowledge.selected.as_ref())
    }
    fn read_entry(&mut self, id: String) {
        self.knowledge.private_review = None;
        self.knowledge.alert = None;
        self.knowledge.mention = None;
        self.knowledge.mentions = None;
        self.knowledge.secret_confirmation = None;
        self.knowledge.body_page = 0;
        self.knowledge.comment_after = 0;
        self.knowledge.tab = Tab::Journal;
        self.knowledge.selected = Some(id);
        self.knowledge.notice.clear();
        self.knowledge.deleting = false;
        self.knowledge.sharing = false;
        if let Some(e) = self.selected_entry()
            && e.shared
            && let Some(c) = &self.client
        {
            c.discussion(e.id.trim_start_matches("shared:"), e.version, 0);
        }
    }
    fn cover(&self, e: &Entry, height: f32) -> Option<AnyElement> {
        let material = if e.shared && self.visible_campaign() {
            self.state
                .shared
                .items
                .iter()
                .find(|m| e.id.strip_prefix("shared:") == Some(&m.id) && e.version == m.version)
        } else {
            None
        };
        if e.shared && material.is_none_or(|m| m.image.is_none()) || !e.shared && e.png.is_empty() {
            return None;
        }
        let key = if e.shared {
            format!("{}:{}", e.id, e.version)
        } else {
            e.id.clone()
        };
        let mut cache = self.knowledge.covers.borrow_mut();
        if cache.len() >= 32 && !cache.contains_key(&key) {
            cache.clear();
        }
        if !cache.contains_key(&key) {
            let bytes = if let Some(m) = material {
                m.image.as_deref()?.clone()
            } else {
                STANDARD.decode(&e.png).ok()?
            };
            cache.insert(
                key.clone(),
                Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes)),
            );
        }
        Some(
            gpui::img(Arc::clone(cache.get(&key)?))
                .w_full()
                .h(px(height))
                .object_fit(if e.shared {
                    gpui::ObjectFit::Contain
                } else {
                    gpui::ObjectFit::Cover
                })
                .rounded_lg()
                .into_any_element(),
        )
    }
    pub(super) fn notebook_active(&self) -> bool {
        self.knowledge.notebook
    }

    pub(super) fn show_primary_tabs(&self) -> bool {
        matches!(
            self.page,
            Page::Transcript | Page::Sessions | Page::Knowledge
        ) && !self.knowledge_dirty()
            && !self.knowledge.sharing
            && self.knowledge.private_review.is_none()
    }

    pub(super) fn resume_sessions(&mut self) {
        self.goto(if self.session().is_some() {
            Page::Transcript
        } else {
            Page::Sessions
        });
    }

    pub(super) fn library_tab(&mut self, notebook: bool) {
        if self.knowledge_dirty() || self.guard_wizard_exit() {
            return;
        }
        self.goto(Page::Knowledge);
        let k = &mut self.knowledge;
        if k.notebook != notebook {
            if notebook {
                k.return_tab = k.tab;
                k.return_preparing = k.preparing;
                k.return_graph_node = if k.tab == Tab::Graph {
                    k.selected.take()
                } else {
                    None
                };
            }
            k.notebook = notebook;
            k.selected = if notebook {
                None
            } else {
                k.return_graph_node
                    .take()
                    .filter(|id| k.entries.iter().any(|entry| &entry.id == id))
            };
            k.query.clear();
            k.collection = None;
            k.status = None;
            k.filters = false;
            k.offset = 0;
            k.handouts_only = false;
            k.unread_only = false;
            k.server_entries_only = false;
            let destination = if notebook { Tab::Journal } else { k.return_tab };
            let preparing = !notebook && k.return_preparing;
            self.set_tab(destination);
            self.knowledge.preparing = preparing;
        }
    }

    pub(super) fn primary_tabs(&self, cx: &Context<Self>) -> Div {
        let mut bar = div()
            .flex()
            .flex_none()
            .border_b_1()
            .border_color(rgb(colours().border));
        let selected = if self.page != Page::Knowledge {
            0
        } else if self.knowledge.notebook {
            1
        } else {
            2
        };
        for (ix, name) in [
            Destination::Sessions,
            Destination::Notebook,
            Destination::Knowledge,
        ]
        .into_iter()
        .enumerate()
        {
            if ix == 0 && self.campaign.is_none() {
                continue;
            }
            let name = name.title();
            let active = selected == ix;
            bar = bar.child(
                div()
                    .id(("primary", ix))
                    .role(Role::Button)
                    .aria_label(tr(name))
                    .aria_selected(active)
                    .flex()
                    .flex_1()
                    .min_h(px(metrics::TOUCH))
                    .justify_center()
                    .items_center()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .when(active, |v| {
                        v.border_b_2()
                            .border_color(rgb(colours().accent))
                            .text_color(rgb(colours().accent))
                    })
                    .child(tr(name))
                    .on_click(cx.listener(move |r, _, _, cx| {
                        if active {
                            return;
                        }
                        if ix == 0 {
                            r.resume_sessions()
                        } else {
                            r.library_tab(ix == 1)
                        }
                        cx.notify();
                    })),
            );
        }
        bar
    }

    fn set_tab(&mut self, t: Tab) {
        let k = &mut self.knowledge;
        k.preparing = false;
        if k.tab == Tab::Transfer && t != Tab::Transfer {
            k.world = Default::default();
            k.transfer = Transfer::default();
        }
        k.secret_confirmation = None;
        k.tab = t;
        k.alert = None;
        k.mention = None;
        k.notice.clear();
        k.sharing = false;
        k.deleting = false;
        if t == Tab::Graph {
            k.pages.center(k.selected.clone());
        }
        if t == Tab::Transfer {
            self.knowledge.transfer = Transfer::from_entry(self.selected_entry());
        }
    }
    fn show_first_note(&self) -> bool {
        let k = &self.knowledge;
        k.notebook
            && !k.handouts_only
            && k.selected.is_none()
            && k.query.is_empty()
            && !k.entries.iter().any(|e| e.category == "Notebook")
    }

    pub(super) fn knowledge_panel(&self, scroll_header: bool, cx: &Context<Self>) -> Div {
        let k = &self.knowledge;
        if k.failed {
            return card().child("Journal unavailable. Unlock the phone and reopen Knowledge.");
        }
        let editing = k.draft.is_some();
        let browsing =
            !editing && k.update.is_none() && k.review.is_none() && k.private_review.is_none();
        let section = tr(if k.notebook {
            Destination::Notebook
        } else {
            Destination::Knowledge
        }
        .title());
        let tabs = Tab::ALL.map(|tab| (tab, tab.as_str()));
        let top = stack()
            .px_3()
            .pt_2()
            .child(
                row()
                    .child(
                        title(section)
                            .id("knowledge-title")
                            .role(Role::Heading)
                            .aria_level(1)
                            .aria_label(section)
                            .flex_auto(),
                    )
                    .when(browsing && !k.notebook, |v| {
                        let prepare = Destination::Prepare;
                        v.child(
                            action_base("prepare", tr(prepare.title()), k.preparing, cx, |r| {
                                let show = !r.knowledge.preparing;
                                r.set_tab(Tab::Journal);
                                r.knowledge.preparing = show;
                                r.knowledge.selected = None;
                            })
                            .child(
                                Controls::new(colours(), 1.).glyph(
                                    prepare.icon().path(),
                                    20.,
                                    if k.preparing {
                                        colours().paper
                                    } else {
                                        colours().text
                                    },
                                ),
                            ),
                        )
                    })
                    .when(browsing, |v| {
                        v.child(journal_tool(
                            "search-journal",
                            Tool::Search,
                            !k.query.is_empty(),
                            cx,
                            |r| r.prompt(Input::Search),
                        ))
                        .when(!self.show_first_note(), |v| {
                            v.child(journal_tool("new-entry", Tool::NewEntry, true, cx, |r| {
                                if r.knowledge.preparing {
                                    r.new_session_plan();
                                    return;
                                }
                                r.new_entry(
                                    if r.knowledge.notebook {
                                        "Notebook"
                                    } else {
                                        "Lore"
                                    },
                                    "Unverified",
                                )
                            }))
                        })
                    }),
            )
            .when_some(self.campaign_label(), |body, name| {
                body.child(
                    label(name.clone())
                        .id("journal-scope")
                        .role(Role::Label)
                        .aria_label(name)
                        .line_clamp(2),
                )
            })
            .when(browsing && !k.notebook, |v| {
                v.children(self.device_shortcuts(quill_design::plugins::Slot::Knowledge, cx))
                    .child(row().gap_1().children(tabs.into_iter().enumerate().map(
                        |(i, (tab, name))| {
                            let selected = !k.preparing && k.tab == tab;
                            action_base(("tab", i), tr(name), selected, cx, move |r| r.set_tab(tab))
                                .aria_selected(selected)
                                .px_1()
                                .gap_1()
                                .child(Controls::new(colours(), 1.).glyph(
                                    tab.icon().path(),
                                    18.,
                                    if selected {
                                        colours().paper
                                    } else {
                                        colours().text
                                    },
                                ))
                                .when(selected, |v| v.flex_auto().child(tr(name)))
                                .when(!selected, |v| v.flex_1())
                                .into_any_element()
                        },
                    )))
            })
            .when(browsing && !k.query.is_empty(), |v| {
                v.child(
                    action("clear-query", format!("×   {}", k.query), false, cx, |r| {
                        r.search_book(String::new())
                    })
                    .aria_label(format!("{} · {}", tr("Clear search"), k.query))
                    .max_w_full()
                    .line_clamp(2),
                )
            });
        let panel = if let Some(review) = &k.private_review {
            self.private_panel(review, cx)
        } else if let Some(review) = &k.review {
            self.peer_panel(review, cx)
        } else if editing {
            self.entry_editor(cx)
        } else {
            match k.tab {
                Tab::Journal if k.preparing && k.selected.is_none() => self.plans(cx),
                Tab::Journal => self.journal(cx),
                Tab::Board => self.board(cx),
                Tab::Graph => self.graph(cx),
                Tab::Timeline => self.timeline(cx),
                Tab::Transfer => self.transfer(cx),
            }
        };
        let scroll: usize = if k.private_review.is_some() {
            10001
        } else if let Some(review) = &k.review {
            review.scroll_id()
        } else if editing {
            if k.picking { 8 } else { 7 }
        } else if k.alert.is_some() {
            10000
        } else if k.sharing {
            6
        } else if k.tab == Tab::Journal && k.selected.is_some() {
            5
        } else if k.preparing {
            11
        } else if k.notebook {
            10
        } else {
            k.tab as usize
        };
        let editing_private =
            editing && !k.picking && k.review.is_none() && k.private_review.is_none();
        let notice = || {
            label(k.notice.clone())
                .text_color(rgb(colours().accent))
                .id("journal-notice")
                .role(Role::Status)
                .aria_label(k.notice.clone())
        };
        let controls = top
            .when(!editing_private && !k.notice.is_empty(), |v| {
                v.child(notice())
            })
            .when_some(
                self.state.shared.message.as_ref().filter(|_| {
                    self.remote && self.campaign.as_ref() == Some(&self.state.shared.campaign)
                }),
                |v, s| {
                    v.child(
                        label(s.clone())
                            .id("server-notice")
                            .role(Role::Status)
                            .aria_label(s.clone()),
                    )
                },
            );
        let body = div().px_3().pb_4().child(panel);
        let scroller = div()
            .id(gpui::SharedString::from(format!(
                "knowledge-{scroll}-{scroll_header}-{:?}-{}-{}",
                if k.tab == Tab::Graph {
                    &k.pages.focus
                } else {
                    &k.selected
                },
                k.offset,
                k.body_page
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let column = stack().flex_1().min_h_0();
        let column = if scroll_header || editing_private {
            column.child(scroller.child(stack().child(controls).child(body)))
        } else {
            column.child(controls).child(scroller.child(body))
        };
        column.when(editing_private && !k.confirm_discard, |v| {
            v.when(!k.notice.is_empty(), |v| {
                v.child(notice().px_3().line_clamp(2))
            })
            .child(self.draft_footer(cx))
        })
    }
}

#[test]
fn compact_windows_can_scroll_the_knowledge_controls_out_of_the_way() {
    assert!(scroll_header(px(320.), px(800.)));
    assert!(scroll_header(px(600.), px(245.)));
    assert!(!scroll_header(px(420.), px(812.)));
}
