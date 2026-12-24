//! Freeze the scope before opening the native save sheet. Session reads,
//! encoding and rendering happen on the blocking pool.
use super::*;
use store::exports::{Format, Request};

pub(super) struct WebShare {
    generation: Uuid,
    campaign: Uuid,
    session: Uuid,
    folder: std::path::PathBuf,
    lan: bool,
    server: Option<store::exports::web::Share>,
    cache: Arc<store::exports::web::SnapshotCache>,
}

impl Desktop {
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
        let (server, publish) = match store::exports::web::Share::start(&self.runtime, lan) {
            Ok(pair) => pair,
            Err(error) => {
                self.error = Some(i18n::diagnostic(&error.to_string()));
                cx.notify();
                return;
            }
        };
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
            server: Some(server),
            cache: Arc::clone(&cache),
        });
        cx.notify();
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
            references: self.references.clone(),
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
        let url = share.server.as_ref()?.url.clone();
        let row = div()
            .flex()
            .flex_none()
            .items_center()
            .flex_wrap()
            .gap_2()
            .px_4()
            .py_1()
            .bg(color(SIDEBAR));
        let copy = url.clone();
        let row = row
            .child(
                label(tr(if share.lan {
                    "Sharing on local network"
                } else {
                    "Sharing on this computer"
                }))
                .flex_1(),
            )
            .child(
                button("open-share", tr("Open in Browser"))
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            )
            .child(button("copy-share", tr("Copy link")).on_click(cx.listener(
                move |v, _, _, cx| {
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy.clone()));
                    v.inform(tr("Link copied"), cx);
                },
            )));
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
        let filename = format!("Power Word Quill.{}", request.extension());
        let campaign = campaign.clone();
        let references = self.references.clone();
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
                    .save(&library, destination, campaign, &references)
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
