//! Listen to a single synchronized input without changing the session path,
//! waveform, playback clock or default scope of any export.
use super::*;
use media::speakers::Track;

#[derive(Default)]
pub(super) struct Tracks {
    pub(super) choices: Vec<Arc<Track>>,
    pub(super) selected: Option<Arc<Track>>,
}

impl Tracks {
    fn contains(&self, track: &Arc<Track>) -> bool {
        self.choices.iter().any(|item| Arc::ptr_eq(item, track))
    }

    pub(super) fn label(&self) -> Option<String> {
        if self.choices.is_empty() {
            return None;
        }
        Some(self.selected.as_ref().map_or_else(
            || tr("All tracks").to_owned(),
            |selected| i18n::tr_format!("Solo · {}", [], self.name(selected)),
        ))
    }

    // Two recordings merged into one session can have the same speaker on
    // distinct inputs. Display stable ordinals without publishing UUIDs.
    fn name(&self, track: &Track) -> String {
        let mut matches = self
            .choices
            .iter()
            .filter(|t| t.speaker == track.speaker)
            .peekable();
        let mut index = 1;
        while let Some(item) = matches.next() {
            if item.id == track.id {
                return if index == 1 && matches.peek().is_none() {
                    track.speaker.clone()
                } else {
                    format!("{} · #{index}", track.speaker)
                };
            }
            index += 1;
        }
        track.speaker.clone()
    }
}

pub(super) struct Copy {
    campaign: Uuid,
    session: Uuid,
    library: Library,
    track: Arc<Track>,
    name: String,
}

impl Copy {
    pub(super) fn dialog(&self, cx: &Context<Desktop>) -> (String, Div, Option<Stateful<Div>>) {
        let notice = tr(
            "This WAV includes the entire track, including binned dialogue and any other voices it captured. Playback mutes and range selections do not apply.",
        );
        (
            format!("{} · {}", tr("Speaker track (.wav)"), self.name),
            div().whitespace_normal().child(notice),
            Some(
                button("save-speaker-track", tr("Save copy"))
                    .on_click(cx.listener(|v, _, _, cx| v.save_speaker_copy(cx))),
            ),
        )
    }
    fn current(&self, view: &Desktop) -> bool {
        view.copy_ready()
            && view.active == Some(self.campaign)
            && view
                .library()
                .is_some_and(|l| l.folder == self.library.folder)
            && view
                .exportable_speakers()
                .is_some_and(|p| p.session == self.session && p.speakers.contains(&self.track))
    }
}

impl Desktop {
    pub(super) fn load_speakers(&self, cx: &Context<Self>) {
        let Some(p) = self.playback.as_ref().filter(|p| p.separated) else {
            return;
        };
        let path = p.path.clone();
        let token = Arc::clone(&p.wave.cancel);
        let job = self
            .runtime
            .spawn_blocking(move || media::speakers::list(&path));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(tracks)) = job.await else {
                return;
            };
            if tracks.is_empty() {
                return;
            }
            let _ = this.update(cx, |v, cx| {
                if let Some(p) = &mut v.playback
                    && Arc::ptr_eq(&token, &p.wave.cancel)
                {
                    p.speakers.choices = tracks.into_iter().map(Arc::new).collect();
                    v.refresh_audio_picker(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn exportable_speakers(&self) -> Option<&Playback> {
        let session = self.session?;
        let p = self.playback.as_ref()?;
        if p.session != session
            || p.speakers.choices.is_empty()
            || p.path.parent()? != archive::package(&self.library()?.folder, session)
        {
            return None;
        }
        Some(p)
    }

    pub(super) fn listen_choices(&self) -> Vec<pickers::Choice> {
        let Some(p) = &self.playback else {
            return Vec::new();
        };
        let mut choices = Vec::new();
        for item in std::iter::once(None).chain(p.speakers.choices.iter().map(Some)) {
            let label = item.map_or_else(|| tr("All tracks").to_owned(), |t| p.speakers.name(t));
            let current = p.speakers.selected.as_ref() == item;
            let selected = item.map(Arc::clone);
            let token = Arc::clone(&p.wave.cancel);
            choices.push(
                pickers::Choice::new(label, move |v, _, cx| {
                    if v.playback.as_ref().is_none_or(|now| {
                        !Arc::ptr_eq(&now.wave.cancel, &token) || now.speakers.selected == selected
                    }) {
                        return;
                    }
                    let resume = v.player.is_some();
                    v.pause_playback();
                    if let Some(p) = &mut v.playback {
                        p.speakers.selected = selected;
                    }
                    if resume {
                        v.toggle_playback(cx);
                    }
                    cx.notify();
                })
                .current(current),
            );
        }
        choices
    }

    pub(super) fn speaker_file_choices(&self) -> Vec<pickers::Choice> {
        let Some(p) = self.exportable_speakers() else {
            return Vec::new();
        };
        p.speakers
            .choices
            .iter()
            .map(|track| {
                let name = p.speakers.name(track);
                let track = Arc::clone(track);
                pickers::Choice::new(name.clone(), move |v, _, cx| {
                    if !v.copy_ready() {
                        v.inform(
                            tr("Finish recording and saving before exporting audio."),
                            cx,
                        );
                        return;
                    }
                    let (Some(current), Some(campaign), Some(library)) =
                        (v.exportable_speakers(), v.active, v.library())
                    else {
                        return;
                    };
                    if !current.speakers.contains(&track) {
                        return;
                    }
                    let session = current.session;
                    v.dialog = Some(Dialog::SpeakerCopy(Arc::new(Copy {
                        campaign,
                        session,
                        library,
                        track,
                        name,
                    })));
                    cx.notify();
                })
            })
            .collect()
    }

    fn save_speaker_copy(&self, cx: &Context<Self>) {
        let Some(Dialog::SpeakerCopy(copy)) = &self.dialog else {
            return;
        };
        let copy = Arc::clone(copy);
        let prompt = cx.prompt_for_new_path(&self.settings.root, Some("Speaker.wav"));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = prompt.await else { return };
            let Ok(Some(runtime)) = this.update(cx, |v, cx| {
                if !matches!(&v.dialog, Some(Dialog::SpeakerCopy(existing)) if Arc::ptr_eq(existing,&copy)) {
                    return None;
                }
                v.dialog = None;
                if !copy.current(v) {
                    v.inform(tr("The speaker track changed. Select the recording again."), cx);
                    return None;
                }
                v.inform(tr("Exporting…"),cx);
                Some(v.runtime.clone())
            }) else { return };
            let result = runtime
                .spawn_blocking(move || {
                    copy.track.save(&copy.library, copy.session, &path).map_err(|e| e.to_string())
                })
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r);
            let _ = this.update(cx, |v, cx| match result {
                Ok(()) => v.inform(tr("Export finished"),cx),
                Err(error) => {
                    v.error = Some(i18n::diagnostic(&error));
                    cx.notify();
                }
            });
        }).detach();
    }
}
