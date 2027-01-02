mod about;
mod actors;
mod assistant;
mod banner;
mod batch;
mod recovery;
use banner::Banner;
mod bin;
mod campaign_settings;
mod chapters;
mod comparison;
mod confidence;
mod connected;
mod demo;
mod devices;
mod exchange;
mod exports;
mod find;
mod foundry;
#[cfg(pwq_frame_bench)]
pub(crate) mod frame_bench;
mod health;
#[cfg(pwq_knowledge_capture)]
mod knowledge_capture;
mod learning;
mod magic;
pub(crate) use magic::init_motion;
mod library;
pub(crate) use library::{portable_views, recover_documents};
mod models;
mod navigation;
mod palette;
#[cfg(target_os = "macos")]
mod permissions;
mod pickers;
mod playback;
mod quick;
mod recording_import;
mod references;
mod refresh;
mod rename;
mod replace;
mod review_scan;
mod revisions;
mod room;
mod selection;
mod server;
mod shell;
mod sound_check;
mod speaker_identities;
mod speaker_tracks;
mod world;
use shell::Workspace;
mod settings;
mod shortcuts;
mod waveform;
use settings::{
    PathTarget, SettingsPage, action_button, option_switch, setting_group, setting_row,
};
mod statistics;
mod storage;
mod templates;
mod timeline;
mod titlebar;
mod updates;
pub(crate) use titlebar::TRAFFIC_LIGHT_Y;
mod vault;
use crate::i18n::{self, tr};
use crate::platform::{Capture, CaptureSource};
use crate::{
    media::{self, Activity, Recording},
    merge, reference_files,
    store::{self, Feed, Library, Line, Settings, Transcript},
    visual,
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, EntityInputHandler, FocusHandle, Focusable,
    KeyDownEvent, MouseButton, MouseDownEvent, PathPromptOptions, Render, Role, SharedString,
    Stateful, Subscription, Task, Window, div, prelude::*, px, rgb,
};
use quill_core::references::{Citation, Evidence, Library as ReferenceLibrary};
use quill_core::review::{self, Finding};
use quill_core::rewhisper::{CONTEXT_SECONDS, Clip, ContextLine, GapDraft};
use quill_core::{
    StorageResult, archive,
    campaigns::{self, Campaign},
};
mod fields;
mod highlights;
use fields::{Field, TextChanged, field, field_view, input};
use serde_json::json;
use std::{
    cell::Cell,
    collections::{BTreeMap, BTreeSet},
    io,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, oneshot},
};
use uuid::Uuid;

mod tags;
mod theme;
mod vision;
use theme::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Transcript,
    Highlights,
    Reference,
    Actors,
    Curate,
    Bin,
}

#[derive(Clone, PartialEq, Eq)]
enum Menu {
    DevicePages(quill_design::plugins::Slot),
    KnowledgeStatus,
    KnowledgeGroup,
    KnowledgeOrder,
    KnowledgeProvider(bool),
    Account,
    NewNoteAudience,
    ServerDestination,
    Seat(usize),
    RoomInput,
    NoteColour(Uuid, Uuid),
    HighlightSort,
    Language,
    Campaigns,
    EditCampaign,
    Codec,
    Acceleration,
    WhisperModel(PathTarget),
    SubmitKey,
    Sessions,
    SavedSearches,
    Sources,
    Quick(Uuid),
    ImportTrack(usize),
    TranscriptActions,
    Export,
    OpenBrowser,
    ExportLan,
    ExportFile,
    ExportSubtitle,
    ExportAudio,
    ExportSpeakerTrack,
    Listen,
    Provider,
    AssistantModel,
    BatchSpeaker,
    BatchActor,
    GmActor(Uuid),
    InputDevice,
    OutputDevice,
    Speaker(Uuid),
    Actor(Uuid),
    ActorGroup(String),
    FoundryCast,
    EditSpeaker,
    EditActor,
    EditTag,
    LineTag(Uuid),
    VisionProfile,
    ReviewFilter,
    ReviewOrder,
    Word(confidence::Target),
}

enum Dialog {
    Plugins {
        removing: Option<String>,
        editor: Option<Box<server::DeviceEditor>>,
    },
    SignIn,
    SignOut(Option<Box<Dialog>>),
    Personal(Box<server::Personal>),
    Developer(Box<server::Developer>),
    PreparingCopy(Uuid),
    EditorConsent(exports::EditorConsent),
    FileConsent(Box<exports::FileConsent>),
    MutedCopy(Arc<exports::MutePreview>),
    ShareCopy(Box<exports::Preview>),
    InspectRecording(Uuid),
    ImportRecording(Box<recording_import::Draft>),
    Room(Box<room::Editor>),
    SoundCheck(Box<sound_check::Panel>),
    Templates {
        campaign: Uuid,
        name: Field,
        remove: Option<String>,
    },
    Obsidian(chapters::Popup),
    Shortcuts(shortcuts::Guide),
    Replace(Box<replace::Form>),
    Marker {
        session: Uuid,
        line: Uuid,
        marker: Option<Uuid>,
        title: Field,
        scene: bool,
    },
    Statistics(Box<statistics::View>),
    Storage(Box<storage::View>),
    Corrections(Vec<exchange::Review>),
    Quick {
        folder: PathBuf,
        session: Uuid,
        points: Vec<quick::Point>,
        sharing: quick::Sharing,
    },
    Health {
        id: Uuid,
        incidents: Vec<quill_core::health::Incident>,
    },
    History {
        id: Uuid,
        versions: Vec<quill_core::revisions::Version>,
    },
    EmptyBin(bin::Confirmation),
    SpeakerCopy(Arc<speaker_tracks::Copy>),
    SpeakerIdentities(speaker_identities::Editor),
    BinSession {
        campaign: Uuid,
        session: Uuid,
        name: String,
    },
    UpdateNames(rename::Plan),
    RenameActor {
        campaign: Uuid,
        original: String,
        name: Field,
    },
    NewActorGroup {
        name: Field,
    },
    Foundry {
        preset: Option<Box<foundry::Preset>>,
        parent: Box<Dialog>,
        url: Field,
        secret: String,
        excluded: BTreeSet<String>,
        copied: bool,
    },
    Campaign {
        section: campaign_settings::Section,
        parent: Option<Box<Dialog>>,
        foundry: foundry::Registration,
        learning: Option<learning::Draft>,
        existing: Option<Uuid>,
        name: Field,
        server: Field,
        vault: Field,
        member: Field,
        members: Vec<rename::Member>,
        next_guests: Field,
        guests: Vec<String>,
        gm: Option<String>,
    },
    Edit {
        id: Uuid,
        source: String,
        text: Field,
        speaker: String,
        actor: Option<String>,
        tag: String,
        target: EditTarget,
    },
    About(about::About),
    Settings {
        template: Option<templates::Editor>,
        page: SettingsPage,
        recorder: shortcuts::Recorder,
        root: Field,
        model: models::ModelChoice,
        review_model: models::ModelChoice,
        ignored: Field,
        forward: Field,
        assistant_model: Field,
        local_ports: BTreeMap<String, Field>,
        mcp_port: Field,
        _port_changes: Vec<Subscription>,
        backward: Field,
        custom_fields: Box<theme::ColourFields>,
        draft: Box<Settings>,
    },
    Merge {
        name: Field,
        ids: BTreeSet<Uuid>,
        audio: bool,
    },
    RenameSession {
        id: Uuid,
        name: Field,
    },
    HighlightNote {
        campaign: Uuid,
        session: Uuid,
        original: Box<store::Highlight>,
        local_only: bool,
        text: Field,
        shared: Option<Field>,
        quote: String,
    },
    RenameReference {
        document: Uuid,
        title: Field,
    },
}

struct ActiveRecording {
    guests: Vec<String>,
    roles: media::deferred::Roles,
    global_keys: Option<Task<()>>,
    mode: store::TranscriptionMode,
    gm_actor: Option<actors::GmActor>,
    table_input: Option<String>,
    control: Recording,
    foundry: foundry::Link,
    id: Uuid,
    library: Library,
    timer: shell::Timer,
    started: bool,
    stopping: bool,
}

struct Playback {
    wave: waveform::Waveform,
    separated: bool,
    speakers: speaker_tracks::Tracks,
    session: Uuid,
    path: PathBuf,
    duration: f64,
    position: f64,
    started: Option<(Instant, media::Speed)>,
}

struct ReviewQueue {
    id: Uuid,
    session: Option<Uuid>,
    findings: Vec<Finding>,
    hidden: Vec<Finding>,
    filter: Option<review::Issue>,
    order: review_scan::Order,
    remaining: u64,
    review_prompt: Option<Field>,
    submitted: bool,
    selected: Option<Uuid>,
    loading: bool,
}

// Only a speaker change goes back to the start of a turn.
#[derive(Clone, Copy)]
enum TurnEdit<'a> {
    Speaker(&'a str),
    Actor(Option<&'a str>),
    Tag(&'static str),
}

#[derive(Clone, Copy)]
enum EditTarget {
    Entry,
    Recovered(f64),
    Suggestion { gap: bool },
    ConfirmGap,
}

#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct EntryContent {
    tag: String,
    speaker: String,
    actor: Option<String>,
    text: String,
}

impl EntryContent {
    fn for_line(line: &Line, text: String) -> Self {
        Self {
            speaker: line.speaker.clone(),
            actor: line.actor.clone(),
            tag: line.tag.clone(),
            text,
        }
    }

    fn recovered(text: String) -> Self {
        Self {
            speaker: "Discord speaker".into(),
            actor: None,
            tag: quill_core::classification::unclassified(),
            text,
        }
    }

    fn patch(&self, line: &Line) -> serde_json::Value {
        let mut patch = json!({});
        if self.text != line.text {
            patch["text"] = json!(self.text);
        }
        if self.speaker != line.speaker {
            patch["speaker"] = json!(self.speaker);
        }
        if self.tag != line.tag {
            patch["tag"] = json!(self.tag);
        }
        if self.actor != line.actor {
            patch["actor"] = json!(self.actor);
        }
        patch
    }
}

impl Playback {
    fn waypoint(&self) -> f64 {
        self.waypoint_at(Instant::now())
    }

    fn waypoint_at(&self, now: Instant) -> f64 {
        let elapsed = self.started.map_or(0., |(started, speed)| {
            now.duration_since(started).as_secs_f64() * speed.multiplier()
        });
        (self.position + elapsed).min(self.duration)
    }
}

enum CaptureState {
    Ready,
    Choosing,
    Sharing(CaptureSource),
    Stopping,
}

pub struct Desktop {
    demo: Option<demo::Visit>,
    demo_host: Option<gpui::WeakEntity<Self>>,
    updates: updates::Status,
    saved_servers: server::Servers,
    runtime: Handle,
    focus: FocusHandle,
    magic: magic::Magic,
    dialog_scope: navigation::FocusScope,
    review_scope: navigation::FocusScope,
    focus_layer: (bool, bool),
    next_guests: BTreeMap<Uuid, Vec<String>>,
    template: Option<templates::Active>,
    settings: Settings,
    web_share: Option<exports::WebShare>,
    connected: connected::Devices,
    server: server::Panel,
    assistant: assistant::Panel,
    chapters: chapters::Chapters,
    campaigns: Vec<Campaign>,
    active: Option<Uuid>,
    session: Option<Uuid>,
    transcript: Option<Transcript>,
    archive_load: Option<Uuid>,
    resume_session: Option<(Uuid, Uuid)>,
    archive_preview: Vec<Line>,
    bin: bin::State,
    references: ReferenceLibrary,
    vault_scan: vault::Monitor,
    highlight_view: highlights::View,
    expanded_references: BTreeSet<Uuid>,
    reference_reader: references::Reader,
    importing_references: bool,
    // Shared by ZIP restore and recording import during campaign writes.
    importing_zip: bool,
    plugins: server::DevicePlugins,
    workspace: Workspace,
    nav: shell::Navigation,
    campaign_search: Option<library::CampaignSearch>,
    world: world::World,
    materials: library::Materials,
    knowledge_width: f32,
    page: Page,
    inspector: Page,
    search: Field,
    find: find::Find,
    timeline: timeline::Timeline,
    insert_hover: Option<Uuid>,
    tag_hover: Option<(Uuid, &'static str)>,
    block_keys: shortcuts::BlockKeys,
    transcript_scroll: gpui::ListState,
    jump_target: Option<Uuid>,
    find_result: Option<Uuid>,
    confidence: confidence::Cache,
    revision_stack: revisions::Stack,
    follow_live: bool,
    selection: selection::Selection,
    hold: Option<(gpui::Point<gpui::Pixels>, Task<()>)>,
    review_queue: Option<ReviewQueue>,
    review_scroll: gpui::ListState,
    actor: Field,
    cast: Option<quill_core::actors::State>,
    collapsed_actor_sections: BTreeSet<actors::ActorSection>,
    passages: BTreeMap<Uuid, (Field, Vec<(Citation, Evidence)>)>,
    highlight_menu: Option<(Uuid, std::ops::Range<usize>)>,
    menu: Option<pickers::Picker>,
    dialog: Option<Dialog>,
    sources: Vec<CaptureSource>,
    #[cfg(target_os = "macos")]
    permissions: permissions::Access,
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
    feeds: BTreeSet<(PathBuf, Uuid)>,
    deferred_feeds: BTreeMap<(PathBuf, Uuid), f64>,
    publishing_feeds: bool,
    feed_scans: BTreeSet<PathBuf>,
    player: Option<media::Player>,
    mixer: media::Mixer,
    gain_focus: [FocusHandle; 2],
    gain_drag: Option<(usize, gpui::Bounds<gpui::Pixels>)>,
    playback: Option<Playback>,
    playback_speed: media::Speed,
    status: String,
    error: Option<String>,
    notice: Option<(String, Instant)>,
    dismissed_device: Option<String>,
    emptying_bin: bool,
    closing: bool,
    merging: bool,
    rewhispering: Option<Uuid>,
    batch: batch::Batch,
    recovered_speech: Option<(Uuid, GapDraft)>,
    _search: Subscription,
    _clock: Task<()>,
}

fn controls() -> quill_ui::Controls {
    quill_ui::Controls::new(theme::active(), f32::from(ui_px(1.)))
}

fn control(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    controls().control(id)
}

fn button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    controls().button(id, label)
}

fn glyph(path: &'static str, size: f32, tint: Tint) -> gpui::Svg {
    gpui::svg()
        .path(path)
        .flex_none()
        .size(px(size))
        .text_color(color(tint))
}

fn picker_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    controls().picker_button(id, label)
}

fn speaker_button(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    control(id)
        .flex()
        .items_center()
        .gap_1()
        .child(glyph("chevron-down.svg", 13., ACCENT))
        .child(div().min_w_0().truncate().child(label.into()))
}

fn checkbox(
    id: impl Into<gpui::ElementId>,
    name: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    controls().checkbox(id, name, selected)
}

fn named_tool(id: impl Into<gpui::ElementId>, tool: quill_design::tools::Tool) -> Stateful<Div> {
    let (label, glyph) = tool.presentation();
    tool_button(id, glyph.path(), tr(label))
}

fn visibility_button(id: impl Into<gpui::ElementId>, visible: bool) -> Stateful<Div> {
    named_tool(id, quill_design::tools::Tool::Visibility(visible))
}

fn icon_button(
    id: impl Into<gpui::ElementId>,
    icon: &'static str,
    description: impl Into<SharedString>,
) -> Stateful<Div> {
    let palette = theme::active();
    let tint = if icon == "play.svg" {
        palette.accent
    } else {
        palette.muted
    };
    controls().tinted_icon_button(id, description, icon, tint)
}

fn tool_button(
    id: impl Into<gpui::ElementId>,
    icon: &'static str,
    description: impl Into<SharedString>,
) -> Stateful<Div> {
    let description = description.into();
    icon_button(id, icon, description.clone())
        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(description.to_string())).into())
}

fn refresh_button(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    named_tool(id, quill_design::tools::Tool::Refresh)
}

fn menu_item(id: impl Into<gpui::ElementId>, label: impl Into<SharedString>) -> Stateful<Div> {
    controls().menu_item(id, label)
}

// Some palettes use the same colour for both parts of the logo.
fn reference_fill() -> gpui::Rgba {
    let die = u32::from(color(DIE)) >> 8;
    let quill = u32::from(color(QUILL)) >> 8;
    if palette::contrast(die, quill) >= 4.5 {
        color(QUILL)
    } else {
        color(QUILL).alpha(0.16)
    }
}

fn collapse_button(id: &'static str, collapsed: bool) -> Stateful<Div> {
    if collapsed {
        tool_button(id, "expand-vertical.svg", tr("Expand All"))
    } else {
        tool_button(id, "collapse-vertical.svg", tr("Collapse All"))
    }
}

fn heading_style() -> Div {
    controls().heading_style()
}

fn heading(title: impl Into<SharedString>) -> Div {
    heading_style().child(
        div()
            .id("panel-heading")
            .role(Role::Heading)
            .aria_level(2)
            .child(title.into()),
    )
}

fn label(text: impl Into<SharedString>) -> Div {
    controls().caption(text)
}

fn card() -> Div {
    div()
        .bg(color(PANEL))
        .border_1()
        .border_color(color(BORDER))
        .rounded_lg()
}

struct ReferenceTooltip(String);
impl Render for ReferenceTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        card()
            .max_w(px(320.))
            .px_2()
            .py_1()
            .text_size(ui_px(12.))
            .line_height(ui_px(16.))
            .text_color(color(TEXT))
            .child(self.0.clone())
    }
}

impl Desktop {
    pub fn new(runtime: Handle, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        #[cfg(pwq_knowledge_capture)]
        if cfg!(pwq_knowledge_capture) {
            return knowledge_capture::desktop(runtime, _window, cx);
        }
        let (settings, error) = match Settings::load() {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error.to_string())),
        };
        Self::with_settings(runtime, _window, cx, settings, error)
    }

    fn with_settings(
        runtime: Handle,
        _window: &mut Window,
        cx: &mut Context<Self>,
        settings: Settings,
        error: Option<String>,
    ) -> Self {
        i18n::select(&settings.language);
        magic::configure_motion(settings.reduce_motion, cx);
        let search = field("", cx);
        let actor = field("", cx);
        let search_subscription = cx.subscribe(&search, |view, _, _: &TextChanged, cx| {
            view.find_changed(cx);
        });
        let mut this = Self {
            demo: None,
            demo_host: None,
            updates: Default::default(),
            saved_servers: Default::default(),
            runtime,
            focus: cx.focus_handle(),
            magic: Default::default(),
            dialog_scope: navigation::FocusScope::new(cx),
            review_scope: navigation::FocusScope::new(cx),
            focus_layer: (false, false),
            next_guests: Default::default(),
            template: None,
            plugins: server::DevicePlugins::open(!settings.demo),
            settings,
            web_share: None,
            connected: Default::default(),
            server: server::Panel::new(cx),
            assistant: assistant::Panel::new(cx),
            chapters: Default::default(),
            campaigns: Vec::new(),
            active: None,
            session: None,
            transcript: None,
            archive_load: None,
            resume_session: None,
            archive_preview: Vec::new(),
            bin: Default::default(),
            references: ReferenceLibrary::default(),
            vault_scan: Default::default(),
            highlight_view: Default::default(),
            expanded_references: BTreeSet::new(),
            reference_reader: Default::default(),
            importing_references: false,
            importing_zip: false,
            workspace: Workspace::Sessions,
            nav: Default::default(),
            campaign_search: None,
            world: Default::default(),
            materials: Default::default(),
            knowledge_width: 0.,
            page: Page::Transcript,
            inspector: Page::Reference,
            search,
            find: Default::default(),
            timeline: Default::default(),
            insert_hover: None,
            tag_hover: None,
            block_keys: Default::default(),
            transcript_scroll: gpui::ListState::new(0, gpui::ListAlignment::Top, px(320.)),
            jump_target: None,
            find_result: None,
            confidence: Default::default(),
            revision_stack: Default::default(),
            follow_live: true,
            selection: Default::default(),
            hold: None,
            review_queue: None,
            review_scroll: gpui::ListState::new(0, gpui::ListAlignment::Top, px(200.)),
            actor,
            cast: None,
            collapsed_actor_sections: BTreeSet::new(),
            passages: BTreeMap::new(),
            highlight_menu: None,
            menu: None,
            dialog: None,
            sources: Vec::new(),
            #[cfg(target_os = "macos")]
            permissions: permissions::Access::Checking,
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
            feeds: BTreeSet::new(),
            deferred_feeds: BTreeMap::new(),
            publishing_feeds: false,
            feed_scans: BTreeSet::new(),
            player: None,
            mixer: Default::default(),
            gain_focus: std::array::from_fn(|_| cx.focus_handle().tab_stop(true)),
            gain_drag: None,
            playback: None,
            playback_speed: media::Speed::default(),
            status: "Ready".into(),
            error,
            notice: None,
            dismissed_device: None,
            emptying_bin: false,
            closing: false,
            merging: false,
            rewhispering: None,
            batch: Default::default(),
            recovered_speech: None,
            _search: search_subscription,
            _clock: cx.spawn(async |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(700))
                        .await;
                    if this
                        .update(cx, |view, cx| {
                            if view.demo.is_some() {
                                return;
                            }
                            view.expire_notice(cx);
                            view.drain_foundry(cx);
                            view.poll_world(cx);
                            if view
                                .live
                                .as_mut()
                                .is_some_and(|l| l.timer.tick(Instant::now()))
                            {
                                cx.notify();
                            }
                            view.publish_feeds(cx);
                            view.poll_suggestions(cx);
                            view.poll_vault(cx);
                            if !view.settings.demo {
                                view.poll_pairing(cx);
                                view.poll_server(cx);
                                view.poll_intelligence(cx);
                            }
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            }),
        };
        cx.observe_window_activation(_window, |view, _, cx| {
            view.magic.reset_input();
            cx.notify();
        })
        .detach();
        this.load_campaigns(cx);
        #[cfg(pwq_frame_bench)]
        frame_bench::start(_window, cx);
        if this.settings.demo || cfg!(pwq_frame_bench) {
            return this;
        }
        this.saved_servers = server::load_destinations();
        this.server.location = this.saved_servers.preferred();
        this.resume_server(cx);
        if this.settings.release_notices && this.error.is_none() {
            this.check_release(true, cx);
        }
        this.refresh_sources(cx);
        #[cfg(target_os = "macos")]
        this.request_permissions(_window, cx);
        this
    }

    fn idle_for_exit(&self) -> bool {
        self.live.is_none()
            && self.feeds_idle()
            && !self.chapters.busy()
            && !self.merging
            && !self.emptying_bin
            && !self.importing_zip
            && self.rewhispering.is_none()
    }

    pub fn request_close(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.flush_material_draft(cx) {
            return false;
        }
        if self.idle_for_exit() {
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
                    .read_with(cx, |view, _| view.idle_for_exit())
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

    fn eligible_guests(&self, session: Uuid) -> Vec<String> {
        let (Some(campaign), Some(library)) = (self.current_campaign(), self.library()) else {
            return Vec::new();
        };
        let bindings = self.settings.speaker_bindings.get(&campaign.id);
        review::session_guests(&library.folder, session)
            .into_iter()
            .filter(|name| {
                crate::identity::guest(
                    name,
                    &campaign.channel_members,
                    bindings,
                    &self.settings.ignored,
                )
            })
            .collect()
    }

    fn update_vision_configuration(&self) {
        if let Ok(mut configuration) = self.vision_configuration.lock() {
            let mut campaigns = self.campaigns.clone();
            if let Some(live) = &self.live
                && let Some(campaign) = campaigns.iter_mut().find(|c| Some(c.id) == self.active)
            {
                campaign.channel_members.extend(live.guests.iter().cloned());
            }
            let next = visual::Configuration {
                guest_session: self
                    .live
                    .as_ref()
                    .filter(|l| !l.guests.is_empty())
                    .map(|l| l.id),
                campaigns,
                ignored: self.settings.ignored.clone(),
                selected: self.active,
                bindings: self
                    .active
                    .and_then(|id| self.settings.speaker_bindings.get(&id))
                    .cloned()
                    .unwrap_or_default(),
            };
            configuration.replace(next, &self.activity);
        }
    }

    fn load_campaigns(&mut self, cx: &mut Context<Self>) {
        let root = self.settings.root.clone();
        let result = (|| {
            if !self.settings.demo
                && std::env::var_os("CALL_NOTES_PREVIEW_HOME").is_none()
                && let Some(data) = dirs::data_local_dir()
            {
                let old = data.join("Call Notes");
                if old.is_dir() {
                    let feeds = dirs::home_dir().unwrap_or_default().join("Transcript");
                    campaigns::migrate_legacy(&root, &old, &feeds)?;
                }
            }
            campaigns::load(&root)
        })();
        if let Some(campaigns) = self.result(result, cx) {
            let mut assigned = false;
            for c in &campaigns {
                assigned |= self.settings.ensure_speaker_ids(c);
            }
            if assigned {
                self.result(self.settings.save(), cx);
            }
            self.campaigns = campaigns;
            let active = self
                .active
                .or(self.settings.last_campaign)
                .filter(|id| self.campaigns.iter().any(|campaign| campaign.id == *id))
                .or_else(|| self.campaigns.first().map(|campaign| campaign.id));
            if self.active != active {
                self.collapsed_actor_sections.clear();
                self.highlight_view.collapsed.clear();
                self.reset_workspace(cx);
                self.template = None;
                self.active = active;
                self.prepare_session_restore();
            }
            self.expire_correction_reviews();
            self.batch.retain_campaign(self.library().as_ref());
            self.update_vision_configuration();
            self.sync_devices(cx);
            self.sync_assistant(cx);
            self.load_references(cx);
            self.load_archive(cx);
        } else {
            // A failed catalogue cannot establish which library can be shared.
            self.connected = Default::default();
        }
    }

    fn prepare_session_restore(&mut self) {
        self.session = None;
        self.resume_session = self
            .active
            .and_then(|id| Some((id, *self.settings.last_sessions.get(&id)?)));
    }

    fn load_references(&mut self, cx: &mut Context<Self>) {
        self.load_categories(cx);
        self.vault_scan.reset();
        self.expanded_references.clear();
        self.reference_reader = Default::default();
        self.invalidate_passages();
        self.references = self
            .library()
            .and_then(|library| {
                self.result(archive::directory(&library.folder), cx)?;
                self.result(ReferenceLibrary::load(&library.folder), cx)
            })
            .unwrap_or_default();
    }

    // Opening a campaign can require a complete index rebuild. Keep disk
    // work off GPUI and reject late snapshots after a switch or local edit.
    fn load_archive(&mut self, cx: &mut Context<Self>) {
        self.start_archive_load(false, cx);
    }

    fn start_archive_load(&mut self, fallback: bool, cx: &mut Context<Self>) {
        self.confidence = Default::default();
        self.recover_feeds(cx);
        self.recover_audio(cx);
        let Some(library) = self.library() else {
            self.reload(cx);
            self.ensure_recording(cx);
            return;
        };
        let request = Uuid::new_v4();
        self.archive_preview.clear();
        self.archive_load = Some(request);
        self.insert_hover = None;
        self.tag_hover = None;
        self.timeline.invalidate();
        self.transcript = None;
        self.bin = Default::default();
        self.load_cast(None, cx);
        let campaign = self.active;
        let folder = library.folder.clone();
        let (send, receive) = oneshot::channel();
        let task = self.runtime.spawn_blocking(move || {
            if fallback {
                return library.load_view().map_err(|e| e.to_string());
            }
            library
                .open_timeline(|first| {
                    // Never expose a partial campaign to edits, recording or search.
                    let _ = send.send(first.iter().take(32).cloned().collect::<Vec<_>>());
                })
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            if let Ok(first) = receive.await {
                let _ = this.update(cx, |view, cx| {
                    if view.archive_load == Some(request) && view.active == campaign {
                        view.archive_preview = first;
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                if view.archive_load != Some(request) {
                    return;
                }
                view.archive_load = None;
                view.archive_preview.clear();
                if view.active != campaign || view.library().is_none_or(|lib| lib.folder != folder)
                {
                    return;
                }
                match result {
                    Ok(data) => view.transcript = view.result(data.map_err(Into::into), cx),
                    Err(error) => view.error = Some(error.to_string()),
                }
                // Only resume against the current, fully loaded library. Imports,
                // active recording and explicit navigation take precedence.
                if let Some((owner, session)) = view.resume_session.take()
                    && Some(owner) == campaign
                    && view.live.is_none()
                    && view.session.is_none()
                    && view
                        .transcript
                        .as_ref()
                        .is_some_and(|data| data.sessions.iter().any(|s| s.id == session))
                {
                    view.session = Some(session);
                    view.load_cast(None, cx);
                }
                view.timeline.invalidate();
                view.refresh_segments();
                view.ensure_recording(cx);
                view.finish_local_link(request, cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.archive_load = None;
        self.archive_preview.clear();
        self.bin = Default::default();
        self.insert_hover = None;
        self.tag_hover = None;
        self.timeline.invalidate();
        if let Some(library) = self.library() {
            self.transcript = self.result(library.open_timeline(|_| {}), cx);
            self.load_cast(None, cx);
        } else {
            self.transcript = None;
            self.cast = None;
        }
        self.refresh_segments();
        cx.notify();
    }

    fn select_campaign(&mut self, campaign: Uuid, cx: &mut Context<Self>) {
        if self.live.is_some() || !self.flush_material_draft(cx) {
            return;
        }
        self.pause_playback();
        self.playback = None;
        self.recovered_speech = None;
        self.review_queue = None;
        self.selection = Default::default();
        if self.active != Some(campaign) {
            self.revision_stack = Default::default();
            self.apply_find(cx);
            self.collapsed_actor_sections.clear();
            self.highlight_view.collapsed.clear();
            self.reset_workspace(cx);
            self.template = None;
            self.active = Some(campaign);
            self.expire_correction_reviews();
            self.server.focus_publication(self.active);
        }
        self.batch.retain_campaign(self.library().as_ref());
        self.prepare_session_restore();
        self.menu = None;
        self.settings.last_campaign = self.active;
        self.update_vision_configuration();
        self.result(self.settings.save(), cx);
        self.sync_assistant(cx);
        self.load_references(cx);
        self.load_archive(cx);
    }

    fn recover_audio(&self, cx: &Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let folder = library.folder;
        let source = folder.clone();
        let job = self.runtime.spawn_blocking(move || {
            let mut recovered = false;
            let mut errors = Vec::new();
            for package in archive::list_packages(&source).map_err(|e| e.to_string())? {
                match quill_core::recording::recover(&package) {
                    Ok(saved) => recovered |= saved,
                    Err(error) => errors.push(error.to_string()),
                }
            }
            if errors.is_empty() {
                Ok(recovered)
            } else {
                Err(errors.join(" · "))
            }
        });
        cx.spawn(async move |this, cx| {
            let result = job
                .await
                .map_err(|e| e.to_string())
                .and_then(|result| result);
            if matches!(result, Ok(false)) {
                return;
            }
            let _ = this.update(cx, |view, cx| {
                if view
                    .library()
                    .is_none_or(|current| current.folder != folder)
                {
                    return;
                }
                view.ensure_recording(cx);
                match result {
                    Ok(_) => view.inform(tr("Recovered interrupted recording"), cx),
                    Err(error) => {
                        view.error = Some(crate::i18n::tr_format!(
                            "Audio recovery failed. {error}",
                            [error]
                        ))
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn refresh_sources(&self, cx: &Context<Self>) {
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
        if self.settings.demo || self.demo.is_some() {
            return;
        }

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
        let activity = Arc::clone(&self.activity);
        let configuration = Arc::clone(&self.vision_configuration);
        let session = self.runtime.spawn(async move {
            let capture = Capture::start(source).await?;
            #[cfg(target_os = "macos")]
            let (source, mut capture) = (capture.selected, capture);
            #[cfg(target_os = "macos")]
            let input = &mut capture;
            #[cfg(not(target_os = "macos"))]
            let input = &capture;
            let _visual = visual::Monitor::start(input, activity, configuration, updates);
            capture
                .hold_until_closed(
                    async {
                        let _ = stopped.await;
                    },
                    || {
                        let _ = ready.send(source);
                    },
                )
                .await
        });
        cx.spawn(async move |this, cx| {
            while let Some(message) = observations.recv().await {
                let _ = this.update(cx, |view, cx| {
                    match message {
                        visual::Message::Campaign(id)
                            if Some(id) != view.active
                                && view.live.is_none()
                                && !view.emptying_bin =>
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
            if let Ok(source) = opened.await {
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
                if let Err(error) = result
                    && !error.to_lowercase().contains("cancel")
                {
                    view.error = Some(error);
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
        self.begin_recording(microphone_only, None, cx);
    }

    fn begin_recording(
        &mut self,
        microphone_only: bool,
        room: Option<quill_core::spatial::Layout>,
        cx: &mut Context<Self>,
    ) {
        if self.settings.demo || self.demo.is_some() {
            return;
        }

        #[cfg(target_os = "macos")]
        if !self.permissions.allows_microphone() {
            self.recheck_permissions(cx);
            return;
        }
        // The original session order and cast must be known before a new
        // recording can inherit the cast and assign a vault note number.
        if self.archive_load.is_some() {
            self.inform(tr("Loading sessions…"), cx);
            return;
        }
        let Some(library) = self.library() else {
            self.error = Some(tr("Create or choose a campaign first.").into());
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
        let table_input = room.as_ref().map(|layout| layout.device.clone());
        if room.is_none()
            && self.template.is_some()
            && self
                .audio_settings()
                .input_device
                .as_ref()
                .is_some_and(|target| {
                    self.device_error.is_some()
                        || self
                            .devices
                            .as_ref()
                            .is_none_or(|d| !d.inputs.contains_key(target))
                })
        {
            self.open_templates(cx);
            return;
        }
        let roles = media::deferred::Roles::default();
        let plan = media::Plan {
            campaign: self.current_campaign().cloned(),
            roles: Arc::clone(&roles),
            room,
            id,
            library: library.clone(),
            settings: self.job_settings(),
            activity: Arc::clone(&self.activity),
            microphone_only,
            #[cfg(target_os = "macos")]
            discord_share: match self.capture {
                CaptureState::Sharing(source) if !microphone_only => source.id(),
                _ => None,
            },
            vault: self
                .active
                .and_then(|id| self.settings.whisper_vaults.get(&id))
                .cloned(),
        };
        let result = Recording::start(plan, sender).map_err(Into::into);
        let Some(control) = self.result(result, cx) else {
            return;
        };
        self.end_browser_share_for_capture();
        self.health_count = 0;
        self.live = Some(ActiveRecording {
            guests: Vec::new(),
            roles,
            global_keys: None,
            timer: Default::default(),
            mode: self.audio_settings().transcription_mode,
            gm_actor: None,
            table_input,
            id,
            library,
            control,
            foundry: Default::default(),
            started: false,
            stopping: false,
        });
        self.error = None;
        self.status =
            if self.audio_settings().transcription_mode == store::TranscriptionMode::Deferred {
                tr("Deferred").into()
            } else {
                tr("Loading Whisper…").into()
            };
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
            live.global_keys = None;
            live.stopping = true;
            live.control.stop();
            self.status = tr("Saving recording…").into();
            cx.notify();
        }
    }

    fn handle_recording(&mut self, id: Uuid, event: media::Event, cx: &mut Context<Self>) {
        let Some(live) = self.live.as_mut().filter(|live| live.id == id) else {
            return;
        };
        let campaign = || self.campaigns.iter().find(|c| Some(c.id) == self.active);
        match event {
            media::Event::Started(start, anchor) => {
                // Only switch sessions and persist the inherited cast once
                // the worker has confirmed the audio sources are ready.
                live.started = true;
                if !live.stopping {
                    live.global_keys = shortcuts::global::listen(
                        &self.settings,
                        id,
                        campaign().is_some_and(|c| c.gm.is_some()),
                        &self.runtime,
                        cx,
                    );
                }
                live.timer.start(anchor, live.control.paused);
                self.nav.forget_source();
                self.review_queue = None;
                self.connected
                    .recording(self.active.map(|campaign| (campaign, id)));
                live.gm_actor = campaign()
                    .and_then(|c| c.gm.as_ref())
                    .map(|_| actors::GmActor::new(anchor));
                self.selection = Default::default();
                self.page = Page::Transcript;
                self.session = Some(id);
                let previous = self
                    .transcript
                    .iter()
                    .flat_map(|data| data.sessions.iter())
                    .filter(|s| s.merged_name.is_none() && s.id != id)
                    .max_by(|a, b| a.latest.total_cmp(&b.latest))
                    .map(|s| s.id);
                self.follow_live = true;
                let registered = match foundry::Registration::load(&live.library.folder) {
                    Ok(registration) => registration.registered(),
                    Err(error) => {
                        self.error = Some(crate::i18n::tr_format!("Foundry · {error}", [error]));
                        false
                    }
                };
                if registered {
                    live.foundry.started(start, anchor, live.control.paused);
                }
                if !live.control.solo
                    && live.table_input.is_none()
                    && let Some(active) = self.active
                    && let Some(guests) = self.next_guests.remove(&active)
                {
                    live.guests = guests;
                    let package = archive::package(&live.library.folder, id);
                    if let Err(error) =
                        store::write(&package.join("session-guests.json"), &live.guests)
                    {
                        self.error = Some(error.to_string());
                    }
                    self.update_vision_configuration();
                }
                self.load_cast(previous, cx);
                if self
                    .active
                    .is_some_and(|id| self.settings.whisper_vaults.contains_key(&id))
                {
                    self.create_session_notes(id, start, cx);
                }
            }
            media::Event::Status(status) if !live.stopping => self.status = status,
            media::Event::Status(_) => {}
            media::Event::Deferred(done, total) => {
                self.status = format!("{} · {done}/{total}", tr("Deferred"));
            }
            media::Event::Warning(message) => self.error = Some(message),
            media::Event::Incident(event) => {
                self.health_count += 1;
                let package = archive::package(&live.library.folder, id);
                if let Err(error) = event.save(&package) {
                    self.error = Some(crate::i18n::tr_format!(
                        "Could not save recording health. {error}",
                        [error]
                    ));
                }
                if let Some(Dialog::Health {
                    id: shown,
                    incidents,
                }) = &mut self.dialog
                    && *shown == id
                {
                    let position = incidents.partition_point(|i| i.offset <= event.offset);
                    incidents.insert(position, event);
                }
            }
            media::Event::SpeakerActivity(names) => self.active_names = names,
            media::Event::MicrophoneError(error) => {
                self.mic_error = error;
                self.mic_voice = None;
            }
            media::Event::Microphone(voice) => self.mic_voice = Some(voice),
            media::Event::Text {
                mut line,
                dominant,
                voiced_at,
            } => {
                let library = live.library.clone();
                let spatial = live.table_input.is_some();
                let deferred =
                    live.mode == store::TranscriptionMode::Deferred && voiced_at.is_some();
                if let Some(time) = voiced_at
                    && !deferred
                {
                    let speaker = dominant.as_deref().unwrap_or(&line.speaker);
                    let selected = live.gm_actor.as_ref().and_then(|gm| gm.at(time));
                    line.actor = campaign()
                        .and_then(|campaign| {
                            campaign.speech_actor(
                                speaker,
                                selected,
                                spatial || line.source == "Discord",
                            )
                        })
                        .map(str::to_owned);
                }
                let result = self.writer.update(&library, id, |feed| {
                    feed.speech(&line, store::now() + 3.)?;
                    if let Some(speaker) = dominant {
                        feed.correct(
                            line.id,
                            json!({"speaker":speaker,"edit_source":if spatial {"Table activity"} else {"Discord activity"}}),
                        )?;
                        line.speaker = speaker;
                    }
                    Ok(())
                });
                if self.result(result, cx).is_some() {
                    if deferred {
                        self.result(media::deferred::acknowledge(&library, id, line.id), cx);
                    }
                    self.feeds.insert((library.folder, id));
                    if self.archive_load.is_some()
                        || !self
                            .transcript
                            .as_mut()
                            .is_some_and(|data| data.append_live(*line))
                    {
                        self.refresh_sessions([id], cx);
                    }
                    if self.follow_live
                        && self.page == Page::Transcript
                        && self.find.applied.is_empty()
                        && self.session.is_none_or(|session| session == id)
                    {
                        self.timeline.follow_pending = true;
                    }
                }
            }
            media::Event::Finished(error) => {
                let started = live.started;
                let hybrid = live.mode == store::TranscriptionMode::Hybrid;
                self.close_gm_picker();
                self.drain_foundry(cx);
                if let Some(live) = &mut self.live {
                    live.disconnect_foundry();
                }
                self.live = None;
                self.update_vision_configuration();
                self.connected.recording(None);
                self.writer = Default::default();
                self.mic_error = None;
                self.mic_voice = None;
                self.active_names.clear();
                self.error = error;
                if !started {
                    #[cfg(target_os = "macos")]
                    if self.error.is_some() {
                        self.recheck_permissions(cx);
                    }
                    self.status = "Ready".into();
                    cx.notify();
                    return;
                }
                self.status = "Ready".into();
                if self.error.is_none() {
                    self.inform(tr("Recording saved"), cx);
                }
                self.refresh_sessions([id], cx);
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
                } else if self.session.is_none() && self.review_queue.is_none() {
                    self.ensure_recording(cx);
                }
                self.finish_chapters(id, cx);
                if hybrid && self.error.is_none() {
                    self.rewhisper_session(id, cx);
                }
            }
        }
        cx.notify();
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
        let gm = existing.and_then(|c| c.gm.clone());
        let guests = self
            .session
            .filter(|_| id.is_some() && id == self.active)
            .map(|session| self.eligible_guests(session))
            .unwrap_or_default();
        let members = existing
            .map(|campaign| {
                campaign
                    .channel_members
                    .iter()
                    .map(|speaker| {
                        let actor = field(campaign.default_actor(speaker).unwrap_or_default(), cx);
                        rename::Member {
                            aliases: self
                                .settings
                                .speaker_bindings
                                .get(&campaign.id)
                                .and_then(|map| map.get(speaker))
                                .cloned()
                                .unwrap_or_default(),
                            original: speaker.clone(),
                            speaker: field(speaker, cx),
                            actor,
                            level: field(
                                campaign
                                    .character_levels
                                    .get(speaker)
                                    .map(u8::to_string)
                                    .unwrap_or_default(),
                                cx,
                            ),
                            existing: true,
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let (foundry, learning) = if let Some(campaign) = existing {
            let folder = self.settings.root.join(&campaign.name).join(".callnotes");
            (
                self.result(foundry::Registration::load(&folder), cx)
                    .unwrap_or_default(),
                self.result(review::learning::Memory::load(&folder), cx)
                    .map(|memory| learning::Draft::new(memory, cx)),
            )
        } else {
            (
                Default::default(),
                Some(learning::Draft::new(Default::default(), cx)),
            )
        };
        window.focus(&name.read(cx).focus_handle(cx), cx);
        self.menu = None;
        let parent = self
            .dialog
            .take()
            .filter(|d| matches!(d, Dialog::Settings { .. }))
            .map(Box::new);
        self.dialog = Some(Dialog::Campaign {
            section: campaign_settings::Section::Characters,
            next_guests: field(
                id.and_then(|id| self.next_guests.get(&id))
                    .map(|items| items.join(", "))
                    .unwrap_or_default(),
                cx,
            ),
            guests,
            parent,
            foundry,
            learning,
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
            gm,
            members,
        });
        cx.notify();
    }

    fn save_campaign(&mut self, cx: &mut Context<Self>) {
        if !self.flush_material_draft(cx) {
            return;
        }
        if self.rewhispering.is_some() {
            self.error =
                Some(tr("Wait for Rewhisper to finish before saving campaign settings.").into());
            cx.notify();
            return;
        }
        let Some(Dialog::Campaign {
            next_guests,
            foundry,
            learning,
            existing,
            name,
            server,
            vault,
            member,
            gm,
            members,
            ..
        }) = &self.dialog
        else {
            return;
        };
        let name = name.read(cx).as_str().trim();
        let server = server.read(cx).as_str().trim();
        let path = vault.read(cx).as_str().trim();
        let vault = match self.settings.validate_vault(*existing, path) {
            Ok(vault) => vault,
            Err(error) => {
                self.campaign_section(campaign_settings::Section::Local);
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        if let Some(path) = vault.as_deref().filter(|p| p.is_dir())
            && let Err(error) = quill_core::obsidian::initialize(path)
        {
            self.campaign_section(campaign_settings::Section::Local);
            self.error = Some(error.to_string());
            cx.notify();
            return;
        }
        let mut names = Vec::new();
        let mut bindings = crate::identity::Bindings::default();
        let mut speaker_ids = BTreeMap::new();
        let mut default_actors = BTreeMap::new();
        let mut character_levels = BTreeMap::new();
        let mut renamed = Vec::new();
        let mut new_gm = None;
        let mut seen = BTreeSet::new();
        for row in members {
            let speaker = row.speaker.read(cx).as_str().trim().to_owned();
            if speaker.is_empty() || !seen.insert(speaker.to_lowercase()) {
                self.campaign_section(campaign_settings::Section::Characters);
                self.error = Some(tr("Enter a unique name for each speaker.").into());
                cx.notify();
                return;
            }
            if gm.as_ref() == Some(&row.original) {
                new_gm = Some(speaker.clone());
            }
            let prior = existing
                .as_ref()
                .and_then(|id| self.settings.speaker_ids.get(id))
                .and_then(|ids| ids.get(&row.original))
                .filter(|_| row.existing);
            speaker_ids.insert(speaker.clone(), prior.copied().unwrap_or_else(Uuid::new_v4));
            if row.existing && speaker != row.original {
                renamed.push((row.original.clone(), speaker.clone()));
            }
            default_actors.insert(
                speaker.clone(),
                row.actor.read(cx).as_str().trim().to_owned(),
            );
            let value = row.level.read(cx).as_str().trim();
            if !value.is_empty() {
                let Some(level) = value
                    .parse::<u8>()
                    .ok()
                    .filter(|v| (1..=20).contains(v) && value.bytes().all(|b| b.is_ascii_digit()))
                else {
                    let member = &speaker;
                    self.campaign_section(campaign_settings::Section::Characters);
                    self.error = Some(crate::i18n::tr_format!(
                        "Enter a level from 1 to 20 for {member} or leave it blank.",
                        [member]
                    ));
                    cx.notify();
                    return;
                };
                character_levels.insert(speaker.clone(), level);
            }
            if !row.aliases.is_empty() {
                bindings.insert(speaker.clone(), row.aliases.clone());
            }
            names.push(speaker);
        }
        let remaining = member.read(cx).as_str().trim();
        if !remaining.is_empty()
            && names
                .iter()
                .all(|name| !name.eq_ignore_ascii_case(remaining))
        {
            names.push(remaining.to_owned());
        }
        if let Err(error) = crate::identity::validate(&names, &bindings) {
            self.campaign_section(campaign_settings::Section::Characters);
            self.error = Some(error.to_string());
            cx.notify();
            return;
        }
        let guests: Vec<String> = next_guests
            .read(cx)
            .as_str()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect();
        if guests.iter().any(|name| {
            !crate::identity::guest(name, &names, Some(&bindings), &self.settings.ignored)
                || !seen.insert(crate::identity::key(name))
        }) {
            self.campaign_section(campaign_settings::Section::Characters);
            self.error = Some(tr("Enter a unique name for each speaker.").into());
            cx.notify();
            return;
        }
        let has_members = !names.is_empty();
        let root = &self.settings.root;
        let update = |id| {
            campaigns::save_roster(
                root,
                id,
                name,
                server,
                names,
                campaigns::RosterAssignments {
                    default_actors: Some(&default_actors),
                    character_levels: Some(&character_levels),
                    gm: Some(new_gm.as_deref()),
                },
            )
        };
        let result = if let Some(id) = existing {
            update(*id)
        } else {
            campaigns::create(root, name, server).and_then(|created| {
                if has_members {
                    update(created.id)
                } else {
                    Ok(created)
                }
            })
        };
        let select_created = existing.is_none();
        let result = result.map(|campaign| {
            let folder = self.settings.root.join(&campaign.name).join(".callnotes");
            let saved = foundry
                .save(&folder)
                .map_err(|error| {
                    crate::i18n::tr_format!(
                        "Campaign saved. Could not save Foundry settings. {error}",
                        [error]
                    )
                })
                .and_then(|()| {
                    if let Some(draft) = learning {
                        draft.save(&folder).map_err(|error| {
                            crate::i18n::tr_format!(
                                "Campaign saved. Could not save learned spellings. {error}",
                                [error]
                            )
                        })?;
                    }
                    Ok(())
                });
            (campaign, saved)
        });
        if let Some((campaign, saved)) = self.result(result, cx) {
            if Some(campaign.id) == self.active {
                self.world = Default::default();
            }
            // Creation or rename may already have happened. Keep the draft and that
            // identity on a credentials write failure so a retry cannot duplicate it.
            if let Err(error) = saved {
                if let Some(Dialog::Campaign { existing, .. }) = &mut self.dialog {
                    *existing = Some(campaign.id);
                }
                self.load_campaigns(cx);
                self.error = Some(error);
                cx.notify();
                return;
            }
            self.error = None;
            if guests.is_empty() {
                self.next_guests.remove(&campaign.id);
            } else {
                self.next_guests.insert(campaign.id, guests);
            }
            self.settings.speaker_ids.insert(campaign.id, speaker_ids);
            if bindings.is_empty() {
                self.settings.speaker_bindings.remove(&campaign.id);
            } else {
                self.settings.speaker_bindings.insert(campaign.id, bindings);
            }
            self.settings.set_vault(campaign.id, vault);
            self.dismiss_dialog();
            self.load_campaigns(cx);
            self.offer_rename(&campaign, rename::Label::Speaker, renamed, cx);
            if select_created {
                self.select_campaign(campaign.id, cx);
            } else {
                self.result(self.settings.save(), cx);
            }
        }
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_at(SettingsPage::General, cx);
    }

    fn settings_at(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        if self.settings.demo || self.demo.is_some() {
            return;
        }

        self.open_settings_form(page, cx);
        self.devices_tab(page, cx);
    }

    fn open_settings_form(&mut self, page: SettingsPage, cx: &mut Context<Self>) {
        self.server.clear_confirmation();
        self.menu = None;
        self.assistant.key_status = None;
        let mut changes = Vec::new();
        let mut port_field = |port: u16| {
            let input = field(port.to_string(), cx);
            changes.push(cx.subscribe(&input, |_, _, _: &TextChanged, cx| cx.notify()));
            input
        };
        let local_ports = quill_core::assistant::LOCAL_SERVERS
            .iter()
            .map(|&(id, default)| {
                let port = self
                    .settings
                    .local_ports
                    .get(id)
                    .copied()
                    .filter(|&p| p != 0)
                    .unwrap_or(default);
                (id.into(), port_field(port))
            })
            .collect();
        let mcp_port = port_field(self.settings.mcp_port);
        self.dialog = Some(Dialog::Settings {
            template: None,
            page,
            recorder: Default::default(),
            root: field(self.settings.root.to_string_lossy(), cx),
            model: models::ModelChoice::new(&self.settings.model, true, cx),
            review_model: models::ModelChoice::new(&self.settings.review_model, false, cx),
            ignored: field("", cx),
            assistant_model: field(self.settings.assistant_model.clone(), cx),
            local_ports,
            mcp_port,
            _port_changes: changes,
            forward: field(self.settings.playback_forward.to_string(), cx),
            backward: field(self.settings.playback_backward.to_string(), cx),
            custom_fields: Box::new(theme::ColourFields::new(self.settings.custom_theme, cx)),
            draft: Box::new(self.settings.clone()),
        });
        cx.notify();
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        if matches!(
            self.dialog,
            Some(Dialog::Settings {
                template: Some(_),
                ..
            })
        ) {
            self.save_template_editor(cx);
            return;
        }
        if self.persist_settings(cx) {
            self.dialog = None;
            self.load_campaigns(cx);
        }
    }

    // An update also needs to save the draft, but only an ordinary Save
    // should dismiss Settings and start a fresh campaign feed scan.
    fn persist_settings(&mut self, cx: &mut Context<Self>) -> bool {
        self.restore_settings_draft(cx);
        if !self.flush_material_draft(cx) {
            return false;
        }
        self.connected.cancel();
        if let Some(Dialog::Settings {
            custom_fields,
            draft,
            page,
            ..
        }) = &mut self.dialog
            && draft.colour_theme == palette::CUSTOM
            && let Some((light, _)) = custom_fields.invalid(cx)
        {
            *page = SettingsPage::Theme;
            draft.light_mode = light;
            custom_fields.show_validation = true;
            cx.notify();
            return false;
        }
        let Some(Dialog::Settings {
            root,
            model,
            review_model,
            ignored,
            forward,
            assistant_model,
            local_ports,
            mcp_port,
            backward,
            draft,
            ..
        }) = &self.dialog
        else {
            return false;
        };
        let mut settings = Settings::clone(draft);
        settings
            .device_appearance
            .clone_from(&self.settings.device_appearance);
        let root = PathBuf::from(root.read(cx).as_str().trim());
        if model.busy() || review_model.busy() {
            self.error = Some(tr("Wait for the model download or cancel it before saving.").into());
            cx.notify();
            return false;
        }
        (settings.model, settings.model_preset) = model.selection(cx);
        (settings.review_model, settings.review_model_preset) = review_model.selection(cx);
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
                        io::Error::other(tr("Playback skip must be a positive number of seconds."))
                    })
            };
            settings.assistant_model = assistant_model.read(cx).as_str().trim().to_owned();
            for (provider, field) in local_ports {
                let port = field
                    .read(cx)
                    .as_str()
                    .trim()
                    .parse::<std::num::NonZeroU16>()
                    .map_err(|_| {
                        io::Error::other(format!(
                            "{provider} · {}",
                            tr("Use a local model port between 1 and 65535.")
                        ))
                    })?;
                settings.local_ports.insert(provider.clone(), port.get());
            }
            settings.set_mcp_port(mcp_port.read(cx).as_str().trim().parse().map_err(|_| {
                io::Error::other(tr("Use an MCP port between 1 and 65535, or 0 to disable."))
            })?);
            settings.playback_forward = parse_seconds(forward)?;
            settings.playback_backward = parse_seconds(backward)?;
            if !root.is_absolute() {
                return Err(io::Error::other(tr("Use an absolute transcripts path.")).into());
            }
            if [&settings.model, &settings.review_model]
                .iter()
                .any(|p| !p.as_os_str().is_empty() && !p.is_file())
            {
                return Err(io::Error::other(tr(
                    "The selected Whisper model file does not exist.",
                ))
                .into());
            }
            if root != self.settings.root {
                if self.assistant.busy || self.chapters.busy() {
                    return Err(io::Error::other(
                        tr("Wait for the assistant and chapter processing to finish before moving the transcript folder."),
                    )
                    .into());
                }
                if self.live.is_some()
                    || !self.feeds_idle()
                    || self.merging
                    || self.importing_zip
                    || self.importing_references
                    || self.rewhispering.is_some()
                {
                    return Err(io::Error::other(tr("Wait for recording and JSONL publishing to finish before moving the transcript folder.")).into());
                }
                if self.settings.root.exists() {
                    campaigns::relocate(&self.settings.root, &root)?;
                } else {
                    archive::directory(&root)?;
                }
            }
            settings.root = root;
            settings.save()?;
            settings.resolve_model();
            Ok(settings)
        })();
        if let Some(settings) = self.result(result, cx) {
            let resume = self.player.is_some()
                && self.audio_settings().output_device != settings.output_device;
            if resume {
                self.pause_playback();
            }
            if self.audio_settings().input_device != settings.input_device
                && let Some(live) = &self.live
                && live.table_input.is_none()
            {
                live.control.microphone(settings.input_device.clone());
                self.mic_error = None;
                self.mic_voice = None;
            }
            if self.settings.language != settings.language {
                self.invalidate_passages();
            }
            i18n::select(&settings.language);
            magic::configure_motion(settings.reduce_motion, cx);
            if self.settings.root != settings.root {
                self.reset_workspace(cx);
            }
            self.template = None;
            let before = self.settings.presentation();
            self.settings = settings;
            self.sync_appearance(&before, cx);
            if resume {
                self.toggle_playback(cx);
            }
            self.menu = None;
            self.error = None;
            true
        } else {
            false
        }
    }

    fn review_actor_names(&self) -> Vec<String> {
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

    fn line(&self, id: Uuid) -> Option<std::borrow::Cow<'_, Line>> {
        let data = self.transcript.as_ref()?;
        if let Some(i) = self.timeline.by_id.get(&id)
            && let Some(line) = data.cached(*i).filter(|l| l.id == id)
        {
            return Some(std::borrow::Cow::Borrowed(line));
        }
        data.lookup(id)
    }

    fn open_edit(&mut self, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let Some(line) = self.line(id) else {
            return;
        };
        if line.foundry.is_some() {
            return;
        }
        self.edit_entry(
            id,
            EntryContent::for_line(&line, line.text.clone()),
            EditTarget::Entry,
            window,
            cx,
        );
    }

    fn edit_entry(
        &mut self,
        id: Uuid,
        draft: EntryContent,
        target: EditTarget,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = field(draft.text, cx);
        window.focus(&text.focus_handle(cx), cx);
        self.menu = None;
        self.highlight_menu = None;
        self.dialog = Some(Dialog::Edit {
            source: self
                .line(id)
                .map(|l| exchange::revision(&l))
                .unwrap_or_default(),
            id,
            text,
            speaker: draft.speaker,
            actor: draft.actor,
            tag: draft.tag,
            target,
        });
        cx.notify();
    }

    fn submit_edit(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Edit {
            id,
            text,
            speaker,
            actor,
            tag,
            target,
            source,
        }) = &self.dialog
        else {
            return;
        };
        let id = *id;
        let content = text.read(cx).as_str().trim();
        if content.is_empty() {
            self.error = Some(tr("Enter the revised transcription.").into());
            cx.notify();
            return;
        }
        let draft = EntryContent {
            tag: tag.clone(),
            speaker: speaker.clone(),
            actor: actor.clone(),
            text: content.into(),
        };
        match *target {
            EditTarget::Suggestion { gap } => {
                self.submit_proposal((id, gap), draft, cx);
                return;
            }
            EditTarget::ConfirmGap => {
                self.insert_proposal(id, draft, cx);
                return;
            }
            EditTarget::Recovered(offset) => {
                let words = self
                    .recovered_speech
                    .as_ref()
                    .filter(|(anchor, gap)| *anchor == id && gap.text == draft.text)
                    .map(|(_, gap)| gap.words.clone())
                    .unwrap_or_default();
                if self.add_manual_entry(id, Some((offset, draft, words)), cx) {
                    self.dialog = None;
                    self.menu = None;
                    self.recovered_speech = None;
                }
                return;
            }
            EditTarget::Entry => {}
        }
        let (Some(line), Some(library)) = (self.line(id), self.library()) else {
            return;
        };
        let session = line.session;
        if *source != exchange::revision(&line)
            || self
                .transcript
                .as_ref()
                .is_none_or(|data| data.binned.contains(&id))
        {
            self.error = Some(tr("This entry changed. Reopen its history.").into());
            cx.notify();
            return;
        }
        let patch = draft.patch(&line);
        let content = draft.text.as_str();
        let result = library.correct_entry(&line, patch).map(|edit| {
            let learned = review::learning::record_edit(
                &library.folder,
                line.session,
                id,
                &line.text,
                content,
            );
            (edit, learned)
        });
        if let Some((edit, learned)) = self.result(result, cx) {
            if let Some(edit) = edit {
                self.record_revision(edit);
            }
            self.dialog = None;
            self.menu = None;
            self.error = None;
            self.refresh_sessions([session], cx);
            if self
                .review_queue
                .as_ref()
                .is_some_and(|queue| queue.findings.iter().any(|item| item.id == id))
                && let Some(updated) = self.line(id)
            {
                let result = review::mark(&library.folder, &updated.review_entry());
                if self.result(result, cx).is_some() {
                    self.finish_review(id, cx);
                }
            }
            if let Err(error) = learned {
                self.error = Some(crate::i18n::tr_format!(
                    "Edit saved. Could not update learned spellings. {error}",
                    [error]
                ));
            }
        }
    }

    fn change_turn(&mut self, id: Uuid, edit: TurnEdit<'_>, cx: &mut Context<Self>) {
        let (Some(transcript), Some(library)) = (&self.transcript, self.library()) else {
            return;
        };
        let Some(session) = self.line(id).map(|l| l.session) else {
            return;
        };
        let result = edit.apply(&library, transcript, self.session, session, id);
        if let Some(Some((edit, count))) = self.result(result, cx) {
            self.record_revision(edit);
            self.error = None;
            self.inform(format!("{} · {count}", tr("Entries updated")), cx);
            self.nav.offer_undo = true;
        }
        self.menu = None;
        self.refresh_sessions([session], cx);
    }

    fn bin_entry(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if let (Some(line), Some(library)) = (self.line(id), self.library()) {
            let session = line.session;
            self.result(library.set_line_bin(&line, true), cx);
            self.refresh_sessions([session], cx);
        }
    }

    fn request_bin_session(&mut self, session: Uuid, cx: &mut Context<Self>) {
        let (Some(campaign), Some(data)) = (self.active, &self.transcript) else {
            return;
        };
        let Some(item) = data.sessions.iter().find(|s| s.id == session) else {
            return;
        };
        if self.merging || self.live.as_ref().is_some_and(|live| live.id == session) {
            return;
        }
        self.error = None;
        self.dialog = Some(Dialog::BinSession {
            campaign,
            session,
            name: item.label(),
        });
        cx.notify();
    }

    fn confirm_bin_session(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::BinSession {
            campaign,
            session,
            ref name,
        }) = self.dialog
        else {
            return;
        };
        // A live Discord preview can change the selected campaign while the
        // confirmation is open. Never target the new campaign or its selection.
        let current = self.active == Some(campaign)
            && self.transcript.as_ref().is_some_and(|data| {
                data.sessions
                    .iter()
                    .any(|s| s.id == session && s.label() == *name)
            });
        self.dialog = None;
        cx.notify();
        if current {
            self.bin_session(session, true, cx);
        } else {
            self.error =
                Some(tr("The campaign or session changed. Choose the session again.").into());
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
                self.error = Some(tr("Wait for session notes to finish first.").into());
                cx.notify();
                return;
            }
            if self
                .result(archive::move_session(&library.folder, id, binned), cx)
                .is_some()
            {
                // Pending records remain in the journal while the feed is in the Bin.
                if binned {
                    self.chapters.drop_review(&library, id);
                    self.feeds.remove(&(library.folder.clone(), id));
                } else if archive::package(&library.folder, id)
                    .join("feed-journal.jsonl")
                    .is_file()
                {
                    self.feeds.insert((library.folder, id));
                }
                self.session = None;
                self.reload(cx);
                self.select_recording(cx);
            }
        }
    }

    fn open_review_queue(&mut self, cx: &mut Context<Self>) {
        self.nav.forget_source();
        let scope = self
            .review_queue
            .as_ref()
            .map_or(self.session, |queue| queue.session);
        let Some(scan) = self.review_scan(scope) else {
            return;
        };
        let references = self.references.clone();
        let request = Uuid::new_v4();
        self.pause_playback();
        self.selection = Default::default();
        self.review_queue = Some(ReviewQueue {
            id: request,
            session: scope,
            findings: Vec::new(),
            hidden: Vec::new(),
            filter: self.review_queue.as_ref().and_then(|q| q.filter),
            order: self
                .review_queue
                .as_ref()
                .map(|q| q.order)
                .unwrap_or_default(),
            remaining: 0,
            review_prompt: None,
            submitted: false,
            selected: None,
            loading: true,
        });
        self.error = None;
        self.menu = None;
        cx.notify();
        let worker = self
            .runtime
            .spawn_blocking(move || scan.run(&references).map_err(|error| error.to_string()));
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
                        view.arrange_queue(cx);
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
                self.review_scroll.scroll_to_reveal_item(index);
            }
        }
        self.pause_playback();

        if let (Some(line), Some(library)) = (self.line(id), self.library())
            && !self
                .live
                .as_ref()
                .is_some_and(|live| live.id == line.session)
            && let Ok(Some((path, offset))) = library.audio_location(&line, false)
        {
            self.set_recording(line.session, path, cx);
            self.seek_recording(offset);
            if autoplay {
                self.toggle_playback(cx);
            }
            cx.notify();
            return;
        }
        self.playback = None;
        cx.notify();
    }

    fn resolve_local_review(&mut self, id: Uuid, accept: bool, cx: &mut Context<Self>) {
        let (Some(queue), Some(data), Some(library)) =
            (&self.review_queue, &self.transcript, self.library())
        else {
            return;
        };
        let Some(suggestion) = queue
            .findings
            .iter()
            .find(|f| f.id == id)
            .and_then(|finding| finding.suggestion.as_ref())
        else {
            return;
        };
        let Some(line) = self.line(id).filter(|line| {
            queue.session.is_none_or(|s| s == line.session)
                && line.foundry.is_none()
                && !data.binned.contains(&id)
        }) else {
            self.error =
                Some(tr("This entry is no longer visible. Refresh the Review Queue.").into());
            cx.notify();
            return;
        };
        let session = line.session;
        let result = library.resolve_local_review(&line, suggestion, accept);
        if self.result(result, cx).is_some() {
            self.error = None;
            if accept {
                self.refresh_sessions([session], cx);
            }
            self.finish_review(id, cx);
        }
    }

    fn finish_review(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.timeline.invalidate();
        let Some(queue) = &mut self.review_queue else {
            return;
        };
        let advance =
            queue.findings.first().is_some_and(|item| item.id == id) || queue.selected == Some(id);
        if let Some(index) = queue.findings.iter().position(|item| item.id == id) {
            queue.remaining = queue
                .remaining
                .saturating_sub(queue.findings.remove(index).review_seconds);
            self.review_scroll.splice(index..index + 1, 0);
        }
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
        Some(
            div()
                .id("review-page")
                .aria_label(tr("Review Queue"))
                .track_focus(&self.review_scope.start)
                .flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(
                    div()
                        .size_full()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .p_4()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(self.section_title(tr("Review Queue")).flex_1())
                                .child(label(crate::i18n::tr_format!(
                                    "{} flagged entries",
                                    [],
                                    queue.findings.len()
                                )))
                                .child(refresh_button("refresh-review").on_click(
                                    cx.listener(|view, _, _, cx| view.open_review_queue(cx)),
                                ))
                                .child(self.queue_review_button(queue, cx))
                                .child(
                                    button("close-review", tr("Close")).on_click(
                                        cx.listener(|view, _, _, cx| view.close_review(cx)),
                                    ),
                                ),
                        )
                        .when(!queue.loading && queue.review_prompt.is_none(), |panel| {
                            panel.child(self.review_filters(queue, cx))
                        })
                        .children(self.queue_review_status(queue, cx))
                        .children(self.recording_controls(true, cx))
                        .when(queue.selected.is_some(), |panel| {
                            panel.child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        tool_button(
                                            "review-previous",
                                            "previous.svg",
                                            tr("Previous entry"),
                                        )
                                        .on_click(
                                            cx.listener(|view, _, window, cx| {
                                                window.focus(&view.focus, cx);
                                                view.step_playback(-1, cx)
                                            }),
                                        ),
                                    )
                                    .child(
                                        control("review-backward")
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(glyph("rewind.svg", 14., ACCENT))
                                            .child(format!("−{}s", self.settings.playback_backward))
                                            .tooltip(|_, cx| {
                                                cx.new(|_| ReferenceTooltip(tr("Skip back").into()))
                                                    .into()
                                            })
                                            .on_click(cx.listener(|view, _, window, cx| {
                                                window.focus(&view.focus, cx);
                                                if let Some(audio) = &view.playback {
                                                    view.seek_playback_at(
                                                        audio.waypoint()
                                                            - view.settings.playback_backward
                                                                as f64,
                                                        cx,
                                                    );
                                                }
                                            })),
                                    )
                                    .child(
                                        control("review-forward")
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .child(glyph("refresh.svg", 14., ACCENT))
                                            .child(format!("+{}s", self.settings.playback_forward))
                                            .tooltip(|_, cx| {
                                                cx.new(|_| {
                                                    ReferenceTooltip(tr("Skip forward").into())
                                                })
                                                .into()
                                            })
                                            .on_click(cx.listener(|view, _, window, cx| {
                                                window.focus(&view.focus, cx);
                                                if let Some(audio) = &view.playback {
                                                    view.seek_playback_at(
                                                        audio.waypoint()
                                                            + view.settings.playback_forward as f64,
                                                        cx,
                                                    );
                                                }
                                            })),
                                    )
                                    .child(
                                        tool_button("review-next", "next.svg", tr("Next entry"))
                                            .on_click(cx.listener(|view, _, window, cx| {
                                                window.focus(&view.focus, cx);
                                                view.step_playback(1, cx)
                                            })),
                                    ),
                            )
                        })
                        .when(self.dialog.is_none(), |panel| {
                            panel.children(self.message_banner(cx))
                        })
                        .child(
                            div()
                                .min_h_0()
                                .flex_1()
                                .flex()
                                .gap_4()
                                .child(
                                    div()
                                        .id("review-items")
                                        .flex_1()
                                        .min_h_0()
                                        .flex()
                                        .flex_col()
                                        .gap_2()
                                        .when(queue.loading, |list| {
                                            list.child(label(tr("Checking transcript context…")))
                                        })
                                        .when(!queue.loading && queue.findings.is_empty(), |list| {
                                            list.child(label(if queue.hidden.is_empty() {
                                                tr("No entries flagged for review.")
                                            } else {
                                                tr("No entries match this issue.")
                                            }))
                                        })
                                        .when(
                                            !queue.loading && !queue.findings.is_empty(),
                                            |panel| {
                                                panel.child(
                                                    gpui::list(
                                                        self.review_scroll.clone(),
                                                        cx.processor(|view, index, _, cx| {
                                                            view.review_item(index, cx)
                                                                .unwrap_or_else(|| {
                                                                    div().into_any_element()
                                                                })
                                                        }),
                                                    )
                                                    .size_full(),
                                                )
                                            },
                                        ),
                                )
                                .children(self.review_evidence(queue, cx)),
                        ),
                )
                .child(self.review_scope.end())
                .into_any_element(),
        )
    }

    fn review_item(&mut self, index: usize, cx: &Context<Self>) -> Option<AnyElement> {
        let queue = self.review_queue.as_ref()?;
        let finding = queue.findings.get(index)?;
        let data = self.transcript.as_ref()?;
        let source = *self.timeline.by_id.get(&finding.id)?;
        let Some(line) = data.cached(source) else {
            self.request_review_page(index, cx);
            return Some(div().h(px(96.)).into_any_element());
        };
        let id = line.id;
        Some(
            div()
                .pb_2()
                .child(
                    card()
                        .id(SharedString::from(format!("review-{id}")))
                        .flex_none()
                        .px_3()
                        .py_2()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .cursor_pointer()
                        .when(queue.selected == Some(id), |row| {
                            row.border_color(color(ACCENT))
                        })
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    tool_button(
                                        SharedString::from(format!("review-play-{id}")),
                                        "play.svg",
                                        tr("Play entry"),
                                    )
                                    .on_click(cx.listener(
                                        move |view, _, window, cx| {
                                            cx.stop_propagation();
                                            window.focus(&view.focus, cx);
                                            view.select_review(id, true, cx)
                                        },
                                    )),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .truncate()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .child(format!(
                                            "{}{}",
                                            line.speaker,
                                            line.actor
                                                .as_ref()
                                                .map_or(String::new(), |actor| format!(
                                                    " · {actor}"
                                                ))
                                        )),
                                )
                                .child(label(format!(
                                    "{} · {}",
                                    store::day_label(line.time),
                                    store::clock(line.time)
                                )))
                                .map(|row| {
                                    if self.settings.show_confidence {
                                        row.child(self.confidence_badge(line, 0))
                                    } else {
                                        row.child(label(confidence::score(finding.confidence)))
                                    }
                                })
                                .child(
                                    tool_button(
                                        SharedString::from(format!("review-edit-{id}")),
                                        "edit.svg",
                                        tr("Edit entry"),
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
                            div()
                                .text_size(px(14. * self.timeline.text_scale()))
                                .line_height(px(19. * self.timeline.text_scale()))
                                .whitespace_normal()
                                .child(self.scored_text(
                                    line,
                                    None,
                                    &line.text,
                                    self.displayed_words(line),
                                    cx,
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    label(
                                        finding
                                            .reasons
                                            .iter()
                                            .map(|s| i18n::review_reason(s))
                                            .collect::<Vec<_>>()
                                            .join(" · "),
                                    )
                                    .whitespace_normal()
                                    .flex_1(),
                                )
                                .when(finding.suggestion.is_some(), |mut actions| {
                                    for (accept, icon, title, tint) in [
                                        (
                                            true,
                                            "check.svg",
                                            tr("Apply suggestion and mark reviewed"),
                                            ACCENT,
                                        ),
                                        (
                                            false,
                                            "close.svg",
                                            tr("Keep original and mark reviewed"),
                                            DANGER,
                                        ),
                                    ] {
                                        actions = actions.child(
                                            control(SharedString::from(format!(
                                                "local-review-{accept}-{id}"
                                            )))
                                            .aria_label(title)
                                            .tooltip(move |_, cx| {
                                                cx.new(|_| ReferenceTooltip(title.into())).into()
                                            })
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .child(glyph(icon, 16., tint))
                                            .on_click(cx.listener(move |v, _, window, cx| {
                                                cx.stop_propagation();
                                                window.focus(&v.review_scope.start, cx);
                                                v.resolve_local_review(id, accept, cx);
                                            })),
                                        );
                                    }
                                    actions
                                }),
                        )
                        .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                            if event.click_count() == 2 {
                                view.open_edit(id, window, cx);
                            } else if event.click_count() == 1 {
                                view.select_review(id, false, cx);
                            }
                        })),
                )
                .into_any_element(),
        )
    }

    fn rewhisper(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if self.live.is_some() || self.merging || self.rewhispering.is_some() {
            return;
        }
        let (Some(line), Some(library), Some(transcript)) =
            (self.line(id), self.library(), &self.transcript)
        else {
            return;
        };
        if transcript.binned.contains(&id) {
            return;
        }
        let transcript = match transcript.scope(Some(line.session)) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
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
            .find(|other| other.session == line.session && other.time > line.time);
        let audio = library.audio_location(&line, false).and_then(|audio| {
            audio.ok_or_else(|| {
                io::Error::other(tr("No audio recording is available for this entry.")).into()
            })
        });
        let clip = audio.map(|(recording, offset)| {
            let seconds_to_next = next.and_then(|other| {
                let wall = other.time - line.time;
                if line.duration_ms.unwrap_or(0) == 0 {
                    return Some(wall);
                }
                let (next_path, next_offset) =
                    library.audio_location(other, false).ok().flatten()?;
                let delta = next_offset - offset;
                (next_path == recording && (delta - wall).abs() < 0.25).then_some(delta)
            });
            Clip {
                speaker: line.speaker.clone(),
                microphone: Some(line.source.eq_ignore_ascii_case("microphone")),
                recording,
                offset,
                duration_ms: line.duration_ms,
                seconds_to_next,
                context,
            }
        });
        let original_text = line.text.clone();
        let original_speaker = line.speaker.clone();
        let timing = |row: &Line| {
            (
                row.session,
                row.audio_session_id,
                row.time,
                row.recording_offset,
                row.duration_ms,
            )
        };
        let original_timing = timing(&line);
        let Some(clip) = self.result(clip, cx) else {
            return;
        };
        let runtime = self.runtime.clone();
        let model = self.audio_settings().review_model().to_path_buf();
        let acceleration = self.audio_settings().acceleration.clone();
        let processing = self.audio_settings().processing;
        self.rewhispering = Some(id);
        self.status = tr("Rewhispering…").into();
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = runtime
                .spawn_blocking(move || {
                    media::rewhisper(&clip, &model, &acceleration, processing)
                        .map_err(|error| error.to_string())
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
                    .filter(|current| {
                        current.text == original_text && current.speaker == original_speaker
                            && timing(current) == original_timing
                    })
                    .filter(|_| {
                        view.transcript
                            .as_ref()
                            .is_some_and(|data| !data.binned.contains(&id))
                    })
                else {
                    view.error = Some(tr("Entry changed while Rewhisper was running.").into());
                    return;
                };
                match result {
                    Ok(result) => {
                        let session = current.session;
                        let saved = result
                            .text
                            .as_deref()
                            .filter(|text| *text != current.text)
                            .map(|text| {
                                library.correct_entry(
                                    &current,
                                    json!({"text": text,"edit_source":"Rewhisper","words": result.words}),
                                )
                            });
                        if let Some(draft) = result.gap {
                            view.recovered_speech = Some((id, draft));
                        }
                        if let Some(saved) = saved {
                            if let Some(Some(edit)) = view.result(saved, cx) {
                                view.record_revision(edit);
                                view.inform(tr("Transcription updated."), cx);
                                view.refresh_sessions([session], cx);
                            }
                        } else if result.text.is_some() {
                            view.inform(tr("Rewhisper matched this entry."), cx);
                        }
                    }
                    Err(error) => {
                        view.error = Some(crate::i18n::tr_format!(
                            "Rewhisper failed. {error}",
                            [error]
                        ))
                    }
                }
            });
        })
        .detach();
    }

    fn import_zip(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        if self.importing_zip
            || self.live.is_some()
            || !self.feeds_idle()
            || self.merging
            || self.rewhispering.is_some()
            || self.importing_references
            || self.assistant.busy
            || self.chapters.busy()
        {
            self.error =
                Some(tr("Finish recording and pending tasks before importing a ZIP.").into());
            cx.notify();
            return;
        }
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(tr("Import ZIP as a new campaign").into()),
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
                        view.status = tr("Importing ZIP…").into();
                        cx.notify();
                    });
                    runtime.spawn_blocking(move || {
                        quill_core::transfer::import(&root, &path)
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
                        view.set_search("", cx);
                        view.page = Page::Transcript;
                        view.select_campaign(id, cx);
                        view.status = "Ready".into();
                        let message = if imported.legacy {
                            tr("Older ZIP restored. Dates use the ZIP modification time. Highlights and hidden-entry status were unavailable.").into()
                        } else if imported.sessions == 1 {
                            tr("Imported one session into a new campaign.").into()
                        } else {
                            crate::i18n::tr_format!("Imported {} sessions into a new campaign.", [], imported.sessions)
                        };
                        view.inform(message, cx);
                    }
                    Ok(None) => {}
                    Err(error) => {
                        view.error = Some(crate::i18n::tr_format!("Could not import the ZIP. {error}", [error]));
                        view.status = "Ready".into();
                    }
                }
                cx.notify();
            });
        }).detach();
    }

    fn import_references(&mut self, replace: Option<Uuid>, cx: &mut Context<Self>) {
        if self.importing_references {
            return;
        }
        let Some(library) = self.library() else {
            self.error = Some(tr("Choose a campaign before importing references.").into());
            cx.notify();
            return;
        };
        self.importing_references = true;
        let campaign = self.active;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: replace.is_none(),
            prompt: Some(
                if replace.is_some() {
                    tr("Import a new edition")
                } else {
                    tr("Import PDF, DOCX or Markdown")
                }
                .into(),
            ),
        });
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let selected = prompt
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result.map_err(|error| error.to_string()));
            let folder = library.folder.clone();
            let current = |view: &Self| {
                view.active == campaign
                    && view.library().is_some_and(|active| active.folder == folder)
            };
            let result = match selected {
                Ok(Some(paths))
                    if !paths.is_empty()
                        && this.update(cx, |view, _| current(view)).unwrap_or(false) =>
                {
                    runtime
                        .spawn_blocking(move || {
                            reference_files::import(&library.folder, paths, replace)
                                .map_err(|error| error.to_string())
                        })
                        .await
                        .map_err(|error| error.to_string())
                        .and_then(|result| result)
                        .map(Some)
                }
                Ok(_) => Ok(None),
                Err(error) => Err(error),
            };
            let _ = this.update(cx, |view, cx| {
                view.importing_references = false;
                if !current(view) {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(Some(references)) => {
                        view.invalidate_passages();
                        view.references = references;
                        view.reference_reader = Default::default();
                        view.nav.tools = true;
                        view.inspector = Page::Reference;
                        view.assistant.open = false;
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

    fn rename_session(&mut self, cx: &mut Context<Self>) {
        let (Some(Dialog::RenameSession { id, name }), Some(library)) =
            (&self.dialog, self.library())
        else {
            return;
        };
        let session = *id;
        let result = archive::rename_session(&library.folder, session, name.read(cx).as_str());
        if self.result(result, cx).is_some() {
            self.dialog = None;
            self.refresh_sessions([session], cx);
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
            self.invalidate_passages();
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
            self.error = Some(tr("Enter a session name and choose at least two sessions.").into());
            cx.notify();
            return;
        }
        let ids = ids.clone();
        let audio = *audio;
        let codec = self.audio_settings().codec.clone();
        let campaign = self.active;
        self.dialog = None;
        self.merging = true;
        self.status = tr("Merging sessions…").into();
        cx.notify();
        let job = self.runtime.spawn_blocking(move || {
            merge::sessions(&library, &name, &ids, audio, &codec).map_err(|error| error.to_string())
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
                        view.status = "Ready".into();
                        view.inform(tr("Merge finished"), cx);
                        if view.active == campaign {
                            view.session = Some(id);
                            view.page = Page::Transcript;
                            view.reload(cx);
                            view.select_recording(cx);
                        }
                    }
                    Err(error) => {
                        view.error = Some(error);
                        view.status = "Ready".into();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn header(&self, window: &Window, cx: &Context<Self>) -> Div {
        let layout = titlebar::buttons(window, cx);
        let locked = self.dialog.is_some();
        let navigation_locked = locked || self.wizard_navigation_guarded();
        let shield = |region: Div| {
            region
                .opacity(0.5)
                .child(div().absolute().inset_0().occlude())
        };
        let campaign = self
            .current_campaign()
            .map(|campaign| campaign.name.as_str())
            .unwrap_or_else(|| tr("Campaigns"));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .border_b_1()
            .border_color(color(BORDER))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .h(px(titlebar::CAPTION_HEIGHT))
                    .children(self.caption_controls(layout.left, window, cx))
                    .child(titlebar::drag_region(
                        div()
                            .flex_1()
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(label("Power Word Quill").text_size(ui_px(12.))),
                        window,
                    ))
                    .children(self.caption_controls(layout.right, window, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(titlebar::ROW_HEIGHT))
                    .px_4()
                    .child(self.emblem(cx))
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .flex()
                            .items_center()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(2.))
                                    .child(
                                        self.picker(
                                            Menu::Campaigns,
                                            picker_button("campaign", campaign.to_owned())
                                                .text_size(ui_px(16.))
                                                .font_weight(gpui::FontWeight::BOLD)
                                                .rounded_r_none()
                                                .h(ui_px(28.))
                                                .max_w(
                                                    if window.viewport_size().width < ui_px(1200.) {
                                                        px(128.)
                                                    } else {
                                                        px(205.)
                                                    },
                                                ),
                                            cx,
                                        ),
                                    )
                                    .when(!self.settings.demo && self.demo.is_none(), |row| {
                                        row.child(self.connection_control(cx))
                                    })
                                    .child({
                                        // Reserve a fixed place even before the first campaign exists.
                                        let active =
                                            self.current_campaign().map(|campaign| campaign.id);
                                        let help = if active.is_some() {
                                            tr("Edit campaign")
                                        } else {
                                            tr("Create or choose a campaign first.")
                                        };
                                        control("edit-campaign")
                                            .flex_none()
                                            .rounded_l_none()
                                            .w(px(27.))
                                            .h(ui_px(28.))
                                            .p_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .aria_label(tr("Edit campaign"))
                                            .aria_disabled(active.is_none())
                                            .tab_stop(active.is_some())
                                            .child(glyph(
                                                "edit.svg",
                                                18.,
                                                if active.is_some() { ACCENT } else { MUTED },
                                            ))
                                            .tooltip(move |_, cx| {
                                                cx.new(|_| ReferenceTooltip(help.into())).into()
                                            })
                                            .when(active.is_none(), |button| {
                                                button.cursor_default().opacity(0.65)
                                            })
                                            .when_some(active, |button, id| {
                                                button.on_click(cx.listener(
                                                    move |v, _, window, cx| {
                                                        v.campaign_dialog(Some(id), window, cx)
                                                    },
                                                ))
                                            })
                                    }),
                            )
                            .when(navigation_locked, shield),
                    )
                    .child(div().flex_none().w(px(1.)).h(px(20.)).bg(color(BORDER)))
                    .child(
                        self.workspace_tabs(window, cx)
                            .when(navigation_locked, shield),
                    )
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .child(
                                tool_button("show-assistant", "panel.svg", tr("Toggle assistant"))
                                    .aria_toggled(self.assistant.open.into())
                                    .on_click(cx.listener(|v, _, window, cx| {
                                        v.toggle_assistant(window, cx);
                                    })),
                            )
                            .when(locked, shield),
                    )
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .gap_1()
                            .when(!self.settings.demo, |row| {
                                row.child(
                                    tool_button("preferences", "settings.svg", tr("Settings"))
                                        .on_click(cx.listener(|v, _, _, cx| v.open_settings(cx))),
                                )
                            })
                            .child(self.theme_toggle(cx))
                            .when(locked, shield),
                    )
                    .child(
                        div()
                            .relative()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(self.live.is_none() && !self.settings.demo, |row| {
                                let action = tr("Capture");
                                #[cfg(target_os = "macos")]
                                let action =
                                    if self.sources.first() == Some(&CaptureSource::FindDiscord) {
                                        CaptureSource::FindDiscord.label()
                                    } else {
                                        action
                                    };
                                let start = control("start")
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(glyph("record.svg", 14., BACKGROUND))
                                    .child(self.magic.lettering(
                                        if matches!(self.capture, CaptureState::Sharing(_)) {
                                            tr("Start transcript")
                                        } else if matches!(self.capture, CaptureState::Choosing) {
                                            tr("Choosing…")
                                        } else if matches!(self.capture, CaptureState::Stopping) {
                                            tr("Stopping…")
                                        } else {
                                            action
                                        },
                                    ))
                                    .rounded_r_none()
                                    .bg(color(ACCENT))
                                    .text_color(color(BACKGROUND));
                                let start = if matches!(self.capture, CaptureState::Ready)
                                    && self.sources.is_empty()
                                {
                                    self.picker(Menu::Sources, start, cx)
                                } else {
                                    start.on_click(cx.listener(|v, _, _, cx| {
                                        if matches!(v.capture, CaptureState::Ready) {
                                            if let Some(source) = v.sources.first().copied() {
                                                v.share(source, cx);
                                            }
                                        } else if matches!(v.capture, CaptureState::Sharing(_)) {
                                            v.start_recording(false, cx);
                                        }
                                    }))
                                };
                                row.child(start).child(
                                    self.picker(
                                        Menu::Sources,
                                        control("capture-options")
                                            .h(ui_px(18.) + px(6.))
                                            .flex()
                                            .items_center()
                                            .ml(px(-6.))
                                            .rounded_l_none()
                                            .bg(color(ACCENT))
                                            .aria_label(tr("Capture options"))
                                            .child(glyph("chevron-down.svg", 14., BACKGROUND)),
                                        cx,
                                    ),
                                )
                            })
                            .when_some(self.live.as_ref(), |row, live| {
                                if live.stopping {
                                    row.child(label(tr("Finishing…")))
                                } else if !live.started {
                                    row.child(
                                        button("stop", tr("Cancel"))
                                            .text_color(color(DANGER))
                                            .on_click(
                                                cx.listener(|v, _, _, cx| v.stop_recording(cx)),
                                            ),
                                    )
                                } else {
                                    row.child(self.picker(
                                        Menu::Quick(live.id),
                                        tool_button(
                                            "quick-marker",
                                            "bookmark.svg",
                                            tr("Quick markers"),
                                        ),
                                        cx,
                                    ))
                                    .child(self.recording_bar(live, window, cx))
                                }
                            })
                            .when(locked, shield),
                    )
                    .child({
                        let name = if self.settings.demo {
                            Some("demo")
                        } else {
                            self.server.account_name()
                        };
                        let label = if name.is_some() {
                            tr("PWQ Server")
                        } else {
                            tr("Sign in")
                        };
                        div()
                            .relative()
                            .flex_none()
                            .child(self.picker(Menu::Account, controls().avatar(name, label), cx))
                            .when(locked, shield)
                    }),
            )
    }

    fn toolbar(&self, window: &Window, cx: &Context<Self>) -> Div {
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
                    tr("Live session").into()
                } else {
                    tr("All sessions").into()
                }
            });
        let in_bin = self.page == Page::Bin;
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .py_3()
            .border_b_1()
            .border_color(color(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        if !in_bin && self.session.is_some() {
                            heading(session.clone())
                        } else {
                            self.section_title(if in_bin { tr("Bin") } else { tr("Transcript") })
                        }
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(ui_px(25.))
                        .line_height(ui_px(30.))
                        .font_weight(gpui::FontWeight::SEMIBOLD),
                    )
                    .child(self.session_tools(cx))
                    .when_some(self.gm_actor_picker(cx), |row, picker| row.child(picker))
                    .child(
                        control("review-queue")
                            .flex()
                            .items_center()
                            .gap_1()
                            .bg(color(BACKGROUND))
                            .text_color(color(ACCENT))
                            .child(glyph("checklist.svg", 15., ACCENT))
                            .aria_label(tr("Review Queue"))
                            .child(self.magic.lettering(tr("Review")))
                            .on_click(cx.listener(|view, _, window, cx| {
                                window.focus(&view.focus, cx);
                                view.open_review_queue(cx);
                            })),
                    )
                    .child(
                        icon_switch(
                            "follow-live",
                            "Follow live",
                            self.follow_live,
                            self.follow_live.then_some("broadcast.svg"),
                        )
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.toggle_follow(cx);
                        })),
                    )
                    .child(self.picker(
                        Menu::TranscriptActions,
                        tool_button(
                            "transcript-actions",
                            "ellipsis.svg",
                            tr("Transcript actions"),
                        ),
                        cx,
                    ))
                    .when(!in_bin && self.active.is_some(), |row| {
                        row.child(self.picker(
                            Menu::Export,
                            tool_button("export", "export.svg", tr("Export")),
                            cx,
                        ))
                    })
                    .child(
                        tool_button(
                            "toggle-bin",
                            if in_bin { "back.svg" } else { "bin.svg" },
                            if in_bin {
                                tr("Back to transcript")
                            } else {
                                tr("Open transcript Bin")
                            },
                        )
                        .relative()
                        .when(!in_bin, |button| button.children(self.magic.bin_visitor()))
                        .on_click(cx.listener(|v, _, _, cx| {
                            v.selection = Default::default();
                            v.menu = None;
                            v.page = if v.page == Page::Bin {
                                Page::Transcript
                            } else {
                                Page::Bin
                            };
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .pl_2()
                            .rounded_md()
                            .bg(color(PANEL))
                            .relative()
                            .children(self.find_suggestions(window, cx))
                            .child(glyph("search.svg", 14., MUTED))
                            .child(
                                input(
                                    "search",
                                    &self.search,
                                    tr("Search dialogue, speakers or references"),
                                )
                                .capture_action(cx.listener(
                                    |v, action: &gpui_base::input::Enter, window, cx| {
                                        cx.stop_propagation();
                                        if action.shift || !v.accept_find(window, cx) {
                                            v.step_find(action.shift, cx);
                                        }
                                    },
                                ))
                                .capture_action(cx.listener(
                                    |v, _: &gpui_base::input::Escape, window, cx| {
                                        cx.stop_propagation();
                                        if !v.dismiss_find(window, cx) {
                                            v.set_search("", cx);
                                            window.focus(&v.focus, cx);
                                        }
                                    },
                                ))
                                .bg(color(PANEL))
                                .border_0()
                                .flex_1()
                                .min_w_0(),
                            )
                            .when(
                                !self.search.read(cx).as_str().trim().is_empty() && !in_bin,
                                |row| {
                                    if self.find.applied
                                        != self
                                            .highlight_view
                                            .categories
                                            .resolve(self.search.read(cx).as_str().trim())
                                    {
                                        return row.child(
                                            tool_button(
                                                "apply-find",
                                                "search.svg",
                                                tr("Apply search"),
                                            )
                                            .on_click(
                                                cx.listener(|v, _, _, cx| v.step_find(false, cx)),
                                            ),
                                        );
                                    }
                                    let current = self.find_result.and_then(|id| {
                                        self.timeline.rows.iter().position(|r| r.id == id)
                                    });
                                    let count = self.timeline.rows.len();
                                    if let Some(status) = self.timeline.query_status() {
                                        return row.child(label(status));
                                    }
                                    row.child(label(current.map_or_else(
                                        || crate::i18n::tr_format!("{count} results", [count]),
                                        |i| format!("{} / {count}", i + 1),
                                    )))
                                    .child(
                                        tool_button(
                                            "find-prev",
                                            "previous.svg",
                                            tr("Previous match"),
                                        )
                                        .on_click(cx.listener(|v, _, _, cx| v.step_find(true, cx))),
                                    )
                                    .child(
                                        tool_button("find-next", "next.svg", tr("Next match"))
                                            .on_click(
                                                cx.listener(|v, _, _, cx| v.step_find(false, cx)),
                                            ),
                                    )
                                },
                            )
                            .when(!self.search.read(cx).as_str().is_empty(), |row| {
                                row.child(
                                    tool_button("clear-search", "close.svg", tr("Clear search"))
                                        .on_click(cx.listener(|view, _, window, cx| {
                                            view.set_search("", cx);
                                            window
                                                .focus(&view.search.read(cx).focus_handle(cx), cx);
                                        })),
                                )
                            })
                            .when(self.active.is_some() && !in_bin, |row| {
                                row.child(
                                    self.picker(
                                        Menu::SavedSearches,
                                        tool_button(
                                            "saved-searches",
                                            "bookmark.svg",
                                            tr("Saved searches"),
                                        )
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .child(glyph(
                                            "chevron-down.svg",
                                            10.,
                                            MUTED,
                                        )),
                                        cx,
                                    ),
                                )
                            }),
                    )
                    .child(self.picker(
                        Menu::Sessions,
                        picker_button("sessions", session).max_w(px(235.)),
                        cx,
                    ))
                    .when_some(self.session, |bar, id| {
                        if self.transcript.as_ref().is_some_and(|data| {
                            data.sessions.iter().any(|s| s.id == id && s.read_only)
                        }) {
                            return bar.child(
                                tool_button("unlock-session", "lock.svg", tr("Unlock session"))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.lock_session(id, false, cx)
                                    })),
                            );
                        }
                        bar.child(
                            tool_button("rename-session", "edit.svg", tr("Rename session"))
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
                        tool_button("merge", "merge.svg", tr("Merge sessions"))
                            .on_click(cx.listener(|v, _, _, cx| v.merge_dialog(cx))),
                    ),
            )
    }

    fn inspector_panel(&self, content: Stateful<Div>, cx: &Context<Self>) -> Div {
        use quill_design::navigation::SessionTool;
        let tabs = SessionTool::ALL.map(|tool| {
            let page = match tool {
                SessionTool::References => Page::Reference,
                SessionTool::Highlights => Page::Highlights,
                SessionTool::Actors => Page::Actors,
                SessionTool::Curate => Page::Curate,
            };
            (page, tr(tool.title()))
        });
        div()
            .flex()
            .flex_col()
            .w(px(SessionTool::WIDTH))
            .flex_none()
            .bg(color(SIDEBAR))
            .border_l_1()
            .border_color(color(BORDER))
            .child(
                div()
                    .id("inspector-tabs")
                    .role(Role::TabList)
                    .m_4()
                    .mb_0()
                    .flex()
                    .p_1()
                    .rounded_lg()
                    .bg(color(BACKGROUND))
                    .children(tabs.into_iter().map(|(page, title)| {
                        control(("inspector", page as usize))
                            .role(Role::Tab)
                            .aria_selected(self.inspector == page)
                            .child(self.magic.lettering(title))
                            .flex_1()
                            .px_0()
                            .text_center()
                            .text_size(ui_px(13.))
                            .bg(color(BACKGROUND))
                            .text_color(color(MUTED))
                            .when(self.inspector == page, |tab| {
                                tab.bg(color(BORDER)).text_color(color(TEXT))
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                view.inspector = page;
                                if page == Page::Curate {
                                    view.load_chapters(cx);
                                }
                                view.menu = None;
                                view.highlight_menu = None;
                                cx.notify();
                            }))
                    })),
            )
            .child(content)
    }

    fn seek_entry(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.set_search("", cx);
        self.follow_live = false;
        self.jump_target = Some(id);
        cx.notify();
    }

    fn add_manual_entry(
        &mut self,
        id: Uuid,
        content: Option<(f64, EntryContent, Vec<quill_core::timing::Word>)>,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(data), Some(library)) = (&self.transcript, self.library()) else {
            return false;
        };
        let Some(session) = self.line(id).map(|l| l.session) else {
            return false;
        };
        let data = match data.scope(Some(session)) {
            Ok(value) => value,
            Err(error) => {
                self.error = Some(error.to_string());
                return false;
            }
        };
        let Some(index) = data.lines.iter().position(|line| line.id == id) else {
            return false;
        };
        if data.binned.contains(&id) || self.merging {
            return false;
        }
        let anchor = &data.lines[index];
        let length = content.as_ref().map_or_else(
            || anchor.duration_ms.unwrap_or(0) as f64 / 1000.,
            |(offset, _, _)| *offset,
        );
        let shift = data.lines[index + 1..]
            .iter()
            .find(|line| line.session == anchor.session)
            .map_or(length, |next| length.min((next.time - anchor.time).max(0.)));
        let (content, words) = content.map_or_else(
            || (EntryContent::recovered(String::new()), Vec::new()),
            |(_, draft, words)| (draft, words),
        );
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
            tag: content.tag,
            original_text: None,
            speaker_durations_ms: None,
            audio_session_id: anchor.audio_session_id,
            recording_offset: anchor.recording_offset.map(|offset| offset + shift),
            origin_line_id: None,
            words,
            indexed_confidence: None,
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
                self.feeds.insert((library.folder, line.session));
            }
            self.refresh_sessions([line.session], cx);
            if self.session.is_some_and(|session| session != line.session) {
                self.session = Some(line.session);
                self.select_recording(cx);
            }
            self.seek_entry(line.id, cx);
            return true;
        }
        false
    }

    fn show_passage_menu(
        &mut self,
        id: Uuid,
        state: &Field,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selected = state.update(cx, |text, cx| text.selected_range(window, cx));
        self.highlight_menu = selected
            .filter(|range| !range.is_empty())
            .map(|range| (id, range));
        cx.notify();
    }

    fn transcript_row(&mut self, line: &Line, surface: gpui::Rgba, cx: &mut Context<Self>) -> Div {
        let id = line.id;
        // Matching a document library per rendered row on every meter tick
        // scales poorly during capture. Invalidate when the text or library changes.
        let (text, links) = self.passages.entry(id).or_insert_with(|| {
            (
                field(line.text.clone(), cx),
                self.references.passage_links(line.id, &line.text),
            )
        });
        if text.read(cx).as_str() != line.text {
            text.update(cx, |text, cx| text.emplace(&line.text, cx));
            *links = self.references.passage_links(line.id, &line.text);
        }
        let reference_links = links.clone();
        let selected_text = text.clone();
        let marks = self.passage_marks(line);
        let tint = Self::passage_colours(&marks, &selected_text, surface);
        let key = Self::highlight_key(line, surface, marks);
        let rewhisper_enabled = self.live.is_none() && !self.merging && self.rewhispering.is_none();
        let rewhisper_label = if self.rewhispering == Some(id) {
            tr("Rewhispering…")
        } else {
            tr("Rewhisper this entry from its recording")
        };
        let actor_label = line.actor.clone().unwrap_or_else(|| tr("Actor").into());
        let time = store::clock(line.time);
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .pl_3()
            .pr(px(self.timeline.targets.inset()))
            .py(px(6.))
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
                            .gap_1()
                            .child(glyph(
                                if line.source == "Microphone" {
                                    "mic.svg"
                                } else {
                                    "headphones.svg"
                                },
                                13.,
                                MUTED,
                            ))
                            .child(
                                control(SharedString::from(format!("play-{id}")))
                                    .aria_label(crate::i18n::tr_format!(
                                        "Play {} at {time}",
                                        [time],
                                        tr(&line.source)
                                    ))
                                    .px_1()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(glyph("play.svg", 14., SECONDARY))
                                    .child(
                                        label(time)
                                            .font_family(if cfg!(target_os = "macos") {
                                                "Menlo"
                                            } else if cfg!(target_os = "windows") {
                                                "Consolas"
                                            } else {
                                                "DejaVu Sans Mono"
                                            })
                                            .text_size(ui_px(11.))
                                            .text_color(color(SECONDARY)),
                                    )
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        window.focus(&view.focus, cx);
                                        view.play_line(id, cx);
                                    })),
                            )
                            .child(
                                tool_button(
                                    SharedString::from(format!("marker-{id}")),
                                    "bookmark.svg",
                                    tr("Start a chapter or scene here"),
                                )
                                .on_click(cx.listener(
                                    move |v, _, window, cx| v.edit_marker(id, None, window, cx),
                                )),
                            )
                            .child(self.cite_buttons(id, cx))
                            .when(self.settings.show_confidence, |row| {
                                row.child(self.confidence_badge(line, reference_links.len()))
                            })
                            .children(key),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                self.picker(
                                    Menu::Actor(id),
                                    picker_button(
                                        SharedString::from(format!("actor-{id}")),
                                        actor_label,
                                    )
                                    .max_w(px(215.))
                                    .when_some(
                                        line.actor.as_deref().and_then(|name| {
                                            self.highlight_view.categories.identity(name, surface)
                                        }),
                                        |button, ink| button.text_color(ink),
                                    )
                                    .aria_label(tr("Change actor for this and subsequent entries")),
                                    cx,
                                ),
                            )
                            .child(
                                tool_button(
                                    SharedString::from(format!("edit-{id}")),
                                    "edit.svg",
                                    tr("Edit transcript entry"),
                                )
                                .on_click(cx.listener(
                                    move |view, _, window, cx| view.open_edit(id, window, cx),
                                )),
                            )
                            .child(
                                tool_button(
                                    SharedString::from(format!("rewhisper-{id}")),
                                    "ear.svg",
                                    rewhisper_label,
                                )
                                .aria_disabled(!rewhisper_enabled)
                                .tab_stop(rewhisper_enabled)
                                .when(!rewhisper_enabled, |button| {
                                    button.opacity(0.5).cursor_default()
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
                                tool_button(
                                    SharedString::from(format!("history-{id}")),
                                    "history.svg",
                                    tr("Revision history and undo"),
                                )
                                .on_click(
                                    cx.listener(move |view, _, _, cx| {
                                        view.revision_history(id, cx)
                                    }),
                                ),
                            )
                            .child(
                                tool_button(
                                    SharedString::from(format!("bin-{id}")),
                                    "bin.svg",
                                    tr("Bin transcript entry"),
                                )
                                .on_click(
                                    cx.listener(move |view, _, _, cx| view.bin_entry(id, cx)),
                                ),
                            ),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("passage-{id}")))
                    .relative()
                    .child(field_view(&selected_text, "", true, true))
                    .children(tint)
                    .map(|passage| {
                        self.decorate_passage(passage, line, &selected_text, surface, cx)
                    })
                    .text_size(px(14. * self.timeline.text_scale()))
                    .line_height(px(19. * self.timeline.text_scale()))
                    .w_full()
                    .min_h(px(19.))
                    // The speaker, actor and action controls must never arm the hold timer.
                    .capture_any_mouse_down(cx.listener(
                        move |view, event: &MouseDownEvent, window, cx| {
                            // Handle editing and highlights before the read-only editor handles text selection.
                            match (event.button, event.click_count) {
                                (MouseButton::Right, _) => {
                                    view.show_passage_menu(id, &selected_text, window, cx);
                                    cx.stop_propagation();
                                }
                                (MouseButton::Left, 2) => {
                                    view.open_edit(id, window, cx);
                                    cx.stop_propagation();
                                }
                                _ => view.passage_press(id, event, window, cx),
                            }
                        },
                    )),
            )
            .when(
                self.highlight_menu
                    .as_ref()
                    .is_some_and(|(line, _)| *line == id),
                |row| {
                    row.child(div().flex().flex_wrap().gap_2().children([false, true].map(
                        |local_only| {
                            button(
                                ("save-highlight", usize::from(local_only)),
                                if local_only {
                                    tr("Highlight privately")
                                } else {
                                    tr("Highlight selection")
                                },
                            )
                            .on_click(cx.listener(
                                move |view, _, window, cx| {
                                    if let Some((_, range)) = view.highlight_menu.take() {
                                        view.save_highlight(id, range, local_only, window, cx);
                                    }
                                },
                            ))
                        },
                    )))
                },
            )
            .when(!reference_links.is_empty(), |row| {
                row.child(
                    div().flex().flex_wrap().gap_2().children(
                        reference_links
                            .into_iter()
                            .filter_map(|(citation, evidence)| {
                                let (document, section) = self.references.get(&citation)?;
                                let id = SharedString::from(format!(
                                    "reference-{}-{}",
                                    citation.document, citation.section
                                ));
                                let mut preview = format!(
                                    "{} · {}\n{}",
                                    document.title,
                                    section.heading,
                                    section.preview()
                                );
                                if document.archived() {
                                    preview = format!("{}\n{preview}", tr("Previous edition"));
                                }
                                if self.settings.show_confidence {
                                    let hint = match evidence {
                                        Evidence::Title => tr("Heading match"),
                                        Evidence::Identifier => tr("Section identifier match"),
                                        Evidence::Parent => tr("Broader section match"),
                                        Evidence::Ambiguous => tr("Several possible matches"),
                                    };
                                    preview = format!("{hint}\n{preview}");
                                }
                                Some(
                                    button(
                                        id,
                                        document.edition().map_or_else(
                                            || section.label().to_owned(),
                                            |n| format!("{} · v{n}", section.label()),
                                        ),
                                    )
                                    .rounded_full()
                                    .px_3()
                                    .py(px(2.))
                                    .border_1()
                                    .border_color(color(QUILL).alpha(0.55))
                                    .bg(reference_fill())
                                    .text_color(color(DIE))
                                    .tooltip(move |_, cx| {
                                        cx.new(|_| ReferenceTooltip(preview.clone())).into()
                                    })
                                    .on_click(cx.listener(
                                        move |view, _, window, cx| {
                                            view.open_reference(&citation, window, cx)
                                        },
                                    )),
                                )
                            }),
                    ),
                )
            })
    }

    fn transcript_list(&self, cx: &Context<Self>) -> AnyElement {
        if self.timeline.rows.is_empty() {
            if self.archive_load.is_some() {
                let mut preview = div().flex_1().overflow_hidden().flex().flex_col().gap_1();
                if self.find.applied.is_empty() && self.session.is_none() {
                    for line in &self.archive_preview {
                        preview = preview.child(
                            card()
                                .flex_none()
                                .p_3()
                                .child(
                                    label(format!(
                                        "{}  ·  {}",
                                        line.speaker,
                                        store::clock(line.time)
                                    ))
                                    .text_color(color(ACCENT)),
                                )
                                .child(div().whitespace_normal().child(line.text.clone())),
                        );
                    }
                }
                if self.archive_preview.is_empty()
                    || !self.find.applied.is_empty()
                    || self.session.is_some()
                {
                    preview = preview.child(label(tr("Loading sessions…")));
                }
                return preview.into_any_element();
            }
            if self.active.is_none() {
                return div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(theme::brand_mark(76.))
                    .child(self.section_title(tr("Start a transcript")))
                    .child(label(tr("Create your first campaign.")))
                    .child(
                        control("first-campaign")
                            .child(self.magic.lettering(tr("New Campaign")))
                            .mt_2()
                            .bg(color(ACCENT))
                            .text_color(color(BACKGROUND))
                            .on_click(
                                cx.listener(|v, _, window, cx| v.campaign_dialog(None, window, cx)),
                            ),
                    )
                    .into_any_element();
            }
            return div()
                .p_8()
                .child(label(if self.live.is_some() {
                    tr("Listening for speech…")
                } else if !self.find.applied.is_empty() {
                    tr("No matching transcript entries.")
                } else {
                    tr("No transcript entries in this session.")
                }))
                .into_any_element();
        }

        gpui::list(
            self.transcript_scroll.clone(),
            cx.processor(|view, index, _, cx| view.transcript_item(index, cx).into_any_element()),
        )
        .size_full()
        .pb(self.block_padding())
        .into_any_element()
    }

    fn transcript_item(&mut self, index: usize, cx: &mut Context<Self>) -> Div {
        let Some(&timeline::Row {
            index: source,
            id,
            first,
            last,
            date,
        }) = self.timeline.rows.get(index)
        else {
            return div();
        };
        let Some(line) = self
            .transcript
            .as_ref()
            .and_then(|t| t.cached(source))
            .filter(|l| l.id == id)
            .cloned()
        else {
            self.request_pages(index, cx);
            return div().h(px(86.)).w_full().bg(color(PANEL));
        };
        // Keep selectable text state for nearby rows, not for every line ever visited.
        if self.passages.len() >= 128 && !self.passages.contains_key(&id) {
            let range = index.saturating_sub(40)..(index + 41).min(self.timeline.rows.len());
            let nearby = &self.timeline.rows[range];
            self.passages
                .retain(|key, _| nearby.iter().any(|r| r.id == *key));
        }
        let line = &line;
        let mut rows = Vec::with_capacity(3);
        if date {
            rows.push(
                div()
                    .flex_none()
                    .mt_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(label(store::day_label(line.time)))
                    .child(div().flex_1().h(px(1.)).bg(color(BORDER))),
            );
        }
        let id = line.id;
        let multi = self.selection.active();
        let speech = line.foundry.is_none();
        let status_change = speech
            && !first
            && index > 0
            && self
                .transcript
                .as_ref()
                .and_then(|t| t.cached(self.timeline.rows[index - 1].index))
                .is_some_and(|prev| prev.tag != line.tag);
        let selected = self.selection.contains(id);
        let found = !multi && self.find_result == Some(id);
        let surface = if selected || found {
            color(SELECTED)
        } else {
            color(PANEL)
        };
        let (above, below) = self.selection.adjacent(&self.timeline.rows, index);
        // The divider belongs to the preceding list item. Its lower half
        // is the top of the next passage inside a speaker panel.
        const HALF_DIVIDER: f32 = 5.;
        let rounded_top = if selected { !above } else { first };
        let start = if first { 1. } else { -HALF_DIVIDER };
        let inset = if selected {
            // Selection adds its outline inside the existing panel sides.
            gpui::point(3., if above { start } else { 2. })
        } else if found {
            gpui::point(2., 2.)
        } else {
            gpui::point(1., start)
        };
        let body = if let Some(event) = &line.foundry {
            self.foundry_card(line, event, cx)
        } else {
            self.transcript_row(line, surface, cx)
        };
        rows.push(
            div()
                .relative()
                .when(first && (index != 0 || date), |row| row.mt(px(4.)))
                .child(
                    div()
                        .id(("transcript-item", index))
                        .role(Role::ListItem)
                        .aria_position_in_set(index + 1)
                        .aria_size_of_set(self.timeline.rows.len())
                        .aria_label(format!("{} · {}", line.speaker, store::clock(line.time)))
                        .when(speech, |row| row.aria_selected(selected))
                        .when(speech && !multi, |row| {
                            row.capture_any_mouse_down(cx.listener(
                                move |view, event, window, cx| {
                                    view.selection_press(id, event, window, cx)
                                },
                            ))
                        })
                        .flex_none()
                        .relative()
                        .bg(surface)
                        .when(speech, |row| row.min_h(px(self.timeline.targets.row())))
                        .border_x_1()
                        .when(first, |row| {
                            // Keep the group inset without breaking the selection outline.
                            if selected {
                                row.pt(px(1.))
                            } else {
                                row.border_t_1()
                            }
                        })
                        .border_color(if selected {
                            color(SELECTED)
                        } else {
                            color(BORDER)
                        })
                        .when(found, |row| {
                            row.bg(color(SELECTED))
                                .border_2()
                                .border_color(color(ACCENT))
                        })
                        .when(!speech, |row| {
                            row.rounded_t_lg().border_color(color(FOUNDRY))
                        })
                        .when(first && speech, |row| {
                            row.when(!selected || !above, |r| r.rounded_t_lg())
                                .child(self.speaker_header(line, surface, cx))
                        })
                        .when(last, |row| {
                            if selected {
                                row.pb(px(1.)).when(!below, |r| r.rounded_b_lg())
                            } else {
                                row.rounded_b_lg().border_b_1()
                            }
                        })
                        .when(status_change, |row| {
                            row.child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .pt_1()
                                    .pr(px(self.timeline.targets.inset()))
                                    .child(self.classification_picker(line, surface, cx)),
                            )
                        })
                        .child(body)
                        .when(multi && speech, |row| {
                            row.child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .block_mouse_except_scroll()
                                    .capture_any_mouse_down(cx.listener(
                                        move |v, event, window, cx| {
                                            v.selection_press(id, event, window, cx)
                                        },
                                    ))
                                    .when(selected, |overlay| {
                                        overlay
                                            .border_x_2()
                                            .border_color(color(ACCENT))
                                            .when(!above, |s| s.border_t_2().rounded_t_lg())
                                            .when(!below, |s| s.border_b_2().rounded_b_lg())
                                    }),
                            )
                        }),
                )
                .when(speech, |row| {
                    row.child(self.tag_strip(line, surface, rounded_top, inset, cx))
                }),
        );
        if index + 1 < self.timeline.rows.len() {
            let joins = selected && below;
            let next_first = self.timeline.rows[index + 1].first;
            rows.push(
                div()
                    .flex_none()
                    .h(px(HALF_DIVIDER * 2.))
                    .when(!last && !joins, |row| {
                        row.bg(color(PANEL))
                            .border_x_1()
                            .border_color(color(BORDER))
                    })
                    .when(joins, |row| {
                        row.bg(color(SELECTED))
                            .border_x_1()
                            .border_color(color(SELECTED))
                            .child(
                                div()
                                    .absolute()
                                    .inset_0()
                                    .border_x_2()
                                    .border_color(color(ACCENT))
                                    .when(next_first, |d| d.bottom(px(-4.)).bg(color(SELECTED))),
                            )
                    })
                    .relative()
                    .flex()
                    .items_center()
                    .justify_between()
                    .when(!joins, |row| {
                        row.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(HALF_DIVIDER - 1.))
                                .h(px(1.))
                                .bg(color(BORDER)),
                        )
                    })
                    .when(!multi && self.insert_hover == Some(id), |row| {
                        row.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .top(px(HALF_DIVIDER - 2.))
                                .h(px(4.))
                                .bg(rgb(0x399661)),
                        )
                    })
                    .when(
                        !multi
                            && self.dialog.is_none()
                            && self.menu.is_none()
                            && self.review_queue.is_none(),
                        |row| row.child(gpui::deferred(self.insert_control(id, cx))),
                    ),
            );
        }
        div().w_full().px(px(16.)).flex().flex_col().children(rows)
    }

    fn speaker_header(&self, line: &Line, surface: gpui::Rgba, cx: &Context<Self>) -> Div {
        div()
            .pl_3()
            .pr(px(self.timeline.targets.inset()))
            .pt_2()
            .flex()
            .items_center()
            .justify_between()
            .child(
                self.picker(
                    Menu::Speaker(line.id),
                    speaker_button(
                        SharedString::from(format!("speaker-{}", line.id)),
                        line.speaker.clone(),
                    )
                    .px_0()
                    .py_0()
                    .text_size(ui_px(14.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(
                        self.highlight_view
                            .categories
                            .identity(&line.speaker, surface)
                            .unwrap_or_else(|| color(ACCENT)),
                    ),
                    cx,
                ),
            )
            .child(self.classification_picker(line, surface, cx))
    }

    fn content(&self, page: Page, cx: &Context<Self>) -> Stateful<Div> {
        let scroll = div()
            .id(match page {
                Page::Actors => "actors-scroll",
                Page::Curate => "curate-scroll",
                Page::Reference => "reference-scroll",
                Page::Highlights => "highlights-scroll",
                Page::Bin => "bin-scroll",
                Page::Transcript => "transcript-scroll",
            })
            .flex_1()
            .min_h_0()
            .when(
                !matches!(page, Page::Transcript | Page::Reference),
                |scroll| scroll.overflow_y_scroll(),
            )
            .px_4()
            .py_3();
        let panel = match page {
            Page::Reference => return scroll.flex().flex_col().child(self.reference_page(cx)),
            Page::Transcript => {
                return scroll
                    .px_0()
                    .flex()
                    .flex_col()
                    .child(self.transcript_list(cx));
            }
            Page::Highlights => self.highlights_page(cx),
            Page::Actors => self.actors_page(cx),
            Page::Curate => self.chapters_page(cx),
            Page::Bin => self.bin_panel(cx),
        };
        scroll.child(panel)
    }

    fn edit_text_area(&self, text: &Field, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .id("edit-transcription")
                    .child(field_view(text, "", true, false))
                    // GPUI Kit handles Enter before a parent key-down listener.
                    // Capture only the submit action. The other chord retains
                    // the textarea's own selection, indentation and undo logic.
                    .capture_action(cx.listener(
                        |v, action: &gpui_base::input::Enter, window, cx| {
                            if fields::submits_edit(action, v.settings.shift_submits) {
                                window.prevent_default();
                                cx.stop_propagation();
                                v.submit_edit(cx);
                            } else {
                                cx.propagate();
                            }
                        },
                    ))
                    .min_h(px(100.))
                    .w_full()
                    .rounded_md()
                    .p_2()
                    .bg(color(BACKGROUND))
                    .border_1()
                    .border_color(color(BORDER))
                    .whitespace_normal(),
            )
            .child(label(if self.settings.shift_submits {
                tr("Shift+Enter submits · Enter adds a newline")
            } else {
                tr("Enter submits · Shift+Enter adds a newline")
            }))
    }

    fn render_dialog(&self, cx: &Context<Self>) -> Option<AnyElement> {
        if self.server_plugin_workspace().is_some() {
            return None;
        }
        let dialog = self.dialog.as_ref()?;
        let banner = match dialog {
            Dialog::Settings {
                page: SettingsPage::Theme,
                custom_fields,
                ..
            } => custom_fields.validation_banner(cx),
            _ => None,
        }
        .or_else(|| self.message_banner(cx));
        let width = match dialog {
            Dialog::Campaign { .. } => 600.,
            Dialog::SpeakerIdentities(_) => 470.,
            Dialog::NewActorGroup { .. }
            | Dialog::RenameActor { .. }
            | Dialog::RenameSession { .. }
            | Dialog::RenameReference { .. }
            | Dialog::Marker { .. } => 400.,
            Dialog::Settings { .. }
            | Dialog::Corrections(_)
            | Dialog::Storage(_)
            | Dialog::Developer(_)
            | Dialog::Statistics(_)
            | Dialog::ImportRecording(_)
            | Dialog::ShareCopy(_)
            | Dialog::Shortcuts(_)
            | Dialog::Room(_)
            | Dialog::About(_)
            | Dialog::Obsidian(_) => 720.,
            Dialog::SoundCheck(_) => 620.,
            Dialog::Foundry { .. } => 580.,
            _ => 520.,
        };
        let (heading, form, action): (String, _, _) = match dialog {
            Dialog::Plugins { removing, editor } => self.device_plugin_modal(removing.as_deref(),editor.as_deref(),cx),
            Dialog::Personal(form) => self.personal_form(form, cx),
            Dialog::Developer(form) => self.developer_form(form,cx),
            Dialog::SignIn => (tr("Sign in").into(), self.server_settings(cx), None),
            Dialog::SignOut(_) => (
                tr("Sign out").into(),
                div().child(tr("Sign out of PWQ Server?")),
                Some(button("confirm-sign-out", tr("Sign out")).on_click(
                    cx.listener(|app, _, window, cx| {
                        app.close_dialog(window, cx);
                        app.sign_out_server(cx);
                    }),
                )),
            ),
            Dialog::Templates {campaign, name, remove} => (tr("Session templates").into(), self.templates_form(*campaign, name, remove.as_deref(), cx), None),
            Dialog::SoundCheck(panel) => (tr("Sound Check").into(), self.sound_check_form(panel, cx), None),
            Dialog::Room(editor) => (
                tr("In-person table").into(),
                self.room_form(editor, cx),
                Some(button("start-room", tr("Start transcript"))
                    .on_click(cx.listener(|v, _, window, cx| v.save_room(true, window, cx)))),
            ),
            Dialog::PreparingCopy(_) => (tr("Preview").into(), div().child(tr("Loading…")), None),
            Dialog::ShareCopy(preview) => preview.dialog(cx),
            Dialog::EditorConsent(preview) => preview.dialog(cx),
            Dialog::FileConsent(preview) => preview.dialog(cx),
            Dialog::MutedCopy(preview) => preview.dialog(cx),
            Dialog::InspectRecording(_) => (tr("Import recording").into(), div().child(tr("Loading…")), None),
            Dialog::SpeakerCopy(copy) => copy.dialog(cx),
            Dialog::SpeakerIdentities(editor) => editor.dialog(cx),
            Dialog::ImportRecording(draft) => self.recording_import_dialog(draft, cx),
            Dialog::About(about) => (tr("About").into(), about.form(cx), None),
            Dialog::Obsidian(popup) => self.obsidian_dialog(popup, cx),
            Dialog::Shortcuts(guide) => (tr("Keyboard shortcuts").into(), self.shortcut_guide(guide,cx), None),
            Dialog::Replace(form) => (tr("Find and Replace").into(), self.replace_form(form,cx), None),
            Dialog::Marker { line, title, scene, marker, .. } => (
                if marker.is_some() { tr("Edit marker") } else { tr("New marker") }.into(),
                self.marker_form(*line, title, *scene, cx),
                Some(button("save-marker", tr("Save")).on_click(cx.listener(|v,_,_,cx| v.save_marker(cx)))),
            ),
            Dialog::Corrections(pending) => (tr("Offline corrections").into(), self.proposal_review(pending,cx),None),
            Dialog::Storage(view) => (tr("Storage Manager").into(), view.render(cx), None),
            Dialog::Statistics(report) => (tr("Session statistics").into(), report.render(cx), None),
            Dialog::Quick { folder, session, points, sharing } => (tr("Quick markers").into(), self.quick_list(folder, *session, points, sharing, cx), None),
            Dialog::Health { id, incidents } => (
                tr("Recording health").into(), self.health_report(*id, incidents, cx), None,
            ),
            Dialog::History { versions, .. } => (
                tr("Revision History").into(),self.history_form(versions,cx),None
            ),
            Dialog::UpdateNames(plan) => (
                tr("Update earlier transcripts?").into(), plan.form(),
                Some(button("update-names", tr("Update labels")).on_click(cx.listener(|v,_,_,cx|v.apply_rename(cx)))),
            ),
            Dialog::RenameActor { name, .. } => (
                tr("Rename actor").into(),
                div().flex().flex_col().gap_2()
                    .child(input("rename-actor-name", name, tr("Actor name")))
                    .child(label(tr("After saving, you can update matching transcript labels.")).whitespace_normal()),
                Some(button("save-actor-name", tr("Save"))
                    .on_click(cx.listener(|v, _, _, cx| v.submit_actor_name(cx)))),
            ),
            Dialog::NewActorGroup { name } => (
                tr("New actor group").into(),
                div().child(input("group-name", name, tr("Group name"))),
                Some(button("create-actor-group", tr("Create group"))
                    .on_click(cx.listener(|v, _, _, cx| v.submit_actor_group(cx)))),
            ),
            Dialog::BinSession { name, campaign, session } => (
                tr("Move session to Bin?").into(),
                div().whitespace_normal().child(crate::i18n::tr_format!("“{name}” and its recordings will move to the Bin. The JSONL file will be withdrawn. You can restore the session from the Bin.", [name]
                )).when(self.server.shares_session(*campaign,*session),|form|form.child(label(tr("This session will leave the shared catalogue on the next successful sync.")).mt_2().text_color(color(DANGER)).whitespace_normal()))
                  .when(self.active.is_some_and(|id|self.settings.whisper_vaults.contains_key(&id)), |form| {
                    form.child(label(tr("Obsidian notes stay in place. Choose whether to keep, archive or delete them when emptying the Bin.")).mt_2().whitespace_normal())
                }),
                Some(button("confirm-bin-session", tr("Move to Bin"))
                    .on_click(cx.listener(|v, _, _, cx| v.confirm_bin_session(cx)))),
            ),
            Dialog::EmptyBin(plan) => (
                tr("Empty this campaign’s bin?").into(),
                self.bin_form(plan,cx),
                Some(button("confirm-empty",tr("Permanently empty bin")).on_click(cx.listener(|v,_,_,cx|v.empty_bin(true,cx))))
            ),
            Dialog::Foundry {url, copied, excluded, ..} => (
                self.foundry_heading().into(),
                self.foundry_form(url, *copied, excluded, cx),
                self.registration_visible().then(||button("apply-foundry", tr("Use registration")).on_click(cx.listener(|v, _, _, cx| {
                    v.finish_foundry_dialog(true, cx);
                }))),
            ),
            Dialog::Campaign {
                section,
                next_guests,
                guests,
                foundry,
                learning,
                existing,
                name,
                server,
                vault,
                member,
                gm,
                members,
                ..
            } => {
                use campaign_settings::Section;
                let section = if *section == Section::Members && !self.linked_tabletop(*existing) {
                    Section::Characters
                } else {
                    *section
                };
                let form = div().flex().flex_col().gap_2();
                let form = match section {
                    Section::Tabletop => form.child(foundry.configure(self.linked_tabletop(*existing),cx)),
                    Section::Members => self.campaign_membership(*existing, cx),
                    Section::Local => form
                    .child(div().mt_1().font_weight(gpui::FontWeight::SEMIBOLD).child(tr("Obsidian Vault")))
                    .child(self.path_row(settings::Folder::Vault, vault, cx))
                    .child(label(tr("Saving an empty vault creates campaign folders. Session notes, reference sync and Whisper hints use this campaign’s vault.")).whitespace_normal())
                    .children(learning.as_ref().map(|draft| draft.form(cx))),
                    Section::Characters => form
                    .children([
                        ("campaign-name", tr("Campaign name"), name, tr("Campaign name")),
                        ("server-name", tr("Discord server name"), server, tr("Discord server name (optional)")),
                    ].into_iter().map(|(id, title, field, hint)| {
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(140.)).flex_none().child(title))
                            .child(input(id, field, hint).flex_1().min_w_0())
                    }))
                    .child(div().flex().items_center().gap_2().font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(div().w(px(34.)).flex_none().text_center().child(tr("GM")))
                        .child(div().w(px(140.)).flex_none().child(tr("Speaker")))
                        .child(div().min_w_0().flex_1().child(tr("Default Actor")))
                        .child(div().w(px(56.)).flex_none().child(tr("Level")))
                        .child(div().w(px(54.)).flex_none()))
                    .when(!members.is_empty(), |form| form.child(
                        div()
                            .id("campaign-members")
                            .max_h(px(225.))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .children(members.iter().enumerate().map(|(index, row)| {
                                let member = &row.original;
                                let actor = &row.actor;
                                div()
                                    .flex()
                                    .flex_none()
                                    .justify_between()
                                    .items_center()
                                    .gap_2()
                                    .child({
                                        let selected=gm.as_ref()==Some(member);
                                        div().w(px(34.)).flex_none().flex().justify_center().child(
                                            checkbox(SharedString::from(format!("gm-{index}")),crate::i18n::tr_format!("GM · {member}", [member]),selected)
                                                .on_click(cx.listener(move |v,_,_,cx| {
                                                    if let Some(Dialog::Campaign{gm,members,..})=&mut v.dialog
                                                        && let Some(row)=members.get(index) {
                                                        let member=&row.original;
                                                        *gm=(gm.as_ref()!=Some(member)).then(||member.clone());
                                                        cx.notify();
                                                    }
                                                })))
                                    })
                                    .child(input(("campaign-speaker",index), &row.speaker,tr("Speaker")).w(px(140.)).flex_none().aria_label(format!("{} · {member}", tr("Speaker"))))
                                    .child(
                                        input(
                                            SharedString::from(format!("default-actor-{index}")),
                                            actor,
                                            tr("Default Actor"),
                                        )
                                        .flex_1()
                                        .min_w_0()
                                        .aria_label(crate::i18n::tr_format!("Default Actor for {member}", [member])),
                                    )
                                    .child(
                                        input(("campaign-level",index), &row.level,"1–20")
                                            .w(px(56.)).flex_none()
                                            .aria_label(crate::i18n::tr_format!("Character level for {member}", [member])),
                                    )
                                    .child(
                                        tool_button(("speaker-identities",index), quill_design::Glyph::UserTag.path(), tr("Discord aliases and IDs"))
                                            .aria_label(format!("{} · {member}", tr("Discord aliases and IDs")))
                                            .on_click(cx.listener(move |v, _, window, cx| v.edit_identities(index, window, cx))),
                                    )
                                    .child(
                                        tool_button(
                                            SharedString::from(format!("remove-member-{index}")),
                                            "remove.svg",
                                            tr("Remove speaker"),
                                        )
                                            .on_click(cx.listener(move |v, _, _, cx| {
                                                if let Some(Dialog::Campaign { members, gm, .. }) =
                                                    &mut v.dialog
                                                {
                                                    let removed=members.remove(index).original;
                                                    if gm.as_ref()==Some(&removed) { *gm=None; }
                                                }
                                                cx.notify();
                                            })),
                                    )
                            }))
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(input("new-member", member, tr("Speaker")).flex_1().min_w_0())
                            .child(
                                tool_button("add-member", "add.svg", tr("Add speaker"))
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        if let Some(Dialog::Campaign {
                                            member, members, ..
                                        }) = &mut v.dialog
                                        {
                                            let name = member.read(cx).as_str().trim().to_owned();
                                            if !name.is_empty()
                                                && members.iter().all(|row| {
                                                    !row.original.eq_ignore_ascii_case(&name) && !row.speaker.read(cx).as_str().trim().eq_ignore_ascii_case(&name)
                                                })
                                            {
                                                members.push(rename::Member{aliases:Vec::new(),speaker:field(&name,cx),original:name,actor:field("",cx),level:field("",cx),existing:false});
                                                member
                                                    .update(cx, |field, cx| field.emplace("", cx));
                                            }
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(label(tr("Guests for the next Discord recording only")).whitespace_normal())
                    .child(input("next-guests",next_guests,tr("Guest names, separated by commas")))
                    .children(guests.iter().enumerate().filter(|(_,guest)|!members.iter().any(|row| row.speaker.read(cx).as_str().trim().eq_ignore_ascii_case(guest))).map(|(index,guest)|{
                        let guest=guest.clone();
                        button(("promote-guest",index),format!("{} · {guest}",tr("Add guest to roster")))
                            .on_click(cx.listener(move |v,_,_,cx| {
                                if let Some(Dialog::Campaign{members,..})=&mut v.dialog {
                                    members.push(rename::Member{aliases:Vec::new(),speaker:field(&guest,cx),original:guest.clone(),actor:field("",cx),level:field("",cx),existing:false});
                                    cx.notify();
                                }
                            }))
                    })),
                };
                (
                    if existing.is_some() {
                        tr("Campaign settings").into()
                    } else {
                        tr("New Campaign").into()
                    },
                    form,
                    Some(
                        button("save-campaign", tr("Save campaign"))
                            .on_click(cx.listener(|v, _, _, cx| v.save_campaign(cx))),
                    ),
                )
            }
            Dialog::Edit {
                text,
                speaker,
                actor,
                tag,
                target,
                ..
            } => {
                let form = div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.picker(
                                Menu::EditSpeaker,
                                picker_button("edit-speaker", crate::i18n::tr_format!("Speaker · {speaker}", [speaker])).max_w(px(230.)),
                                cx,
                            ))
                            .child(self.picker(
                                Menu::EditActor,
                                picker_button("edit-actor", crate::i18n::tr_format!("Actor · {}", [], actor.as_deref().unwrap_or_else(|| tr("None")))).max_w(px(230.)),
                                cx,
                            )),
                    )
                    .child(div().flex().items_center().gap_2()
                        .child(self.picker(Menu::EditTag, picker_button("edit-tag",tags::name(tag)).aria_label(tr("Classification")),cx))
                        .child(button("suggest-tag", tr("Suggest classification")).on_click(cx.listener(|v,_,_,cx|v.suggest_tag(cx)))))
                    .child(self.edit_text_area(text, cx))
                    .when(matches!(target,EditTarget::Entry), |form|form.child(button("save-proposal",tr("Save correction file…")).on_click(cx.listener(|v,_,_,cx|v.save_proposal(cx)))));
                let (heading, action) = match target {
                    EditTarget::Entry => (tr("Edit transcript entry"), tr("Done")),
                    EditTarget::Suggestion { .. } => (tr("Edit suggestion"), tr("Save suggestion")),
                    EditTarget::Recovered(_) | EditTarget::ConfirmGap => (tr("Review recovered speech"), tr("Add Entry")),
                };
                (
                    heading.into(),
                    form,
                    Some(button("submit-edit", action)
                        .on_click(cx.listener(|v, _, _, cx| v.submit_edit(cx)))),
                )
            }
            Dialog::Settings { template, .. } => (
                template.as_ref().map_or_else(
                    || tr("Settings").to_owned(),
                    |editor| format!("{} · {}", tr("Session templates"), editor.name),
                ),
                self.settings_form(cx),
                Some(button("save-settings", if template.is_some() { tr("Save template") } else { tr("Save changes") })
                    .on_click(cx.listener(|v, _, _, cx| v.save_settings(cx)))),
            ),
            Dialog::Merge { name, ids, audio } => {
                let form = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(label(tr("Session name")))
                    .child(input("merge-name", name, tr("Name for the merged session")))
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
                                    if let Some(Dialog::Merge { ids, .. }) = &mut v.dialog
                                        && !ids.remove(&id) {
                                            ids.insert(id);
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
                                tr("☑  Merge audio recordings")
                            } else {
                                tr("☐  Merge audio recordings")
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
                    tr("Merge sessions").into(),
                    form,
                    Some(
                        button("commit-merge", tr("Merge"))
                            .on_click(cx.listener(|v, _, _, cx| v.merge_selected(cx))),
                    ),
                )
            }
            Dialog::RenameSession { name, .. } => (
                tr("Rename session").into(),
                div()
                    .child(input("session-title", name, tr("Session name")))
                    .child(label(tr("Leave empty to restore the original label."))),
                Some(
                    button("save-session-name", tr("Save"))
                        .on_click(cx.listener(|view, _, _, cx| view.rename_session(cx))),
                ),
            ),
            Dialog::HighlightNote { text, shared, quote, local_only, .. } => (
                tr("Highlight note").into(),
                div().flex().flex_col().gap_2()
                    .child(label(quote.clone()).whitespace_normal())
                    .child(label(tr("Private note")))
                    .child(div().id("highlight-note-editor").bg(color(BACKGROUND))
                        .border_1().border_color(color(BORDER)).rounded_md().p_2()
                        .child(fields::highlight_note(text)))
                    .child(settings::option_switch("local-highlight", tr("Keep highlight local"), *local_only)
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(Dialog::HighlightNote{local_only,..}) = &mut v.dialog {
                                *local_only = !*local_only;
                                cx.notify();
                            }
                        })))
                    .child(label(if *local_only {
                        tr("Only this desktop and full ZIP backups keep the mark and notes. Dialogue and copies already shared remain visible.")
                    } else {
                        tr("Shared notes appear in synced sessions and Markdown. ZIP backups include both notes.")
                    }).whitespace_normal())
                    .map(|g| if let Some(shared) = shared {
                        g.child(label(if *local_only {tr("Unpublished note")} else {tr("Shared note")}).text_color(color(ACCENT)))
                            .child(div().id("highlight-shared-editor").bg(color(BACKGROUND))
                                .border_1().border_color(color(BORDER)).rounded_md().p_2()
                                .child(fields::highlight_note(shared)))
                    } else if *local_only {
                        g
                    } else {
                        g.child(div().flex().flex_wrap().gap_2().children([false,true].map(|copy| {
                            button(("share-note",usize::from(copy)), if copy {tr("Copy to shared note")} else {tr("Add shared note")})
                                .on_click(cx.listener(move |v,_,window,cx| {
                                    if let Some(Dialog::HighlightNote{text,shared:slot @ None,..})=&mut v.dialog {
                                        let value= if copy {text.read(cx).as_str().to_owned()} else {String::new()};
                                        let input=field(value,cx);
                                        window.focus(&input.focus_handle(cx),cx);
                                        *slot=Some(input);
                                        cx.notify();
                                    }
                                }))
                        })))
                    }),
                Some(button("save-note",if shared.is_some(){tr("Save both notes")} else {tr("Save")}).on_click(cx.listener(|v,_,_,cx|v.save_note(cx)))),
            ),
            Dialog::RenameReference { title, .. } => (
                tr("Rename reference").into(),
                div().child(input("reference-title", title, tr("Document name"))),
                Some(
                    button("save-reference-name", tr("Save"))
                        .on_click(cx.listener(|view, _, _, cx| view.rename_reference(cx))),
                ),
            ),
        };
        Some(
            div()
                .id("modal-backdrop")
                .track_focus(&self.dialog_scope.start)
                .tab_group()
                .absolute()
                .inset_0()
                .top(px(titlebar::HEIGHT + 1.))
                .bg(gpui::rgba(0x000000aa))
                .flex()
                .items_center()
                .justify_center()
                .px_5()
                .py(px(10.))
                .occlude()
                .child(
                    card()
                        .id("dialog")
                        .role(Role::Dialog)
                        .aria_label(heading.clone())
                        .w(px(width))
                        .when(matches!(dialog, Dialog::Settings { .. }), |card| {
                            // Leave the controls in view while displaying a validation error.
                            card.h(px(if banner.is_some() { 556. } else { 510. }))
                        })
                        .max_w_full()
                        .max_h_full()
                        .p_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .shadow_lg()
                        .child(
                            div()
                                .flex_none()
                                .text_size(ui_px(18.))
                                .line_height(ui_px(23.))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(heading),
                        )
                        .when_some(self.settings_tabs(cx), |card, tabs| card.child(tabs))
                        .when_some(self.campaign_sections(cx), |card, tabs| card.child(tabs))
                        .child(
                            div()
                                .id(match dialog {
                                    Dialog::About(_) => "about-fields",
                                    Dialog::Campaign { section, .. } => section.fields(),
                                    Dialog::SpeakerIdentities(_) => "speaker-identity-fields",
                                    Dialog::Settings { page, .. } => page.id(),
                                    _ => "dialog-fields",
                                })
                                .when(matches!(dialog, Dialog::Settings { .. }), |fields| {
                                    fields.flex_1()
                                })
                                .min_h_0()
                                .overflow_y_scroll()
                                .child(form),
                        )
                        .children(banner)
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .justify_end()
                                .gap_2()
                                .when(
                                    matches!(dialog, Dialog::Settings { template: None, .. }),
                                    |row| {
                                        row.child(
                                            button("about", tr("About"))
                                                .bg(color(BACKGROUND))
                                                .text_color(color(ACCENT))
                                                .mr_auto()
                                                .on_click(cx.listener(|v, _, window, cx| {
                                                    v.show_about(window, cx)
                                                })),
                                        )
                                    },
                                )
                                .child(
                                    button(
                                        "close-dialog",
                                        if matches!(dialog, Dialog::UpdateNames(_)) {
                                            tr("Keep earlier labels")
                                        } else if action.is_some()
                                            || matches!(
                                                dialog,
                                                Dialog::ImportRecording(_)
                                                    | Dialog::InspectRecording(_)
                                            )
                                        {
                                            tr("Cancel")
                                        } else {
                                            tr("Close")
                                        },
                                    )
                                    .on_click(cx.listener(
                                        |v, _, window, cx| {
                                            if v.finish_foundry_dialog(false, cx) {
                                                return;
                                            }
                                            v.close_dialog(window, cx);
                                            v.menu = None;
                                            v.error = None;
                                            cx.notify();
                                        },
                                    )),
                                )
                                .when_some(action, |row, button| {
                                    row.child(
                                        button.bg(color(ACCENT)).text_color(color(BACKGROUND)),
                                    )
                                }),
                        ),
                )
                .child(self.dialog_scope.end())
                .into_any_element(),
        )
    }
}

impl Drop for Desktop {
    fn drop(&mut self) {
        if let Some(live) = &mut self.live {
            live.disconnect_foundry();
        }
    }
}

impl Focusable for Desktop {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Desktop {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(visit) = &self.demo {
            return visit.view.clone().into_any_element();
        }
        self.sync_focus(window, cx);
        self.nav.focus = window.focused(cx);
        self.clear_stale_share();
        self.magic_frame(window, cx);
        theme::sync(
            match &self.dialog {
                Some(Dialog::Settings { draft, .. }) => draft,
                _ => &self.settings,
            },
            &self.magic,
            cx,
        );
        if self.dialog.is_some()
            || self.menu.is_some()
            || self.review_queue.is_some()
            || self.selection.active()
            || self.workspace != Workspace::Sessions
            || self.page != Page::Transcript
        {
            self.insert_hover = None;
            self.tag_hover = None;
        }
        self.sync_bin(cx);
        self.sync_timeline(cx);
        self.block_keys.begin_frame();
        self.sync_wave_words(cx);
        self.request_confidence(cx);
        let searching = self.searching_campaign();
        let sessions = !searching
            && self.server_plugin_workspace().is_none()
            && self.plugins.workspace.is_none()
            && self.workspace == Workspace::Sessions
            && self.review_queue.is_none();
        let content = if let Some(form) = self.server_plugin_workspace() {
            self.server_plugin_body(form, cx).into_any_element()
        } else if searching {
            self.campaign_results(cx)
        } else if let Some(editor) = &self.plugins.workspace {
            self.device_plugin_workspace(editor, cx).into_any_element()
        } else {
            match self.workspace {
                Workspace::Notebook => self.notebook_workspace(cx),
                Workspace::Knowledge => {
                    self.knowledge_width = f32::from(window.viewport_size().width)
                        - if self.assistant.open { 348. } else { 0. };
                    self.knowledge_workspace(cx)
                }
                Workspace::Foundry => self.world_workspace(cx),
                Workspace::Wizard => self.wizard_workspace(window, cx),
                Workspace::Sessions => self
                    .render_review(cx)
                    .unwrap_or_else(|| self.content(self.page, cx).into_any_element()),
            }
        };
        self.materials
            .finish_review_frame(window.is_window_active() && self.dialog.is_none());
        let warning = self.device_prompt();
        if self.dismissed_device != warning {
            self.dismissed_device = None;
        }
        #[cfg(target_os = "macos")]
        let permission_notice = self.permission_notice(cx);
        #[cfg(not(target_os = "macos"))]
        let permission_notice: Option<Div> = None;
        let inspector = (sessions && self.nav.tools && !self.assistant.open)
            .then(|| self.content(self.inspector, cx));
        let sharing = match self.capture {
            CaptureState::Sharing(source) => {
                crate::i18n::tr_format!("Sharing {}", [], tr(source.label()).to_lowercase())
            }
            CaptureState::Choosing => tr("Choose a source in the system picker").into(),
            CaptureState::Stopping => tr("Ending share…").into(),
            CaptureState::Ready => tr("Screen sharing off").into(),
        };
        div()
            .id("app")
            .capture_any_mouse_down(cx.listener(|v, _, _, _| {
                v.magic.reset_input();
                v.confidence.pressed = None;
                v.block_keys.cancel_prefix();
                if let Some(p) = &mut v.playback {
                    p.wave.cancel_drag();
                }
                v.hold = None;
                v.gain_drag = None;
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, _, _, _| {
                    if let Some(p) = &mut v.playback {
                        p.wave.cancel_drag();
                    }
                    v.hold = None;
                    v.gain_drag = None;
                }),
            )
            .capture_any_mouse_up(cx.listener(|v, event: &gpui::MouseUpEvent, window, cx| {
                if event.button == MouseButton::Left {
                    v.release_word(event.position, window, cx);
                    v.wave_drag(event.position.x, true, cx);
                    v.hold = None;
                    v.gain_drag = None;
                }
            }))
            .on_mouse_move(cx.listener(|v, event: &gpui::MouseMoveEvent, _, cx| {
                v.magic.pointer(event.position, cx);
                if event.pressed_button == Some(MouseButton::Left) {
                    v.set_gain(event.position.x, cx);
                    v.wave_drag(event.position.x, false, cx);
                } else {
                    v.gain_drag = None;
                }
                if let Some((origin, _)) = &v.hold
                    && (event.pressed_button != Some(MouseButton::Left)
                        || (event.position.x - origin.x).abs() > px(5.)
                        || (event.position.y - origin.y).abs() > px(5.))
                {
                    v.hold = None;
                }
            }))
            .track_focus(&self.focus)
            .key_context("PowerWordQuill")
            .on_action(cx.listener(|view, _: &super::NextControl, window, cx| {
                view.cancel_recording_key(cx);
                view.move_focus(false, window, cx)
            }))
            .on_action(cx.listener(|view, _: &super::PreviousControl, window, cx| {
                view.cancel_recording_key(cx);
                view.move_focus(true, window, cx)
            }))
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                if view.emptying_bin
                    || view.record_hotkey(event, cx)
                    || view.magic_key(event, window, cx)
                    || view.workspace_key(event, window, cx)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if view.searching_campaign() && view.dialog.is_none() && view.menu.is_none() {
                    if view.campaign_key(event, window, cx) {
                        window.prevent_default();
                        cx.stop_propagation();
                    }
                    return;
                }
                if view.find_key(event, window, cx) {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if view.picker_key(event, window, cx) {
                    return;
                }
                if view.handle_shortcut(event, window, cx)
                    || view.submit_question(event, window, cx)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if event.keystroke.key == "backspace"
                    && !event.keystroke.modifiers.modified()
                    && view.back_from_reference(window, cx)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if event.keystroke.key == "enter"
                    && !event.keystroke.modifiers.modified()
                    && view.submit_name_field(window, cx)
                {
                    window.prevent_default();
                    cx.stop_propagation();
                    return;
                }
                if event.keystroke.key == "escape" {
                    if view.finish_foundry_dialog(false, cx) {
                        cx.stop_propagation();
                        return;
                    }
                    if view.dialog.is_none()
                        && view.menu.is_none()
                        && view.workspace_escape(window, cx)
                    {
                        cx.stop_propagation();
                        return;
                    }
                    if view.dialog.is_none() && view.review_visible() {
                        view.close_review(cx);
                        cx.stop_propagation();
                        return;
                    }
                    if view.dialog.is_none() && view.menu.is_none() {
                        view.selection = Default::default();
                    }
                    view.menu = None;
                    if view.dialog.is_some() {
                        view.error = None;
                    }
                    view.close_dialog(window, cx);
                    view.highlight_menu = None;
                    cx.notify();
                }
            }))
            .relative()
            .size_full()
            .flex()
            .bg(color(BACKGROUND))
            .text_color(color(TEXT))
            .text_size(ui_px(13.))
            .line_height(ui_px(18.))
            .flex_col()
            .children(self.demo_banner(window))
            .child(self.header(window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .when(sessions, |v| {
                                v.children(self.source_bar(cx))
                                    .child(self.toolbar(window, cx))
                            })
                            .children(self.web_banner(cx))
                            .children(permission_notice)
                            .when_some(
                                warning.filter(|_| {
                                    self.dismissed_device.is_none()
                                        && !matches!(
                                            self.dialog,
                                            Some(Dialog::Settings {
                                                page: SettingsPage::Audio,
                                                template: None,
                                                ..
                                            })
                                        )
                                }),
                                |view, warning| {
                                    view.child(
                                        Banner::render("dismiss-device", &warning, true, cx, |v| {
                                            v.dismissed_device = v.device_prompt();
                                        })
                                        .mx_3()
                                        .my_1()
                                        .when(
                                            !self.missing_table_input(),
                                            |b| {
                                                b.child(
                                                    button(
                                                        "change-device",
                                                        tr("Change audio device"),
                                                    )
                                                    .on_click(cx.listener(|v, _, _, cx| {
                                                        v.settings_at(SettingsPage::Audio, cx)
                                                    })),
                                                )
                                            },
                                        ),
                                    )
                                },
                            )
                            .children(
                                (sessions && self.page == Page::Transcript)
                                    .then(|| self.recording_controls(false, cx))
                                    .flatten(),
                            )
                            .when(sessions, |v| v.children(self.batch_panel(cx)))
                            .when(
                                sessions
                                    && self.selection.active()
                                    && self.page == Page::Transcript,
                                |view| view.child(self.selection_toolbar(cx)),
                            )
                            .when(
                                sessions
                                    && self.recovered_speech.is_some()
                                    && self.page == Page::Transcript,
                                |view| {
                                    view.child(
                                        div().px_6().py_2().child(
                                            button(
                                                "review-recovered-speech",
                                                tr("Review recovered speech"),
                                            )
                                            .on_click(
                                                cx.listener(|view, _, window, cx| {
                                                    let Some((id, draft)) = &view.recovered_speech
                                                    else {
                                                        return;
                                                    };
                                                    view.edit_entry(
                                                        *id,
                                                        EntryContent::recovered(draft.text.clone()),
                                                        EditTarget::Recovered(
                                                            draft.offset_after_entry,
                                                        ),
                                                        window,
                                                        cx,
                                                    );
                                                }),
                                            ),
                                        ),
                                    )
                                },
                            )
                            .when(self.dialog.is_none() && !self.review_visible(), |view| {
                                view.when_some(self.message_banner(cx), |view, banner| {
                                    view.child(banner.mx_3().my_1())
                                })
                            })
                            .child(content)
                            .when_some(
                                self.live
                                    .as_ref()
                                    .and_then(|live| live.foundry.diagnostic(cx)),
                                |view, message| view.child(message),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .gap_2()
                                    .items_center()
                                    .flex_wrap()
                                    .px_4()
                                    .py_2()
                                    .border_t_1()
                                    .border_color(color(BORDER))
                                    .child(label(format!(
                                        "{sharing} · {}",
                                        if self
                                            .live
                                            .as_ref()
                                            .is_some_and(
                                                |live| live.control.paused && !live.stopping
                                            )
                                        {
                                            tr("Paused")
                                        } else if self.archive_load.is_some() && self.live.is_none()
                                        {
                                            tr("Loading sessions…")
                                        } else {
                                            tr(&self.status)
                                        }
                                    )))
                                    .when(self.connected.running(), |row| {
                                        row.child(
                                            label(tr("Device sharing on")).text_color(color(MUTED)),
                                        )
                                    })
                                    .when_some(
                                        self.server.badge(self.active, &self.campaigns),
                                        |row, badge| {
                                            row.child(
                                                label(badge)
                                                    .max_w(px(290.))
                                                    .truncate()
                                                    .text_color(color(MUTED)),
                                            )
                                        },
                                    )
                                    .when_some(self.foundry_button(cx), |row, button| {
                                        row.child(button)
                                    })
                                    .when_some(
                                        self.live.as_ref().filter(|_| self.health_count > 0),
                                        |status, live| {
                                            let id = live.id;
                                            status.child(
                                                button(
                                                    "live-health",
                                                    crate::i18n::tr_format!(
                                                        "Capture alerts · {}",
                                                        [],
                                                        self.health_count
                                                    ),
                                                )
                                                .text_color(color(DANGER))
                                                .on_click(cx.listener(move |v, _, _, cx| {
                                                    v.open_health(id, cx)
                                                })),
                                            )
                                        },
                                    )
                                    .when(
                                        self.live
                                            .as_ref()
                                            .is_some_and(|l| l.started && !l.stopping),
                                        |status| {
                                            status.child(
                                                button("live-sound-check", tr("Sound Check"))
                                                    .on_click(cx.listener(|v, _, _, cx| {
                                                        v.show_sound_check(cx)
                                                    })),
                                            )
                                        },
                                    )
                                    .when(self.live.is_some(), |status| {
                                        status.child(label(match self.mic_voice {
                                            None => tr("Microphone · Waiting"),
                                            Some(true) => tr("Microphone · Voice detected"),
                                            Some(false) => tr("Microphone · Quiet"),
                                        }))
                                    })
                                    .child(label(
                                        if self
                                            .live
                                            .as_ref()
                                            .is_some_and(|l| l.table_input.is_some())
                                        {
                                            if self.active_names.is_empty() {
                                                tr("Table · Quiet").into()
                                            } else {
                                                crate::i18n::tr_format!(
                                                    "Table · {}",
                                                    [],
                                                    self.active_names.join(", ")
                                                )
                                            }
                                        } else if self.active_names.is_empty() {
                                            tr("Discord activity · Quiet").into()
                                        } else {
                                            crate::i18n::tr_format!(
                                                "Discord activity · {}",
                                                [],
                                                self.active_names.join(", ")
                                            )
                                        },
                                    )),
                            ),
                    )
                    .when(self.assistant.open, |row| {
                        row.child(self.assistant_panel(cx))
                    })
                    .when_some(inspector, |row, panel| {
                        row.child(self.inspector_panel(panel, cx))
                    }),
            )
            .children(self.magic.overlay(window))
            .when_some(self.render_dialog(cx), |window, modal| window.child(modal))
            .when_some(self.render_picker(cx), |window, picker| {
                window.child(picker)
            })
            .when(self.emptying_bin, |root| {
                root.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .bg(gpui::rgba(0x000000aa))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(card().p_4().child(tr("Emptying Bin…"))),
                )
            })
            .children(titlebar::resize_grips(window))
            .into_any_element()
    }
}
