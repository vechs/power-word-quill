//! Freeze the scope before opening the native save sheet. Session reads,
//! encoding and rendering happen on the blocking pool.
use super::*;
use store::exports::{Format, Request};
mod consent;
pub(super) use consent::FileConsent;

pub(super) fn backup_warning() -> &'static str {
    tr(
        "Keep ZIPs private. They include members, actors, references, recordings, local highlights, private notes and JSONL history with hidden entries. Waveform mutes do not apply.",
    )
}

#[derive(Clone, Copy)]
enum AudienceLabel {
    Editor { audio: bool },
    Reviewed(Audience),
    Muted,
}

impl AudienceLabel {
    fn label(self) -> &'static str {
        match self {
            Self::Muted => tr("Muted recording"),
            Self::Editor { audio: true } => tr("Transcript with audio"),
            Self::Editor { audio: false } => tr("Transcript only"),
            Self::Reviewed(Audience::Players) => tr("Player copy · text only"),
            Self::Reviewed(Audience::Public) => tr("Public copy · text only"),
        }
    }
}

pub(super) struct EditorConsent {
    id: Uuid,
    campaign: Uuid,
    session: Uuid,
    folder: PathBuf,
    name: String,
    lan: bool,
    audio: bool,
}

impl EditorConsent {
    fn required(lan: bool, audio: bool, partial: bool, mute_draft: bool) -> bool {
        lan || partial || (audio && mute_draft)
    }

    fn current(&self, app: &Desktop) -> bool {
        app.copy_ready()
            && app.active == Some(self.campaign)
            && app.session == Some(self.session)
            && app
                .library()
                .is_some_and(|library| library.folder == self.folder)
    }

    pub(super) fn dialog(&self, cx: &Context<Desktop>) -> (String, Div, Option<Stateful<Div>>) {
        let id = self.id;
        let lan = self.lan;
        let warning = tr(
            "The editor includes all visible dialogue, names, Foundry events and search details. Filters and selections do not limit it.",
        );
        let form = div().flex().flex_col().gap_2()
            .child(label(self.name.clone()).whitespace_normal().text_color(color(ACCENT)))
            .child(div().whitespace_normal().child(warning))
            .when(self.audio, |d| d.child(div().text_color(color(DANGER)).whitespace_normal()
                .child(tr("This shares complete recordings, including hidden dialogue and audio from linked sessions. Waveform mutes do not apply."))))
            .when(lan, |d| d.child(div().text_color(color(DANGER)).whitespace_normal()
                .child(tr("Anyone with the link on this network can read and save a copy over unencrypted HTTP."))))
            .child(label(tr("For a limited text-only copy, review the pages first.")).whitespace_normal())
            .child(div().flex().gap_2().flex_wrap().children([Audience::Players, Audience::Public].map(|audience| {
                button(("limited-editor", usize::from(audience == Audience::Public)), audience.label())
                    .on_click(cx.listener(move |app,_,_,cx| {
                        if matches!(&app.dialog, Some(Dialog::EditorConsent(p)) if p.id == id && p.current(app)) {
                            app.dialog = None;
                            app.review_copy(audience, CopyTarget::Browser { lan }, cx);
                        }
                    }))
            })));
        let action = button(
            "open-full-editor",
            if lan {
                tr("Share full session")
            } else {
                tr("Open full session")
            },
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            if !matches!(&app.dialog, Some(Dialog::EditorConsent(p)) if p.id == id) {
                return;
            }
            if let Some(Dialog::EditorConsent(p)) = app.dialog.take() {
                app.open_editor(p, cx);
            }
        }));
        (
            AudienceLabel::Editor { audio: self.audio }.label().into(),
            form,
            Some(action),
        )
    }
}

pub(super) struct WebShare {
    generation: Uuid,
    campaign: Uuid,
    session: Uuid,
    folder: std::path::PathBuf,
    lan: bool,
    audience: AudienceLabel,
    server: Option<store::exports::web::Share>,
    cache: Arc<store::exports::web::SnapshotCache>,
}

impl Desktop {
    pub(super) fn end_browser_share_for_capture(&mut self) {
        // A recorder may be starting up for several seconds before Started
        // switches sessions. Drop the listener and pending share consent now.
        self.web_share = None;
        if matches!(
            self.dialog,
            Some(
                Dialog::EditorConsent(_)
                    | Dialog::FileConsent(_)
                    | Dialog::PreparingCopy(_)
                    | Dialog::MutedCopy(_)
                    | Dialog::ShareCopy(_)
            )
        ) {
            self.dialog = None;
        }
    }

    pub(super) fn clear_stale_share(&mut self) {
        if self.web_share.as_ref().is_some_and(|share| {
            self.active != Some(share.campaign)
                || self.session != Some(share.session)
                || self.library().is_none_or(|lib| lib.folder != share.folder)
        }) {
            self.web_share = None;
        }
    }

    pub(super) fn share_web(&mut self, lan: bool, audio: bool, cx: &mut Context<Self>) {
        self.menu = None;
        self.clear_stale_share();
        if let Some(share) = &mut self.web_share {
            share.server = None;
        }
        let (Some(session), Some(campaign), Some(library)) =
            (self.session, self.active, self.library())
        else {
            self.inform(tr("Select a single session for this export."), cx);
            return;
        };
        if self.live.is_some() || !self.feeds_idle() || self.merging || self.importing_zip {
            self.inform(
                tr("Finish recording and saving before sharing a session."),
                cx,
            );
            return;
        }
        let name = self
            .transcript
            .as_ref()
            .and_then(|t| t.sessions.iter().find(|s| s.id == session))
            .map(store::Session::label)
            .unwrap_or_else(|| tr("Session").into());
        let request = EditorConsent {
            id: Uuid::new_v4(),
            campaign,
            session,
            folder: library.folder,
            name,
            lan,
            audio,
        };
        if EditorConsent::required(
            lan,
            audio,
            self.partial_transcript(cx),
            self.audio_selection(),
        ) {
            self.dialog = Some(Dialog::EditorConsent(request));
            cx.notify();
        } else {
            self.open_editor(request, cx);
        }
    }

    fn open_editor(&mut self, request: EditorConsent, cx: &mut Context<Self>) {
        if !request.current(self) {
            self.inform(
                tr("The campaign or session changed. Choose the session again."),
                cx,
            );
            return;
        }
        let EditorConsent {
            campaign,
            session,
            folder,
            lan,
            audio,
            ..
        } = request;
        let library = Library { folder };
        let (server, publish) = match store::exports::web::Share::start(&self.runtime, lan) {
            Ok(pair) => pair,
            Err(error) => {
                self.error = Some(i18n::diagnostic(&error.to_string()));
                cx.notify();
                return;
            }
        };
        let mut expiry = server.expiry_watch();
        cx.open_url(&server.url);
        self.clear_stale_share();
        let cache = self
            .web_share
            .as_ref()
            .map(|previous| Arc::clone(&previous.cache))
            .unwrap_or_default();
        let generation = Uuid::new_v4();
        let folder = library.folder.clone();
        self.web_share = Some(WebShare {
            generation,
            campaign,
            session,
            folder,
            lan,
            audience: AudienceLabel::Editor { audio },
            server: Some(server),
            cache: Arc::clone(&cache),
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            if expiry.changed().await.is_ok() {
                let _ = this.update(cx, |v, cx| {
                    if v.web_share
                        .as_ref()
                        .is_some_and(|s| s.generation == generation && s.server.is_some())
                    {
                        cx.notify();
                    }
                });
            }
        })
        .detach();
        let campaign = self.current_campaign();
        let context = store::exports::web::SearchContext {
            gm: campaign.and_then(|c| c.gm.clone()),
            speakers: campaign
                .map(|c| c.channel_members.clone())
                .unwrap_or_default(),
            roster: campaign
                .into_iter()
                .flat_map(|c| c.default_actors.values().cloned())
                .collect(),
            actors: self
                .cast
                .as_ref()
                .and_then(|c| c.stages.get(&session))
                .cloned()
                .unwrap_or_default(),
            review_actors: self.review_actor_names(),
            reference_ids: self
                .references
                .documents
                .iter()
                .filter(|doc| doc.active)
                .map(|doc| doc.id)
                .collect(),
        };
        let prepare = self.runtime.spawn_blocking(move || {
            cache
                .prepare(&library, session, audio, context)
                .map_err(|err| err.to_string())
        });
        cx.spawn(async move |this, cx| {
            let prepared = prepare.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |v, cx| {
                v.clear_stale_share();
                if v.web_share
                    .as_ref()
                    .is_none_or(|s| s.generation != generation || s.server.is_none())
                {
                    return;
                }
                match prepared {
                    Ok(site) => publish.ready(site),
                    Err(error) => {
                        v.web_share = None;
                        v.error = Some(i18n::diagnostic(&error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn web_banner(&self, cx: &Context<Self>) -> Option<Div> {
        let share = self.web_share.as_ref()?;
        let server = share.server.as_ref()?;
        let url = server.url.clone();
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .flex_wrap()
            .gap_2()
            .px_4()
            .py_1()
            .bg(color(SIDEBAR));
        let row = if server.expired() {
            row.child(label(tr("Session changed. Open a new link to resume sharing.")).flex_1())
        } else {
            let copy = url.clone();
            row.child(
                label(tr(if share.lan {
                    "Sharing on local network"
                } else {
                    "Sharing on this computer"
                }))
                .flex_1(),
            )
            .child(label(share.audience.label()))
            .child(
                button("open-share", tr("Open in Browser"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
            .child(button("copy-share", tr("Copy link")).on_click(cx.listener(
                move |v, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                    v.inform(tr("Link copied"), cx);
                },
            )))
        };
        Some(row.child(
            button("stop-share", tr("Stop sharing")).on_click(cx.listener(|v, _, _, cx| {
                // Reuse only the snapshot while the same session stays selected.
                // Dropping the listener revokes the link and its active streams.
                if let Some(share) = &mut v.web_share {
                    share.server = None;
                }
                cx.notify();
            })),
        ))
    }

    fn partial_transcript(&self, cx: &Context<Self>) -> bool {
        self.selection.active() || !self.search.read(cx).as_str().trim().is_empty()
    }

    fn audio_selection(&self) -> bool {
        self.playback
            .as_ref()
            .is_some_and(|p| p.wave.mute_draft.is_some() || p.wave.selected_range().is_some())
    }

    pub(super) fn export(&mut self, format: Format, cx: &mut Context<Self>) {
        self.menu = None;
        if format.needs_audio()
            && (self.live.is_some() || !self.feeds_idle() || self.merging || self.importing_zip)
        {
            self.error = Some(
                tr(if format == Format::Zip {
                    "Finish recording and saving before exporting a ZIP."
                } else {
                    "Finish recording and saving before exporting audio."
                })
                .into(),
            );
            cx.notify();
            return;
        }
        let (Some(library), Some(campaign), Some(data)) =
            (self.library(), self.current_campaign(), &self.transcript)
        else {
            return;
        };
        let mut clips = BTreeSet::new();
        if format == Format::Clips {
            if self.selection.active() {
                clips.clone_from(self.selection.ids());
            } else if let Some(id) = self.playback.as_ref().and_then(|p| p.wave.selected) {
                clips.insert(id);
            }
            if clips.is_empty() {
                self.inform(
                    tr("Select one or more transcript entries with Shift-click first."),
                    cx,
                );
                return;
            }
        }
        let session = self.session;
        if session.is_none() && matches!(format, Format::Recording | Format::Chapter(_)) {
            self.inform(tr("Select a single session for this export."), cx);
            return;
        }
        let multi_track = matches!(format, Format::Srt | Format::WebVtt)
            && session.is_none_or(|id| {
                data.headers().any(|line| {
                    line.session == id && line.audio_session_id.is_some_and(|audio| audio != id)
                })
            });
        let request = Request {
            format,
            session,
            clips,
            multi_track,
        };
        let range = self.audio_selection();
        if FileConsent::required(format, self.partial_transcript(cx), range) {
            let name = match session {
                Some(id) => data
                    .sessions
                    .iter()
                    .find(|s| s.id == id)
                    .map(store::Session::label)
                    .unwrap_or_else(|| tr("Session").into()),
                None => tr("All sessions").into(),
            };
            self.dialog = Some(Dialog::FileConsent(Box::new(FileConsent {
                id: Uuid::new_v4(),
                campaign: campaign.id,
                folder: library.folder,
                name: format!("{} · {name}", campaign.name),
                request,
                offer_text: self.copy_ready() && (session.is_some() || self.selection.active()),
                offer_mutes: range
                    && format.needs_audio()
                    && self
                        .playback
                        .as_ref()
                        .is_some_and(|p| Some(p.session) == session),
            })));
            cx.notify();
            return;
        }
        self.save_standard_export(request, cx);
    }

    fn save_standard_export(&self, request: Request, cx: &Context<Self>) {
        let (Some(library), Some(campaign)) = (self.library(), self.current_campaign()) else {
            return;
        };
        let session = request.session;
        let format = request.format;
        let filename = format!("Power Word Quill.{}", request.extension());
        let campaign = campaign.clone();
        let references = if matches!(format, Format::Zip | Format::Markdown) {
            self.references.clone()
        } else {
            Default::default()
        };
        let prompt = cx.prompt_for_new_path(&self.settings.root, Some(&filename));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(destination))) = prompt.await else {
                return;
            };
            let Ok(Some(runtime)) = this.update(cx, |view, cx| {
                if view.active != Some(campaign.id)
                    || view.session != session
                    || view
                        .library()
                        .is_none_or(|lib| lib.folder != library.folder)
                {
                    view.error = Some(
                        tr("The campaign or session changed. Choose the session again.").into(),
                    );
                    cx.notify();
                    return None;
                }
                if format.needs_audio()
                    && (view.live.is_some()
                        || !view.feeds_idle()
                        || view.merging
                        || view.importing_zip)
                {
                    view.error =
                        Some(tr("Finish recording and saving before exporting audio.").into());
                    cx.notify();
                    return None;
                }
                view.inform(tr("Exporting…"), cx);
                Some(view.runtime.clone())
            }) else {
                return;
            };
            let job = runtime.spawn_blocking(move || {
                request
                    .save(&library, &destination, campaign, &references)
                    .map_err(|error| error.to_string())
            });
            let result = job
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = this.update(cx, |view, cx| {
                match result {
                    Ok(()) => view.inform(tr("Export finished"), cx),
                    Err(error) => view.error = Some(i18n::diagnostic(&error)),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

use store::exports::reviewed::{Audience, CopyFormat, Scope, Snapshot};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CopyTarget {
    File(CopyFormat),
    Browser { lan: bool },
}

struct PageMask {
    matcher: quill_core::replace::NameMask,
    before: String,
    after: String,
    count: usize,
}

impl PageMask {
    fn new(matcher: quill_core::replace::NameMask, text: &str, label: &str) -> Self {
        let (after, count) = matcher.preview(text, label);
        Self {
            matcher,
            before: text.to_owned(),
            after,
            count,
        }
    }

    fn update(&mut self, text: &str, label: &str) {
        self.before = text.to_owned();
        (self.after, self.count) = self.matcher.preview(text, label);
    }

    fn caption(&self, current: &str) -> String {
        if current == self.before && self.count > 0 {
            format!("{} · {}", tr("Mask names on page"), self.count)
        } else if current == self.after && self.count > 0 {
            tr("Undo name masks").into()
        } else {
            tr("Check names on page").into()
        }
    }

    // Any manual edit invalidates both the proposal and the undo target.
    fn toggle(&mut self, current: &str, label: &str) -> Option<String> {
        if current == self.before && self.count > 0 {
            Some(self.after.clone())
        } else if current == self.after && self.count > 0 {
            Some(self.before.clone())
        } else {
            self.update(current, label);
            None
        }
    }
}

fn copy_editor(text: String, cx: &mut Context<Desktop>) -> Field {
    let input = field(text, cx);
    cx.subscribe(&input, |_, _, _: &TextChanged, cx| cx.notify())
        .detach();
    input
}

// An explicit decision applies to exactly one page and wording. Never
// retain a matched excerpt or put private details in a warning or a log.
#[derive(Default)]
struct PrivacyCheck {
    decision: Option<(Uuid, String, bool)>,
}

impl PrivacyCheck {
    fn allows(&mut self, text: &str) -> bool {
        if let Some((_, reviewed, accepted)) = &self.decision
            && reviewed == text
        {
            return *accepted;
        }
        self.decision = quill_core::replace::needs_privacy_review(text)
            .then(|| (Uuid::new_v4(), text.to_owned(), false));
        self.decision.is_none()
    }

    fn pending(&self, text: &str) -> Option<Uuid> {
        match &self.decision {
            Some((id, page, false)) if page == text => Some(*id),
            _ => None,
        }
    }

    fn confirm(&mut self, request: Uuid, text: &str) {
        if let Some((id, page, accepted)) = &mut self.decision
            && *id == request
            && page == text
        {
            *accepted = true;
        }
    }
}

pub(super) struct Preview {
    privacy: PrivacyCheck,
    mask: Option<PageMask>,
    id: Uuid,
    scope: Arc<Scope>,
    original: Arc<Snapshot>,
    edits: Vec<String>,
    page: usize,
    target: CopyTarget,
    draft: Field,
    saving: bool,
}

impl Preview {
    fn capture(&mut self, forward: bool, cx: &mut Context<Desktop>) -> bool {
        let text = self.draft.read(cx).as_str();
        if forward && (!self.original.valid_page(self.page, text) || !self.privacy.allows(text)) {
            cx.notify();
            return false;
        }
        self.edits[self.page] = text.to_owned();
        true
    }
    fn next(&mut self, forward: bool, cx: &mut Context<Desktop>) {
        if self.saving || !self.capture(forward, cx) {
            return;
        }
        self.privacy = PrivacyCheck::default();
        self.page = if forward {
            (self.page + 1).min(self.edits.len() - 1)
        } else {
            self.page.saturating_sub(1)
        };
        if let Some(mask) = &mut self.mask {
            mask.update(&self.edits[self.page], self.scope.speaker_label);
        }
        self.draft = copy_editor(self.edits[self.page].clone(), cx);
        cx.notify();
    }

    pub(super) fn dialog(&self, cx: &Context<Desktop>) -> (String, Div, Option<Stateful<Div>>) {
        let scope = if self.scope.selection.is_some() {
            tr("Selected entries")
        } else {
            tr("Entire session")
        };
        let policy = if self.scope.audience == Audience::Public {
            tr("Speaker labels are numbered. Check the dialogue for names and secrets.")
        } else {
            tr("Speaker and actor names are included. Check the dialogue for secrets.")
        };
        let heading = format!(
            "{}  ·  {} / {}",
            self.scope.audience.label().trim_end_matches('…'),
            self.page + 1,
            self.edits.len()
        );
        let editor = div()
            .id("export-copy-editor")
            .bg(color(BACKGROUND))
            .border_1()
            .border_color(color(BORDER))
            .rounded_md()
            .p_2();
        let editor = if self.saving {
            editor.child(tr("Loading…"))
        } else {
            editor.child(field_view(&self.draft, tr("Preview"), true, false))
        };
        let timed = matches!(self.target, CopyTarget::File(format) if format.timed());
        let formats = if timed {
            CopyFormat::SUBTITLES.as_slice()
        } else {
            CopyFormat::DOCUMENTS.as_slice()
        };
        let pending = self.privacy.pending(self.draft.read(cx).as_str());
        let invalid = timed
            && !self
                .original
                .valid_page(self.page, self.draft.read(cx).as_str());
        let notice = tr(
            "Edit this copy only. Search filters do not apply. No audio, history, notes or events.",
        );
        let id = self.id;
        let page = self.page;
        let mut tools = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_1()
            .child(label(format!("{scope} · {}", self.original.ids.len())))
            .child(div().flex_1());
        if page > 0 && !self.saving {
            tools = tools.child(
                tool_button("copy-previous", "previous.svg", tr("Previous page")).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if let Some(Dialog::ShareCopy(p)) = &mut v.dialog
                            && p.id == id
                            && p.page == page
                        {
                            p.next(false, cx);
                        }
                    }),
                ),
            );
        }
        if matches!(self.target, CopyTarget::File(_)) && !self.saving {
            tools = tools.children(formats.iter().copied().map(|format| {
                let active = self.target == CopyTarget::File(format);
                library::choice(format.filename(), format.label(), active)
                    .aria_toggled(active.into())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(Dialog::ShareCopy(p)) = &mut v.dialog
                            && p.id == id
                            && !p.saving
                        {
                            p.target = CopyTarget::File(format);
                            cx.notify();
                        }
                    }))
            }));
        }
        let form =
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(tools)
                .child(div().whitespace_normal().child(policy))
                .child(label(notice).whitespace_normal())
                .when(timed, |d| d.child(
                    label(if invalid {
                        tr("A subtitle number or time is missing, changed or out of order. Restore the bracketed label or remove that line.")
                    } else {
                        tr("Keep the number and time in brackets. Edit the words or delete a whole line to omit a subtitle.")
                    })
                        .whitespace_normal()
                        .when(invalid, |l| l.text_color(color(DANGER)))
                ))
                .when(self.scope.audience == Audience::Public && self.mask.is_none() && !self.saving, |d| {
                    d.child(label(tr("Name checks are unavailable. Review names manually.")).whitespace_normal())
                })
                .when_some(self.mask.as_ref().filter(|_| !self.saving), |d, mask| {
                    let current = self.draft.read(cx).as_str();
                    if mask.count == 0 && current == mask.before {
                        return d.child(label(tr("No matching names on this page. Check the text manually.")).whitespace_normal());
                    }
                    d.child(button("mask-copy", mask.caption(current)).on_click(cx.listener(
                        |app, _, _, cx| {
                            if let Some(Dialog::ShareCopy(p)) = &mut app.dialog
                                && !p.saving
                                && let Some(mask) = &mut p.mask
                            {
                                let current = p.draft.read(cx).as_str();
                                if let Some(text) = mask.toggle(current, p.scope.speaker_label) {
                                    p.draft = copy_editor(text, cx);
                                }
                                cx.notify();
                            }
                        }
                    )))
                })
                .when(matches!(self.target, CopyTarget::Browser { .. }), |d| {
                    d.child(label(if matches!(self.target, CopyTarget::Browser {lan:true}) {
                        tr("Anyone with the link on this network can read the reviewed text over unencrypted HTTP.")
                    } else {
                        tr("Open the reviewed text on this computer only.")
                    }).whitespace_normal())
                })
                .when_some(pending, |d, request| {
                    d.child(div().whitespace_normal().text_color(color(DANGER)).child(tr(
                        "Check this page for links, email addresses, file paths or credentials. Remove private details before sharing.",
                    )))
                    .child(div().flex().child(button("keep-details", tr("Keep these details")).on_click(cx.listener(
                        move |app, _, _, cx| {
                            if let Some(Dialog::ShareCopy(p)) = &mut app.dialog && !p.saving {
                                p.privacy.confirm(request, p.draft.read(cx).as_str());
                                cx.notify();
                            }
                        }
                    ))))
                })
                .child(editor);
        let action = if self.saving || pending.is_some() || invalid {
            None
        } else if self.page + 1 < self.edits.len() {
            Some(
                button("copy-next", tr("Next")).on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(Dialog::ShareCopy(p)) = &mut v.dialog
                        && p.id == id
                        && p.page == page
                    {
                        p.next(true, cx);
                    }
                })),
            )
        } else {
            Some(
                button(
                    "copy-save",
                    match self.target {
                        CopyTarget::File(_) => tr("Save copy"),
                        CopyTarget::Browser { lan: true } => tr("Share on local network"),
                        CopyTarget::Browser { lan: false } => tr("Open in Browser"),
                    },
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    if matches!(&v.dialog, Some(Dialog::ShareCopy(p)) if p.id == id && p.page == page) {
                        v.save_reviewed_copy(cx);
                    }
                })),
            )
        };
        (heading, form, action)
    }
}

impl Desktop {
    pub(super) fn copy_ready(&self) -> bool {
        self.live.is_none() && self.feeds_idle() && !self.merging && !self.importing_zip
    }
    fn copy_matches(&self, scope: &Scope) -> bool {
        self.active == Some(scope.campaign)
            && self.session == scope.session
            && self
                .library()
                .is_some_and(|l| l.folder == scope.library.folder)
    }
    pub(super) fn review_copy(
        &mut self,
        audience: Audience,
        target: CopyTarget,
        cx: &mut Context<Self>,
    ) {
        self.menu = None;
        if matches!(target, CopyTarget::Browser { .. }) {
            // Retire the previous audience even when this preview cannot open.
            self.web_share = None;
        }
        if !self.copy_ready() {
            self.inform(
                tr("Finish recording and saving before sharing a session."),
                cx,
            );
            return;
        }
        let (Some(campaign), Some(library)) = (self.active, self.library()) else {
            return;
        };
        if matches!(target, CopyTarget::Browser { .. }) && self.session.is_none() {
            self.inform(tr("Select a single session for this export."), cx);
            return;
        }
        let selection = self
            .selection
            .active()
            .then(|| self.selection.ids().clone());
        if selection.as_ref().is_some_and(BTreeSet::is_empty)
            || (selection.is_none() && self.session.is_none())
        {
            self.inform(
                tr("Select one or more transcript entries with Shift-click first."),
                cx,
            );
            return;
        }
        let scope = Arc::new(Scope {
            campaign,
            library,
            session: self.session,
            selection,
            audience,
            speaker_label: tr("Speaker"),
        });
        let id = Uuid::new_v4();
        self.dialog = Some(Dialog::PreparingCopy(id));
        let read = Arc::clone(&scope);
        let job = self.runtime.spawn_blocking(move || {
            let data = if matches!(target, CopyTarget::File(format) if format.timed()) {
                read.load_for(true)
            } else {
                read.load()
            };
            data.map(|data| {
                let mask = data
                    .masker()
                    .map(|matcher| PageMask::new(matcher, &data.pages[0], read.speaker_label));
                (data, mask)
            })
            .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                if !matches!(app.dialog, Some(Dialog::PreparingCopy(current)) if current == id) {
                    return;
                }
                app.dialog = None;
                if !app.copy_matches(&scope) || !app.copy_ready() {
                    cx.notify();
                    return;
                }
                match result {
                    Ok((data, mask)) => {
                        let draft = copy_editor(data.pages[0].clone(), cx);
                        app.dialog = Some(Dialog::ShareCopy(Box::new(Preview {
                            privacy: PrivacyCheck::default(),
                            mask,
                            id,
                            scope,
                            edits: data.pages.clone(),
                            original: Arc::new(data),
                            page: 0,
                            target,
                            draft,
                            saving: false,
                        })));
                    }
                    Err(e) => app.error = Some(i18n::diagnostic(&e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn host_reviewed_copy(
        &self,
        id: Uuid,
        scope: Arc<Scope>,
        original: Arc<Snapshot>,
        text: String,
        lan: bool,
        cx: &mut Context<Self>,
    ) {
        let read = Arc::clone(&scope);
        let job = self.runtime.spawn_blocking(move || {
            read.approve(&original, &text)
                .map(|approved| approved.html())
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                let valid = app.copy_matches(&scope) && app.copy_ready() && app.web_share.is_none();
                let Some(Dialog::ShareCopy(preview)) = &mut app.dialog else {
                    return;
                };
                if preview.id != id || !preview.saving {
                    return;
                }
                preview.saving = false;
                cx.notify();
                let Some(session) = scope.session.filter(|_| {
                    valid && preview.draft.read(cx).as_str() == preview.edits[preview.page]
                }) else {
                    app.error = Some(tr("The transcript changed. Review the copy again.").into());
                    return;
                };
                match result.and_then(|page| {
                    store::exports::web::Share::reviewed(&app.runtime, lan, page)
                        .map_err(|e| e.to_string())
                }) {
                    Ok(server) => {
                        app.dialog = None;
                        cx.open_url(&server.url);
                        app.web_share = Some(WebShare {
                            generation: Uuid::new_v4(),
                            campaign: scope.campaign,
                            session,
                            folder: scope.library.folder.clone(),
                            lan,
                            audience: AudienceLabel::Reviewed(scope.audience),
                            server: Some(server),
                            cache: Arc::default(),
                        });
                    }
                    Err(error) => app.error = Some(i18n::diagnostic(&error)),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn save_reviewed_copy(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::ShareCopy(p)) = &mut self.dialog else {
            return;
        };
        if p.saving || p.page + 1 != p.edits.len() {
            return;
        }
        if !p.capture(true, cx) {
            return;
        }
        let text = p
            .edits
            .iter()
            .filter(|s| !s.trim().is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        if text.is_empty() {
            self.error = Some(tr("The copy is empty.").into());
            cx.notify();
            return;
        }
        p.saving = true;
        let id = p.id;
        let scope = Arc::clone(&p.scope);
        let original = Arc::clone(&p.original);
        let format = match p.target {
            CopyTarget::File(format) => format,
            CopyTarget::Browser { lan } => {
                self.host_reviewed_copy(id, scope, original, text, lan, cx);
                return;
            }
        };
        let prompt = cx.prompt_for_new_path(&self.settings.root, Some(format.filename()));
        cx.spawn(async move |this, cx| {
            let path = prompt.await;
            let Ok(Some((runtime, destination))) = this.update(cx, |v, cx| {
                let valid = v.copy_matches(&scope) && v.copy_ready();
                let Some(Dialog::ShareCopy(preview)) = &mut v.dialog else {
                    return None;
                };
                if preview.id != id {
                    return None;
                }
                let Ok(Ok(Some(destination))) = path else {
                    preview.saving = false;
                    cx.notify();
                    return None;
                };
                if !valid || preview.draft.read(cx).as_str() != preview.edits[preview.page] {
                    preview.saving = false;
                    v.error = Some(tr("The transcript changed. Review the copy again.").into());
                    cx.notify();
                    return None;
                }
                Some((v.runtime.clone(), destination))
            }) else {
                return;
            };
            let result = runtime
                .spawn_blocking(move || {
                    scope
                        .save(&original, &text, format, &destination)
                        .map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            let _ = this.update(cx, |v, cx| {
                if let Some(Dialog::ShareCopy(p)) = &mut v.dialog
                    && p.id == id
                {
                    p.saving = false;
                    match result {
                        Ok(()) => {
                            v.dialog = None;
                            v.inform(tr("Export finished"), cx);
                        }
                        Err(e) => v.error = Some(i18n::diagnostic(&e)),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum MuteTarget {
    #[default]
    Wav,
    Html,
    Browser {
        lan: bool,
    },
}

#[derive(Clone)]
pub(super) struct MutePreview {
    campaign: Uuid,
    token: Arc<std::sync::atomic::AtomicBool>,
    selection: Option<(f64, f64)>,
    copy: Arc<store::exports::MutedCopy>,
    target: MuteTarget,
}

impl MutePreview {
    fn current(&self, app: &Desktop) -> bool {
        app.copy_ready()
            && app.active == Some(self.campaign)
            && app.session == Some(self.copy.session)
            && app
                .library()
                .is_some_and(|l| l.folder == self.copy.library.folder)
            && app.playback.as_ref().is_some_and(|p| {
                p.session == self.copy.session
                    && p.path == self.copy.path
                    && Arc::ptr_eq(&p.wave.cancel, &self.token)
                    && p.wave.selected_range() == self.selection
            })
    }

    pub(super) fn dialog(&self, cx: &Context<Desktop>) -> (String, Div, Option<Stateful<Div>>) {
        let notice = tr(
            "All voices in the listed ranges will be silent in the copy. Everything else, including binned dialogue, stays audible. Playback and original files are unchanged.",
        );
        let destinations = div().flex().flex_wrap().gap_2().children(
            [
                (MuteTarget::Wav, "WAV"),
                (MuteTarget::Html, "HTML"),
                (MuteTarget::Browser { lan: false }, tr("Open in Browser")),
                (MuteTarget::Browser { lan: true }, tr("Local network")),
            ]
            .into_iter()
            .enumerate()
            .map(|(index, (target, title))| {
                library::choice(("mute-target", index), title, target == self.target).on_click(
                    cx.listener(move |app, _, _, cx| {
                        if let Some(Dialog::MutedCopy(p)) = &mut app.dialog {
                            Arc::make_mut(p).target = target;
                            cx.notify();
                        }
                    }),
                )
            }),
        );
        let save = match self.target {
            MuteTarget::Wav => tr("Save copy"),
            MuteTarget::Html => tr("Save audio in HTML"),
            MuteTarget::Browser { lan: false } => tr("Open muted recording"),
            MuteTarget::Browser { lan: true } => tr("Share muted audio"),
        };
        (
            tr("Mute range in copy").into(),
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .id("mute-ranges")
                        .max_h(px(180.))
                        .overflow_y_scroll()
                        .children(self.copy.bounds().enumerate().map(|(index, bounds)| {
                            div().flex().items_center().gap_2().child(bounds).when(
                                self.copy.ranges().len() > 1,
                                |row| {
                                    row.child(
                                        tool_button(
                                            ("remove-mute", index),
                                            "close.svg",
                                            tr("Remove"),
                                        )
                                        .on_click(
                                            cx.listener(move |app, _, _, cx| {
                                                if let Some(Dialog::MutedCopy(p)) = &mut app.dialog
                                                {
                                                    Arc::make_mut(&mut Arc::make_mut(p).copy)
                                                        .remove(index);
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                    )
                                },
                            )
                        })),
                )
                .child(div().whitespace_normal().child(notice))
                .child(destinations)
                .when(self.target == MuteTarget::Html, |d| {
                    let warning = tr("This file includes the entire recording outside the muted ranges. No transcript is included. Anyone with the file can extract the audio.");
                    d.child(label(warning).whitespace_normal())
                })
                .when(matches!(self.target, MuteTarget::Browser { .. }), |d| {
                    d.child(div().whitespace_normal().child(tr("Only the rendered audio is shared. No transcript is included. Anyone with access can download the entire muted copy.")))
                })
                .when(matches!(self.target, MuteTarget::Browser { lan: true }), |d| {
                    d.child(div().text_color(color(DANGER)).whitespace_normal().child(tr("Anyone with the link on this network can read and save a copy over unencrypted HTTP.")))
                })
                .child(
                    div().flex().child(
                        button("add-mute", tr("Add another range"))
                            .on_click(cx.listener(|app, _, _, cx| app.stage_muted_copy(cx))),
                    ),
                ),
            Some(
                button("save-muted-copy", save)
                    .on_click(cx.listener(|app, _, _, cx| app.save_muted_copy(cx))),
            ),
        )
    }
}

impl Desktop {
    fn stage_muted_copy(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::MutedCopy(preview)) = &self.dialog else {
            return;
        };
        if preview.current(self)
            && let Some(p) = &mut self.playback
        {
            p.wave.stage_mutes(Arc::clone(&preview.copy));
            self.inform(tr("Shift-drag to select audio"), cx);
        } else {
            self.inform(tr("The recording changed. Select the range again."), cx);
        }
        self.dialog = None;
        cx.notify();
    }

    pub(super) fn preview_mute(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        // Never leave an unmuted link open while reviewing a redaction.
        self.web_share = None;
        if !self.copy_ready() {
            self.inform(
                tr("Finish recording and saving before exporting audio."),
                cx,
            );
            return;
        }
        let (Some(library), Some(campaign), Some(session), Some(playback)) =
            (self.library(), self.active, self.session, &self.playback)
        else {
            self.inform(tr("Select a single session for this export."), cx);
            return;
        };
        let selection = playback.wave.selected_range();
        let draft = playback.wave.mute_draft.as_ref().map(Arc::clone);
        if playback.session != session || (selection.is_none() && draft.is_none()) {
            self.inform(
                tr("Shift-drag on the session waveform to select a range first."),
                cx,
            );
            return;
        }
        let token = Arc::clone(&playback.wave.cancel);
        let path = playback.path.clone();
        let id = Uuid::new_v4();
        self.dialog = Some(Dialog::PreparingCopy(id));
        let job = self.runtime.spawn_blocking(move || {
            let plan = match (draft, selection) {
                (Some(draft), range) => draft.include(range),
                (None, Some(range)) => {
                    store::exports::MutedCopy::prepare(library, session, path, range)
                }
                (None, None) => unreachable!("a range or a draft is required"),
            };
            plan.map(|copy| MutePreview {
                campaign,
                token,
                selection,
                copy: Arc::new(copy),
                target: MuteTarget::default(),
            })
            .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                if !matches!(app.dialog, Some(Dialog::PreparingCopy(current)) if current == id) {
                    return;
                }
                app.dialog = None;
                match result {
                    Ok(p) if p.current(app) => app.dialog = Some(Dialog::MutedCopy(Arc::new(p))),
                    Ok(_) => {
                        app.error =
                            Some(tr("The recording changed. Select the range again.").into())
                    }
                    Err(e) => app.error = Some(i18n::diagnostic(&e)),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn host_muted_copy(
        &mut self,
        mut preview: Arc<MutePreview>,
        lan: bool,
        cx: &mut Context<Self>,
    ) {
        if !preview.current(self) || self.web_share.is_some() {
            self.inform(tr("The recording changed. Select the range again."), cx);
            return;
        }
        let Some(playback) = &mut self.playback else {
            return;
        };
        // Keep the exact ranges for another review after cancellation, a
        // failed render or a local listen before a deliberate LAN share.
        let copy = Arc::clone(&preview.copy);
        playback.wave.stage_mutes(Arc::clone(&copy));
        Arc::make_mut(&mut preview).selection = None;
        let id = Uuid::new_v4();
        self.dialog = Some(Dialog::PreparingCopy(id));
        let job = self
            .runtime
            .spawn_blocking(move || copy.render().map_err(|e| e.to_string()));
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                if !matches!(app.dialog, Some(Dialog::PreparingCopy(current)) if current == id) {
                    return;
                }
                app.dialog = None;
                cx.notify();
                if !preview.current(app)
                    || app.web_share.is_some()
                    || !app
                        .playback
                        .as_ref()
                        .and_then(|p| p.wave.mute_draft.as_ref())
                        .is_some_and(|draft| Arc::ptr_eq(draft, &preview.copy))
                {
                    app.inform(tr("The recording changed. Select the range again."), cx);
                    return;
                }
                match result.and_then(|wave| {
                    store::exports::web::Share::muted(&app.runtime, lan, wave)
                        .map_err(|e| e.to_string())
                }) {
                    Ok(server) => {
                        cx.open_url(&server.url);
                        app.web_share = Some(WebShare {
                            generation: Uuid::new_v4(),
                            campaign: preview.campaign,
                            session: preview.copy.session,
                            folder: preview.copy.library.folder.clone(),
                            lan,
                            audience: AudienceLabel::Muted,
                            server: Some(server),
                            cache: Arc::default(),
                        });
                    }
                    Err(error) => app.error = Some(i18n::diagnostic(&error)),
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn save_muted_copy(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::MutedCopy(preview)) = &self.dialog else {
            return;
        };
        let preview = Arc::clone(preview);
        if let MuteTarget::Browser { lan } = preview.target {
            self.host_muted_copy(preview, lan, cx);
            return;
        }
        let embed = preview.target == MuteTarget::Html;
        let name = if embed {
            "Muted copy.html"
        } else {
            "Muted copy.wav"
        };
        let prompt = cx.prompt_for_new_path(&self.settings.root, Some(name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(destination))) = prompt.await else {
                return;
            };
            let Ok(Some(runtime)) = this.update(cx, |app, cx| {
                if !matches!(&app.dialog, Some(Dialog::MutedCopy(p)) if Arc::ptr_eq(p, &preview)) {
                    return None;
                }
                app.dialog = None;
                if !preview.current(app) {
                    app.inform(tr("The recording changed. Select the range again."), cx);
                    return None;
                }
                // Retain the full plan on failure. On success clear only
                // this export, never a newer draft or another session.
                app.playback
                    .as_mut()?
                    .wave
                    .stage_mutes(Arc::clone(&preview.copy));
                app.inform(tr("Exporting…"), cx);
                Some(app.runtime.clone())
            }) else {
                return;
            };
            let copy = Arc::clone(&preview.copy);
            let result = runtime
                .spawn_blocking(move || {
                    if embed {
                        copy.save_html(&destination)
                    } else {
                        copy.save(&destination)
                    }
                    .map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            let _ = this.update(cx, |app, cx| match result {
                Ok(()) => {
                    if let Some(p) = &mut app.playback
                        && p.wave
                            .mute_draft
                            .as_ref()
                            .is_some_and(|d| Arc::ptr_eq(d, &preview.copy))
                    {
                        p.wave.mute_draft = None;
                    }
                    app.inform(tr("Export finished"), cx);
                }
                Err(e) => {
                    app.error = Some(i18n::diagnostic(&e));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod copy_mask_tests {
    use super::*;

    #[test]
    fn full_editor_needs_consent_for_lan_partial_or_muted_contexts() {
        for audio in [false, true] {
            assert!(EditorConsent::required(true, audio, false, false));
            assert!(EditorConsent::required(false, audio, true, false));
            assert!(!EditorConsent::required(false, audio, false, false));
        }
        assert!(EditorConsent::required(false, true, false, true));
        assert!(!EditorConsent::required(false, false, false, true));
    }

    #[test]
    fn private_details_require_review_of_exact_page_before_any_output() {
        let mut check = PrivacyCheck::default();
        assert!(check.allows("Ordinary dialogue"));
        let link = "pwq://campaign/example";
        let edited = "New paste user@example.invalid";
        assert!(!check.allows(link));
        let first = check.pending(link).expect("pending");
        assert!(!check.allows(link));
        assert!(check.pending(edited).is_none());
        check.confirm(first, edited);
        assert!(!check.allows(link));
        check.confirm(first, link);
        assert!(check.allows(link));
        assert!(!check.allows(edited));
        check.confirm(first, edited);
        assert!(!check.allows(edited));
        assert!(check.allows("Removed private text"));
        assert!(!check.allows(link));
        assert_ne!(check.pending(link), Some(first));
    }

    #[test]
    fn applying_and_undoing_masks_never_overwrites_a_manual_edit() {
        let matcher = quill_core::replace::NameMask::new(["Taylor"].into_iter()).expect("name");
        let page = "Speaker 1: Taylor sails";
        let mut mask = PageMask::new(matcher, page, "Speaker");
        let masked = mask.toggle(page, "Speaker").expect("mask");
        assert_eq!(masked, "Speaker 1: [•••] sails");
        assert_eq!(mask.toggle(&masked, "Speaker").as_deref(), Some(page));
        let edited = "Speaker 1: Taylor boards";
        assert!(mask.toggle(edited, "Speaker").is_none());
        assert_eq!(
            mask.toggle(edited, "Speaker").as_deref(),
            Some("Speaker 1: [•••] boards")
        );
        assert!(mask.toggle("Manual", "Speaker").is_none());
        assert_eq!(mask.count, 0);
    }
}
