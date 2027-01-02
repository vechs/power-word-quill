//! A GPUI journal and transcript companion for a paired Power Word Quill campaign.
use gpui::{
    DispatchPhase, Div, FollowMode, FontWeight, HitboxBehavior, KeyDownEvent, ListAlignment,
    ListOffset, ListState, LongPressEvent, ScrollDelta, ScrollEvent, TouchPhase, Window,
    accesskit::Role, canvas, div, list, prelude::*, px, rgb, rgba, svg,
};
use quill_design::{Glyph, metrics, navigation::Page as Destination};
use quill_sync::{Client, ClientState, Note, Session, Status};
use quill_ui::Controls;
use std::{sync::Arc, time::Duration};

#[cfg(target_os = "android")]
mod android;
mod campaign;
mod corrections;
#[cfg(any(target_os = "ios", test))]
mod ios;
mod knowledge;
mod locale;
use locale::tr;
mod intelligence;
mod library;
mod navigation;
mod review;
mod settings;
pub use settings::Preferences;

mod appearance;
use appearance::colours;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Sync,
    Server,
    Campaigns,
    CampaignSettings,
    Knowledge,
    Wizard,
    Sessions,
    Transcript,
    Review,
    Actors,
    Highlights,
    References,
    Settings,
    Plugins,
}

impl Page {
    fn destination(self) -> Option<Destination> {
        Some(match self {
            Self::Sync => Destination::LocalSync,
            Self::Server => Destination::Server,
            Self::CampaignSettings => Destination::CampaignAdmin,
            Self::Knowledge => Destination::Knowledge,
            Self::Wizard => Destination::Wizard,
            Self::Sessions => Destination::Sessions,
            Self::Settings => Destination::Settings,
            _ => return None,
        })
    }

    fn title(self) -> &'static str {
        tr(match self {
            Self::Plugins => "Plugin library",
            Self::Campaigns => "Campaigns",
            Self::Transcript => "Transcript",
            Self::Review => "Review session",
            Self::Highlights => "Highlights",
            Self::Actors => "Actors",
            Self::References => "References",
            _ => self.destination().expect("shared page").title(),
        })
    }

    fn needs_session(self) -> bool {
        matches!(
            self,
            Self::Transcript | Self::Review | Self::Actors | Self::Highlights
        )
    }
}

enum Dialog {
    Correction(Box<corrections::Editor>),
    Forget,
    Colour(String),
}

/// One panel at a time. Retain the transcript scroll anchor across view changes.
pub struct Reader {
    knowledge: knowledge::Knowledge,
    journal_store: Option<quill_sync::JournalStore>,
    page: Page,
    returns: Vec<Page>,
    client: Option<Arc<Client>>,
    alternate: Option<Arc<Client>>,
    remote: bool,
    state: Arc<ClientState>,
    transcript: ListState,
    review: review::Review,
    intelligence: Option<intelligence::Panel>,
    selected: Option<String>,
    opening: Option<String>,
    campaign: Option<String>,
    roster: Option<campaign::Panel>,
    prefs: Preferences,
    device_plugins: appearance::DevicePlugins,
    appearance: appearance::Appearance,
    drawer: bool,
    account_open: bool,
    campaign_open: bool,
    layout: Option<(Page, gpui::Pixels, gpui::Pixels)>,
    swipe: Option<f32>,
    dialog: Option<Dialog>,
    reference: Option<usize>,
    invitation_error: bool,
}

impl std::fmt::Debug for Reader {
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("Reader")
            .field("page", &self.page)
            .finish_non_exhaustive()
    }
}

impl Reader {
    /// Create a reader and observe the client's immutable state snapshots.
    pub fn start(client: Option<Arc<Client>>, prefs: Preferences, cx: &Context<Self>) -> Self {
        let mut reader = Self::new(prefs);
        if let Some(c) = client.as_ref() {
            reader.apply(c.state());
        }
        reader.client = client;
        // Only wake GPUI to repaint when a different snapshot was published.
        cx.spawn(async move |view, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                if view
                    .update(cx, |reader, cx| {
                        if let Some(c) = &reader.client {
                            let next = c.state();
                            if !Arc::ptr_eq(&reader.state, &next) {
                                reader.apply(next);
                                cx.notify();
                            }
                        }
                        if reader.poll_appearance() | reader.device_plugins.poll() {
                            cx.notify();
                        }
                        if reader.poll_reader() | reader.poll_roster() {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        reader
    }

    fn new(prefs: Preferences) -> Self {
        Self {
            knowledge: Default::default(),
            journal_store: None,
            page: Page::Sync,
            returns: Vec::new(),
            client: None,
            alternate: None,
            remote: false,
            state: Arc::default(),
            review: Default::default(),
            intelligence: None,
            transcript: ListState::new(0, ListAlignment::Top, px(180.)),
            selected: None,
            opening: None,
            campaign: None,
            roster: None,
            prefs,
            device_plugins: Default::default(),
            appearance: appearance::Appearance::local(prefs),
            drawer: false,
            account_open: false,
            campaign_open: false,
            layout: None,
            swipe: None,
            dialog: None,
            reference: None,
            invitation_error: false,
        }
    }

    fn apply(&mut self, next: Arc<ClientState>) {
        let paired = next.paired && !self.state.paired;
        let switched = self.state.session != next.session;
        let old_live = self.session().is_some_and(|s| s.live);
        let old = std::mem::replace(&mut self.state, next);
        if switched
            || self.state.account_id != old.account_id
            || self.state.access != old.access
            || self.state.intelligence_version() != old.intelligence_version()
        {
            self.intelligence = None;
        }
        if self.state.paired != old.paired
            || self.state.account_id != old.account_id
            || self.state.desktop_id != old.desktop_id
        {
            self.account_open = false;
            self.campaign_open = false;
            self.returns.clear();
            self.review = Default::default();
        }
        if !self.state.paired && old.paired {
            self.campaign = None;
            self.goto(self.connection());
        } else if paired
            || (self.remote
                && old.workspace.as_ref().map(|w| &w.id)
                    != self.state.workspace.as_ref().map(|w| &w.id))
            || (self.campaign.is_some() && self.campaign_name().is_none())
        {
            self.campaign = None;
            self.goto(Page::Campaigns);
        } else if self.session().is_none() && self.page.needs_session() {
            self.goto(Page::Sessions);
        } else if let Some(id) = &self.opening {
            if self.state.session.as_ref() == Some(id) {
                self.goto(Page::Transcript);
            } else if !self
                .state
                .catalog
                .as_ref()
                .is_some_and(|c| c.sessions.iter().any(|s| s.id == *id))
            {
                self.opening = None;
            }
        }
        if old.catalog.as_ref().map(|c| &c.references)
            != self.state.catalog.as_ref().map(|c| &c.references)
        {
            self.reference = None;
        }
        self.update_knowledge(&old);
        if self.page == Page::CampaignSettings && !self.current_roster() {
            self.goto(Page::Sessions);
        }
        let lines = &self.state.lines;
        let live = self.session().is_some_and(|s| s.live);
        if old.account_id != self.state.account_id
            && matches!(self.dialog, Some(Dialog::Correction(_)))
        {
            self.dialog = None;
        }
        if switched || self.session().is_none() {
            self.review = Default::default();
        }
        if switched {
            self.selected = None;
            self.dialog = None;
            self.transcript.reset(lines.len());
        } else if !Arc::ptr_eq(lines, &old.lines) {
            // Preserve the first visible entry across corrections and insertions.
            let anchor = self.transcript.logical_scroll_top();
            let prefix = old
                .lines
                .iter()
                .zip(lines.iter())
                .take_while(|(a, b)| a == b)
                .count();
            if prefix < lines.len() || prefix < old.lines.len() {
                // Preserve measured rows after a small correction. GPUI adjusts
                // the scroll anchor automatically when it lies in that suffix.
                let suffix = old.lines[prefix..]
                    .iter()
                    .rev()
                    .zip(lines[prefix..].iter().rev())
                    .take_while(|(a, b)| a == b)
                    .count();
                let replaced = prefix..old.lines.len() - suffix;
                let anchor_replaced = replaced.contains(&anchor.item_ix);
                self.transcript
                    .splice(replaced, lines.len() - prefix - suffix);
                if !self.transcript.is_following_tail()
                    && anchor_replaced
                    && let Some(before) = old.lines.get(anchor.item_ix)
                    && let Some(index) = lines.iter().position(|line| line.id == before.id)
                {
                    self.transcript.scroll_to(ListOffset {
                        item_ix: index,
                        ..anchor
                    });
                }
            }
            if let Some(Dialog::Colour(id)) = &self.dialog
                && !lines.iter().flat_map(|l| &l.notes).any(|n| &n.id == id)
            {
                self.dialog = None;
            }
        }
        if self.page == Page::Review {
            self.refresh_review();
        }
        if switched || live != old_live {
            self.transcript
                .set_follow_mode(if live && self.prefs.follow {
                    FollowMode::Tail
                } else {
                    FollowMode::Normal
                });
        }
    }

    fn session(&self) -> Option<&Session> {
        let id = self.state.session.as_ref()?;
        self.state
            .catalog
            .as_ref()?
            .sessions
            .iter()
            .find(|s| &s.id == id && Some(&s.campaign_id) == self.campaign.as_ref())
    }

    fn connection(&self) -> Page {
        if self.remote {
            Page::Server
        } else {
            Page::Sync
        }
    }

    fn goto(&mut self, page: Page) {
        self.navigate(page, false);
    }

    fn navigate(&mut self, page: Page, going_back: bool) {
        self.close_plugin();
        self.account_open = false;
        self.campaign_open = false;
        if page == Page::Wizard && (self.page == page || !self.wizard_destination()) {
            self.drawer = false;
            return;
        }
        if self.page == Page::Wizard && self.guard_wizard_exit() {
            return;
        }
        if self.page == Page::Knowledge && page != Page::Knowledge && self.knowledge_dirty() {
            self.drawer = false;
            self.knowledge_back();
            return;
        }
        // Only follow nested detours, never keep a general browsing history.
        // The longest chain is Knowledge → Highlights → Transcript → Settings.
        if page != self.page {
            if self.returns.last() == Some(&page) {
                self.returns.pop();
            } else if going_back {
                self.returns.clear();
            } else if page == Page::Wizard
                || (matches!(
                    page,
                    Page::Settings | Page::CampaignSettings | Page::Plugins
                ) && self.page != Page::Wizard)
                || (self.page == Page::Knowledge
                    && (page.needs_session() || page == Page::References))
                || (matches!(self.page, Page::Actors | Page::Highlights | Page::Review)
                    && page == Page::Transcript)
            {
                self.returns.push(self.page);
            } else {
                self.returns.clear();
            }
        }
        if matches!(page, Page::Sync | Page::Server) && page != self.connection() {
            self.returns.clear();
            // Keep the Local Sync pairing and the server account independent.
            // Never reuse a scroll anchor or a selected row across libraries.
            if let Some(c) = &self.client {
                if self.remote {
                    c.watch_materials(None);
                }
                c.close_session();
            }
            std::mem::swap(&mut self.client, &mut self.alternate);
            self.remote = page == Page::Server;
            self.state = self.client.as_ref().map(|c| c.state()).unwrap_or_default();
            self.campaign = None;
            self.selected = None;
            self.reference = None;
            self.invitation_error = false;
            self.transcript.reset(0);
            self.review = Default::default();
        }
        if self.session().is_none() {
            self.review = Default::default();
        } else if page == Page::Review {
            self.refresh_review();
        }
        self.review.pending = None;
        self.knowledge_navigation(page);
        self.drawer = false;
        self.opening = None;
        self.swipe = None;
        self.dialog = None;
        if page != Page::Review {
            self.intelligence = None;
        }
        if page == Page::Settings && page != self.page {
            self.refresh_appearance();
        }
        if page != Page::CampaignSettings {
            self.roster = None;
        }
        self.device_plugins.dismiss();
        self.page = page;
        if page == Page::CampaignSettings && !self.current_roster() {
            self.request_roster(None);
        }
        if page == Page::Wizard {
            self.poll_wizard();
        }
    }

    fn back(&mut self) -> bool {
        if std::mem::take(&mut self.account_open) || std::mem::take(&mut self.campaign_open) {
            return true;
        }
        if matches!(self.dialog, Some(Dialog::Correction(_))) {
            self.cancel_correction();
            return true;
        }
        if self.dialog.take().is_some() {
            return true;
        }
        if self.drawer {
            self.drawer = false;
            return true;
        }
        if self.device_plugins.dismiss() || self.close_plugin() {
            return true;
        }
        if self.intelligence.take().is_some() {
            return true;
        }
        if self.page == Page::Review && self.review.filters_open {
            self.review.pending = None;
            self.review.filters_open = false;
            return true;
        }
        if self.page == Page::Wizard && self.wizard_back() {
            return true;
        }
        if self.page == Page::Knowledge && self.knowledge_back() {
            return true;
        }
        if let Some(&page) = self.returns.last() {
            // A permission or catalogue change can invalidate an old target
            // while Settings is open. Never reopen missing sessions.
            if !page.needs_session() || self.session().is_some() {
                self.navigate(page, true);
                return true;
            }
            self.returns.clear();
        }
        self.navigate(
            match self.page {
                Page::Settings
                | Page::Actors
                | Page::Highlights
                | Page::References
                | Page::Review
                    if self.session().is_some() =>
                {
                    Page::Transcript
                }
                Page::Campaigns => return false,
                Page::Sessions => Page::Campaigns,
                Page::Sync if !self.state.paired => return false,
                Page::Server if !self.state.paired => Page::Sync,
                _ if !self.state.paired => self.connection(),
                _ if self.campaign.is_none() => Page::Campaigns,
                _ => Page::Sessions,
            },
            true,
        );
        true
    }

    fn reveal(&mut self, index: usize) {
        if let Some(line) = self.state.lines.get(index) {
            self.selected = Some(line.id.clone());
            self.goto(Page::Transcript);
            self.transcript.pause_following_tail();
            self.transcript.scroll_to(ListOffset {
                item_ix: index,
                offset_in_item: px(0.),
            });
        }
    }

    fn refresh_button(
        id: &'static str,
        cx: &Context<Self>,
        action: impl Fn(&mut Self) + 'static,
    ) -> gpui::Stateful<Div> {
        Controls::new(colours(), 1.)
            .icon_button(id, tr("Refresh"), Glyph::Refresh.path())
            .flex()
            .min_h(px(metrics::TOUCH))
            .min_w(px(metrics::TOUCH))
            .items_center()
            .justify_center()
            .on_click(cx.listener(move |reader, _, _, cx| {
                action(reader);
                cx.notify();
            }))
    }

    fn button(
        id: &'static str,
        title: impl Into<gpui::SharedString>,
        primary: bool,
        cx: &Context<Self>,
        action: impl Fn(&mut Self) + 'static,
    ) -> gpui::Stateful<Div> {
        let title = title.into();
        Controls::new(colours(), 1.)
            .control(id)
            .text_size(px(16.))
            .line_height(px(22.))
            .aria_label(title.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .min_h(px(metrics::TOUCH))
            .min_w(px(metrics::TOUCH))
            .rounded_lg()
            .px_3()
            .font_weight(FontWeight::SEMIBOLD)
            .bg(rgb(if primary {
                colours().accent
            } else {
                colours().panel
            }))
            .text_color(rgb(if primary {
                colours().paper
            } else {
                colours().text
            }))
            .child(title)
            .on_click(cx.listener(move |reader, _, _, cx| {
                action(reader);
                cx.notify();
            }))
    }
}

fn label(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .text_size(px(metrics::BODY))
        .text_color(rgb(colours().muted))
        .child(text.into())
}

fn title(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .font_family("Noto Serif")
        .font_weight(FontWeight::BOLD)
        .text_size(px(metrics::TITLE))
        .child(text.into())
}

fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap_1()
        .bg(rgb(colours().panel))
        .border_1()
        .border_color(rgb(colours().border))
        .rounded_lg()
        .p_3()
}

impl Render for Reader {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_appearance(cx);
        let safe = window.insets().safe_area;
        let viewport = window.viewport_size();
        let width = (viewport.width - safe.left - safe.right).max(px(0.));
        let height = (viewport.height - safe.top - safe.bottom).max(px(0.));
        // Android can deliver final surface dimensions and insets after the
        // navigation frame. Recheck once on changes without polling when idle.
        let layout = (self.page, width, height);
        if self.layout.replace(layout) != Some(layout) {
            window.request_animation_frame();
        }
        div()
            .w(viewport.width)
            .h(viewport.height)
            .pt(safe.top)
            .pb(safe.bottom)
            .pl(safe.left)
            .pr(safe.right)
            .bg(rgb(colours().paper))
            .text_color(rgb(colours().text))
            .font_family("Roboto")
            .text_size(px(16.))
            .child(
                div()
                    .relative()
                    .w(width)
                    .h(height)
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .on_key_down(cx.listener(|reader, event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" && reader.back() {
                            window.prevent_default();
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }))
                    .child(self.header(width.into(), cx))
                    .when(self.show_primary_tabs(), |v| v.child(self.primary_tabs(cx)))
                    .map(|root| {
                        if self.page == Page::Transcript {
                            root.child(self.transcript_panel(cx))
                        } else if self.page == Page::Review {
                            root.child(self.review_panel(cx))
                        } else if self.page == Page::Wizard {
                            root.child(self.wizard_panel(cx))
                        } else if self.page == Page::Knowledge {
                            let scroll_header = knowledge::scroll_header(width, height);
                            root.child(self.knowledge_panel(scroll_header, cx))
                        } else {
                            root.child(
                                div()
                                    .id(("page", self.page as usize))
                                    .flex_1()
                                    .min_h_0()
                                    .flex()
                                    .flex_col()
                                    .overflow_y_scroll()
                                    .px_3()
                                    .pb_3()
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .flex_none()
                                            .min_w_0()
                                            .gap_2()
                                            .pt_3()
                                            .when(!self.device_plugins.full_page() && self.server_presentation()!=Some(quill_design::plugins::Presentation::Workspace), |d| {
                                                d.child(
                                                    title(self.page.title())
                                                        .id("reader-title")
                                                        .role(Role::Heading)
                                                        .aria_level(1)
                                                        .aria_label(self.page.title()),
                                                )
                                            })
                                            .child(match self.page {
                                                Page::Sync => self.sync_page(cx),
                                                Page::Server => self.server_page(cx),
                                                Page::Campaigns => self.campaigns(cx),
                                                Page::Sessions => self.sessions(cx),
                                                Page::Highlights | Page::Actors => {
                                                    self.notebook(cx)
                                                }
                                                Page::References => self.references(cx),
                                                Page::Settings => self.settings(cx),
                                                Page::Plugins => self.device_library(cx),
                                                Page::CampaignSettings => self.roster_panel(cx),
                                                Page::Transcript
                                                | Page::Knowledge
                                                | Page::Wizard
                                                | Page::Review => {
                                                    unreachable!()
                                                }
                                            }),
                                    ),
                            )
                        }
                    })
                    .child(self.swipe_target(cx))
                    .when(self.drawer, |root| root.child(self.drawer(cx)))
                    .when(self.account_open, |root| root.child(self.account_menu(cx)))
                    .when(self.campaign_open, |root| {
                        root.child(self.campaign_menu(cx))
                    })
                    .children(self.device_plugin_overlay(cx))
                    .when_some(self.dialog.as_ref(), |root, dialog| {
                        root.child(self.modal(dialog, cx))
                    }),
            )
    }
}

#[cfg(test)]
mod tests;
