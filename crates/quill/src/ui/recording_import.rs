//! Pick, audition and map local recordings before creating a historical session.
use super::*;
use crate::identity::Reviewed;
use jiff::{Timestamp, ZonedDateTime, civil::DateTime, tz::TimeZone};
use media::import::{self, Alignment, Assignment, Plan, Progress, Track};
use std::sync::atomic::{AtomicBool, Ordering};

const DATE: &str = "%Y-%m-%d %H:%M";
const START: &str = "Enter a whole number of seconds from 0 to 86400.";

#[derive(Clone, Copy)]
pub(super) enum Source {
    Files,
    Craig,
    Stored(Uuid),
}

struct Row {
    track: Track,
    assignment: Assignment,
    remember: bool,
    guest: Field,
    offset: Field,
}

impl Row {
    fn assign(&mut self, next: Assignment) {
        self.remember = false;
        self.assignment = next;
    }

    fn account(&self, campaign: &Campaign, settings: &Settings) -> Option<&str> {
        self.track
            .craig
            .as_ref()?
            .binding(&self.assignment, campaign, settings)
    }
}

pub(super) struct Draft {
    id: Uuid,
    campaign: Campaign,
    name: Field,
    date: Field,
    stored: Option<(Uuid, f64)>,
    rows: Vec<Row>,
    at: Field,
    preview: Option<(Uuid, Option<usize>)>,
    levels: Option<(Alignment, Option<usize>, import::Peaks)>,
    stop: Arc<AtomicBool>,
    player: Option<(media::Player, tempfile::TempDir)>,
    running: Option<Arc<Progress>>,
}

impl Drop for Draft {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(job) = &self.running {
            job.cancelled.store(true, Ordering::Relaxed);
        }
    }
}

fn peak_label(peak: Option<i32>, clips: bool) -> Div {
    let title = match peak {
        None => tr("Outside preview window").to_owned(),
        Some(0) => tr("Silent preview").to_owned(),
        Some(level) => {
            let db = 20. * (f64::from(level) / f64::from(i16::MAX)).log10();
            let title = if clips {
                tr("Mix clips")
            } else if level >= i32::from(i16::MAX) {
                tr("Full scale")
            } else {
                tr("Preview peak")
            };
            format!("{title} · {db:.1} dBFS")
        }
    };
    label(title).when(peak.is_some_and(|p| p >= i32::from(i16::MAX)), |el| {
        el.text_color(color(ACCENT))
    })
}

fn precise_start(time: &ZonedDateTime) -> String {
    time.strftime("%Y-%m-%d %H:%M:%S%.3f %:z").to_string()
}

fn local_start(value: &str) -> Option<f64> {
    let value = value.trim();
    // A Craig instant can be in either occurrence of a repeated local hour.
    // Keep its offset visible, and never guess when it is removed.
    let millis = if let Ok(instant) = Timestamp::strptime("%Y-%m-%d %H:%M:%S%.f %:z", value) {
        // Jiff accepts timezone offsets up to 25:59. Preserve the input
        // contract for civil clock offsets from recording providers.
        let offset = value.rsplit_once(' ')?.1;
        if offset.get(1..3)?.parse::<u8>().ok()? > 23 {
            return None;
        }
        instant.as_millisecond()
    } else {
        let local = DateTime::strptime(DATE, value)
            .or_else(|_| DateTime::strptime("%Y-%m-%d %H:%M:%S%.f", value))
            .ok()?;
        TimeZone::system()
            .to_ambiguous_timestamp(local)
            .unambiguous()
            .ok()?
            .as_millisecond()
    };
    Some((millis - 978_307_200_000) as f64 / 1000.)
}

impl Draft {
    fn new(
        id: Uuid,
        campaign: Campaign,
        tracks: Vec<Track>,
        source: Source,
        cx: &mut Context<Desktop>,
    ) -> Self {
        let stored = match source {
            Source::Stored(session) => tracks
                .first()
                .and_then(Track::stored_start)
                .map(|start| (session, start)),
            _ => None,
        };
        let start = tracks
            .first()
            .and_then(|track| track.craig.as_ref())
            .and_then(import::craig::Hint::start)
            .as_ref()
            .map(precise_start)
            .unwrap_or_else(|| ZonedDateTime::now().strftime(DATE).to_string());
        Self {
            id,
            campaign,
            stored,
            name: field("", cx),
            date: field(start, cx),
            rows: tracks
                .into_iter()
                .enumerate()
                .map(|(i, track)| Row {
                    offset: field(track.offset_ms.to_string(), cx),
                    guest: field(track.guest_hint().unwrap_or_default(), cx),
                    remember: false,
                    assignment: if i == 0 && matches!(source, Source::Files) {
                        Assignment::Mix
                    } else {
                        Assignment::Skip
                    },
                    track,
                })
                .collect(),
            at: field("0", cx),
            preview: None,
            levels: None,
            stop: Arc::default(),
            player: None,
            running: None,
        }
    }

    fn stop_preview(&mut self) {
        self.preview = None;
        self.player = None;
        self.stop.store(true, Ordering::Relaxed);
    }

    fn alignment(&self, solo: Option<usize>, cx: &Context<Desktop>) -> io::Result<Alignment> {
        let start = self
            .at
            .read(cx)
            .as_str()
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|t| *t <= 86_400)
            .ok_or_else(|| io::Error::other(tr(START)))?;
        if let Some(index) = solo {
            return Ok(Alignment {
                start,
                lanes: vec![(index, 0)],
            });
        }
        let lanes = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.assignment != Assignment::Skip)
            .map(|(index, row)| Ok((index, import::offset_ms(row.offset.read(cx).as_str())?)))
            .collect::<io::Result<Vec<_>>>()?;
        if lanes.is_empty() {
            return Err(io::Error::other(tr(
                "Choose one shared mix or assign each included track to a different campaign speaker.",
            )));
        }
        Ok(Alignment { start, lanes })
    }

    fn plan(
        &self,
        settings: &Settings,
        cx: &Context<Desktop>,
    ) -> io::Result<(Plan, Option<Reviewed>)> {
        let plan = Plan {
            campaign: self.campaign.clone(),
            name: self.name.read(cx).as_str().trim().to_owned(),
            start: self
                .stored
                .map(|(_, start)| start)
                .or_else(|| local_start(self.date.read(cx).as_str()))
                .ok_or_else(|| {
                    io::Error::other(tr(
                        "Enter an unambiguous local date and time in YYYY-MM-DD HH:MM format.",
                    ))
                })?,
            tracks: self
                .rows
                .iter()
                .filter(|r| r.assignment != Assignment::Skip)
                .map(|row| {
                    let mut track = row.track.clone();
                    track.offset_ms = import::offset_ms(row.offset.read(cx).as_str())?;
                    let assignment = match &row.assignment {
                        Assignment::Guest(_) => {
                            Assignment::Guest(row.guest.read(cx).as_str().trim().to_owned())
                        }
                        other => other.clone(),
                    };
                    Ok((track, assignment))
                })
                .collect::<io::Result<_>>()?,
        };
        plan.validate(settings)?;
        let mut additions = Vec::new();
        for row in self.rows.iter().filter(|r| r.remember) {
            let id = row.account(&self.campaign, settings).ok_or_else(|| {
                io::Error::other(tr(
                    "The recording or campaign changed. Choose the files again.",
                ))
            })?;
            additions.push((row.assignment.label().to_owned(), id.to_owned()));
        }
        Ok((
            plan,
            Reviewed::prepare(&self.campaign, settings, additions)?,
        ))
    }
}

impl Desktop {
    fn import_dialog(&mut self) -> Option<&mut Dialog> {
        match self.dialog.as_mut()? {
            Dialog::Shortcuts(guide) => guide.parent.as_deref_mut(),
            other => Some(other),
        }
    }

    fn replace_import_dialog(&mut self, next: Option<Dialog>) {
        if let Some(Dialog::Shortcuts(guide)) = &mut self.dialog {
            guide.parent = next.map(Box::new);
        } else {
            self.dialog = next;
        }
    }

    pub(super) fn inspect_recording(&mut self, source: Source, cx: &mut Context<Self>) {
        self.menu = None;
        let Some(campaign) = self.current_campaign().cloned() else {
            self.inform(tr("Create or choose a campaign first."), cx);
            return;
        };
        if self.live.is_some()
            || !self.feeds_idle()
            || self.merging
            || self.importing_zip
            || self.rewhispering.is_some()
            || self.emptying_bin
            || self.archive_load.is_some()
        {
            self.inform(
                tr("Finish recording and saving before importing audio."),
                cx,
            );
            return;
        }
        let stored = if let Source::Stored(session) = source {
            let (Some(library), Some(p)) = (
                self.library(),
                self.exportable_speakers().filter(|p| p.session == session),
            ) else {
                return;
            };
            Some((library, session, p.speakers.choices.clone()))
        } else {
            None
        };
        let craig = matches!(source, Source::Craig);
        let prompt = stored.is_none().then(|| {
            cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: !craig,
                prompt: Some(
                    if craig {
                        tr("Import Craig ZIP…")
                    } else {
                        tr("Import recording")
                    }
                    .into(),
                ),
            })
        });
        self.pause_playback();
        let runtime = self.runtime.clone();
        let id = Uuid::new_v4();
        self.dialog = Some(Dialog::InspectRecording(id));
        self.error = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = if let Some((library, session, tracks)) = stored {
                runtime.spawn_blocking(move || import::stored_tracks(&library, session, &tracks).map_err(|e|e.to_string()))
                .await.map_err(|e|e.to_string()).and_then(|r|r).map(Some)
            } else { match prompt.expect("file picker")
                .await
                .map_err(|e| e.to_string())
                .and_then(|p| p.map_err(|e| e.to_string()))
            {
                Ok(Some(paths)) if !paths.is_empty() => runtime
                    .spawn_blocking(move || {
                        if craig {
                            import::craig::inspect(&paths[0])
                        } else {
                            import::inspect(&paths)
                        }
                        .map_err(|e| e.to_string())
                    })
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r)
                    .map(Some),
                Ok(_) => Ok(None),
                Err(error) => Err(error),
            }};
            let _ = this.update(cx, |v, cx| {
                if !matches!(v.import_dialog(),Some(Dialog::InspectRecording(token)) if *token==id)
                {
                    return;
                }
                let next = match result {
                    Ok(Some(tracks)) if v.current_campaign() == Some(&campaign)
                        && !matches!(source, Source::Stored(session) if v.session != Some(session)) => Some(
                        Dialog::ImportRecording(Box::new(Draft::new(id, campaign, tracks, source, cx))),
                    ),
                    Err(error) => {
                        v.error = Some(error);
                        None
                    }
                    _ => None,
                };
                v.replace_import_dialog(next);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn track_choices(&self, index: usize) -> Vec<pickers::Choice> {
        let Some(Dialog::ImportRecording(draft)) = &self.dialog else {
            return Vec::new();
        };
        let Some(row) = draft.rows.get(index) else {
            return Vec::new();
        };
        let id = draft.id;
        [
            Assignment::Skip,
            Assignment::Mix,
            Assignment::Guest(String::new()),
        ]
        .into_iter()
        .filter(|assignment| draft.stored.is_none() || *assignment != Assignment::Mix)
        .chain(
            draft
                .campaign
                .channel_members
                .iter()
                .filter(|name| {
                    !self
                        .settings
                        .ignored
                        .iter()
                        .any(|s| crate::identity::key(s) == crate::identity::key(name))
                })
                .cloned()
                .map(Assignment::Speaker),
        )
        .map(|assignment| {
            let current = assignment == row.assignment;
            pickers::Choice::new(assignment.label().to_owned(), move |v, _, cx| {
                if let Some(Dialog::ImportRecording(draft)) = &mut v.dialog
                    && draft.id == id
                    && draft.running.is_none()
                {
                    draft.rows[index].assign(assignment);
                    cx.notify();
                }
            })
            .current(current)
        })
        .collect()
    }

    fn listen_to_import(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        let Some(Dialog::ImportRecording(draft)) = &mut self.dialog else {
            return;
        };
        let was_playing = draft.preview.is_some_and(|(_, i)| i == index);
        draft.stop_preview();
        if was_playing || draft.running.is_some() {
            cx.notify();
            return;
        }
        let alignment = match draft.alignment(index, cx) {
            Ok(a) => a,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        self.error = None;
        let token = (Uuid::new_v4(), index);
        draft.preview = Some(token);
        draft.levels = None;
        draft.stop = Arc::default();
        let stop = Arc::clone(&draft.stop);
        let tracks = draft
            .rows
            .iter()
            .map(|r| r.track.clone())
            .collect::<Vec<_>>();
        let selected = alignment.clone();
        let job = self
            .runtime
            .spawn_blocking(move || selected.preview(&tracks, &stop).map_err(|e| e.to_string()));
        cx.notify();
        cx.spawn(async move |this, cx| {
            let preview = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |v, cx| {
                let visible = matches!(v.dialog, Some(Dialog::ImportRecording(_)));
                let output = v.audio_settings().output_device.clone();
                let Some(Dialog::ImportRecording(draft)) = v.import_dialog() else {
                    return;
                };
                if draft.preview != Some(token) {
                    return;
                }
                if !visible || draft.alignment(index, cx).as_ref().ok() != Some(&alignment) {
                    draft.stop_preview();
                    cx.notify();
                    return;
                }
                match preview.and_then(|preview| {
                    let import::Preview { dir, path, peaks } = preview;
                    draft.levels = Some((alignment.clone(), index, peaks));
                    media::play(
                        &path,
                        0.,
                        output.as_deref(),
                        Default::default(),
                        Default::default(),
                        None,
                    )
                    .map(|p| (p, dir))
                    .map_err(|e| e.to_string())
                }) {
                    Ok(player) => draft.player = Some(player),
                    Err(error) => {
                        draft.preview = None;
                        v.error = Some(error);
                    }
                }
                cx.notify();
            });
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                if !this
                    .update(cx, |v, cx| {
                        let Some(Dialog::ImportRecording(draft)) = v.import_dialog() else {
                            return false;
                        };
                        if draft.preview != Some(token) {
                            return false;
                        }
                        if draft.alignment(index, cx).as_ref().ok() != Some(&alignment) {
                            draft.stop_preview();
                            cx.notify();
                            return false;
                        }
                        let Some((player, _)) = &mut draft.player else {
                            return false;
                        };
                        let result = player.finished();
                        if matches!(result, Ok(false)) {
                            return true;
                        }
                        draft.player = None;
                        draft.preview = None;
                        if let Err(error) = result {
                            v.error = Some(error.to_string());
                        }
                        cx.notify();
                        false
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
    }

    fn import_recording(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::ImportRecording(draft)) = &self.dialog else {
            return;
        };
        if draft.running.is_some()
            || self.importing_zip
            || self.live.is_some()
            || self.current_campaign() != Some(&draft.campaign)
            || draft
                .stored
                .is_some_and(|(session, _)| self.session != Some(session))
        {
            return;
        }
        let settings = self.job_settings();
        let (plan, reviewed) = match draft.plan(&settings, cx) {
            Ok(plan) => plan,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
        };
        let Some(Dialog::ImportRecording(draft)) = &mut self.dialog else {
            return;
        };
        let id = draft.id;
        let campaign = plan.campaign.id;
        let progress = Arc::new(Progress::default());
        draft.running = Some(Arc::clone(&progress));
        draft.stop_preview();
        self.importing_zip = true;
        self.error = None;
        self.status = tr("Importing recording…").into();
        cx.notify();
        let job = self.runtime.spawn_blocking(move || {
            import::run(&plan, &settings, &progress).map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            while !job.is_finished() {
                cx.background_executor()
                    .timer(Duration::from_millis(400))
                    .await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |v, cx| {
                v.importing_zip = false;
                v.status = "Ready".into();
                let visible =
                    matches!(v.import_dialog(),Some(Dialog::ImportRecording(draft)) if draft.id==id);
                match result {
                    Ok(session) => {
                        let saved = reviewed.is_none_or(|changes| {
                            if visible
                                && let Some(next) = changes.updated(v.current_campaign(), &v.settings)
                                && next.save().is_ok()
                            {
                                v.settings.speaker_bindings = next.speaker_bindings;
                                return true;
                            }
                            false
                        });
                        if visible {
                            v.replace_import_dialog(None);
                        }
                        if v.active == Some(campaign) {
                            if visible {
                                v.set_search("", cx);
                                v.pick_session(Some(session), cx);
                            }
                            v.load_archive(cx);
                        }
                        v.inform(if saved {
                            tr("Recording imported into a new session.")
                        } else {
                            tr("Recording imported. Discord IDs were not saved. Check the aliases in Campaign Settings.")
                        }, cx);
                    }
                    Err(error) if visible => {
                        if let Some(Dialog::ImportRecording(draft)) = v.import_dialog() {
                            draft.running = None;
                        }
                        v.error = Some(error);
                    }
                    _ => (),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn recording_import_dialog(
        &self,
        draft: &Draft,
        cx: &Context<Self>,
    ) -> (String, Div, Option<Stateful<Div>>) {
        let title = format!(
            "{} · {}",
            if draft.stored.is_some() {
                tr("Transcribe speaker tracks…")
            } else {
                tr("Import recording")
            },
            draft.campaign.name
        );
        if let Some(job) = &draft.running {
            return (
                title,
                div().child(format!(
                    "{}   {}",
                    tr("Importing recording…"),
                    playback::clock(job.seconds.load(Ordering::Relaxed) as f64)
                )),
                None,
            );
        }
        let fields = div()
            .flex()
            .gap_2()
            .child(div().flex_1().child(label(tr("Session name"))).child(input(
                "recording-name",
                &draft.name,
                tr("Session name"),
            )))
            .child(if let Some((_, start)) = draft.stored {
                div()
                    .flex_1()
                    .child(label(tr("Local start · YYYY-MM-DD HH:MM")))
                    .child(div().child(format!("{} {}", store::day(start), store::clock(start))))
            } else {
                div()
                    .flex_1()
                    .child(label(tr("Local start · YYYY-MM-DD HH:MM")))
                    .child(input(
                        "recording-date",
                        &draft.date,
                        tr("Local start · YYYY-MM-DD HH:MM"),
                    ))
            });
        let consent = tr(
            "Only import recordings you have permission to use. Linked campaigns may sync new sessions.",
        );
        let mapping = if draft.stored.is_some() {
            tr(
                "Assign a different speaker or guest to each included track. A new session will contain the full selected tracks, including binned speech. The original stays unchanged.",
            )
        } else {
            tr(
                "Choose one shared mix or assign each included track to a different campaign speaker.",
            )
        };
        let suppress_mix = self.settings.skip_unidentified
            && !self.settings.ignored.is_empty()
            && draft
                .rows
                .iter()
                .any(|row| row.assignment == Assignment::Mix);
        let levels = draft.levels.as_ref().filter(|(selection, index, _)| {
            draft.alignment(*index, cx).as_ref().ok() == Some(selection)
        });
        let form = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(label(consent).whitespace_normal())
            .child(fields)
            .child(label(mapping).whitespace_normal())
            .when(draft.stored.is_none(), |el| {
                el.child(
                    label(tr(
                        "Positive offsets delay audio. Negative offsets trim the start.",
                    ))
                    .whitespace_normal(),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(label(tr("Preview from (s)")))
                    .child(
                        div()
                            .w(px(90.))
                            .child(input("alignment-preview-time", &draft.at, "0")),
                    )
                    .child(
                        button(
                            "alignment-preview",
                            if draft.preview.is_some_and(|(_, i)| i.is_none()) {
                                tr("Stop")
                            } else {
                                tr("Preview aligned mix · 10 s")
                            },
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.listen_to_import(None, cx))),
                    )
                    .when_some(levels.filter(|(_, index, _)| index.is_none()), |el, (_, _, peaks)| {
                        el.child(peak_label(Some(peaks.mix), peaks.clips))
                    }),
            )
            .when(suppress_mix, |form| {
                form.child(
                    label(tr(
                        "Your ignore settings keep the shared mix as audio only.",
                    ))
                    .whitespace_normal()
                    .text_color(color(ACCENT)),
                )
            })
            .children(draft.rows.iter().enumerate().map(|(i, row)| {
                let listening = draft.preview.is_some_and(|(_, index)| index == Some(i));
                let title = if listening {
                    tr("Stop")
                } else {
                    tr("Preview 10 s")
                };
                let control = button(("listen-track", i), title)
                    .aria_label(format!("{} · {}", title, row.track.description))
                    .on_click(cx.listener(move |v, _, _, cx| v.listen_to_import(Some(i), cx)));
                let assign = self.picker(
                    Menu::ImportTrack(i),
                    picker_button(("map-track", i), row.assignment.label().to_owned())
                        .aria_label(format!(
                            "{} · {}",
                            row.track.description,
                            row.assignment.label()
                        ))
                        .max_w(px(240.)),
                    cx,
                );
                let controls = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(control)
                    .when_some(levels.and_then(|(_, _, peaks)| peaks.tracks.get(&i)), |el, peak| el.child(peak_label(*peak, false)))
                    .child(assign)
                    .when_some(
                        row.track
                            .craig
                            .as_ref()
                            .and_then(|hint| hint.suggestion(&draft.campaign, &self.settings))
                            .filter(|_| row.assignment == Assignment::Skip)
                            .map(str::to_owned),
                        |el, name| {
                            let id = draft.id;
                            el.child(
                                button(
                                    ("suggested-speaker", i),
                                    format!("{} · {name}", tr("Use match")),
                                )
                                .on_click(cx.listener(
                                    move |v, _, _, cx| {
                                        if let Some(Dialog::ImportRecording(draft)) = &mut v.dialog
                                            && draft.id == id
                                            && draft.running.is_none()
                                        {
                                            draft.rows[i].assign(Assignment::Speaker(name.clone()));
                                            cx.notify();
                                        }
                                    },
                                )),
                            )
                        },
                    )
                    .when_some(row.account(&draft.campaign, &self.settings), |el, account| {
                        let id = draft.id;
                        let title = tr("Remember Discord ID on this device");
                        let speaker = row.assignment.label().to_owned();
                        el.child(
                            button(("remember-discord", i), title)
                                .role(Role::CheckBox)
                                .aria_toggled(row.remember.into())
                                .aria_label(format!("{title} · {speaker} · {account}"))
                                .when(row.remember, |b| b.bg(color(SELECTED)).child(glyph("check.svg", 14., ACCENT)))
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if let Some(Dialog::ImportRecording(draft)) = &mut v.dialog
                                        && draft.id == id
                                        && draft.running.is_none()
                                        && let Some(r) = draft.rows.get_mut(i)
                                        && matches!(&r.assignment, Assignment::Speaker(n) if *n == speaker)
                                        && r.account(&draft.campaign,&v.settings).is_some()
                                    {
                                        r.remember = !r.remember;
                                        cx.notify();
                                    }
                                }))
                        )
                    })
                    .when(matches!(row.assignment, Assignment::Guest(_)), |el| {
                        el.child(div().w(px(154.)).child(input(
                            ("guest-name", i),
                            &row.guest,
                            tr("Guest name"),
                        )))
                    })
                    .when(
                        draft.stored.is_none() && row.assignment != Assignment::Skip,
                        |el| {
                            el.child(label(tr("Offset (ms)"))).child(
                                div().w(px(112.)).child(input(
                                    ("track-offset", i),
                                    &row.offset,
                                    tr("Offset (ms)"),
                                )),
                            )
                        },
                    );
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .border_t_1()
                    .border_color(color(BORDER))
                    .pt_2()
                    .child(
                        div()
                            .whitespace_normal()
                            .text_size(ui_px(13.))
                            .child(row.track.description.clone()),
                    )
                    .child(controls)
            }));
        (
            title,
            form,
            Some(
                button("confirm-import-recording", tr("Import recording"))
                    .on_click(cx.listener(|v, _, _, cx| v.import_recording(cx))),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn provider_clock_preserves_subminute_offsets_and_repeated_local_hours() {
        for (iso, expected) in [
            ("2001-01-01T00:00:42.375Z", 42.375),
            ("2000-12-31T18:59:59.875-05:00", -0.125),
            ("2001-01-01T05:30:12.250+05:30", 12.25),
        ] {
            let local = iso
                .parse::<jiff::Timestamp>()
                .expect("provider instant")
                .to_zoned_datetime(jiff::tz::TimeZone::system());
            assert_eq!(local_start(&precise_start(&local)), Some(expected));
        }
        let early = local_start("2025-11-02 01:30:15.125 -04:00").expect("early");
        let late = local_start("2025-11-02 01:30:15.125 -05:00").expect("late");
        assert_eq!(late - early, 3600.);
        assert!(local_start("2025-11-02 01:30:15.125 -25:00").is_none());
    }

    #[test]
    fn local_dates_use_the_archive_epoch_and_reject_bad_input() {
        let start = local_start("2023-05-08 18:15").expect("ordinary local time");
        assert_eq!(store::clock(start), "18:15:00");
        assert_eq!(local_start("2023-05-08 18:15:23.125"), Some(start + 23.125));
        assert_eq!(store::day(start).to_string(), "2023-05-08");
        assert!(local_start("2023-02-29 25:00").is_none());
    }
}
