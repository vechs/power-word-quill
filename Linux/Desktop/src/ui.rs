mod actors;
mod assistant;
mod chapters;
mod devices;
mod health;
mod foundry;
mod vault;
mod selection;
mod revisions;
use crate::{
    media::{self, Activity, Recording},
    merge, reference_files,
    store::{self, Feed, Library, Line, Settings, Transcript},
    visual,
};
use call_notes_backend::references::{Citation, Library as ReferenceLibrary};
use call_notes_backend::review::{self, Finding};
use call_notes_backend::rewhisper::{CONTEXT_SECONDS, Clip, ContextLine, GapDraft};
use call_notes_backend::{
    StorageResult, archive,
    campaigns::{self, Campaign},
};
use call_notes_wayland::{Capture, CaptureSource};
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, EntityInputHandler, FocusHandle, Focusable,
    KeyDownEvent, MouseButton, MouseDownEvent, PathPromptOptions, Render, Role, ScrollHandle,
    SharedString, Stateful, Subscription, Task, Window, div, prelude::*, px, rgb,
};
use gpui_ce_elements::editable_text::{
    EditableTextState, StringStorage, TextChanged, text_area, text_input,
};
use serde_json::json;
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    io,
    path::PathBuf,
    process::Child,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, oneshot},
};
use uuid::Uuid;

mod theme;
use theme::*;

type Field = Entity<EditableTextState>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Transcript,
    Highlights,
    Reference,
    Actors,
    Chapters,
    Bin,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Campaigns,
    Sessions,
    Sources,
    TranscriptActions,
    Provider,
    AssistantModel,
    BatchSpeaker,
    BatchActor,
    InputDevice,
    OutputDevice,
    Speaker(Uuid),
    Actor(Uuid),
    ActorGroup(usize),
    EditSpeaker,
    EditActor,
}

enum Dialog {
    Marker {
        session: Uuid,
        line: Uuid,
        marker: Option<Uuid>,
        title: Field,
        scene: bool,
    },
    Health {
        id: Uuid,
        incidents: Vec<call_notes_backend::health::Incident>,
    },
    History {
        id: Uuid,
        versions: Vec<call_notes_backend::revisions::Version>,
    },
    EmptyBin,
    Foundry {
        parent: Box<Dialog>,
        url: Field,
        secret: String,
        excluded: BTreeSet<String>,
        copied: bool,
    },
    Campaign {
        foundry: foundry::Registration,
        existing: Option<Uuid>,
        name: Field,
        server: Field,
        vault: Field,
        member: Field,
        members: Vec<(String, Field)>,
    },
    Edit {
        id: Uuid,
        text: Field,
        speaker: String,
        actor: Option<String>,
        recovered_offset: Option<f64>,
    },
    Settings {
        root: Field,
        model: Field,
        ignored: Field,
        forward: Field,
        assistant_model: Field,
        mcp_port: Field,
        backward: Field,
        draft: Settings,
    },
    Merge {
        name: Field,
        ids: BTreeSet<Uuid>,
        audio: bool,
    },
    Reference {
        title: String,
        body: String,
    },
    RenameSession {
        id: Uuid,
        name: Field,
    },
    RenameReference {
        document: Uuid,
        title: Field,
    },
}

struct ActiveRecording {
    control: Recording,
    foundry: foundry::Link,
    vault_refresh: Option<(f64, Instant)>,
    id: Uuid,
    library: Library,
    stopping: bool,
}

struct Playback {
    separated: bool,
    session: Uuid,
    path: PathBuf,
    duration: f64,
    position: f64,
    started: Option<Instant>,
}

struct ReviewQueue {
    id: Uuid,
    session: Option<Uuid>,
    findings: Vec<Finding>,
    review_prompt: Option<Field>,
    submitted: bool,
    selected: Option<Uuid>,
    loading: bool,
}

struct ManualContent {
    offset: f64,
    speaker: String,
    actor: Option<String>,
    text: String,
}

impl Playback {
    fn waypoint(&self) -> f64 {
        (self.position
            + self
                .started
                .map_or(0., |started| started.elapsed().as_secs_f64()))
        .min(self.duration)
    }
}

enum CaptureState {
    Ready,
    Choosing,
    Sharing(CaptureSource),
    Stopping,
}

pub struct Desktop {
    runtime: Handle,
    focus: FocusHandle,
    settings: Settings,
    assistant: assistant::Panel,
    chapters: chapters::Chapters,
    campaigns: Vec<Campaign>,
    active: Option<Uuid>,
    session: Option<Uuid>,
    transcript: Option<Transcript>,
    bin: Option<Transcript>,
    references: ReferenceLibrary,
    vault_scan: vault::Monitor,
    expanded_references: BTreeSet<Uuid>,
    importing_references: bool,
    importing_zip: bool,
    page: Page,
    search: Field,
    transcript_scroll: ScrollHandle,
    jump_target: Option<Uuid>,
    follow_live: bool,
    selection: selection::Selection,
    hold: Option<(gpui::Point<gpui::Pixels>, Task<()>)>,
    review_queue: Option<ReviewQueue>,
    review_scroll: ScrollHandle,
    actor: Field,
    actor_group: Field,
    cast: Option<call_notes_backend::actors::State>,
    collapsed_actor_sections: BTreeSet<actors::ActorSection>,
    passages: BTreeMap<Uuid, (Field, Vec<Citation>)>,
    highlight_menu: Option<(Uuid, std::ops::Range<usize>)>,
    menu: Option<Menu>,
    dialog: Option<Dialog>,
    sources: Vec<CaptureSource>,
    capture: CaptureState,
    capture_task: Option<Task<()>>,
    stop_capture: Option<oneshot::Sender<()>>,
    activity: Arc<Mutex<Activity>>,
    vision_configuration: Arc<Mutex<visual::Configuration>>,
    active_names: Vec<String>,
    mic_voice: Option<bool>,
    health_count: usize,
    devices: Option<media::Devices>,
    device_error: Option<String>,
    mic_error: Option<String>,
    _device_monitor: Task<()>,
    live: Option<ActiveRecording>,
    writer: store::LiveWriter,
    feeds: BTreeMap<Uuid, Library>,
    player: Option<Child>,
    mixer: media::Mixer,
    gain_drag: Option<(usize, gpui::Bounds<gpui::Pixels>)>,
    playback: Option<Playback>,
    status: String,
    error: Option<String>,
    closing: bool,
    merging: bool,
    rewhispering: Option<Uuid>,
    recovered_speech: Option<(Uuid, GapDraft)>,
    _search: Subscription,
    _clock: Task<()>,
}

fn field(value: impl Into<String>, cx: &mut Context<Desktop>) -> Field {
    let value = value.into();
    cx.new(|cx| EditableTextState::new(StringStorage::from(value), cx))
}

fn button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    let label = label.into();
    div()
        .id(id)
        .role(Role::Button)
        .focusable()
        .tab_stop(true)
        .rounded_md()
        .px_3()
        .py_2()
        .text_sm()
        .cursor_pointer()
        .bg(color(PANEL))
        .hover(|style| style.bg(color(BORDER)))
        .focus_visible(|style| style.border_1().border_color(color(GREEN)))
        .child(label)
}

fn icon_button(
    id: impl Into<gpui::ElementId>,
    icon: &'static str,
    description: &'static str,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(description)
        .focusable()
        .tab_stop(true)
        .rounded_md()
        .p_2()
        .cursor_pointer()
        .hover(|style| style.bg(color(BORDER)))
        .focus_visible(|style| style.border_1().border_color(color(GREEN)))
        .child(gpui::svg().path(icon).size(px(16.)).text_color(color(MUTED)))
}

fn menu_item(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .w_full()
        .rounded_sm()
        .px_3()
        .py_2()
        .text_sm()
        .hover(|style| style.bg(color(BORDER)))
        .focus_visible(|style| style.bg(color(BORDER)))
        .child(label.into())
}

fn label(text: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(color(MUTED)).child(text.into())
}

fn card() -> Div {
    div()
        .bg(color(PANEL))
        .border_1()
        .border_color(color(BORDER))
        .rounded_lg()
}

fn input(
    id: impl Into<gpui::ElementId>,
    state: &Field,
    hint: &'static str,
) -> gpui_ce_elements::editable_text::EditableTextElement {
    text_input(id)
        .state(state.downgrade())
        .placeholder(hint)
        .placeholder_color(color(MUTED))
        .caret_color(gpui::rgb_to_hsla(color(GREEN)))
        .caret_blink_interval_500ms()
        .text_color(color(TEXT))
        .bg(color(BACKGROUND))
        .border_1()
        .border_color(color(BORDER))
        .focus(|style| style.border_color(color(GREEN)))
        .rounded_md()
        .px_3()
        .py_2()
        .w_full()
        .whitespace_nowrap()
}

struct ReferenceTooltip(String);
impl Render for ReferenceTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        card()
            .max_w(px(320.))
            .p_3()
            .text_sm()
            .text_color(color(TEXT))
            .child(self.0.clone())
    }
}

impl Desktop {
    pub fn new(runtime: Handle, cx: &mut Context<Self>) -> Self {
        let (settings, error) = match Settings::load() {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error.to_string())),
        };
        let search = field("", cx);
        let actor = field("", cx);
        let search_subscription = cx.subscribe(&search, |view, _, _: &TextChanged, cx| {
            view.selection = Default::default();
            cx.notify()
        });
        let mut this = Self {
            runtime,
            focus: cx.focus_handle(),
            settings,
            assistant: assistant::Panel::new(cx),
            chapters: Default::default(),
            campaigns: Vec::new(),
            active: None,
            session: None,
            transcript: None,
            bin: None,
            references: ReferenceLibrary::default(),
            vault_scan: Default::default(),
            expanded_references: BTreeSet::new(),
            importing_references: false,
            importing_zip: false,
            page: Page::Transcript,
            search,
            transcript_scroll: ScrollHandle::new(),
            jump_target: None,
            follow_live: true,
            selection: Default::default(),
            hold: None,
            review_queue: None,
            review_scroll: ScrollHandle::new(),
            actor,
            actor_group: field("", cx),
            cast: None,
            collapsed_actor_sections: BTreeSet::new(),
            passages: BTreeMap::new(),
            highlight_menu: None,
            menu: None,
            dialog: None,
            sources: Vec::new(),
            capture: CaptureState::Ready,
            capture_task: None,
            stop_capture: None,
            activity: Arc::new(Mutex::new(Activity::default())),
            vision_configuration: Arc::new(Mutex::new(visual::Configuration::default())),
            active_names: Vec::new(),
            mic_voice: None,
            health_count: 0,
            devices: None,
            mic_error: None,
            device_error: None,
            _device_monitor: Self::monitor_devices(cx),
            live: None,
            writer: Default::default(),
            feeds: BTreeMap::new(),
            player: None,
            mixer: Default::default(),
            gain_drag: None,
            playback: None,
            status: "Ready".into(),
            error,
            closing: false,
            merging: false,
            rewhispering: None,
            recovered_speech: None,
            _search: search_subscription,
            _clock: cx.spawn(async |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(700))
                        .await;
                    if this
                        .update(cx, |view, cx| {
                            view.drain_foundry(cx);
                            view.publish_feeds(cx);
                            view.update_playback(cx);
                            view.poll_suggestions(cx);
                            view.poll_vault(cx);
                            view.refresh_live_notes(cx);
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }),
        };
        this.load_campaigns(cx);
        this.refresh_sources(cx);
        this
    }

    pub fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.live.is_none()
            && self.feeds.is_empty()
            && !self.chapters.busy()
            && !self.merging
            && !self.importing_zip
            && self.rewhispering.is_none()
        {
            return true;
        }
        if self.closing {
            return false;
        }
        self.closing = true;
        self.stop_recording(cx);
        cx.spawn_in(window, async |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(300))
                    .await;
                if this
                    .read_with(cx, |view, _| {
                        view.live.is_none()
                            && view.feeds.is_empty()
                            && !view.chapters.busy()
                            && !view.merging
                            && !view.importing_zip
                            && view.rewhispering.is_none()
                    })
                    .unwrap_or(true)
                {
                    let _ = cx.update(|window, _| window.remove_window());
                    break;
                }
            }
        })
        .detach();
        false
    }

    fn result<T>(&mut self, result: StorageResult<T>, cx: &mut Context<Self>) -> Option<T> {
        cx.notify();
        match result {
            Ok(value) => Some(value),
            Err(error) => {
                self.error = Some(error.to_string());
                None
            }
        }
    }

    fn current_campaign(&self) -> Option<&Campaign> {
        self.campaigns
            .iter()
            .find(|campaign| Some(campaign.id) == self.active)
    }

    fn library(&self) -> Option<Library> {
        self.current_campaign().map(|campaign| Library {
            folder: self.settings.root.join(&campaign.name).join(".callnotes"),
        })
    }

    fn update_vision_configuration(&self) {
        if let Ok(mut configuration) = self.vision_configuration.lock() {
            *configuration = visual::Configuration {
                campaigns: self.campaigns.clone(),
                ignored: self.settings.ignored.clone(),
                selected: self.active,
            };
        }
    }

    fn load_campaigns(&mut self, cx: &mut Context<Self>) {
        let root = self.settings.root.clone();
        let result = (|| {
            if let Some(data) = dirs::data_local_dir() {
                let old = data.join("Call Notes");
                if old.is_dir() {
                    let feeds = dirs::home_dir().unwrap_or_default().join("Transcript");
                    campaigns::migrate_legacy(&root, &old, &feeds)?;
                }
            }
            campaigns::load(&root)
        })();
        if let Some(campaigns) = self.result(result, cx) {
            self.campaigns = campaigns;
            let active = self
                .active
                .or(self.settings.last_campaign)
                .filter(|id| self.campaigns.iter().any(|campaign| campaign.id == *id))
                .or_else(|| self.campaigns.first().map(|campaign| campaign.id));
            if self.active != active {
                self.collapsed_actor_sections.clear();
                self.active = active;
            }
            self.update_vision_configuration();
            self.sync_assistant(cx);
            self.load_references(cx);
            self.reload(cx);
            if let Some(library) = self.library() {
                match library.recover_feeds() {
                    Ok(ids) => self
                        .feeds
                        .extend(ids.into_iter().map(|id| (id, library.clone()))),
                    Err(error) => self.error = Some(error.to_string()),
                }
            }
        }
    }

    fn load_references(&mut self, cx: &mut Context<Self>) {
        self.vault_scan.reset();
        self.expanded_references.clear();
        self.passages.clear();
        self.references = self
            .library()
            .and_then(|library| {
                self.result(archive::directory(&library.folder), cx)?;
                self.result(ReferenceLibrary::load(&library.folder), cx)
            })
            .unwrap_or_default();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = self.library() {
            self.transcript = self.result(library.load(false), cx);
            self.load_cast(None, cx);
            self.bin = self.result(library.load(true), cx);
        } else {
            self.transcript = None;
            self.cast = None;
            self.bin = None;
        }
        cx.notify();
    }

    fn select_campaign(&mut self, campaign: Uuid, cx: &mut Context<Self>) {
        if self.live.is_some() {
            return;
        }
        self.pause_playback();
        self.playback = None;
        self.recovered_speech = None;
        self.review_queue = None;
        self.selection = Default::default();
        if self.active != Some(campaign) {
            self.collapsed_actor_sections.clear();
            self.active = Some(campaign);
        }
        self.session = None;
        self.menu = None;
        self.settings.last_campaign = self.active;
        self.update_vision_configuration();
        self.result(self.settings.save(), cx);
        self.sync_assistant(cx);
        self.load_references(cx);
        self.reload(cx);
    }

    fn refresh_sources(&mut self, cx: &mut Context<Self>) {
        let list = self.runtime.spawn(Capture::available_sources());
        cx.spawn(async move |this, cx| {
            let result = list
                .await
                .map_err(|error| error.to_string())
                .and_then(|inner| inner.map_err(|error| error.to_string()));
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(sources) => view.sources = sources,
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn share(&mut self, source: CaptureSource, cx: &mut Context<Self>) {
        if !matches!(self.capture, CaptureState::Ready)
            || !self.sources.contains(&source)
            || self.live.is_some()
        {
            return;
        }
        self.menu = None;
        self.capture = CaptureState::Choosing;
        self.error = None;
        let (stop, stopped) = oneshot::channel();
        self.stop_capture = Some(stop);
        let (ready, opened) = oneshot::channel();
        let (updates, mut observations) = mpsc::unbounded_channel();
        self.activity = Arc::new(Mutex::new(Activity::default()));
        let activity = self.activity.clone();
        let configuration = self.vision_configuration.clone();
        let session = self.runtime.spawn(async move {
            let capture = Capture::start(source, None).await?;
            let _visual = visual::Monitor::start(&capture, activity, configuration, updates);
            capture
                .hold_until_closed(
                    async {
                        let _ = stopped.await;
                    },
                    || {
                        let _ = ready.send(());
                    },
                )
                .await
        });
        cx.spawn(async move |this, cx| {
            while let Some(message) = observations.recv().await {
                let _ = this.update(cx, |view, cx| {
                    match message {
                        visual::Message::Campaign(id)
                            if Some(id) != view.active && view.live.is_none() =>
                        {
                            view.select_campaign(id, cx)
                        }
                        visual::Message::Status(status) => view.status = status,
                        _ => {}
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        self.capture_task = Some(cx.spawn(async move |this, cx| {
            if opened.await.is_ok() {
                let _ = this.update(cx, |view, cx| {
                    view.capture = CaptureState::Sharing(source);
                    cx.notify();
                });
            }
            let result = session
                .await
                .map_err(|error| error.to_string())
                .and_then(|response| response.map_err(|error| error.to_string()));
            let _ = this.update(cx, |view, cx| {
                view.stop_capture = None;
                view.capture = CaptureState::Ready;
                if let Err(error) = result {
                    if !error.to_lowercase().contains("cancel") {
                        view.error = Some(error);
                    }
                }
                if let Ok(mut activity) = view.activity.lock() {
                    *activity = Activity::default();
                }
                view.active_names.clear();
                if view.live.is_some() {
                    view.stop_recording(cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn start_recording(&mut self, microphone_only: bool, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            self.error = Some("Create or choose a campaign first.".into());
            cx.notify();
            return;
        };
        if self.live.is_some()
            || self.importing_zip
            || self.rewhispering.is_some()
            || (!microphone_only && !matches!(self.capture, CaptureState::Sharing(_)))
        {
            return;
        }
        let id = Uuid::new_v4();
        let (sender, mut events) = mpsc::unbounded_channel();
        let plan = media::Plan {
            id,
            library: library.clone(),
            settings: self.settings.clone(),
            activity: self.activity.clone(),
            microphone_only,
            vault: self.active.and_then(|id| self.settings.whisper_vaults.get(&id)).cloned(),
        };
        let result = Recording::start(plan, sender).map_err(Into::into);
        let Some(control) = self.result(result, cx) else {
            return;
        };
        self.selection = Default::default();
        self.health_count = 0;
        self.live = Some(ActiveRecording {
            id,
            library,
            control,
            foundry: Default::default(),
            vault_refresh: None,
            stopping: false,
        });
        self.page = Page::Transcript;
        self.session = Some(id);
        let previous = self
            .transcript
            .iter()
            .flat_map(|data| data.sessions.iter())
            .filter(|s| s.merged_name.is_none() && s.id != id)
            .max_by(|a, b| a.latest.total_cmp(&b.latest))
            .map(|s| s.id);
        self.load_cast(previous, cx);
        self.follow_live = true;
        self.error = None;
        self.status = "Loading Whisper…".into();
        cx.spawn(async move |this, cx| {
            while let Some(event) = events.recv().await {
                let _ = this.update(cx, |view, cx| view.handle_recording(id, event, cx));
            }
        })
        .detach();
    }

    fn stop_recording(&mut self, cx: &mut Context<Self>) {
        self.drain_foundry(cx);
        if let Some(live) = &mut self.live {
            live.disconnect_foundry();
            live.stopping = true;
            live.control.stop();
            self.status = "Saving recording…".into();
            cx.notify();
        }
    }

    fn handle_recording(&mut self, id: Uuid, event: media::Event, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_ref().filter(|live| live.id == id) else {
            return;
        };
        match event {
            media::Event::Started(start, anchor) => {
                let registered = match foundry::Registration::load(&live.library.folder) {
                    Ok(registration) => registration.registered(),
                    Err(error) => {
                        self.error = Some(format!("Foundry · {error}"));
                        false
                    }
                };
                if registered {
                    if let Some(live) = &mut self.live {
                        live.foundry.started(start, anchor, live.control.paused);
                    }
                }
                if self.active.is_some_and(|id| self.settings.whisper_vaults.contains_key(&id)) {
                    if let Some(live) = &mut self.live {
                        live.vault_refresh = Some((start, Instant::now()));
                    }
                    self.refresh_live_notes(cx);
                }
            }
            media::Event::Status(status) if !live.stopping => self.status = status,
            media::Event::Status(_) => {}
            media::Event::Incident(event) => {
                self.health_count += 1;
                let package = archive::package(&live.library.folder, id);
                if let Err(error) = event.save(&package) {
                    self.error = Some(format!("Could not save recording health. {error}"));
                }
                if let Some(Dialog::Health { id: shown, incidents }) = &mut self.dialog {
                    if *shown == id {
                        let position = incidents.partition_point(|i| i.offset <= event.offset);
                        incidents.insert(position, event);
                    }
                }
            }
            media::Event::SpeakerActivity(names) => self.active_names = names,
            media::Event::MicrophoneError(error) => {
                self.mic_error = error;
                self.mic_voice = None;
            }
            media::Event::Microphone(voice) => self.mic_voice = Some(voice),
            media::Event::Text(mut line, dominant) => {
                let library = live.library.clone();
                if line.source == "Discord" {
                    let speaker = dominant.as_deref().unwrap_or(&line.speaker);
                    line.actor = self
                        .current_campaign()
                        .and_then(|campaign| campaign.default_actor(speaker))
                        .map(str::to_owned);
                }
                let result = self.writer.update(&library, id, |feed| {
                    feed.speech(&line, store::now() + 3.)?;
                    if let Some(speaker) = dominant {
                        feed.correct(line.id, json!({"speaker":speaker,"edit_source":"Discord activity"}))?;
                        line.speaker = speaker;
                    }
                    Ok(())
                });
                if self.result(result, cx).is_some() {
                    self.feeds.insert(id, library);
                    if !self
                        .transcript
                        .as_mut()
                        .is_some_and(|data| data.append_live(line))
                    {
                        self.reload(cx);
                    }
                    if self.follow_live
                        && self.page == Page::Transcript
                        && self.search.read(cx).as_str().trim().is_empty()
                        && self.session.is_none_or(|session| session == id)
                    {
                        self.transcript_scroll.scroll_to_bottom();
                    }
                }
            }
            media::Event::Finished(error) => {
                self.drain_foundry(cx);
                if let Some(live) = &mut self.live { live.disconnect_foundry(); }
                self.live = None;
                self.writer = Default::default();
                self.mic_error = None;
                self.mic_voice = None;
                self.active_names.clear();
                self.error = error;
                self.status = if self.error.is_some() {
                    "Recording ended".into()
                } else {
                    "Recording saved".into()
                };
                self.reload(cx);
                if self.session == Some(id)
                    && !self
                        .transcript
                        .as_ref()
                        .is_some_and(|t| t.sessions.iter().any(|s| s.id == id))
                {
                    self.session = None;
                }
                if self.session == Some(id) {
                    self.select_recording(cx);
                }
                self.summarize_on_stop(id, cx);
            }
        }
        cx.notify();
    }

    fn publish_feeds(&mut self, cx: &mut Context<Self>) {
        let feeds = std::mem::take(&mut self.feeds);
        for (session, library) in feeds {
            let publish = |feed: &mut Feed| {
                feed.publish_due(store::now())?;
                Ok(feed.pending())
            };
            let result = if self.live.as_ref().is_some_and(|live| live.id == session) {
                self.writer.update(&library, session, publish)
            } else {
                Feed::open(&library, session).and_then(|mut feed| publish(&mut feed))
            };
            match result {
                Ok(true) => {
                    self.feeds.insert(session, library);
                }
                Ok(false) => {}
                Err(error) => {
                    self.error = Some(error.to_string());
                    cx.notify();
                }
            }
        }
    }

    fn campaign_dialog(&mut self, id: Option<Uuid>, window: &mut Window, cx: &mut Context<Self>) {
        if self.live.is_some()
            || self.merging
            || self.importing_zip
            || self.importing_references
            || self.assistant.busy
            || self.chapters.busy()
        {
            return;
        }
        let existing = self
            .campaigns
            .iter()
            .find(|campaign| Some(campaign.id) == id);
        let name = field(
            existing
                .map(|campaign| campaign.name.clone())
                .unwrap_or_default(),
            cx,
        );
        let server = field(
            existing
                .map(|campaign| campaign.server_name.clone())
                .unwrap_or_default(),
            cx,
        );
        let member = field("", cx);
        let members = existing
            .map(|campaign| {
                campaign
                    .channel_members
                    .iter()
                    .map(|speaker| {
                        let actor = field(campaign.default_actor(speaker).unwrap_or_default(), cx);
                        (speaker.clone(), actor)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let foundry = if let Some(campaign) = existing {
            let folder = self.settings.root.join(&campaign.name).join(".callnotes");
            self.result(foundry::Registration::load(&folder), cx).unwrap_or_default()
        } else {
            Default::default()
        };
        window.focus(&name.read(cx).focus_handle(cx), cx);
        self.menu = None;
        self.dialog = Some(Dialog::Campaign {
            foundry,
            existing: id,
            vault: field(
                id.and_then(|id| self.settings.whisper_vaults.get(&id))
                    .map(|path| path.to_string_lossy())
                    .unwrap_or_default(),
                cx,
            ),
            name,
            server,
            member,
            members,
        });
        cx.notify();
    }

    fn save_campaign(&mut self, cx: &mut Context<Self>) {
        if self.rewhispering.is_some() {
            self.error =
                Some("Wait for Rewhisper to finish before saving campaign settings.".into());
            cx.notify();
            return;
        }
        let Some(Dialog::Campaign {
            foundry,
            existing,
            name,
            server,
            vault,
            member,
            members,
        }) = &self.dialog
        else {
            return;
        };
        let name = name.read(cx).as_str().trim().to_owned();
        let server = server.read(cx).as_str().trim().to_owned();
        let path = vault.read(cx).as_str().trim();
        let vault = match self.settings.validate_vault(*existing, path) {
            Ok(vault) => vault,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        if let Some(path) = vault.as_deref().filter(|p| p.is_dir()) {
            if let Err(error) = call_notes_backend::obsidian::initialize(path) {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        }
        let mut names: Vec<_> = members.iter().map(|(name, _)| name.clone()).collect();
        let default_actors: BTreeMap<_, _> = members
            .iter()
            .map(|(name, actor)| (name.clone(), actor.read(cx).as_str().trim().to_owned()))
            .collect();
        let remaining = member.read(cx).as_str().trim();
        if !remaining.is_empty()
            && names
                .iter()
                .all(|name| !name.eq_ignore_ascii_case(remaining))
        {
            names.push(remaining.to_owned());
        }
        let update = |id| {
            campaigns::update_roster(
                &self.settings.root,
                id,
                name.clone(),
                server.clone(),
                names.clone(),
                Some(default_actors.clone()),
            )
        };
        let result = if let Some(id) = existing {
            update(*id)
        } else {
            campaigns::create(&self.settings.root, name.clone(), server.clone()).and_then(
                |created| {
                    if names.is_empty() {
                        Ok(created)
                    } else {
                        update(created.id)
                    }
                },
            )
        };
        let select_created = existing.is_none();
        let result = result.map(|campaign| {
            let folder = self.settings.root.join(&campaign.name).join(".callnotes");
            let saved = foundry.save(&folder);
            (campaign, saved)
        });
        if let Some((campaign, saved)) = self.result(result, cx) {
            // Creation or rename may already have happened. Keep the draft and that
            // identity on a credentials write failure so a retry cannot duplicate it.
            if let Err(error) = saved {
                if let Some(Dialog::Campaign { existing, .. }) = &mut self.dialog {
                    *existing = Some(campaign.id);
                }
                self.load_campaigns(cx);
                self.error = Some(format!("Campaign saved. Could not save Foundry settings. {error}"));
                cx.notify();
                return;
            }
            self.dialog = None;
            self.error = None;
            self.settings.set_vault(campaign.id, vault);
            self.load_campaigns(cx);
            if select_created {
                self.select_campaign(campaign.id, cx);
            } else {
                self.result(self.settings.save(), cx);
            }
        }
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.dialog = Some(Dialog::Settings {
            root: field(self.settings.root.to_string_lossy(), cx),
            model: field(self.settings.model.to_string_lossy(), cx),
            ignored: field("", cx),
            assistant_model: field(self.settings.assistant_model.clone(), cx),
            mcp_port: field(self.settings.mcp_port.to_string(), cx),
            forward: field(self.settings.playback_forward.to_string(), cx),
            backward: field(self.settings.playback_backward.to_string(), cx),
            draft: self.settings.clone(),
        });
        cx.notify();
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Settings {
            root,
            model,
            ignored,
            forward,
            assistant_model,
            mcp_port,
            backward,
            draft,
        }) = &self.dialog
        else {
            return;
        };
        let mut settings = draft.clone();
        let root = PathBuf::from(root.read(cx).as_str().trim());
        let model = PathBuf::from(model.read(cx).as_str().trim());
        let ignored = ignored.read(cx).as_str().trim();
        if !ignored.is_empty()
            && !settings
                .ignored
                .iter()
                .any(|name| name.eq_ignore_ascii_case(ignored))
        {
            settings.ignored.push(ignored.into());
        }
        let result = (|| {
            let parse_seconds = |field: &Field| {
                field
                    .read(cx)
                    .as_str()
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .filter(|value| *value > 0)
                    .ok_or_else(|| {
                        io::Error::other("Playback skip must be a positive number of seconds.")
                    })
            };
            settings.assistant_model = assistant_model.read(cx).as_str().trim().to_owned();
            settings.mcp_port = mcp_port.read(cx).as_str().trim().parse().map_err(|_| {
                io::Error::other("Use an MCP port between 1 and 65535, or 0 to disable.")
            })?;
            settings.playback_forward = parse_seconds(forward)?;
            settings.playback_backward = parse_seconds(backward)?;
            if !root.is_absolute() {
                return Err(io::Error::other("Use an absolute transcripts path.").into());
            }
            if !model.as_os_str().is_empty() && !model.is_file() {
                return Err(
                    io::Error::other("The selected Whisper model file does not exist.").into(),
                );
            }
            if root != self.settings.root {
                if self.assistant.busy || self.chapters.busy() {
                    return Err(io::Error::other(
                        "Wait for the assistant and chapter processing to finish before moving the transcript folder.",
                    )
                    .into());
                }
                if self.live.is_some()
                    || !self.feeds.is_empty()
                    || self.merging
                    || self.importing_zip
                    || self.importing_references
                    || self.rewhispering.is_some()
                {
                    return Err(io::Error::other("Wait for recording and JSONL publishing to finish before moving the transcript folder.").into());
                }
                if self.settings.root.exists() {
                    campaigns::relocate(&self.settings.root, &root)?;
                } else {
                    archive::directory(&root)?;
                }
            }
            settings.root = root;
            settings.model = model;
            settings.save()?;
            Ok(settings)
        })();
        if let Some(settings) = self.result(result, cx) {
            let resume =
                self.player.is_some() && self.settings.output_device != settings.output_device;
            if resume {
                self.pause_playback();
            }
            if self.settings.input_device != settings.input_device {
                if let Some(live) = &self.live {
                    live.control.microphone(settings.input_device.clone());
                    self.mic_error = None;
                    self.mic_voice = None;
                }
            }
            self.settings = settings;
            if resume {
                self.toggle_playback(cx);
            }
            self.menu = None;
            self.dialog = None;
            self.error = None;
            self.load_campaigns(cx);
        }
    }

    fn actor_choices(&self) -> Vec<String> {
        let listed = self.cast.iter().flat_map(|cast| &cast.actors);
        let defaults = self
            .current_campaign()
            .into_iter()
            .flat_map(|campaign| campaign.default_actors.values());
        let mut choices: Vec<_> = listed.chain(defaults).cloned().collect();
        choices.sort_by_key(|actor| {
            (
                !self
                    .cast
                    .as_ref()
                    .is_some_and(|cast| cast.current.contains(actor)),
                actor.to_lowercase(),
            )
        });
        choices.dedup_by(|left, right| left.eq_ignore_ascii_case(right));
        choices
    }

    fn line(&self, id: Uuid) -> Option<&Line> {
        self.transcript
            .as_ref()?
            .lines
            .iter()
            .find(|line| line.id == id)
    }

    fn open_edit(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.line(id).cloned() else {
            return;
        };
        if line.foundry.is_some() { return; }
        let text = field(line.text, cx);
        window.focus(&text.read(cx).focus_handle(cx), cx);
        self.menu = None;
        self.highlight_menu = None;
        self.dialog = Some(Dialog::Edit {
            id,
            text,
            speaker: line.speaker,
            actor: line.actor,
            recovered_offset: None,
        });
        cx.notify();
    }

    fn submit_edit(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Edit {
            id,
            text,
            speaker,
            actor,
            recovered_offset,
        }) = &self.dialog
        else {
            return;
        };
        let (Some(line), Some(library)) = (self.line(*id).cloned(), self.library()) else {
            return;
        };
        let content = text.read(cx).as_str().trim();
        if content.is_empty() {
            self.error = Some("Enter the revised transcription.".into());
            cx.notify();
            return;
        }
        if let Some(offset) = recovered_offset {
            let draft = ManualContent {
                offset: *offset,
                speaker: speaker.clone(),
                actor: actor.clone(),
                text: content.into(),
            };
            if self.add_manual_entry(line.id, Some(draft), cx) {
                self.dialog = None;
                self.menu = None;
                self.recovered_speech = None;
            }
            return;
        }
        let mut patch = json!({});
        if content != line.text {
            patch["text"] = json!(content);
        }
        if *speaker != line.speaker {
            patch["speaker"] = json!(speaker);
        }
        if *actor != line.actor {
            patch["actor"] = json!(actor);
        }
        if self.result(library.correct(&line, patch), cx).is_some() {
            self.dialog = None;
            self.menu = None;
            self.error = None;
            self.reload(cx);
            if self
                .review_queue
                .as_ref()
                .is_some_and(|queue| queue.findings.iter().any(|item| item.id == line.id))
            {
                if let Some(updated) = self.line(line.id) {
                    let result = review::mark(&library.folder, &updated.review_entry());
                    if self.result(result, cx).is_some() {
                        self.finish_review(line.id, cx);
                    }
                }
            }
        }
    }

    fn change_turn(
        &mut self,
        id: Uuid,
        actor: bool,
        value: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let (Some(transcript), Some(library)) = (&self.transcript, self.library()) else {
            return;
        };
        let lines: Vec<_> = transcript.display_rows(self.session).collect();
        let Some(index) = lines.iter().position(|line| line.id == id) else {
            return;
        };
        let line = lines[index];
        let same = |other: &Line| {
            other.shares_panel(line)
                && (self.session.is_some() || store::day(other.time) == store::day(line.time))
        };
        let start = if actor {
            index
        } else {
            lines[..index]
                .iter()
                .rposition(|line| !same(line))
                .map_or(0, |pos| pos + 1)
        };
        let affected: Vec<_> = lines[start..]
            .iter()
            .copied()
            .take_while(|other| same(other))
            .filter(|item| !transcript.binned.contains(&item.id))
            .filter(|item| {
                if actor {
                    item.actor != value
                } else {
                    value.as_ref().is_some_and(|name| *name != item.speaker)
                }
            })
            .collect();
        let patch = if actor {
            json!({"actor":value})
        } else {
            json!({"speaker":value})
        };
        let result = library.correct_many(line.session, &affected, patch);
        self.result(result, cx);
        self.menu = None;
        self.reload(cx);
    }

    fn empty_bin(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        if self.live.is_some()
            || !self.feeds.is_empty()
            || self.merging
            || self.rewhispering.is_some()
            || self.assistant.busy
            || self.chapters.busy()
        {
            self.error = Some("Wait for recording and pending changes to finish first.".into());
            cx.notify();
            return;
        }
        let Some(library) = self.library() else {
            return;
        };
        self.error = None;
        if !confirmed {
            self.dialog = Some(Dialog::EmptyBin);
            cx.notify();
            return;
        }
        self.pause_playback();
        self.playback = None;
        if self
            .result(archive::empty_bin(&library.folder), cx)
            .is_some()
        {
            self.dialog = None;
            self.passages.clear();
            self.assistant.refresh();
            self.poll_suggestions(cx);
        }
        self.reload(cx);
        self.select_recording(cx);
    }

    fn bin_entry(&mut self, id: Uuid, binned: bool, cx: &mut Context<Self>) {
        if let (Some(line), Some(library)) = (self.line(id).cloned(), self.library()) {
            self.result(library.set_line_bin(&line, binned), cx);
            self.reload(cx);
        }
    }

    fn bin_session(&mut self, id: Uuid, binned: bool, cx: &mut Context<Self>) {
        if self.merging {
            return;
        }
        if self.live.as_ref().is_some_and(|live| live.id == id) {
            return;
        }
        if let Some(library) = self.library() {
            if self.chapters.pending(&library, id) {
                self.error = Some("Wait for session notes to finish first.".into());
                cx.notify();
                return;
            }
            if self
                .result(archive::move_session(&library.folder, id, binned), cx)
                .is_some()
            {
                // Pending records remain in the journal while the feed is in the Bin.
                if binned {
                    self.feeds.remove(&id);
                } else if archive::package(&library.folder,id).join("feed-journal.jsonl").is_file() {
                    self.feeds.insert(id,library);
                }
                self.session = None;
                self.select_recording(cx);
                self.reload(cx);
            }
        }
    }

    fn play_line(&mut self, line: Line, in_bin: bool, cx: &mut Context<Self>) {
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.id == line.session)
        {
            self.error = Some("This recording is still being saved.".into());
            cx.notify();
            return;
        }
        let Some(library) = self.library() else {
            return;
        };
        let result = (|| {
            let Some((path, offset)) = library.audio_location(&line, in_bin)? else {
                return Err(
                    io::Error::other("No audio recording is available for this entry.").into(),
                );
            };
            Ok((path, offset))
        })();
        if let Some((path, offset)) = self.result(result, cx) {
            self.pause_playback();
            self.set_recording(line.session, path);
            self.seek_recording(offset);
            self.toggle_playback(cx);
        }
    }

    fn set_recording(&mut self, session: Uuid, path: PathBuf) {
        if self
            .playback
            .as_ref()
            .is_some_and(|audio| audio.path == path && audio.session == session)
        {
            return;
        }
        let separated = media::track_duration(&path);
        let duration = separated.unwrap_or_else(|| media::recording_duration(&path).unwrap_or(f64::INFINITY));
        self.playback = Some(Playback {
            separated: separated.is_some(),
            session,
            path,
            duration,
            position: 0.,
            started: None,
        });
    }

    fn select_recording(&mut self, cx: &mut Context<Self>) {
        self.load_cast(None, cx);
        self.selection = Default::default();
        self.pause_playback();
        self.playback = None;
        let (Some(session), Some(library)) = (self.session, self.library()) else {
            return;
        };
        if self.live.as_ref().is_some_and(|live| live.id == session) {
            return;
        }
        if let Some(Some((path, _))) = self.result(library.recording(session, false), cx) {
            self.set_recording(session, path);
        }
    }

    fn pause_playback(&mut self) {
        if let Some(playback) = &mut self.playback {
            playback.position = playback.waypoint();
            playback.started = None;
        }
        if let Some(mut player) = self.player.take() {
            let _ = player.kill();
            let _ = player.wait();
        }
    }

    fn seek_recording(&mut self, at: f64) {
        if let Some(playback) = &mut self.playback {
            playback.position = at.clamp(0., playback.duration);
        }
    }

    fn seek_playback_at(&mut self, position: f64, cx: &mut Context<Self>) {
        let playing = self.player.is_some();
        self.pause_playback();
        self.seek_recording(position);
        if playing {
            self.toggle_playback(cx);
        }
        cx.notify();
    }

    fn step_playback(&mut self, direction: i32, cx: &mut Context<Self>) {
        if let Some(queue) = &self.review_queue {
            let Some(selected) = queue.selected else {
                return;
            };
            let Some(index) = queue.findings.iter().position(|item| item.id == selected) else {
                return;
            };
            let target = index as i32 + direction;
            if target >= 0 {
                if let Some(item) = queue.findings.get(target as usize) {
                    self.select_review(item.id, self.player.is_some(), cx);
                }
            }
            return;
        }
        let (Some(playback), Some(data), Some(library)) =
            (&self.playback, &self.transcript, self.library())
        else {
            return;
        };
        let position = playback.waypoint();
        let entries: Vec<_> = data
            .display_rows(Some(playback.session))
            .filter(|line| !data.binned.contains(&line.id))
            .filter_map(|line| {
                library
                    .audio_location(line, false)
                    .ok()
                    .flatten()
                    .map(|(path, offset)| (line, path, offset))
            })
            .collect();
        let current = entries
            .iter()
            .rposition(|(_, path, offset)| *path == playback.path && *offset <= position + 0.01)
            .map(|i| i as i32)
            .or_else(|| {
                entries
                    .iter()
                    .position(|(_, path, _)| *path == playback.path)
                    .map(|i| i as i32 - 1)
            });
        let Some(target) = current
            .map(|index| index + direction)
            .filter(|&index| index >= 0)
            .and_then(|index| entries.get(index as usize))
        else {
            return;
        };
        let (line, path, offset) = (target.0.clone(), target.1.clone(), target.2);
        let playing = self.player.is_some();
        self.pause_playback();
        self.set_recording(line.session, path);
        self.seek_recording(offset);
        if playing {
            self.toggle_playback(cx);
        }
        self.session = Some(line.session);
        self.load_cast(None, cx);
        self.jump_to_entry(line.id, cx);
    }

    fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        if self.player.is_some() {
            self.pause_playback();
        } else if let Some(playback) = &mut self.playback {
            if playback.position + 0.05 >= playback.duration {
                playback.position = 0.;
            }
            if self.devices.as_ref().is_some_and(|d| {
                self.settings
                    .output_device
                    .as_ref()
                    .is_some_and(|target| !d.outputs.contains_key(target))
            }) {
                self.error =
                    Some("Selected output unavailable. Choose another output in Settings.".into());
                cx.notify();
                return;
            }
            let result = media::play(
                &playback.path,
                playback.position,
                self.settings.output_device.as_deref(),
                self.mixer.clone(),
            );
            self.player = self.result(result, cx);
            if self.player.is_some() {
                if let Some(playback) = &mut self.playback {
                    playback.started = Some(Instant::now());
                }
            }
        }
        cx.notify();
    }

    fn update_playback(&mut self, cx: &mut Context<Self>) {
        if let Some(player) = &mut self.player {
            if player.try_wait().is_ok_and(|status| status.is_some()) {
                self.pause_playback();
            }
            cx.notify();
        }
    }

    fn jump_to_playback(&mut self, cx: &mut Context<Self>) {
        let (Some(audio), Some(data), Some(library)) =
            (&self.playback, &self.transcript, self.library())
        else {
            return;
        };
        let position = audio.waypoint();
        if let Some(queue) = &self.review_queue {
            let target = queue
                .findings
                .iter()
                .filter_map(|item| {
                    let line = self.line(item.id)?;
                    let (path, offset) = library.audio_location(line, false).ok().flatten()?;
                    (path == audio.path && offset <= position).then_some((item.id, offset))
                })
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((id, _)) = target {
                if let Some(queue) = &mut self.review_queue {
                    queue.selected = Some(id);
                    if let Some(index) = queue.findings.iter().position(|finding| finding.id == id)
                    {
                        self.review_scroll.scroll_to_item(index);
                    }
                }
                cx.notify();
            }
        }
        let mut prior: Option<(Uuid, f64)> = None;
        let mut upcoming: Option<(Uuid, f64)> = None;
        for line in data
            .display_rows(Some(audio.session))
            .filter(|line| !data.binned.contains(&line.id))
        {
            if let Ok(Some((path, offset))) = library.audio_location(line, false) {
                if path != audio.path {
                    continue;
                }
                if offset <= position && prior.is_none_or(|(_, best)| offset > best) {
                    prior = Some((line.id, offset));
                } else if offset > position && upcoming.is_none_or(|(_, best)| offset < best) {
                    upcoming = Some((line.id, offset));
                }
            }
        }
        if let Some((id, _)) = prior.or(upcoming) {
            if self.review_queue.is_none() {
                self.session = Some(audio.session);
                self.load_cast(None, cx);
            }
            self.page = Page::Transcript;
            self.jump_to_entry(id, cx);
        }
    }

    fn set_gain(&mut self, x: gpui::Pixels, cx: &mut Context<Self>) {
        let Some((index, bounds)) = self.gain_drag else {
            return;
        };
        if bounds.size.width <= px(0.) {
            return;
        }
        let fraction = ((x - bounds.left()) / bounds.size.width).clamp(0., 1.);
        self.mixer.lock().unwrap_or_else(|e| e.into_inner()).gain[index] =
            (fraction * 100.).round() as u8;
        cx.notify();
    }

    fn gain_control(&self, index: usize, cx: &Context<Self>) -> Div {
        let levels = *self.mixer.lock().unwrap_or_else(|e| e.into_inner());
        let gain = levels.gain[index];
        let muted = levels.muted[index];
        let name = ["Mic", "Discord"][index];
        let bounds = Rc::new(Cell::new(gpui::Bounds::<gpui::Pixels>::default()));
        let measured = bounds.clone();
        div()
            .flex()
            .items_center()
            .gap_2()
            .flex_1()
            .child(
                button(
                    ("mute-track", index),
                    if muted {
                        format!("Unmute {name}")
                    } else {
                        format!("Mute {name}")
                    },
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.mixer.lock().unwrap_or_else(|e| e.into_inner()).muted[index] = !muted;
                    cx.notify();
                })),
            )
            .child(
                div()
                    .id(("gain-track", index))
                    .flex_1()
                    .relative()
                    .h(px(12.))
                    .rounded_full()
                    .bg(color(BORDER))
                    .aria_label(format!("{name} volume"))
                    .cursor_pointer()
                    .child(
                        gpui::canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {})
                            .absolute()
                            .size_full(),
                    )
                    .child(
                        div()
                            .h_full()
                            .bg(color(if muted { MUTED } else { GREEN }))
                            .rounded_full()
                            .w(gpui::relative(f32::from(gain) / 100.)),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |v, event: &MouseDownEvent, _, cx| {
                            v.gain_drag = Some((index, bounds.get()));
                            v.set_gain(event.position.x, cx);
                        }),
                    ),
            )
            .child(label(format!("{gain}%")).w(px(38.)))
    }

    fn recording_controls(&self, cx: &Context<Self>) -> Option<Div> {
        let playback = self.playback.as_ref()?;
        let position = playback.waypoint();
        let bounds = Rc::new(Cell::new(gpui::Bounds::<gpui::Pixels>::default()));
        let measured = bounds.clone();
        let clock = |seconds: f64| format!("{:02}:{:02}", seconds as u64 / 60, seconds as u64 % 60);
        let bar = div()
            .flex()
            .items_center()
            .gap_3()
            .px_6()
            .py_2()
            .child(
                button(
                    "recording-play",
                    if self.player.is_some() {
                        "Pause recording"
                    } else {
                        "Play recording"
                    },
                )
                .on_click(cx.listener(|view, _, _, cx| view.toggle_playback(cx))),
            )
            .child(label(clock(position)))
            .when(playback.duration.is_finite(), |bar| {
                bar.child(
                    div()
                        .id("recording-position")
                        .flex_1()
                        .relative()
                        .h(px(10.))
                        .rounded_full()
                        .bg(color(BORDER))
                        .aria_label("Recording position")
                        .cursor_pointer()
                        .child(
                            gpui::canvas(move |bounds, _, _| measured.set(bounds), |_, _, _, _| {})
                                .absolute()
                                .size_full(),
                        )
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(color(GREEN))
                                .w(gpui::relative((position / playback.duration) as f32)),
                        )
                        .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                            let bounds = bounds.get();
                            if bounds.size.width <= px(0.) {
                                return;
                            }
                            let fraction = (event.position().x - bounds.left()) / bounds.size.width;
                            if let Some(playback) = &view.playback {
                                view.seek_playback_at(playback.duration * f64::from(fraction), cx);
                            }
                        })),
                )
                .child(label(clock(playback.duration)))
            })
            .child(
                icon_button("jump-playback", "jump.svg", "Jump to playback position")
                    .on_click(cx.listener(|view, _, _, cx| view.jump_to_playback(cx))),
            );
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .child(bar)
                .when(playback.separated, |controls| {
                    controls.child(
                        div()
                            .flex()
                            .gap_3()
                            .px_6()
                            .pb_2()
                            .child(self.gain_control(0, cx))
                            .child(self.gain_control(1, cx)),
                    )
                }),
        )
    }

    fn open_review_queue(&mut self, cx: &mut Context<Self>) {
        let (Some(data), Some(library)) = (&self.transcript, self.library()) else {
            return;
        };
        let scope = self
            .review_queue
            .as_ref()
            .map_or(self.session, |queue| queue.session);
        let entries: Vec<_> = data
            .display_rows(scope)
            .filter(|line| line.foundry.is_none() && !data.binned.contains(&line.id))
            .map(Line::review_entry)
            .collect();
        let speakers = self
            .current_campaign()
            .map(|campaign| campaign.channel_members.clone())
            .unwrap_or_default();
        let actors = self.actor_choices();
        let references = self.references.clone();
        let request = Uuid::new_v4();
        self.pause_playback();
        self.selection = Default::default();
        self.review_queue = Some(ReviewQueue {
            id: request,
            session: scope,
            findings: Vec::new(),
            review_prompt: None,
            submitted: false,
            selected: None,
            loading: true,
        });
        self.error = None;
        self.menu = None;
        cx.notify();
        let worker = self.runtime.spawn_blocking(move || {
            review::scan(&library.folder, &entries, &speakers, &actors, &references)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = worker
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = this.update(cx, |view, cx| {
                let Some(queue) = view
                    .review_queue
                    .as_mut()
                    .filter(|queue| queue.id == request)
                else {
                    return;
                };
                queue.loading = false;
                match result {
                    Ok(findings) => {
                        queue.findings = findings;
                        if let Some(first) = queue.findings.first().map(|item| item.id) {
                            view.select_review(first, false, cx);
                        }
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn select_review(&mut self, id: Uuid, autoplay: bool, cx: &mut Context<Self>) {
        if let Some(queue) = &mut self.review_queue {
            queue.selected = Some(id);
            if let Some(index) = queue.findings.iter().position(|item| item.id == id) {
                self.review_scroll.scroll_to_item(index);
            }
        }
        self.pause_playback();
        self.page = Page::Transcript;
        self.jump_to_entry(id, cx);
        if let (Some(line), Some(library)) = (self.line(id).cloned(), self.library()) {
            if !self
                .live
                .as_ref()
                .is_some_and(|live| live.id == line.session)
            {
                if let Ok(Some((path, offset))) = library.audio_location(&line, false) {
                    self.set_recording(line.session, path);
                    self.seek_recording(offset);
                    if autoplay {
                        self.toggle_playback(cx);
                    }
                    cx.notify();
                    return;
                }
            }
        }
        self.playback = None;
        cx.notify();
    }

    fn finish_review(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let Some(queue) = &mut self.review_queue else {
            return;
        };
        let advance =
            queue.findings.first().is_some_and(|item| item.id == id) || queue.selected == Some(id);
        queue.findings.retain(|item| item.id != id);
        if advance {
            if let Some(next) = queue.findings.first().map(|item| item.id) {
                self.select_review(next, true, cx);
            } else {
                queue.selected = None;
                self.pause_playback();
                self.playback = None;
            }
        }
        cx.notify();
    }

    fn close_review(&mut self, cx: &mut Context<Self>) {
        self.review_queue = None;
        if self.playback.is_none() {
            self.select_recording(cx);
        }
        self.error = None;
        cx.notify();
    }

    fn render_review(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let queue = self.review_queue.as_ref()?;
        let lines: BTreeMap<_, _> = self
            .transcript
            .iter()
            .flat_map(|data| data.lines.iter())
            .map(|line| (line.id, line))
            .collect();
        Some(
            div()
                .id("review-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui::rgba(0x000000aa))
                .flex()
                .items_center()
                .justify_center()
                .p_5()
                .occlude()
                .child(
                    card()
                        .w(px(900.))
                        .h(px(620.))
                        .max_w_full()
                        .max_h_full()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_4()
                        .shadow_lg()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(div().flex_1().text_xl().child("Review Queue"))
                                .child(label(format!("{} flagged entries", queue.findings.len())))
                                .child(button("refresh-review", "Refresh").on_click(
                                    cx.listener(|view, _, _, cx| view.open_review_queue(cx)),
                                ))
                                .child(self.queue_review_button(queue, cx))
                                .child(
                                    button("close-review", "Close").on_click(
                                        cx.listener(|view, _, _, cx| view.close_review(cx)),
                                    ),
                                ),
                        )
                        .children(self.queue_review_status(queue, cx))
                        .children(self.recording_controls(cx))
                        .when(queue.selected.is_some(), |panel| {
                            panel.child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .items_center()
                                    .child(button("review-previous", "← Entry").on_click(
                                        cx.listener(|view, _, _, cx| view.step_playback(-1, cx)),
                                    ))
                                    .child(
                                        button(
                                            "review-backward",
                                            format!("−{}s", self.settings.playback_backward),
                                        )
                                        .on_click(
                                            cx.listener(|view, _, _, cx| {
                                                if let Some(audio) = &view.playback {
                                                    view.seek_playback_at(
                                                        audio.waypoint()
                                                            - view.settings.playback_backward
                                                                as f64,
                                                        cx,
                                                    );
                                                }
                                            }),
                                        ),
                                    )
                                    .child(
                                        button(
                                            "review-forward",
                                            format!("+{}s", self.settings.playback_forward),
                                        )
                                        .on_click(
                                            cx.listener(|view, _, _, cx| {
                                                if let Some(audio) = &view.playback {
                                                    view.seek_playback_at(
                                                        audio.waypoint()
                                                            + view.settings.playback_forward as f64,
                                                        cx,
                                                    );
                                                }
                                            }),
                                        ),
                                    )
                                    .child(button("review-next", "Entry →").on_click(
                                        cx.listener(|view, _, _, cx| view.step_playback(1, cx)),
                                    )),
                            )
                        })
                        .when_some(self.error.clone(), |panel, error| {
                            panel.child(label(error).text_color(color(DANGER)))
                        })
                        .child(
                            div()
                                .id("review-items")
                                .flex_1()
                                .overflow_y_scroll()
                                .track_scroll(&self.review_scroll)
                                .flex()
                                .flex_col()
                                .gap_2()
                                .when(queue.loading, |list| {
                                    list.child(label("Checking transcript context…"))
                                })
                                .when(!queue.loading && queue.findings.is_empty(), |list| {
                                    list.child(label("No entries flagged for review."))
                                })
                                .children(queue.findings.iter().filter_map(|finding| {
                                    let line = *lines.get(&finding.id)?;
                                    let id = line.id;
                                    Some(
                                        card()
                                            .id(SharedString::from(format!("review-{id}")))
                                            .flex_none()
                                            .p_3()
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .cursor_pointer()
                                            .when(queue.selected == Some(id), |row| {
                                                row.border_color(color(GREEN))
                                            })
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        button(
                                                            SharedString::from(format!(
                                                                "review-play-{id}"
                                                            )),
                                                            "▶",
                                                        )
                                                        .aria_label("Play entry")
                                                        .on_click(cx.listener(
                                                            move |view, _, _, cx| {
                                                                cx.stop_propagation();
                                                                view.select_review(id, true, cx)
                                                            },
                                                        )),
                                                    )
                                                    .child(div().flex_1().child(format!(
                                                        "{}{}",
                                                        line.speaker,
                                                        line.actor.as_ref().map_or(
                                                            String::new(),
                                                            |actor| format!(" · {actor}")
                                                        )
                                                    )))
                                                    .child(label(format!(
                                                        "{} · {}",
                                                        store::day_label(line.time),
                                                        store::clock(line.time)
                                                    )))
                                                    .child(
                                                        icon_button(
                                                            SharedString::from(format!(
                                                                "review-edit-{id}"
                                                            )),
                                                            "edit.svg",
                                                            "Edit entry",
                                                        )
                                                        .on_click(cx.listener(
                                                            move |view, _, window, cx| {
                                                                cx.stop_propagation();
                                                                view.open_edit(id, window, cx)
                                                            },
                                                        )),
                                                    ),
                                            )
                                            .child(
                                                div().whitespace_normal().child(line.text.clone()),
                                            )
                                            .child(
                                                label(finding.reasons.join(" · "))
                                                    .whitespace_normal(),
                                            )
                                            .on_click(cx.listener(
                                                move |view, event: &ClickEvent, window, cx| {
                                                    if event.click_count() == 2 {
                                                        view.open_edit(id, window, cx);
                                                    } else if event.click_count() == 1 {
                                                        view.select_review(id, false, cx);
                                                    }
                                                },
                                            )),
                                    )
                                })),
                        ),
                )
                .into_any_element(),
        )
    }

    fn rewhisper(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if self.live.is_some() || self.merging || self.rewhispering.is_some() {
            return;
        }
        let (Some(line), Some(library), Some(transcript)) =
            (self.line(id).cloned(), self.library(), &self.transcript)
        else {
            return;
        };
        if transcript.binned.contains(&id) {
            return;
        }
        let context: Vec<_> = transcript
            .lines
            .iter()
            .filter_map(|other| {
                let delta = other.time - line.time;
                (other.session == line.session
                    && other.id != id
                    && delta.abs() <= CONTEXT_SECONDS
                    && !transcript.binned.contains(&other.id))
                .then(|| ContextLine {
                    relative_seconds: delta,
                    text: other.text.clone(),
                })
            })
            .collect();
        let next = transcript
            .lines
            .iter()
            .find(|other| other.session == line.session && other.time > line.time)
            .cloned();
        let audio = library.audio_location(&line, false).and_then(|audio| {
            audio.ok_or_else(|| {
                io::Error::other("No audio recording is available for this entry.").into()
            })
        });
        let Some((recording, offset)) = self.result(audio, cx) else {
            return;
        };
        let seconds_to_next = next.and_then(|other| {
            let wall = other.time - line.time;
            if line.duration_ms.unwrap_or(0) == 0 {
                return Some(wall);
            }
            let (next_path, next_offset) = library.audio_location(&other, false).ok().flatten()?;
            let delta = next_offset - offset;
            (next_path == recording && (delta - wall).abs() < 0.25).then_some(delta)
        });
        let clip = Clip {
            microphone: Some(line.source.eq_ignore_ascii_case("microphone")),
            recording,
            offset,
            duration_ms: line.duration_ms,
            seconds_to_next,
            context,
        };
        let runtime = self.runtime.clone();
        let settings = self.settings.clone();
        self.rewhispering = Some(id);
        self.status = "Rewhispering…".into();
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || {
                    media::rewhisper(clip, settings).map_err(|error| error.to_string())
                })
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = this.update(cx, |view, cx| {
                view.rewhispering = None;
                view.status = "Ready".into();
                cx.notify();
                if view
                    .library()
                    .is_none_or(|current| current.folder != library.folder)
                {
                    return;
                }
                let Some(current) = view
                    .line(id)
                    .filter(|current| current.text == line.text)
                    .filter(|_| {
                        view.transcript
                            .as_ref()
                            .is_some_and(|data| !data.binned.contains(&id))
                    })
                else {
                    view.status = "Entry changed while Rewhisper was running.".into();
                    return;
                };
                match result {
                    Ok(result) => {
                        let current_text = current.text.clone();
                        let saved = result
                            .text
                            .as_deref()
                            .filter(|text| *text != current_text)
                            .map(|text| library.correct(current, json!({"text": text,"edit_source":"Rewhisper"})));
                        if let Some(draft) = result.gap {
                            view.recovered_speech = Some((id, draft));
                        }
                        if let Some(saved) = saved {
                            if view.result(saved, cx).is_some() {
                                view.status = "Transcription updated.".into();
                                view.reload(cx);
                            }
                        } else if result.text.is_some() {
                            view.status = "Rewhisper matched this entry.".into();
                        }
                    }
                    Err(error) => view.error = Some(format!("Rewhisper failed. {error}")),
                }
            });
        })
        .detach();
    }

    fn import_zip(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        if self.importing_zip
            || self.live.is_some()
            || !self.feeds.is_empty()
            || self.merging
            || self.rewhispering.is_some()
            || self.importing_references
            || self.assistant.busy
            || self.chapters.busy()
        {
            self.error = Some("Finish recording and pending tasks before importing a ZIP.".into());
            cx.notify();
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import ZIP as a new campaign".into()),
        });
        let root = self.settings.root.clone();
        let runtime = self.runtime.clone();
        self.importing_zip = true;
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let selected = prompt.await.map_err(|error| error.to_string())
                .and_then(|paths| paths.map_err(|error| error.to_string()));
            let result = match selected {
                Ok(Some(mut paths)) if !paths.is_empty() => {
                    let path = paths.remove(0);
                    let _ = this.update(cx, |view, cx| {
                        view.status = "Importing ZIP…".into();
                        cx.notify();
                    });
                    runtime.spawn_blocking(move || {
                        call_notes_backend::transfer::import(&root, &path)
                            .map(Some).map_err(|error| error.to_string())
                    }).await.map_err(|error| error.to_string()).and_then(|r| r)
                }
                Ok(_) => Ok(None),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |view, cx| {
                view.importing_zip = false;
                match result {
                    Ok(Some(imported)) => {
                        let id = imported.campaign.id;
                        view.campaigns.push(imported.campaign);
                        view.campaigns.sort_by_cached_key(|c| c.name.to_lowercase());
                        view.search.update(cx, |text, cx| text.emplace("", cx));
                        view.page = Page::Transcript;
                        view.select_campaign(id, cx);
                        view.status = if imported.legacy {
                            "Older ZIP restored. Dates use the ZIP modification time. Highlights and hidden-entry status were unavailable.".into()
                        } else if imported.sessions == 1 {
                            "Imported one session into a new campaign.".into()
                        } else {
                            format!("Imported {} sessions into a new campaign.", imported.sessions)
                        };
                    }
                    Ok(None) => {}
                    Err(error) => {
                        view.error = Some(format!("Could not import the ZIP. {error}"));
                        view.status = "Import failed".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn export(&mut self, zip: bool, cx: &mut Context<Self>) {
        if zip
            && (self.live.is_some() || !self.feeds.is_empty() || self.merging || self.importing_zip)
        {
            self.error = Some("Finish recording and saving before exporting a ZIP.".into());
            self.menu = None;
            cx.notify();
            return;
        }
        let (Some(library), Some(campaign)) = (self.library(), self.current_campaign()) else {
            return;
        };
        let campaign = campaign.clone();
        let title = campaign.name.clone();
        let references = self.references.clone();
        let visible = self.session;
        self.menu = None;
        let home = self.settings.root.clone();
        let filename = if zip {
            "Call Notes.zip"
        } else {
            "Call Notes.md"
        };
        let prompt = cx.prompt_for_new_path(&home, Some(filename));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(destination))) = prompt.await else {
                return;
            };
            let runtime = this.read_with(cx, |view, _| view.runtime.clone());
            let Ok(runtime) = runtime else {
                return;
            };
            let job = runtime.spawn_blocking(move || {
                (|| -> StorageResult<()> {
                    let data = library.load(false)?;
                    if zip {
                        return library.export_zip(
                            destination,
                            &data,
                            visible,
                            campaign,
                            &references,
                        );
                    }
                    let lines: Vec<_> = data
                        .lines
                        .iter()
                        .filter(|line| {
                            visible.is_none_or(|id| id == line.session)
                                && !data.binned.contains(&line.id)
                        })
                        .collect();
                    std::fs::write(
                        destination,
                        store::markdown(&title, &lines, &data.highlights, &references),
                    )?;
                    Ok(())
                })()
                .map_err(|error| error.to_string())
            });
            let result = job
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = this.update(cx, |view, cx| {
                view.status = "Export finished".into();
                view.error = result.err();
                cx.notify();
            });
        })
        .detach();
    }

    fn import_references(&mut self, cx: &mut Context<Self>) {
        if self.importing_references {
            return;
        }
        let Some(library) = self.library() else {
            self.error = Some("Choose a campaign before importing references.".into());
            cx.notify();
            return;
        };
        self.importing_references = true;
        let campaign = self.active;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Import PDF, DOCX or Markdown".into()),
        });
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let selected = prompt
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()));
            let result = match selected {
                Ok(Some(paths)) if !paths.is_empty() => runtime
                    .spawn_blocking(move || {
                        reference_files::import(&library.folder, paths)
                            .map_err(|error| error.to_string())
                    })
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|result| result)
                    .map(Some),
                Ok(_) => Ok(None),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |view, cx| {
                view.importing_references = false;
                match result {
                    Ok(Some(references)) if view.active == campaign => {
                        view.passages.clear();
                        view.references = references;
                        view.page = Page::Reference;
                        view.error = None;
                    }
                    Err(error) => view.error = Some(error),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open_reference(&mut self, citation: &Citation, cx: &mut Context<Self>) {
        let Some((document, section)) = self.references.get(citation) else {
            return;
        };
        self.expanded_references.insert(document.id);
        self.page = Page::Reference;
        let source = section.page.map_or_else(
            || document.title.clone(),
            |page| format!("{} · PDF page {page}", document.title),
        );
        self.dialog = Some(Dialog::Reference {
            title: section.heading.clone(),
            body: format!("{source}\n\n{}", section.body),
        });
        cx.notify();
    }

    fn reference_page(&self, cx: &Context<Self>) -> Div {
        let query = self.search.read(cx).as_str().trim().to_lowercase();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(div().text_xl().child("References"))
                    .child(
                        button("import-reference", "Import documents")
                            .on_click(cx.listener(|view, _, _, cx| view.import_references(cx))),
                    ),
            )
            .when(self.references.documents.is_empty(), |panel| {
                panel.child(label("Import a PDF, DOCX or Markdown document."))
            })
            .children(self.references.documents.iter().filter_map(|document| {
                let id = document.id;
                let sections: Vec<_> = document
                    .sections
                    .iter()
                    .enumerate()
                    .filter(|(_, section)| {
                        query.is_empty()
                            || document.title.to_lowercase().contains(&query)
                            || section.heading.to_lowercase().contains(&query)
                            || section.body.to_lowercase().contains(&query)
                    })
                    .collect();
                if sections.is_empty() {
                    return None;
                }
                let expanded = self.expanded_references.contains(&id);
                let title = document.title.clone();
                Some(
                    card()
                        .p_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    button(
                                        SharedString::from(format!("reference-expand-{id}")),
                                        if expanded { "⌄" } else { "›" },
                                    )
                                    .aria_label(if expanded {
                                        "Collapse document"
                                    } else {
                                        "Expand document"
                                    })
                                    .on_click(cx.listener(
                                        move |view, _, _, cx| {
                                            if !view.expanded_references.remove(&id) {
                                                view.expanded_references.insert(id);
                                            }
                                            cx.notify();
                                        },
                                    )),
                                )
                                .child(
                                    button(
                                        SharedString::from(format!("active-{id}")),
                                        if document.active {
                                            "ACTIVE"
                                        } else {
                                            "INACTIVE"
                                        },
                                    )
                                    .text_color(color(if document.active { GREEN } else { MUTED }))
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            if v.importing_references {
                                                return;
                                            }
                                            let Some(library) = v.library() else {
                                                return;
                                            };
                                            if let Some(references) = v.result(
                                                ReferenceLibrary::toggle(&library.folder, id),
                                                cx,
                                            ) {
                                                v.passages.clear();
                                                v.references = references;
                                            }
                                        },
                                    )),
                                )
                                .child(
                                    menu_item(SharedString::from(id.to_string()), title.clone())
                                        .flex_1()
                                        .aria_label(format!("Rename {title}"))
                                        .on_click(cx.listener(
                                            move |view, event: &ClickEvent, window, cx| {
                                                if event.click_count() == 2 || event.is_keyboard() {
                                                    if view.importing_references {
                                                        return;
                                                    }
                                                    let title = field(title.clone(), cx);
                                                    window.focus(
                                                        &title.read(cx).focus_handle(cx),
                                                        cx,
                                                    );
                                                    view.error = None;
                                                    view.dialog = Some(Dialog::RenameReference {
                                                        document: id,
                                                        title,
                                                    });
                                                    cx.notify();
                                                }
                                            },
                                        )),
                                ),
                        )
                        .when(expanded, |panel| {
                            panel.children(sections.into_iter().map(|(index, section)| {
                                let citation = Citation {
                                    document: id,
                                    section: index,
                                };
                                let preview = section.preview();
                                menu_item(
                                    SharedString::from(format!("{id}-{index}")),
                                    section.heading.clone(),
                                )
                                .ml(px((section.depth.min(4) * 10) as f32))
                                .tooltip(move |_, cx| {
                                    cx.new(|_| ReferenceTooltip(preview.clone())).into()
                                })
                                .on_click(cx.listener(
                                    move |view, _, _, cx| view.open_reference(&citation, cx),
                                ))
                            }))
                        }),
                )
            }))
    }

    fn rename_session(&mut self, cx: &mut Context<Self>) {
        let (Some(Dialog::RenameSession { id, name }), Some(library)) =
            (&self.dialog, self.library())
        else {
            return;
        };
        let result = archive::rename_session(&library.folder, *id, name.read(cx).as_str());
        if self.result(result, cx).is_some() {
            self.dialog = None;
            self.reload(cx);
        }
    }

    fn rename_reference(&mut self, cx: &mut Context<Self>) {
        let (Some(Dialog::RenameReference { document, title }), Some(library)) =
            (&self.dialog, self.library())
        else {
            return;
        };
        let result = ReferenceLibrary::rename(&library.folder, *document, title.read(cx).as_str());
        if let Some(references) = self.result(result, cx) {
            self.passages.clear();
            self.references = references;
            self.dialog = None;
            self.error = None;
            cx.notify();
        }
    }

    fn merge_dialog(&mut self, cx: &mut Context<Self>) {
        if self
            .transcript
            .as_ref()
            .is_none_or(|t| t.sessions.len() < 2)
            || self.importing_zip
            || self.live.is_some()
            || self.merging
            || self.rewhispering.is_some()
        {
            return;
        }
        self.dialog = Some(Dialog::Merge {
            name: field("", cx),
            ids: BTreeSet::new(),
            audio: true,
        });
        cx.notify();
    }

    fn merge_selected(&mut self, cx: &mut Context<Self>) {
        let (Some(Dialog::Merge { name, ids, audio }), Some(library)) =
            (&self.dialog, self.library())
        else {
            return;
        };
        let name = name.read(cx).as_str().trim().to_owned();
        if name.is_empty() || ids.len() < 2 {
            self.error = Some("Enter a session name and choose at least two sessions.".into());
            cx.notify();
            return;
        }
        let ids = ids.clone();
        let audio = *audio;
        let codec = self.settings.codec.clone();
        let campaign = self.active;
        self.dialog = None;
        self.merging = true;
        self.status = "Merging sessions…".into();
        cx.notify();
        let job = self.runtime.spawn_blocking(move || {
            merge::sessions(library, name, ids, audio, codec).map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = job
                .await
                .map_err(|error| error.to_string())
                .and_then(|value| value);
            let _ = this.update(cx, |view, cx| {
                view.merging = false;
                match result {
                    Ok(id) => {
                        view.status = "Merge finished".into();
                        if view.active == campaign {
                            view.session = Some(id);
                            view.select_recording(cx);
                            view.page = Page::Transcript;
                            view.reload(cx);
                        }
                    }
                    Err(error) => {
                        view.error = Some(error);
                        view.status = "Merge stopped".into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_menu(&mut self, menu: Menu, cx: &mut Context<Self>) {
        self.menu = if self.menu == Some(menu) {
            None
        } else {
            Some(menu)
        };
        cx.notify();
    }

    fn toolbar(&self, cx: &Context<Self>) -> Div {
        let campaign = self
            .current_campaign()
            .map(|campaign| campaign.name.as_str())
            .unwrap_or("Campaigns");
        let session = self
            .transcript
            .as_ref()
            .and_then(|t| {
                t.sessions
                    .iter()
                    .find(|session| Some(session.id) == self.session)
            })
            .map(|s| s.label())
            .unwrap_or_else(|| {
                if self.live.is_some() {
                    "Live session".into()
                } else {
                    "All sessions".into()
                }
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .px_6()
            .py_4()
            .border_b_1()
            .border_color(color(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(button("campaign", format!("{campaign}  ⌄")).on_click(
                                cx.listener(|v, _, _, cx| v.toggle_menu(Menu::Campaigns, cx)),
                            ))
                            .when_some(self.active, |row, id| {
                                row.child(
                                    icon_button("edit-campaign", "edit.svg", "Edit campaign")
                                        .on_click(cx.listener(move |v, _, window, cx| {
                                            v.campaign_dialog(Some(id), window, cx)
                                        })),
                                )
                            })
                            .child(self.theme_toggle(cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                button("preferences", "Settings")
                                    .on_click(cx.listener(|v, _, _, cx| v.open_settings(cx))),
                            )
                            .when(self.live.is_none(), |row| {
                                row.child(
                                    button(
                                        "start",
                                        if matches!(self.capture, CaptureState::Sharing(_)) {
                                            "Start transcript"
                                        } else {
                                            "Capture"
                                        },
                                    )
                                    .bg(color(GREEN))
                                    .text_color(color(BACKGROUND))
                                    .hover(|style| style.bg(color(ACCENT_HOVER)))
                                    .on_click(cx.listener(
                                        |v, _, _, cx| {
                                            if matches!(v.capture, CaptureState::Ready) {
                                                if let Some(source) = v.sources.first().copied() {
                                                    v.share(source, cx);
                                                } else {
                                                    v.toggle_menu(Menu::Sources, cx);
                                                }
                                            } else {
                                                v.start_recording(false, cx);
                                            }
                                        },
                                    )),
                                )
                                .child(
                                    button("capture-options", "⌄")
                                        .aria_label("Capture options")
                                        .on_click(cx.listener(|v, _, _, cx| {
                                            v.toggle_menu(Menu::Sources, cx)
                                        })),
                                )
                            })
                            .when_some(self.live.as_ref(), |row, live| {
                                row.when(!live.stopping, |row| {
                                    row.child(
                                        button(
                                            "pause-capture",
                                            if live.control.paused {
                                                "Resume"
                                            } else {
                                                "Pause"
                                            },
                                        )
                                        .on_click(
                                            cx.listener(|view, _, _, cx| {
                                                if let Some(live) = &mut view.live {
                                                    let at = Instant::now();
                                                    live.control.toggle_pause(at);
                                                    live.foundry.pause(live.control.paused, at);
                                                    view.mic_voice = None;
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                    )
                                })
                                .child(
                                    button(
                                        "stop",
                                        if live.stopping {
                                            "Finishing…"
                                        } else {
                                            "Stop recording"
                                        },
                                    )
                                    .text_color(color(DANGER))
                                    .on_click(cx.listener(|v, _, _, cx| v.stop_recording(cx))),
                                )
                            }),
                    ),
            )
            .child(
                div().flex().items_center().justify_between().gap_3().child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            button("sessions", format!("{session}  ⌄"))
                                .max_w(px(300.))
                                .truncate()
                                .on_click(
                                    cx.listener(|v, _, _, cx| v.toggle_menu(Menu::Sessions, cx)),
                                ),
                        )
                        .when_some(self.session, |bar, id| {
                            bar.child(
                                button("rename-session", "Rename")
                                    .aria_label("Rename session")
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        if view.importing_zip || view.merging {
                                            return;
                                        }
                                        let Some(session) = view
                                            .transcript
                                            .as_ref()
                                            .and_then(|t| t.sessions.iter().find(|s| s.id == id))
                                        else {
                                            return;
                                        };
                                        let name = field(
                                            session
                                                .custom_name
                                                .clone()
                                                .or_else(|| session.merged_name.clone())
                                                .unwrap_or_default(),
                                            cx,
                                        );
                                        window.focus(&name.read(cx).focus_handle(cx), cx);
                                        view.menu = None;
                                        view.dialog = Some(Dialog::RenameSession { id, name });
                                        cx.notify();
                                    })),
                            )
                        })
                        .child(
                            button("merge", "Merge")
                                .aria_label("Merge sessions")
                                .on_click(cx.listener(|v, _, _, cx| v.merge_dialog(cx))),
                        )
                        .child(
                            button("transcript-actions", "Transcript actions  …").on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.toggle_menu(Menu::TranscriptActions, cx)
                                }),
                            ),
                        ),
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(input(
                        "search",
                        &self.search,
                        "Search transcripts",
                    )))
                    .child(button("review-queue", "Review Queue").on_click(cx.listener(
                        |view, _, window, cx| {
                            window.focus(&view.focus, cx);
                            view.open_review_queue(cx);
                        },
                    )))
                    .child(
                        button(
                            "follow-live",
                            if self.follow_live {
                                "✓ Follow live"
                            } else {
                                "Follow live"
                            },
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.follow_live = !view.follow_live;
                            if view.follow_live {
                                view.transcript_scroll.scroll_to_bottom();
                            }
                            cx.notify();
                        })),
                    ),
            )
            .when_some(self.toolbar_menu(cx), |toolbar, menu| toolbar.child(menu))
    }

    fn toolbar_menu(&self, cx: &Context<Self>) -> Option<Div> {
        let base = || card().p_1().max_w(px(520.));
        Some(match self.menu? {
            Menu::Campaigns => base()
                .children(self.campaigns.iter().map(|campaign| {
                    let id = campaign.id;
                    menu_item(
                        SharedString::from(id.to_string()),
                        format!("{} · {}", campaign.name, campaign.server_name),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| view.select_campaign(id, cx)))
                }))
                .child(div().my_1().h(px(1.)).bg(color(BORDER)))
                .child(menu_item("new-campaign", "New Campaign").on_click(
                    cx.listener(|view, _, window, cx| view.campaign_dialog(None, window, cx)),
                )),
            Menu::Sessions => {
                base()
                    .child(
                        menu_item("all-sessions", "All sessions").on_click(cx.listener(
                            |view, _, _, cx| {
                                view.session = None;
                                view.select_recording(cx);
                                view.page = Page::Transcript;
                                view.menu = None;
                                cx.notify();
                            },
                        )),
                    )
                    .children(self.transcript.iter().flat_map(|data| &data.sessions).map(
                        |session| {
                            let id = session.id;
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    menu_item(SharedString::from(id.to_string()), session.label())
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.session = Some(id);
                                            view.select_recording(cx);
                                            if view.page == Page::Chapters {
                                                view.load_chapters(cx);
                                            } else {
                                                view.page = Page::Transcript;
                                            }
                                            view.menu = None;
                                            cx.notify();
                                        })),
                                )
                                .when(self.live.as_ref().is_none_or(|live| live.id != id), |row| {
                                    row.child(
                                        icon_button(
                                            SharedString::from(format!("bin-{id}")),
                                            "bin.svg",
                                            "Bin session",
                                        )
                                        .on_click(
                                            cx.listener(move |view, _, _, cx| {
                                                view.menu = None;
                                                view.bin_session(id, true, cx);
                                            }),
                                        ),
                                    )
                                })
                        },
                    ))
            }
            Menu::Sources => base()
                .children(self.sources.iter().copied().map(|source| {
                    menu_item(source.label(), source.label())
                        .on_click(cx.listener(move |view, _, _, cx| view.share(source, cx)))
                }))
                .when(matches!(self.capture, CaptureState::Sharing(_)), |list| {
                    list.child(
                        menu_item("stop-share", "Stop sharing").on_click(cx.listener(
                            |view, _, _, cx| {
                                if let Some(stop) = view.stop_capture.take() {
                                    view.capture = CaptureState::Stopping;
                                    let _ = stop.send(());
                                }
                                view.menu = None;
                                cx.notify();
                            },
                        )),
                    )
                })
                .child(
                    menu_item("refresh", "Refresh sharing sources")
                        .on_click(cx.listener(|view, _, _, cx| view.refresh_sources(cx))),
                )
                .when(self.live.is_none(), |list| {
                    list.child(
                        menu_item("mic-only", "Transcribe microphone only").on_click(cx.listener(
                            |view, _, _, cx| {
                                view.menu = None;
                                view.start_recording(true, cx);
                            },
                        )),
                    )
                }),
            Menu::TranscriptActions => {
                base()
                    .when(self.page == Page::Transcript && !self.selection.active(), |list| {
                        list.child(menu_item("multi-select", "Multi-Select").on_click(
                            cx.listener(|view, _, window, cx| view.start_selection(None, window, cx)),
                        ))
                    })
                    .when_some(self.session, |list, id| {
                        list.child(menu_item("recording-health", "Recording health…")
                            .on_click(cx.listener(move |v, _, _, cx| v.open_health(id, cx))))
                        .child(menu_item("copy-jsonl", "Copy JSONL path").on_click(
                            cx.listener(move |view, _, _, cx| {
                                if let Some(library) = view.library() {
                                    let path = library.feed_path(id);
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        path.to_string_lossy().into_owned(),
                                    ));
                                    view.status = "JSONL path copied".into();
                                }
                                view.menu = None;
                                cx.notify();
                            }),
                        ))
                    })
                    .child(
                        menu_item("markdown", "Export to Obsidian Markdown")
                            .on_click(cx.listener(|view, _, _, cx| view.export(false, cx))),
                    )
                    .child(
                        menu_item("zip", "Export to ZIP")
                            .on_click(cx.listener(|view, _, _, cx| view.export(true, cx))),
                    )
                    .child(label("Includes members, actors, full references, audio and JSONL history, including hidden entries.").px_3().pb_2().max_w(px(330.)).whitespace_normal())
                    .child(menu_item("import-zip", "Import from ZIP…").on_click(cx.listener(|view, _, _, cx| view.import_zip(cx))))
            }
            _ => return None,
        })
    }

    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let rows = [
            (Page::Transcript, "Transcripts"),
            (Page::Reference, "References"),
            (Page::Highlights, "Highlights"),
            (Page::Actors, "Actors"),
            (Page::Chapters, "Chapters"),
            (Page::Bin, "Bin"),
        ];
        div()
            .flex()
            .flex_col()
            .w(px(206.))
            .flex_none()
            .bg(color(SIDEBAR))
            .border_r_1()
            .border_color(color(BORDER))
            .p_4()
            .child(
                div()
                    .px_2()
                    .pt_2()
                    .pb_6()
                    .text_xl()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Call Notes"),
            )
            .children(rows.into_iter().map(|(page, title)| {
                menu_item(title, title)
                    .when(page == self.page, |row| {
                        row.bg(color(PANEL)).text_color(color(GREEN))
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.selection = Default::default();
                        view.page = page;
                        if page == Page::Chapters {
                            view.load_chapters(cx);
                        }
                        view.menu = None;
                        view.highlight_menu = None;
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(
                button("show-assistant", "Assistant").on_click(cx.listener(|v, _, _, cx| {
                    v.assistant.open = true;
                    v.assistant.refresh();
                    v.poll_suggestions(cx);
                    cx.notify();
                })),
            )
    }

    fn visible_groups(&self, cx: &Context<Self>) -> Vec<Vec<Line>> {
        let Some(t) = &self.transcript else {
            return Vec::new();
        };
        let query = self.search.read(cx).as_str().trim().to_lowercase();
        let mut groups = Vec::<Vec<Line>>::new();
        let mut last: Option<&Line> = None;
        for line in t.display_rows(self.session) {
            if last.is_none_or(|last| {
                !last.shares_panel(line)
                    || (self.session.is_none() && store::day(last.time) != store::day(line.time))
            }) {
                groups.push(Vec::new());
            }
            last = Some(line);
            if !t.binned.contains(&line.id)
                && (query.is_empty()
                    || line.text.to_lowercase().contains(&query)
                    || line.foundry.as_ref().is_some_and(|event| {
                        "foundryvtt".contains(&query) || event.kind.replace('_', " ").contains(&query)
                    })
                    || line.speaker.to_lowercase().contains(&query)
                    || line
                        .actor
                        .as_ref()
                        .is_some_and(|name| name.to_lowercase().contains(&query))
                    || self
                        .references
                        .matches(&line.text)
                        .iter()
                        .filter_map(|citation| self.references.get(citation))
                        .any(|(document, section)| {
                            section.heading.to_lowercase().contains(&query)
                                || document.title.to_lowercase().contains(&query)
                        }))
            {
                groups.last_mut().expect("turn recorded").push(line.clone());
            }
        }
        groups.retain(|group| !group.is_empty());
        groups
    }

    fn jump_to_entry(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.search.update(cx, |text, cx| text.emplace("", cx));
        self.follow_live = false;
        self.jump_target = Some(id);
        cx.notify();
    }

    fn add_manual_entry(
        &mut self,
        id: Uuid,
        content: Option<ManualContent>,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(data), Some(library)) = (&self.transcript, self.library()) else {
            return false;
        };
        let Some(index) = data.lines.iter().position(|line| line.id == id) else {
            return false;
        };
        if data.binned.contains(&id) || self.merging {
            return false;
        }
        let anchor = &data.lines[index];
        let length = content
            .as_ref()
            .map_or(anchor.duration_ms.unwrap_or(0) as f64 / 1000., |draft| {
                draft.offset
            });
        let shift = data.lines[index + 1..]
            .iter()
            .find(|line| line.session == anchor.session)
            .map_or(length, |next| length.min((next.time - anchor.time).max(0.)));
        let content = content.unwrap_or_else(|| ManualContent {
            offset: shift,
            speaker: "Discord speaker".into(),
            actor: None,
            text: String::new(),
        });
        let line = Line {
            id: Uuid::new_v4(),
            session: anchor.session,
            session_start: anchor.session_start,
            time: anchor.time + shift,
            speaker: content.speaker,
            source: "Discord".into(),
            foundry: None,
            text: content.text,
            duration_ms: None,
            actor: content.actor,
            original_text: None,
            speaker_durations_ms: None,
            audio_session_id: anchor.audio_session_id,
            recording_offset: anchor.recording_offset.map(|offset| offset + shift),
            origin_line_id: None,
            absorbed_ids: Vec::new(),
        };
        let result = (|| {
            let at = store::now();
            let mut feed = Feed::open(&library, anchor.session)?;
            if !feed.contains(id) {
                for original in data
                    .lines
                    .iter()
                    .filter(|entry| entry.session == anchor.session)
                {
                    feed.speech(original, at)?;
                }
            }
            feed.insert(&line, id, at)?;
            feed.publish_due(at)?;
            Ok(feed.pending())
        })();
        if let Some(pending) = self.result(result, cx) {
            if pending {
                self.feeds.insert(line.session, library);
            }
            self.reload(cx);
            if self.session.is_some_and(|session| session != line.session) {
                self.session = Some(line.session);
                self.select_recording(cx);
            }
            self.jump_to_entry(line.id, cx);
            return true;
        }
        false
    }

    fn show_passage_menu(
        &mut self,
        id: Uuid,
        state: Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = state.update(cx, |text, cx| text.selected_text_range(true, window, cx));
        self.highlight_menu = selected
            .filter(|selection| !selection.range.is_empty())
            .map(|selection| (id, selection.range));
        cx.notify();
    }

    fn transcript_row(&mut self, line: &Line, cx: &mut Context<Self>) -> Div {
        let id = line.id;
        // Matching a document library per rendered row on every meter tick
        // scales poorly during capture. Invalidate when the text or library changes.
        let (text, links) = self.passages.entry(id).or_insert_with(|| {
            (
                field(line.text.clone(), cx),
                self.references.matches(&line.text),
            )
        });
        if text.read(cx).as_str() != line.text {
            text.update(cx, |text, cx| text.emplace(&line.text, cx));
            *links = self.references.matches(&line.text);
        }
        let reference_links = links.clone();
        let selected_text = text.clone();
        let rewhisper_enabled = self.live.is_none() && !self.merging && self.rewhispering.is_none();
        let rewhisper_label = if self.rewhispering == Some(id) {
            "Rewhispering…"
        } else {
            "Rewhisper this entry from its recording"
        };
        let actor_label = line.actor.clone().unwrap_or_else(|| "Actor".into());
        div()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .py_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(label(store::clock(line.time)))
                            .child(
                                button(SharedString::from(format!("play-{id}")), "▶")
                                    .aria_label("Play audio at this time")
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        if let Some(playable) = view.line(id).cloned() {
                                            view.play_line(playable, false, cx)
                                        }
                                    })),
                            )
                            .child(
                                icon_button(SharedString::from(format!("marker-{id}")), "bookmark.svg",
                                    "Start a chapter or scene here")
                                    .tooltip(|_, cx| cx.new(|_| ReferenceTooltip("Start a chapter or scene here".into())).into())
                                    .on_click(cx.listener(move |v, _, window, cx| v.edit_marker(id, None, window, cx))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                button(
                                    SharedString::from(format!("actor-{id}")),
                                    format!("{actor_label}  ⌄"),
                                )
                                .aria_label("Change actor for this and subsequent entries")
                                .on_click(cx.listener(
                                    move |view, _, _, cx| view.toggle_menu(Menu::Actor(id), cx),
                                )),
                            )
                            .child(
                                icon_button(
                                    SharedString::from(format!("edit-{id}")),
                                    "edit.svg",
                                    "Edit transcript entry",
                                )
                                .on_click(cx.listener(
                                    move |view, _, window, cx| view.open_edit(id, window, cx),
                                )),
                            )
                            .child(
                                icon_button(
                                    SharedString::from(format!("rewhisper-{id}")),
                                    "ear.svg",
                                    rewhisper_label,
                                )
                                .aria_disabled(!rewhisper_enabled)
                                .tab_stop(rewhisper_enabled)
                                .when(!rewhisper_enabled, |button| {
                                    button.opacity(0.5).cursor_default()
                                })
                                .tooltip(move |_, cx| {
                                    cx.new(|_| ReferenceTooltip(rewhisper_label.into())).into()
                                })
                                .when(
                                    rewhisper_enabled,
                                    |button| {
                                        button.on_click(
                                            cx.listener(move |view, _, _, cx| {
                                                view.rewhisper(id, cx)
                                            }),
                                        )
                                    },
                                ),
                            )
                            .child(
                                icon_button(
                                    SharedString::from(format!("history-{id}")),
                                    "history.svg",
                                    "Revision history and undo",
                                )
                                .tooltip(|_, cx| {
                                    cx.new(|_| ReferenceTooltip("Revision history and undo".into())).into()
                                })
                                .on_click(cx.listener(move |view, _, _, cx| view.revision_history(id, cx))),
                            )
                            .child(
                                icon_button(
                                    SharedString::from(format!("bin-{id}")),
                                    "bin.svg",
                                    "Bin transcript entry",
                                )
                                .on_click(
                                    cx.listener(move |view, _, _, cx| view.bin_entry(id, true, cx)),
                                ),
                            ),
                    ),
            )
            .child(
                text_area(SharedString::from(format!("passage-{id}")))
                    .state(text.downgrade())
                    .accepts_input(false)
                    .text_sm()
                    .w_full()
                    .min_h(px(22.))
                    .whitespace_normal()
                    .selection_color(gpui::rgb_to_hsla(color(HIGHLIGHT)))
                    // The speaker, actor and action controls must never arm the hold timer.
                    .capture_any_mouse_down(cx.listener(move |view, event, window, cx| {
                        view.passage_press(id, event, window, cx);
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |view, _: &MouseDownEvent, window, cx| {
                            view.show_passage_menu(id, selected_text.clone(), window, cx);
                        }),
                    )
                    .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                        if event.click_count() == 2 {
                            view.open_edit(id, window, cx);
                        }
                    })),
            )
            .when(
                self.highlight_menu
                    .as_ref()
                    .is_some_and(|(line, _)| *line == id),
                |row| {
                    row.child(button("save-highlight", "Highlight selection").on_click(
                        cx.listener(move |view, _, _, cx| {
                            if let (Some((_, range)), Some(line), Some(library)) = (
                                view.highlight_menu.take(),
                                view.line(id).cloned(),
                                view.library(),
                            ) {
                                view.result(library.add_highlight(&line, range), cx);
                                view.reload(cx);
                            }
                        }),
                    ))
                },
            )
            .when(self.menu == Some(Menu::Actor(id)), |row| {
                let actors = self.actor_choices();
                row.child(
                    card()
                        .p_1()
                        .child(menu_item("no-actor", "No actor").on_click(
                            cx.listener(move |v, _, _, cx| v.change_turn(id, true, None, cx)),
                        ))
                        .children(actors.iter().cloned().map(|actor| {
                            menu_item(SharedString::from(actor.clone()), actor.clone()).on_click(
                                cx.listener(move |v, _, _, cx| {
                                    v.change_turn(id, true, Some(actor.clone()), cx)
                                }),
                            )
                        })),
                )
            })
            .when(!reference_links.is_empty(), |row| {
                row.child(div().flex().flex_wrap().gap_2().children(
                    reference_links.into_iter().filter_map(|citation| {
                        let (document, section) = self.references.get(&citation)?;
                        let id = SharedString::from(format!(
                            "reference-{}-{}",
                            citation.document, citation.section
                        ));
                        let preview = format!(
                            "{} · {}\n{}",
                            document.title,
                            section.heading,
                            section.preview()
                        );
                        Some(
                            button(id, section.label().to_owned())
                                .text_color(color(GREEN))
                                .tooltip(move |_, cx| {
                                    cx.new(|_| ReferenceTooltip(preview.clone())).into()
                                })
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.open_reference(&citation, cx)
                                })),
                        )
                    }),
                ))
            })
    }

    fn transcript_rows(&mut self, cx: &mut Context<Self>) -> Vec<Div> {
        let groups = self.visible_groups(cx);
        if groups.is_empty() {
            self.jump_target = None;
            return vec![div().p_8().child(label(if self.active.is_none() {
                "Create a campaign to start a transcript."
            } else if self.live.is_some() {
                "Listening for speech…"
            } else if !self.search.read(cx).as_str().trim().is_empty() {
                "No matching transcript entries."
            } else {
                "No transcript entries in this session."
            }))];
        }

        let members = self
            .current_campaign()
            .map(|campaign| campaign.channel_members.clone())
            .unwrap_or_default();
        let target = self.jump_target.take();
        let mut rows = Vec::new();
        let total = groups.iter().map(Vec::len).sum::<usize>();
        let mut displayed = 0;
        let mut day = None;
        for group in groups {
            let count = group.len();
            for (index, line) in group.iter().enumerate() {
                let date = store::day(line.time);
                if self.session.is_none() && day != Some(date) {
                    rows.push(
                        div()
                            .flex_none()
                            .mt_4()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(label(store::day_label(line.time)))
                            .child(div().flex_1().h(px(1.)).bg(color(BORDER))),
                    );
                }
                day = Some(date);
                if target == Some(line.id) {
                    self.transcript_scroll.scroll_to_top_of_item(rows.len());
                }
                let first = index == 0;
                let last = index + 1 == count;
                let id = line.id;
                let multi = self.selection.active();
                let speech = line.foundry.is_none();
                let body = if let Some(event) = &line.foundry {
                    self.foundry_card(line, event, cx)
                } else if multi {
                    div()
                        .p_3()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(label(format!(
                            "{}  ·  {}  ·  {}",
                            store::clock(line.time),
                            line.speaker,
                            line.actor.as_deref().unwrap_or("No actor")
                        )))
                        .child(div().whitespace_normal().child(line.text.clone()))
                } else {
                    self.transcript_row(line, cx)
                };
                rows.push(
                    div()
                        .when(multi && speech, |row| {
                            row.capture_any_mouse_down(cx.listener(
                                move |view, event, window, cx| {
                                    view.selection_press(id, event, window, cx)
                                },
                            ))
                        })
                        .flex_none()
                        .bg(color(PANEL))
                        .border_x_1()
                        .border_t_1()
                        .border_color(color(BORDER))
                        .when(self.selection.contains(id), |row| {
                            row.bg(color(SELECTED)).border_2().border_color(color(GREEN))
                        })
                        .when(first && !rows.is_empty(), |row| row.mt_4())
                        .when(!speech, |row| row.rounded_t_lg().border_color(color(FOUNDRY)))
                        .when(first && !multi && speech, |row| {
                            row.rounded_t_lg()
                                .child(self.speaker_header(line, &members, cx))
                        })
                        .when(last, |row| row.rounded_b_lg().border_b_1())
                        .child(body),
                );
                displayed += 1;
                if !multi && displayed < total {
                    rows.push(
                        div()
                            .flex_none()
                            .h(px(10.))
                            .relative()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .right_0()
                                    .top(px(4.))
                                    .h(px(1.))
                                    .bg(color(BORDER)),
                            )
                            .children(["left", "right"].into_iter().map(|side| {
                                div()
                                    .id(SharedString::from(format!("manual-{side}-{}", line.id)))
                                    .role(Role::Button)
                                    .aria_label("Add Manual Entry")
                                    .focusable()
                                    .tab_stop(true)
                                    .cursor_pointer()
                                    .w(px(24.))
                                    .h(px(10.))
                                    .rounded_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(gpui::rgba(0xffffff00))
                                    .hover(|style| {
                                        style.bg(gpui::rgba(0x47a46ad9)).text_color(rgb(0xffffff))
                                    })
                                    .focus_visible(|style| {
                                        style.bg(gpui::rgba(0x47a46ad9)).text_color(rgb(0xffffff))
                                    })
                                    .child("+")
                                    .on_click(cx.listener({
                                        let id = line.id;
                                        move |view, _, _, cx| {
                                            view.add_manual_entry(id, None, cx);
                                        }
                                    }))
                            })),
                    );
                }
            }
        }
        rows
    }

    fn speaker_header(&self, line: &Line, members: &[String], cx: &Context<Self>) -> Div {
        let id = line.id;
        div()
            .px_4()
            .pt_3()
            .child(
                button(
                    SharedString::from(format!("speaker-{id}")),
                    format!("{}  ⌄", line.speaker),
                )
                .text_color(color(GREEN))
                .on_click(
                    cx.listener(move |view, _, _, cx| view.toggle_menu(Menu::Speaker(id), cx)),
                ),
            )
            .when(self.menu == Some(Menu::Speaker(id)), |panel| {
                panel.child(
                    div()
                        .mt_2()
                        .bg(color(BACKGROUND))
                        .rounded_md()
                        .p_1()
                        .when(members.is_empty(), |menu| {
                            menu.child(label("Add channel members in Campaign Settings."))
                        })
                        .children(members.iter().cloned().map(|member| {
                            menu_item(SharedString::from(member.clone()), member.clone()).on_click(
                                cx.listener(move |view, _, _, cx| {
                                    view.change_turn(id, false, Some(member.clone()), cx)
                                }),
                            )
                        })),
                )
            })
    }

    fn content(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let scroll = div()
            .id(match self.page {
                Page::Actors => "actors-scroll",
                Page::Chapters => "chapters-scroll",
                _ => "transcript-scroll",
            })
            .flex_1()
            .overflow_y_scroll()
            .px_6()
            .py_5();
        let panel = match self.page {
            Page::Reference => self.reference_page(cx),
            Page::Transcript => {
                return scroll
                    .track_scroll(&self.transcript_scroll)
                    .flex()
                    .flex_col()
                    .children(self.transcript_rows(cx));
            }
            Page::Highlights => {
                let mut panel = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_xl().child("Highlights"));
                if let Some(data) = &self.transcript {
                    for (session, highlight) in &data.highlights {
                        let Some(line) = data.lines.iter().find(|line| {
                            line.id == highlight.line && !data.binned.contains(&line.id)
                        }) else {
                            continue;
                        };
                        let Some(quote) = highlight.excerpt(line) else {
                            continue;
                        };
                        let id = highlight.id;
                        let session = *session;
                        panel = panel.child(
                            card()
                                .p_4()
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .child(label(format!(
                                            "{} · {}",
                                            line.speaker,
                                            store::clock(line.time)
                                        )))
                                        .child(
                                            button(SharedString::from(id.to_string()), "Remove")
                                                .on_click(cx.listener(move |view, _, _, cx| {
                                                    if let Some(library) = view.library() {
                                                        view.result(
                                                            library.remove_highlight(session, id),
                                                            cx,
                                                        );
                                                        view.reload(cx);
                                                    }
                                                })),
                                        ),
                                )
                                .child(div().text_color(color(GREEN)).child(quote)),
                        );
                    }
                }
                panel
            }
            Page::Actors => self.actors_page(cx),
            Page::Chapters => self.chapters_page(cx),
            Page::Bin => {
                let session_rows = self
                    .bin
                    .iter()
                    .flat_map(|data| &data.sessions)
                    .map(|session| {
                        let id = session.id;
                        card()
                            .flex()
                            .items_center()
                            .justify_between()
                            .p_3()
                            .child(session.label())
                            .child(
                                button(SharedString::from(id.to_string()), "Restore session")
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.bin_session(id, false, cx)
                                    })),
                            )
                    });
                let entries = self
                    .transcript
                    .iter()
                    .flat_map(|data| {
                        data.lines
                            .iter()
                            .filter(|line| data.binned.contains(&line.id))
                    })
                    .map(|line| {
                        let id = line.id;
                        card()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .p_3()
                            .child(line.text.clone())
                            .child(
                                button(SharedString::from(id.to_string()), "Restore entry")
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.bin_entry(id, false, cx)
                                    })),
                            )
                    });
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_xl().child("Bin"))
                            .child(
                                button("empty-bin", "Empty")
                                    .text_color(color(DANGER))
                                    .on_click(cx.listener(|v, _, _, cx| v.empty_bin(false, cx))),
                            ),
                    )
                    .children(session_rows)
                    .children(entries)
            }
        };
        scroll.child(panel)
    }

    fn render_dialog(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let dialog = self.dialog.as_ref()?;
        let (heading, form, action) = match dialog {
            Dialog::Marker { line, title, scene, marker, .. } => (
                if marker.is_some() { "Edit marker" } else { "New marker" }.into(),
                self.marker_form(*line, title, *scene, cx),
                Some(button("save-marker", "Save").on_click(cx.listener(|v,_,_,cx| v.save_marker(cx)))),
            ),
            Dialog::Health { id, incidents } => (
                "Recording health".into(), self.health_report(*id, incidents, cx), None,
            ),
            Dialog::History { versions, .. } => (
                "Revision History".into(),self.history_form(versions,cx),None
            ),
            Dialog::EmptyBin => (
                "Empty this campaign’s bin?".into(),
                div().whitespace_normal().child(concat!(
                    "This permanently deletes binned sessions, their JSONL files and unshared recordings, ",
                    "and removes deleted entries from retained transcripts. Published lines and shared ",
                    "recordings for retained sessions remain. This cannot be undone."
                )),
                Some(button("confirm-empty","Permanently empty bin").on_click(cx.listener(|v,_,_,cx|v.empty_bin(true,cx))))
            ),
            Dialog::Foundry {url, copied, excluded, ..} => (
                "Register FoundryVTT".into(),
                self.foundry_form(url, *copied, excluded, cx),
                Some(button("apply-foundry", "Use registration").on_click(cx.listener(|v, _, _, cx| {
                    v.finish_foundry_dialog(true, cx);
                }))),
            ),
            Dialog::Campaign {
                foundry,
                existing,
                name,
                server,
                vault,
                member,
                members,
            } => {
                let form = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(label("Campaign name"))
                    .child(input("campaign-name", name, "Campaign name"))
                    .child(label("Discord server name"))
                    .child(input("server-name", server, "Discord server name"))
                    .child(label("Obsidian Vault"))
                    .child(input("vault-path", vault, "Optional absolute folder path · clear to disconnect"))
                    .child(label("Saving a blank vault creates campaign folders. Recording writes linked notes in Call Notes/Sessions and Player Notes/Sessions. Call Notes/References syncs to References. Whisper can use note names as hints.").whitespace_normal())
                    .child(foundry.configure(cx))
                    .child(label("Channel members"))
                    .children(members.iter().enumerate().map(|(index, (member, actor))| {
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(160.)).flex_none().child(member.clone()))
                            .child(
                                input(
                                    SharedString::from(format!("default-actor-{index}")),
                                    actor,
                                    "Default Actor",
                                )
                                .aria_label("Default Actor"),
                            )
                            .child(
                                button(SharedString::from(format!("remove-member-{index}")), "−")
                                    .aria_label("Remove channel member")
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        if let Some(Dialog::Campaign { members, .. }) =
                                            &mut v.dialog
                                        {
                                            members.remove(index);
                                        }
                                        cx.notify();
                                    })),
                            )
                    }))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(input("new-member", member, "Display name in Discord"))
                            .child(
                                button("add-member", "+")
                                    .aria_label("Add channel member")
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        if let Some(Dialog::Campaign {
                                            member, members, ..
                                        }) = &mut v.dialog
                                        {
                                            let name = member.read(cx).as_str().trim().to_owned();
                                            if !name.is_empty()
                                                && members.iter().all(|(member, _)| {
                                                    !member.eq_ignore_ascii_case(&name)
                                                })
                                            {
                                                members.push((name, field("", cx)));
                                                member
                                                    .update(cx, |field, cx| field.emplace("", cx));
                                            }
                                        }
                                        cx.notify();
                                    })),
                            ),
                    );
                (
                    if existing.is_some() {
                        "Campaign settings".into()
                    } else {
                        "New Campaign".into()
                    },
                    form,
                    Some(
                        button("save-campaign", "Save campaign")
                            .on_click(cx.listener(|v, _, _, cx| v.save_campaign(cx))),
                    ),
                )
            }
            Dialog::Edit {
                text,
                speaker,
                actor,
                recovered_offset,
                ..
            } => {
                let speakers = self
                    .current_campaign()
                    .map(|c| c.channel_members.as_slice())
                    .unwrap_or_default();
                let actors = self.actor_choices();
                let form = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                button("edit-speaker", format!("Speaker · {speaker}  ⌄")).on_click(
                                    cx.listener(|v, _, _, cx| v.toggle_menu(Menu::EditSpeaker, cx)),
                                ),
                            )
                            .child(
                                button(
                                    "edit-actor",
                                    format!("Actor · {}  ⌄", actor.as_deref().unwrap_or("None")),
                                )
                                .on_click(
                                    cx.listener(|v, _, _, cx| v.toggle_menu(Menu::EditActor, cx)),
                                ),
                            ),
                    )
                    .when(self.menu == Some(Menu::EditSpeaker), |form| {
                        form.child(
                            card()
                                .p_1()
                                .when(speakers.is_empty(), |list| {
                                    list.child(label("Add channel members in Campaign Settings."))
                                })
                                .children(speakers.iter().cloned().map(|name| {
                                    menu_item(SharedString::from(name.clone()), name.clone())
                                        .on_click(cx.listener(move |v, _, _, cx| {
                                            if let Some(Dialog::Edit { speaker, .. }) =
                                                &mut v.dialog
                                            {
                                                *speaker = name.clone();
                                            }
                                            v.menu = None;
                                            cx.notify();
                                        }))
                                })),
                        )
                    })
                    .when(self.menu == Some(Menu::EditActor), |form| {
                        form.child(
                            card().p_1().children(
                                std::iter::once(None)
                                    .chain(actors.iter().cloned().map(Some))
                                    .map(|name| {
                                        let label =
                                            name.clone().unwrap_or_else(|| "No actor".into());
                                        menu_item(SharedString::from(label.clone()), label)
                                            .on_click(cx.listener(move |v, _, _, cx| {
                                                if let Some(Dialog::Edit { actor, .. }) =
                                                    &mut v.dialog
                                                {
                                                    *actor = name.clone();
                                                }
                                                v.menu = None;
                                                cx.notify();
                                            }))
                                    }),
                            ),
                        )
                    })
                    .child(
                        text_area("edit-transcription")
                            .state(text.downgrade())
                            .key_context("TranscriptEdit")
                            .min_h(px(160.))
                            .w_full()
                            .rounded_md()
                            .p_3()
                            .bg(color(BACKGROUND))
                            .border_1()
                            .border_color(color(BORDER))
                            .caret_color(gpui::rgb_to_hsla(color(GREEN)))
                            .caret_blink_interval_500ms()
                            .whitespace_normal(),
                    )
                    .child(label(if self.settings.shift_submits {
                        "Shift+Enter submits · Enter adds a newline"
                    } else {
                        "Enter submits · Shift+Enter adds a newline"
                    }))
                    .on_action(cx.listener(|v, _: &super::EditorEnter, window, cx| {
                        v.editor_key(false, window, cx)
                    }))
                    .on_action(cx.listener(|v, _: &super::EditorShiftEnter, window, cx| {
                        v.editor_key(true, window, cx)
                    }));
                (
                    if recovered_offset.is_some() {
                        "Review recovered speech"
                    } else {
                        "Edit transcript entry"
                    }
                    .into(),
                    form,
                    Some(
                        button(
                            "submit-edit",
                            if recovered_offset.is_some() {
                                "Add Entry"
                            } else {
                                "Done"
                            },
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.submit_edit(cx))),
                    ),
                )
            }
            Dialog::Settings {
                root,
                model,
                ignored,
                forward,
                assistant_model,
                mcp_port,
                backward,
                draft,
            } => {
                let form = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(self.device_picker(true, draft, cx))
                    .child(self.device_picker(false, draft, cx))
                    .when_some(self.device_error.clone(), |form,error| form.child(label(error).text_color(color(DANGER))))
                    .child(label("Transcripts folder"))
                    .child(input("transcript-path", root, "Transcripts folder"))
                    .child(label("Whisper model file"))
                    .child(input("model-path", model, "Path to a Whisper .bin model"))
                    .child(label("Whisper acceleration"))
                    .child(div().flex().flex_wrap().gap_2().children(
                        media::ACCELERATORS.iter().copied().map(|choice| {
                            button(choice, choice)
                                .when(draft.acceleration == choice, |button| {
                                    button.text_color(color(GREEN)).bg(color(BORDER))
                                })
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                        draft.acceleration = choice.into();
                                    }
                                    cx.notify();
                                }))
                        }),
                    ))
                    .child(label("Recording format"))
                    .child(div().flex().flex_wrap().gap_2().children(
                        media::CODECS.iter().copied().map(|choice| {
                            button(choice, choice.to_uppercase())
                                .when(draft.codec == choice, |button| {
                                    button.text_color(color(GREEN)).bg(color(BORDER))
                                })
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                        draft.codec = choice.into();
                                    }
                                    cx.notify();
                                }))
                        }),
                    ))
                    .child(label("Playback skip seconds"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(label("Forward"))
                            .child(input("playback-forward", forward, "30"))
                            .child(label("Back"))
                            .child(input("playback-backward", backward, "10")),
                    )
                    .child(
                        button(
                            "submit-key",
                            if draft.shift_submits {
                                "Submit with Shift+Enter"
                            } else {
                                "Submit with Enter"
                            },
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                draft.shift_submits = !draft.shift_submits;
                            }
                            cx.notify();
                        })),
                    )
                    .child(label("Ignored Discord members"))
                    .children(draft.ignored.iter().enumerate().map(|(index, name)| {
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(name.clone())
                            .child(
                                button(SharedString::from(format!("remove-ignored-{index}")), "−")
                                    .aria_label("Stop ignoring this member")
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog
                                        {
                                            draft.ignored.remove(index);
                                        }
                                        cx.notify();
                                    })),
                            )
                    }))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(input("ignored-name", ignored, "Display name in Discord"))
                            .child(
                                button("add-ignored", "+")
                                    .aria_label("Ignore this Discord member")
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        if let Some(Dialog::Settings { draft, ignored, .. }) =
                                            &mut v.dialog
                                        {
                                            let name = ignored.read(cx).as_str().trim().to_owned();
                                            if !name.is_empty()
                                                && draft
                                                    .ignored
                                                    .iter()
                                                    .all(|other| !other.eq_ignore_ascii_case(&name))
                                            {
                                                draft.ignored.push(name);
                                            }
                                            ignored.update(cx, |field, cx| field.emplace("", cx));
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        button(
                            "skip-unidentified",
                            if draft.skip_unidentified {
                                "✓ Skip unidentified Discord audio when filtering"
                            } else {
                                "Skip unidentified Discord audio when filtering"
                            },
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                draft.skip_unidentified = !draft.skip_unidentified;
                            }
                            cx.notify();
                        })),
                    )
                    .child(self.assistant_settings(draft,assistant_model,mcp_port,cx))
                    .child(label("Campaign settings"))
                    .children(self.campaigns.iter().map(|campaign| {
                        let id = campaign.id;
                        menu_item(SharedString::from(id.to_string()), campaign.name.clone())
                            .on_click(cx.listener(move |v, _, window, cx| {
                                v.campaign_dialog(Some(id), window, cx)
                            }))
                    }));
                (
                    "Settings".into(),
                    form,
                    Some(
                        button("save-settings", "Save changes")
                            .on_click(cx.listener(|v, _, _, cx| v.save_settings(cx))),
                    ),
                )
            }
            Dialog::Merge { name, ids, audio } => {
                let form = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(label("Session name"))
                    .child(input("merge-name", name, "Name for the merged session"))
                    .children(self.transcript.iter().flat_map(|data| &data.sessions).map(
                        |session| {
                            let id = session.id;
                            menu_item(
                                SharedString::from(id.to_string()),
                                format!(
                                    "{}  {}",
                                    if ids.contains(&id) { "☑" } else { "☐" },
                                    session.label()
                                ),
                            )
                            .on_click(cx.listener(
                                move |v, _, _, cx| {
                                    if let Some(Dialog::Merge { ids, .. }) = &mut v.dialog {
                                        if !ids.remove(&id) {
                                            ids.insert(id);
                                        }
                                    }
                                    cx.notify();
                                },
                            ))
                        },
                    ))
                    .child(
                        button(
                            "merge-audio",
                            if *audio {
                                "☑  Merge audio recordings"
                            } else {
                                "☐  Merge audio recordings"
                            },
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(Dialog::Merge { audio, .. }) = &mut v.dialog {
                                *audio = !*audio;
                            }
                            cx.notify();
                        })),
                    );
                (
                    "Merge sessions".into(),
                    form,
                    Some(
                        button("commit-merge", "Merge")
                            .on_click(cx.listener(|v, _, _, cx| v.merge_selected(cx))),
                    ),
                )
            }
            Dialog::Reference { title, body } => (
                title.clone(),
                div().whitespace_normal().child(body.clone()),
                None,
            ),
            Dialog::RenameSession { name, .. } => (
                "Rename session".into(),
                div()
                    .child(input("session-title", name, "Session name"))
                    .child(label("Leave empty to restore the original label.")),
                Some(
                    button("save-session-name", "Save")
                        .on_click(cx.listener(|view, _, _, cx| view.rename_session(cx))),
                ),
            ),
            Dialog::RenameReference { title, .. } => (
                "Rename reference".into(),
                div().child(input("reference-title", title, "Document name")),
                Some(
                    button("save-reference-name", "Save")
                        .on_click(cx.listener(|view, _, _, cx| view.rename_reference(cx))),
                ),
            ),
        };
        Some(
            div()
                .id("modal-backdrop")
                .absolute()
                .inset_0()
                .bg(gpui::rgba(0x000000aa))
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .occlude()
                .child(
                    card()
                        .id("dialog")
                        .w(px(620.))
                        .max_w_full()
                        .max_h_full()
                        .overflow_y_scroll()
                        .p_5()
                        .flex()
                        .flex_col()
                        .gap_4()
                        .shadow_lg()
                        .child(
                            div()
                                .text_xl()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(heading),
                        )
                        .child(form)
                        .when_some(self.error.clone(), |dialog, error| {
                            dialog.child(label(error).text_color(color(DANGER)))
                        })
                        .child(
                            div()
                                .flex()
                                .justify_end()
                                .gap_2()
                                .child(
                                    button(
                                        "close-dialog",
                                        if action.is_some() { "Cancel" } else { "Close" },
                                    )
                                    .on_click(cx.listener(
                                        |v, _, _, cx| {
                                            if v.finish_foundry_dialog(false, cx) { return; }
                                            v.dialog = None;
                                            v.menu = None;
                                            v.error = None;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .when_some(action, |row, button| {
                                    row.child(
                                        button
                                            .bg(color(GREEN))
                                            .text_color(color(BACKGROUND))
                                            .hover(|style| style.bg(color(ACCENT_HOVER))),
                                    )
                                }),
                        ),
                )
                .into_any_element(),
        )
    }

    fn editor_key(&mut self, shift: bool, window: &mut Window, cx: &mut Context<Self>) {
        if shift == self.settings.shift_submits {
            self.submit_edit(cx);
        } else if let Some(Dialog::Edit { text, .. }) = &self.dialog {
            text.update(cx, |text, cx| {
                text.replace_text_in_range(None, "\n", window, cx)
            });
        }
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        if let Some(live) = &mut self.live { live.disconnect_foundry(); }
        if let Some(mut player) = self.player.take() {
            let _ = player.kill();
            let _ = player.wait();
        }
    }
}

impl Render for Desktop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        theme::apply(self.settings.light_mode);
        let content = self.content(cx);
        let sharing = match self.capture {
            CaptureState::Sharing(source) => format!("Sharing {}", source.label().to_lowercase()),
            CaptureState::Choosing => "Choose a source in the system picker".into(),
            CaptureState::Stopping => "Ending share…".into(),
            CaptureState::Ready => "Screen sharing off".into(),
        };
        div()
            .id("app")
            .capture_any_mouse_down(cx.listener(|v, _, _, _| {
                v.hold = None;
                v.gain_drag = None;
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, _, _, _| {
                    v.hold = None;
                    v.gain_drag = None;
                }),
            )
            .capture_any_mouse_up(cx.listener(|v, event: &gpui::MouseUpEvent, _, _| {
                if event.button == MouseButton::Left {
                    v.hold = None;
                    v.gain_drag = None;
                }
            }))
            .on_mouse_move(cx.listener(|v, event: &gpui::MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    v.set_gain(event.position.x, cx);
                } else {
                    v.gain_drag = None;
                }
                if let Some((origin, _)) = &v.hold {
                    if event.pressed_button != Some(MouseButton::Left)
                        || (event.position.x - origin.x).abs() > px(5.)
                        || (event.position.y - origin.y).abs() > px(5.)
                    {
                        v.hold = None;
                    }
                }
            }))
            .track_focus(&self.focus)
            .key_context("CallNotes")
            .on_action(cx.listener(|view, _: &super::OpenSettings, _, cx| view.open_settings(cx)))
            .on_action(|_: &super::NextControl, window, cx| window.focus_next(cx))
            .on_action(|_: &super::PreviousControl, window, cx| window.focus_prev(cx))
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    if view.finish_foundry_dialog(false, cx) {
                        cx.stop_propagation();
                        return;
                    }
                    if view.dialog.is_none() && view.review_queue.is_some() {
                        view.close_review(cx);
                        cx.stop_propagation();
                        return;
                    }
                    if view.dialog.is_none() && view.menu.is_none() {
                        view.selection = Default::default();
                    }
                    view.menu = None;
                    view.dialog = None;
                    view.highlight_menu = None;
                    cx.notify();
                    return;
                }
                if view.dialog.is_some()
                    || view.menu.is_some()
                    || (view.playback.is_none()
                        && view.review_queue.is_none()
                        && !view.selection.active())
                    || view
                        .review_queue
                        .as_ref()
                        .and_then(|q| q.review_prompt.as_ref())
                        .is_some_and(|prompt| prompt.read(cx).focus_handle(cx).is_focused(window))
                    || view.search.read(cx).focus_handle(cx).is_focused(window)
                    || view.actor.read(cx).focus_handle(cx).is_focused(window)
                    || view
                        .actor_group
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                    || view
                        .assistant
                        .prompt
                        .read(cx)
                        .focus_handle(cx)
                        .is_focused(window)
                {
                    return;
                }
                let modifiers = event.keystroke.modifiers;
                if modifiers.control || modifiers.alt || modifiers.platform || modifiers.function {
                    return;
                }
                match (event.keystroke.key.as_str(), modifiers.shift) {
                    ("space", false) => {
                        if !event.is_held && view.playback.is_some() {
                            view.toggle_playback(cx);
                        }
                    }
                    ("left", false) | ("right", false) => {
                        if let Some(audio) = &view.playback {
                            let delta = if event.keystroke.key == "left" {
                                -(view.settings.playback_backward as f64)
                            } else {
                                view.settings.playback_forward as f64
                            };
                            view.seek_playback_at(audio.waypoint() + delta, cx);
                        }
                    }
                    ("left" | "up", true) if view.selection.active() => {
                        view.extend_selection(-1, cx)
                    }
                    ("right" | "down", true) if view.selection.active() => {
                        view.extend_selection(1, cx)
                    }
                    ("left" | "up", true) => view.step_playback(-1, cx),
                    ("right" | "down", true) => view.step_playback(1, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .relative()
            .size_full()
            .flex()
            .bg(color(BACKGROUND))
            .text_color(color(TEXT))
            .child(if self.assistant.open {
                self.assistant_panel(cx)
            } else {
                self.sidebar(cx)
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(self.toolbar(cx))
                    .when_some(self.device_prompt(), |view, warning| {
                        view.child(
                            div()
                                .px_6()
                                .py_2()
                                .flex()
                                .gap_2()
                                .items_center()
                                .child(
                                    label(warning)
                                        .whitespace_normal()
                                        .flex_1()
                                        .text_color(color(DANGER)),
                                )
                                .child(
                                    button("change-device", "Change audio device")
                                        .on_click(cx.listener(|v, _, _, cx| v.open_settings(cx))),
                                ),
                        )
                    })
                    .children(
                        (self.page == Page::Transcript)
                            .then(|| self.recording_controls(cx))
                            .flatten(),
                    )
                    .when(
                        self.selection.active() && self.page == Page::Transcript,
                        |view| view.child(self.selection_toolbar(cx)),
                    )
                    .when(
                        self.recovered_speech.is_some() && self.page == Page::Transcript,
                        |view| {
                            view.child(
                                div().px_6().py_2().child(
                                    button("review-recovered-speech", "Review recovered speech")
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            let Some((id, draft)) = &view.recovered_speech else {
                                                return;
                                            };
                                            let text = field(draft.text.clone(), cx);
                                            window.focus(&text.read(cx).focus_handle(cx), cx);
                                            view.dialog = Some(Dialog::Edit {
                                                id: *id,
                                                text,
                                                speaker: "Discord speaker".into(),
                                                actor: None,
                                                recovered_offset: Some(draft.offset_after_entry),
                                            });
                                            view.menu = None;
                                            cx.notify();
                                        })),
                                ),
                            )
                        },
                    )
                    .when_some(self.error.as_ref(), |view, error| {
                        view.child(
                            div()
                                .px_6()
                                .py_2()
                                .text_sm()
                                .text_color(color(DANGER))
                                .child(error.clone()),
                        )
                    })
                    .child(content)
                    .when_some(self.live.as_ref().and_then(|live| live.foundry.diagnostic()), |view, message| {
                        view.child(message)
                    })
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_2()
                            .items_center()
                            .flex_wrap()
                            .px_6()
                            .py_3()
                            .border_t_1()
                            .border_color(color(BORDER))
                            .child(label(format!(
                                "{sharing} · {}",
                                if self
                                    .live
                                    .as_ref()
                                    .is_some_and(|live| live.control.paused && !live.stopping)
                                {
                                    "Paused"
                                } else {
                                    &self.status
                                }
                            )))
                            .when_some(self.foundry_button(cx), |row, button| row.child(button))
                            .when_some(self.live.as_ref().filter(|_| self.health_count > 0), |status, live| {
                                let id = live.id;
                                status.child(button("live-health", format!("Capture alerts · {}", self.health_count))
                                    .text_color(color(DANGER))
                                    .on_click(cx.listener(move |v, _, _, cx| v.open_health(id, cx))))
                            })
                            .when(self.live.is_some(), |status| {
                                status.child(label(match self.mic_voice {
                                    None => "Microphone · Waiting",
                                    Some(true) => "Microphone · Voice detected",
                                    Some(false) => "Microphone · Quiet",
                                }))
                            })
                            .child(label(if self.active_names.is_empty() {
                                "Discord activity · Quiet".into()
                            } else {
                                format!("Discord activity · {}", self.active_names.join(", "))
                            })),
                    ),
            )
            .when_some(self.render_review(cx), |window, modal| window.child(modal))
            .when_some(self.render_dialog(cx), |window, modal| window.child(modal))
    }
}
