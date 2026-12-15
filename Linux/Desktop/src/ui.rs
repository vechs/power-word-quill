use crate::{
    codex::Codex,
    media::{self, Activity, Recording},
    merge,
    store::{self, Feed, Library, Line, Settings, Transcript},
    visual,
};
use call_notes_backend::{
    StorageResult, archive,
    campaigns::{self, Campaign},
};
use call_notes_wayland::{Capture, CaptureSource};
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, EntityInputHandler, FocusHandle, Focusable,
    KeyDownEvent, MouseButton, MouseDownEvent, PathPromptOptions, Render, Role, SharedString,
    Stateful, Subscription, Task, Window, div, prelude::*, px, rgb,
};
use gpui_ce_elements::editable_text::{
    EditableTextState, StringStorage, TextChanged, text_area, text_input,
};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
    path::PathBuf,
    process::Child,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    runtime::Handle,
    sync::{mpsc, oneshot},
};
use uuid::Uuid;

const BACKGROUND: u32 = 0x141917;
const SIDEBAR: u32 = 0x1a211e;
const PANEL: u32 = 0x212b26;
const BORDER: u32 = 0x35423b;
const TEXT: u32 = 0xeaf0ec;
const MUTED: u32 = 0xa6b6ad;
const GREEN: u32 = 0xa9debf;
const DANGER: u32 = 0xffc2b4;

type Field = Entity<EditableTextState>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Transcript,
    Highlights,
    Actors,
    Bin,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Campaigns,
    Sessions,
    Sources,
    Export,
    Speaker(Uuid),
    Actor(Uuid),
    EditSpeaker,
    EditActor,
}

enum Dialog {
    Campaign {
        existing: Option<Uuid>,
        name: Field,
        server: Field,
        member: Field,
        members: Vec<String>,
    },
    Edit {
        id: Uuid,
        text: Field,
        speaker: String,
        actor: Option<String>,
    },
    Settings {
        root: Field,
        model: Field,
        ignored: Field,
        draft: Settings,
    },
    Merge {
        name: Field,
        ids: BTreeSet<Uuid>,
        audio: bool,
    },
    Article {
        title: String,
        body: String,
    },
}

struct ActiveRecording {
    control: Recording,
    id: Uuid,
    library: Library,
    stopping: bool,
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
    campaigns: Vec<Campaign>,
    active: Option<Uuid>,
    session: Option<Uuid>,
    transcript: Option<Transcript>,
    bin: Option<Transcript>,
    codex: Codex,
    page: Page,
    search: Field,
    actor: Field,
    passages: BTreeMap<Uuid, Field>,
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
    live: Option<ActiveRecording>,
    feeds: BTreeMap<Uuid, Library>,
    player: Option<Child>,
    status: String,
    error: Option<String>,
    closing: bool,
    merging: bool,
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
        .bg(rgb(PANEL))
        .hover(|style| style.bg(rgb(BORDER)))
        .focus_visible(|style| style.border_1().border_color(rgb(GREEN)))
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
        .hover(|style| style.bg(rgb(BORDER)))
        .focus_visible(|style| style.border_1().border_color(rgb(GREEN)))
        .child(gpui::svg().path(icon).size(px(16.)).text_color(rgb(MUTED)))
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
        .hover(|style| style.bg(rgb(BORDER)))
        .focus_visible(|style| style.bg(rgb(BORDER)))
        .child(label.into())
}

fn label(text: impl Into<SharedString>) -> Div {
    div().text_sm().text_color(rgb(MUTED)).child(text.into())
}

fn card() -> Div {
    div()
        .bg(rgb(PANEL))
        .border_1()
        .border_color(rgb(BORDER))
        .rounded_lg()
}

fn input(
    id: &'static str,
    state: &Field,
    hint: &'static str,
) -> gpui_ce_elements::editable_text::EditableTextElement {
    text_input(id)
        .state(state.downgrade())
        .placeholder(hint)
        .placeholder_color(rgb(MUTED))
        .caret_color(gpui::rgb_to_hsla(rgb(GREEN)))
        .caret_blink_interval_500ms()
        .text_color(rgb(TEXT))
        .bg(rgb(BACKGROUND))
        .border_1()
        .border_color(rgb(BORDER))
        .focus(|style| style.border_color(rgb(GREEN)))
        .rounded_md()
        .px_3()
        .py_2()
        .w_full()
        .whitespace_nowrap()
}

struct ArticleTooltip(String);
impl Render for ArticleTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        card()
            .max_w(px(320.))
            .p_3()
            .text_sm()
            .text_color(rgb(TEXT))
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
        let search_subscription = cx.subscribe(&search, |_, _, _: &TextChanged, cx| cx.notify());
        let mut this = Self {
            runtime,
            focus: cx.focus_handle(),
            settings,
            campaigns: Vec::new(),
            active: None,
            session: None,
            transcript: None,
            bin: None,
            codex: Codex::default(),
            page: Page::Transcript,
            search,
            actor,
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
            live: None,
            feeds: BTreeMap::new(),
            player: None,
            status: "Ready".into(),
            error,
            closing: false,
            merging: false,
            _search: search_subscription,
            _clock: cx.spawn(async |this, cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(700))
                        .await;
                    if this.update(cx, |view, cx| view.publish_feeds(cx)).is_err() {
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
        if self.live.is_none() && self.feeds.is_empty() && !self.merging {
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
                        view.live.is_none() && view.feeds.is_empty() && !view.merging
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
            self.active = self
                .active
                .or(self.settings.last_campaign)
                .filter(|id| self.campaigns.iter().any(|campaign| campaign.id == *id))
                .or_else(|| self.campaigns.first().map(|campaign| campaign.id));
            self.update_vision_configuration();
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

    fn reload(&mut self, cx: &mut Context<Self>) {
        if let Some(library) = self.library() {
            self.transcript = self.result(library.load(false), cx);
            self.bin = self.result(library.load(true), cx);
            if let Some(codex) = self.result(Codex::load(&library), cx) {
                self.codex = codex;
            }
        } else {
            self.transcript = None;
            self.bin = None;
            self.codex = Codex::default();
        }
        cx.notify();
    }

    fn select_campaign(&mut self, campaign: Uuid, cx: &mut Context<Self>) {
        if self.live.is_some() {
            return;
        }
        self.active = Some(campaign);
        self.session = None;
        self.menu = None;
        self.settings.last_campaign = self.active;
        self.update_vision_configuration();
        self.result(self.settings.save(), cx);
        self.passages.clear();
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
        };
        let result = Recording::start(plan, sender).map_err(Into::into);
        let Some(control) = self.result(result, cx) else {
            return;
        };
        self.live = Some(ActiveRecording {
            id,
            library,
            control,
            stopping: false,
        });
        self.page = Page::Transcript;
        self.session = Some(id);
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
        if let Some(live) = &mut self.live {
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
            media::Event::Status(status) if !live.stopping => self.status = status,
            media::Event::Status(_) => {}
            media::Event::SpeakerActivity(names) => self.active_names = names,
            media::Event::Microphone(voice) => self.mic_voice = Some(voice),
            media::Event::Text(line, dominant) => {
                let library = live.library.clone();
                let result = (|| {
                    let mut feed = Feed::open(&library, id)?;
                    feed.speech(&line, store::now() + 3.)?;
                    if let Some(speaker) = dominant {
                        feed.correct(line.id, json!({"speaker":speaker}))?;
                    }
                    Ok(())
                })();
                if self.result(result, cx).is_some() {
                    self.feeds.insert(id, library);
                    self.reload(cx);
                }
            }
            media::Event::Finished(error) => {
                self.live = None;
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
            }
        }
        cx.notify();
    }

    fn publish_feeds(&mut self, cx: &mut Context<Self>) {
        let feeds = std::mem::take(&mut self.feeds);
        for (session, library) in feeds {
            match Feed::open(&library, session).and_then(|mut feed| {
                feed.publish_due(store::now())?;
                Ok(feed.pending())
            }) {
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
        if self.live.is_some() || self.merging {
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
            .map(|campaign| campaign.channel_members.clone())
            .unwrap_or_default();
        window.focus(&name.read(cx).focus_handle(cx), cx);
        self.menu = None;
        self.dialog = Some(Dialog::Campaign {
            existing: id,
            name,
            server,
            member,
            members,
        });
        cx.notify();
    }

    fn save_campaign(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Campaign {
            existing,
            name,
            server,
            member,
            members,
        }) = &self.dialog
        else {
            return;
        };
        let name = name.read(cx).as_str().trim().to_owned();
        let server = server.read(cx).as_str().trim().to_owned();
        let mut members = members.clone();
        let remaining = member.read(cx).as_str().trim().to_owned();
        if !remaining.is_empty() {
            members.push(remaining);
        }
        let result = if let Some(id) = existing {
            campaigns::update(&self.settings.root, *id, name, server, members)
        } else {
            campaigns::create(&self.settings.root, name.clone(), server.clone()).and_then(
                |created| {
                    if members.is_empty() {
                        Ok(created)
                    } else {
                        campaigns::update(&self.settings.root, created.id, name, server, members)
                    }
                },
            )
        };
        let select_created = existing.is_none();
        if let Some(campaign) = self.result(result, cx) {
            self.dialog = None;
            self.error = None;
            self.load_campaigns(cx);
            if select_created {
                self.select_campaign(campaign.id, cx);
            }
        }
    }

    fn open_settings(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        self.dialog = Some(Dialog::Settings {
            root: field(self.settings.root.to_string_lossy(), cx),
            model: field(self.settings.model.to_string_lossy(), cx),
            ignored: field("", cx),
            draft: self.settings.clone(),
        });
        cx.notify();
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Settings {
            root,
            model,
            ignored,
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
            if !root.is_absolute() {
                return Err(io::Error::other("Use an absolute transcripts path.").into());
            }
            if !model.as_os_str().is_empty() && !model.is_file() {
                return Err(
                    io::Error::other("The selected Whisper model file does not exist.").into(),
                );
            }
            if root != self.settings.root {
                if self.live.is_some() || !self.feeds.is_empty() || self.merging {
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
            self.settings = settings;
            self.dialog = None;
            self.error = None;
            self.load_campaigns(cx);
        }
    }

    fn add_actor(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let name = self.actor.read(cx).as_str().trim().to_owned();
        if name.is_empty() {
            return;
        }
        let mut actors = self
            .transcript
            .as_ref()
            .map(|t| t.actors.clone())
            .unwrap_or_default();
        if actors.iter().any(|actor| actor.eq_ignore_ascii_case(&name)) {
            return;
        }
        actors.push(name);
        actors.sort_by_key(|name| name.to_lowercase());
        if self
            .result(
                store::write(&library.folder.join("actors.json"), &actors),
                cx,
            )
            .is_some()
        {
            self.actor.update(cx, |field, cx| field.emplace("", cx));
            self.reload(cx);
        }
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
        let text = field(line.text, cx);
        window.focus(&text.read(cx).focus_handle(cx), cx);
        self.menu = None;
        self.highlight_menu = None;
        self.dialog = Some(Dialog::Edit {
            id,
            text,
            speaker: line.speaker,
            actor: line.actor,
        });
        cx.notify();
    }

    fn submit_edit(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Edit {
            id,
            text,
            speaker,
            actor,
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
        let Some(index) = transcript.lines.iter().position(|line| line.id == id) else {
            return;
        };
        let line = &transcript.lines[index];
        let same = |other: &Line| other.speaker == line.speaker && other.session == line.session;
        let start = if actor {
            index
        } else {
            transcript.lines[..index]
                .iter()
                .rposition(|line| !same(line))
                .map_or(0, |pos| pos + 1)
        };
        let result = (|| {
            for item in transcript.lines[start..]
                .iter()
                .take_while(|other| same(other))
            {
                if actor && item.actor != value {
                    library.correct(item, json!({"actor": value}))?;
                }
                if !actor && value.as_ref().is_some_and(|name| *name != item.speaker) {
                    library.correct(item, json!({"speaker":value}))?;
                }
            }
            Ok(())
        })();
        self.result(result, cx);
        self.menu = None;
        self.reload(cx);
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
            if self
                .result(archive::move_session(&library.folder, id, binned), cx)
                .is_some()
            {
                self.session = None;
                self.reload(cx);
            }
        }
    }

    fn play_line(&mut self, line: Line, in_bin: bool, cx: &mut Context<Self>) {
        if let Some(mut player) = self.player.take() {
            let _ = player.kill();
            let _ = player.wait();
        }
        let Some(library) = self.library() else {
            return;
        };
        let id = line.audio_session_id.unwrap_or(line.session);
        let result = (|| {
            let Some((path, start)) = library
                .recording(id, in_bin)?
                .or(library.recording(id, !in_bin)?)
            else {
                return Err(
                    io::Error::other("No audio recording is available for this entry.").into(),
                );
            };
            media::play(
                &path,
                line.recording_offset.unwrap_or((line.time - start).max(0.)),
            )
        })();
        self.player = self.result(result, cx);
    }

    fn export(&mut self, zip: bool, cx: &mut Context<Self>) {
        let (Some(library), Some(campaign)) = (self.library(), self.current_campaign()) else {
            return;
        };
        let title = campaign.name.clone();
        let codex = self.codex.clone();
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
                        return library.export_zip(destination, &data, visible, &title, &codex);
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
                        store::markdown(&title, &lines, &data.highlights, &codex),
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

    fn import_codex(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Import Codex PDF".into()),
        });
        let job = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = prompt.await else {
                return;
            };
            let Some(pdf) = paths.into_iter().next() else {
                return;
            };
            let task = job.spawn_blocking(move || {
                Codex::import(&pdf, &library).map_err(|error| error.to_string())
            });
            let result = task
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = this.update(cx, |view, cx| match result {
                Ok(codex) => {
                    view.codex = codex;
                    view.status = "Codex imported".into();
                    cx.notify();
                }
                Err(error) => {
                    view.error = Some(error);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn merge_dialog(&mut self, cx: &mut Context<Self>) {
        if self
            .transcript
            .as_ref()
            .is_none_or(|t| t.sessions.len() < 2)
            || self.live.is_some()
            || self.merging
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
        let source = match self.capture {
            CaptureState::Ready => "Discord source",
            CaptureState::Choosing => "Choosing source…",
            CaptureState::Sharing(source) => source.label(),
            CaptureState::Stopping => "Ending share…",
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .px_6()
            .py_4()
            .border_b_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(button("discord-source", format!("{source}  ⌄")).on_click(
                                cx.listener(|v, _, _, cx| v.toggle_menu(Menu::Sources, cx)),
                            ))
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
                            }),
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
                                    button("start", "Start transcription")
                                        .bg(rgb(GREEN))
                                        .text_color(rgb(BACKGROUND))
                                        .hover(|style| style.bg(rgb(0xc6ead6)))
                                        .on_click(cx.listener(|v, _, _, cx| {
                                            if matches!(v.capture, CaptureState::Ready) {
                                                v.toggle_menu(Menu::Sources, cx);
                                                v.status =
                                                    "Choose the Discord window or display to begin"
                                                        .into();
                                            } else {
                                                v.start_recording(false, cx);
                                            }
                                        })),
                                )
                            })
                            .when_some(self.live.as_ref(), |row, live| {
                                row.child(
                                    button(
                                        "stop",
                                        if live.stopping {
                                            "Finishing…"
                                        } else {
                                            "Stop recording"
                                        },
                                    )
                                    .text_color(rgb(DANGER))
                                    .on_click(cx.listener(|v, _, _, cx| v.stop_recording(cx))),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(button("sessions", format!("{session}  ⌄")).on_click(
                                cx.listener(|v, _, _, cx| v.toggle_menu(Menu::Sessions, cx)),
                            ))
                            .child(
                                button("merge", "Merge")
                                    .aria_label("Merge sessions")
                                    .on_click(cx.listener(|v, _, _, cx| v.merge_dialog(cx))),
                            )
                            .child(button("export", "Export  ⌄").on_click(
                                cx.listener(|v, _, _, cx| v.toggle_menu(Menu::Export, cx)),
                            )),
                    )
                    .child(div().w(px(264.)).child(input(
                        "search",
                        &self.search,
                        "Search transcripts",
                    ))),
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
                .child(div().my_1().h(px(1.)).bg(rgb(BORDER)))
                .child(menu_item("new-campaign", "New Campaign").on_click(
                    cx.listener(|view, _, window, cx| view.campaign_dialog(None, window, cx)),
                )),
            Menu::Sessions => {
                base()
                    .child(
                        menu_item("all-sessions", "All sessions").on_click(cx.listener(
                            |view, _, _, cx| {
                                view.session = None;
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
                                            view.page = Page::Transcript;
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
            Menu::Export => {
                base()
                    .when_some(self.session, |list, id| {
                        list.child(menu_item("copy-jsonl", "Copy JSONL path").on_click(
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
            }
            _ => return None,
        })
    }

    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let rows = [
            (Page::Transcript, "Transcripts"),
            (Page::Highlights, "Highlights"),
            (Page::Actors, "Actors"),
            (Page::Bin, "Bin"),
        ];
        div()
            .flex()
            .flex_col()
            .w(px(206.))
            .flex_none()
            .bg(rgb(SIDEBAR))
            .border_r_1()
            .border_color(rgb(BORDER))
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
                        row.bg(rgb(PANEL)).text_color(rgb(GREEN))
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.page = page;
                        view.menu = None;
                        view.highlight_menu = None;
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(label(if self.codex.len() == 0 {
                "No Codex imported".into()
            } else {
                format!("{} Codex articles", self.codex.len())
            }))
            .child(
                button("import-codex", "Import Codex PDF")
                    .on_click(cx.listener(|v, _, _, cx| v.import_codex(cx))),
            )
    }

    fn visible_groups(&self, cx: &Context<Self>) -> Vec<Vec<Line>> {
        let Some(t) = &self.transcript else {
            return Vec::new();
        };
        let query = self.search.read(cx).as_str().trim().to_lowercase();
        let mut groups = Vec::<Vec<Line>>::new();
        let mut last: Option<(Uuid, &str)> = None;
        for line in &t.lines {
            let key = (line.session, line.speaker.as_str());
            if last != Some(key) {
                groups.push(Vec::new());
            }
            last = Some(key);
            if self.session.is_none_or(|session| session == line.session)
                && !t.binned.contains(&line.id)
                && (query.is_empty()
                    || line.text.to_lowercase().contains(&query)
                    || line.speaker.to_lowercase().contains(&query)
                    || line
                        .actor
                        .as_ref()
                        .is_some_and(|name| name.to_lowercase().contains(&query))
                    || self
                        .codex
                        .references(&line.text)
                        .iter()
                        .any(|reference| reference.label.to_lowercase().contains(&query)))
            {
                groups.last_mut().expect("turn recorded").push(line.clone());
            }
        }
        groups.retain(|group| !group.is_empty());
        groups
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
        let text = self
            .passages
            .entry(id)
            .or_insert_with(|| field(line.text.clone(), cx))
            .clone();
        if text.read(cx).as_str() != line.text {
            text.update(cx, |text, cx| text.emplace(&line.text, cx));
        }
        let selected_text = text.clone();
        let playable = line.clone();
        let actor_label = line.actor.clone().unwrap_or_else(|| "Actor".into());
        let article_links = self.codex.references(&line.text);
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
                                        view.play_line(playable.clone(), false, cx)
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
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
                    .selection_color(gpui::rgb_to_hsla(rgb(0x486d57)))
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
                let actors = self
                    .transcript
                    .as_ref()
                    .map(|t| t.actors.as_slice())
                    .unwrap_or_default();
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
            .when(!article_links.is_empty(), |row| {
                row.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .children(article_links.into_iter().map(|reference| {
                            let title = reference.label;
                            let preview = reference.preview;
                            let body = reference.body;
                            button(SharedString::from(title.clone()), title.clone())
                                .text_color(rgb(GREEN))
                                .tooltip(move |_, cx| {
                                    cx.new(|_| ArticleTooltip(preview.clone())).into()
                                })
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    v.dialog = Some(Dialog::Article {
                                        title: title.clone(),
                                        body: body.clone(),
                                    });
                                    cx.notify();
                                }))
                        })),
                )
            })
    }

    fn content(&mut self, cx: &mut Context<Self>) -> Div {
        match self.page {
            Page::Transcript => {
                let groups = self.visible_groups(cx);
                if groups.is_empty() {
                    return div().p_8().child(label(if self.active.is_none() {
                        "Create a campaign to start a transcript."
                    } else if self.live.is_some() {
                        "Listening for speech…"
                    } else if !self.search.read(cx).as_str().trim().is_empty() {
                        "No matching transcript entries."
                    } else {
                        "No transcript entries in this session."
                    }));
                }
                let members = self
                    .current_campaign()
                    .map(|campaign| campaign.channel_members.clone())
                    .unwrap_or_default();
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .children(groups.into_iter().map(|group| {
                        let line = &group[0];
                        let id = line.id;
                        let speaker = line.speaker.clone();
                        card()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px_4()
                                    .pt_3()
                                    .child(
                                        button(
                                            SharedString::from(format!("speaker-{id}")),
                                            format!("{speaker}  ⌄"),
                                        )
                                        .text_color(rgb(GREEN))
                                        .on_click(
                                            cx.listener(move |v, _, _, cx| {
                                                v.toggle_menu(Menu::Speaker(id), cx)
                                            }),
                                        ),
                                    ),
                            )
                            .when(self.menu == Some(Menu::Speaker(id)), |panel| {
                                panel.child(
                                    div()
                                        .mx_4()
                                        .mt_2()
                                        .bg(rgb(BACKGROUND))
                                        .rounded_md()
                                        .p_1()
                                        .when(members.is_empty(), |menu| {
                                            menu.child(label(
                                                "Add channel members in Campaign Settings.",
                                            ))
                                        })
                                        .children(members.iter().cloned().map(|member| {
                                            menu_item(
                                                SharedString::from(member.clone()),
                                                member.clone(),
                                            )
                                            .on_click(
                                                cx.listener(move |v, _, _, cx| {
                                                    v.change_turn(
                                                        id,
                                                        false,
                                                        Some(member.clone()),
                                                        cx,
                                                    )
                                                }),
                                            )
                                        })),
                                )
                            })
                            .children(group.iter().enumerate().map(|(index, line)| {
                                self.transcript_row(line, cx).when(index > 0, |row| {
                                    row.border_t_1().border_color(rgb(BORDER))
                                })
                            }))
                    }))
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
                                .child(div().text_color(rgb(GREEN)).child(quote)),
                        );
                    }
                }
                panel
            }
            Page::Actors => div()
                .flex()
                .flex_col()
                .gap_3()
                .child(div().text_xl().child("Actors"))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(input("actor-name", &self.actor, "Actor name"))
                        .child(
                            button("add-actor", "Add actor")
                                .on_click(cx.listener(|view, _, _, cx| view.add_actor(cx))),
                        ),
                )
                .children(
                    self.transcript
                        .iter()
                        .flat_map(|data| &data.actors)
                        .map(|actor| card().p_3().child(actor.clone())),
                ),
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
                    .child(div().text_xl().child("Bin"))
                    .children(session_rows)
                    .children(entries)
            }
        }
    }

    fn render_dialog(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let dialog = self.dialog.as_ref()?;
        let (heading, form, action) = match dialog {
            Dialog::Campaign {
                existing,
                name,
                server,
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
                    .child(label("Channel members"))
                    .children(members.iter().enumerate().map(|(index, member)| {
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(member.clone())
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
                                                && members.iter().all(|member| {
                                                    !member.eq_ignore_ascii_case(&name)
                                                })
                                            {
                                                members.push(name);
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
                ..
            } => {
                let speakers = self
                    .current_campaign()
                    .map(|c| c.channel_members.as_slice())
                    .unwrap_or_default();
                let actors = self
                    .transcript
                    .as_ref()
                    .map(|t| t.actors.as_slice())
                    .unwrap_or_default();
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
                            .bg(rgb(BACKGROUND))
                            .border_1()
                            .border_color(rgb(BORDER))
                            .caret_color(gpui::rgb_to_hsla(rgb(GREEN)))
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
                    "Edit transcript entry".into(),
                    form,
                    Some(
                        button("submit-edit", "Done")
                            .on_click(cx.listener(|v, _, _, cx| v.submit_edit(cx))),
                    ),
                )
            }
            Dialog::Settings {
                root,
                model,
                ignored,
                draft,
            } => {
                let form = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(label("Transcripts folder"))
                    .child(input("transcript-path", root, "Transcripts folder"))
                    .child(label("Whisper model file"))
                    .child(input("model-path", model, "Path to a Whisper .bin model"))
                    .child(label("Whisper acceleration"))
                    .child(div().flex().flex_wrap().gap_2().children(
                        media::ACCELERATORS.iter().copied().map(|choice| {
                            button(choice, choice)
                                .when(draft.acceleration == choice, |button| {
                                    button.text_color(rgb(GREEN)).bg(rgb(BORDER))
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
                                    button.text_color(rgb(GREEN)).bg(rgb(BORDER))
                                })
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                        draft.codec = choice.into();
                                    }
                                    cx.notify();
                                }))
                        }),
                    ))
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
            Dialog::Article { title, body } => (
                title.clone(),
                div().whitespace_normal().child(body.clone()),
                None,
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
                            dialog.child(label(error).text_color(rgb(DANGER)))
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
                                            .bg(rgb(GREEN))
                                            .text_color(rgb(BACKGROUND))
                                            .hover(|style| style.bg(rgb(0xc6ead6))),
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
        if let Some(mut player) = self.player.take() {
            let _ = player.kill();
            let _ = player.wait();
        }
    }
}

impl Render for Desktop {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = self.content(cx);
        let sharing = match self.capture {
            CaptureState::Sharing(source) => format!("Sharing {}", source.label().to_lowercase()),
            CaptureState::Choosing => "Choose a source in the system picker".into(),
            CaptureState::Stopping => "Ending share…".into(),
            CaptureState::Ready => "Screen sharing off".into(),
        };
        div()
            .id("app")
            .track_focus(&self.focus)
            .key_context("CallNotes")
            .on_action(cx.listener(|view, _: &super::OpenSettings, _, cx| view.open_settings(cx)))
            .on_action(|_: &super::NextControl, window, cx| window.focus_next(cx))
            .on_action(|_: &super::PreviousControl, window, cx| window.focus_prev(cx))
            .capture_key_down(cx.listener(|view, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    view.menu = None;
                    view.dialog = None;
                    view.highlight_menu = None;
                    cx.notify();
                }
            }))
            .relative()
            .size_full()
            .flex()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(TEXT))
            .child(self.sidebar(cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(self.toolbar(cx))
                    .when_some(self.error.as_ref(), |view, error| {
                        view.child(
                            div()
                                .px_6()
                                .py_2()
                                .text_sm()
                                .text_color(rgb(DANGER))
                                .child(error.clone()),
                        )
                    })
                    .child(
                        div()
                            .id("transcript-scroll")
                            .flex_1()
                            .overflow_y_scroll()
                            .px_6()
                            .py_5()
                            .child(content),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap_2()
                            .items_center()
                            .px_6()
                            .py_3()
                            .border_t_1()
                            .border_color(rgb(BORDER))
                            .child(label(format!("{sharing} · {}", self.status)))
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
            .when_some(self.render_dialog(cx), |window, modal| window.child(modal))
    }
}
