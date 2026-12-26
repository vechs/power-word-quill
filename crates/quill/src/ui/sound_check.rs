//! Passive setup checks and an explicitly requested disposable microphone test.
//! During a session this panel reads the recorder's meters only.
mod comparison;
mod live;
use super::*;
use crate::media::sound_check::{self as audio, Audition, Meters, Progress};

#[derive(Clone, Copy, Default, PartialEq)]
enum Playback {
    #[default]
    Original,
    Configured,
    Trial,
}

struct Checks {
    model: bool,
    backends: Vec<&'static str>,
    capacity: Option<(u64, u64, u64)>,
    registered: Option<bool>,
}

#[derive(Default)]
pub(super) struct Panel {
    id: Uuid,
    campaign: Option<Uuid>,
    recording: Option<Uuid>,
    checks: Option<Checks>,
    meters: Arc<Meters>,
    array: Option<Arc<audio::ArrayPeaks>>,
    levels: [Option<f32>; 2],
    live: live::Readings,
    rings: Option<(String, bool)>,
    testing: Option<Arc<Progress>>,
    sample: Option<Audition>,
    playing: Playback,
    comparison: Option<comparison::Trial>,
    voiced: [bool; 2],
    player: Option<media::Player>,
}

impl Panel {
    fn discard_sample(&mut self) {
        if let Some(test) = self.testing.take() {
            test.cancel();
        }
        self.player = None;
        self.sample = None;
        self.comparison = None;
        self.levels = [None; 2];
    }

    fn finish_test(&mut self, test: &Arc<Progress>, active: Option<Uuid>, recording: bool) -> bool {
        self.testing
            .take_if(|pending| Arc::ptr_eq(pending, test))
            .is_some()
            && !test.cancelled()
            && self.campaign == active
            && self.recording.is_none()
            && !recording
    }
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.discard_sample();
    }
}

fn panel(dialog: &mut Option<Dialog>, id: Uuid) -> Option<&mut Panel> {
    let dialog = match dialog.as_mut() {
        Some(Dialog::Shortcuts(guide)) => guide.parent.as_deref_mut(),
        other => other,
    };
    match dialog {
        Some(Dialog::SoundCheck(p)) if p.id == id => Some(p),
        _ => None,
    }
}

impl Desktop {
    pub(super) fn show_sound_check(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        let id = Uuid::new_v4();
        let meters = self.live.as_ref().map_or_else(
            || Arc::new(Meters::default()),
            |live| Arc::clone(&live.control.meters),
        );
        // Exclude peaks from before the panel opened.
        meters.read();
        meters.read_gate();
        let mut state = Panel::default();
        state.id = id;
        state.campaign = self.active;
        state.recording = self.live.as_ref().map(|l| l.id);
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.table_input.is_some())
        {
            state.array = Some(meters.watch_array());
        }
        state.meters = meters;
        self.dialog = Some(Dialog::SoundCheck(Box::new(state)));
        if self.live.is_none() {
            #[cfg(target_os = "macos")]
            self.recheck_permissions(cx);
            let model = self.audio_settings().model.clone();
            let preset = self.audio_settings().model_preset.clone();
            let backend = self.audio_settings().acceleration.clone();
            let folder = self.library().map(|l| l.folder);
            let root = self.settings.root.clone();
            let deferred =
                self.audio_settings().transcription_mode == store::TranscriptionMode::Deferred;
            let job = self.runtime.spawn_blocking(move || Checks {
                model: audio::model_present(&model, preset.as_deref()),
                backends: audio::backends(&backend),
                capacity: audio::capacity(folder.as_deref().unwrap_or(&root), deferred),
                registered: folder.as_deref().and_then(|dir| {
                    foundry::Registration::load(dir)
                        .ok()
                        .map(|r| r.registered())
                }),
            });
            cx.spawn(async move |this, cx| {
                let result = job.await;
                let _ = this.update(cx, |v, cx| {
                    if let Some(p) = panel(&mut v.dialog, id) {
                        match result {
                            Ok(checks) => p.checks = Some(checks),
                            Err(_) => v.error = Some(tr("Unavailable").into()),
                        }
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(120))
                    .await;
                if !this
                    .update(cx, |v, cx| {
                        let current = matches!(v.capture, CaptureState::Sharing(_)).then(|| {
                            let roster = v
                                .current_campaign()
                                .map_or(&[][..], |c| c.channel_members.as_slice());
                            rings(v.activity.lock().ok().as_deref(), roster)
                        });
                        let Some(p) = panel(&mut v.dialog, id) else {
                            return false;
                        };
                        if p.campaign != v.active || p.recording != v.live.as_ref().map(|l| l.id) {
                            // The silent preview can auto-select another campaign even
                            // while the keyboard guide temporarily covers this panel.
                            p.discard_sample();
                            if matches!(v.dialog, Some(Dialog::SoundCheck(_))) {
                                v.show_sound_check(cx);
                                return false;
                            }
                            return true;
                        }
                        let mut levels = p.meters.read();
                        let mut voiced = p.meters.read_gate();
                        let raw = p.array.as_ref().map(|m| m.read());
                        let changed = if let Some(live) = &v.live {
                            if live.control.paused {
                                levels = [None; 2];
                                voiced = [false; 2];
                                p.live = Default::default();
                                false
                            } else {
                                let changed = p.live.observe(levels, Instant::now());
                                raw.is_some_and(|peaks| p.live.observe_array(peaks)) || changed
                            }
                        } else {
                            false
                        };
                        let changed = changed
                            || levels != p.levels
                            || current != p.rings
                            || voiced != p.voiced;
                        p.voiced = voiced;
                        p.rings = current;
                        p.levels = levels;
                        if let Some(player) = &mut p.player {
                            match player.finished() {
                                Ok(false) => {}
                                status => {
                                    p.player = None;
                                    if status.is_err() {
                                        v.error = Some(playback_error());
                                    }
                                    cx.notify();
                                }
                            }
                        }
                        if changed || p.testing.is_some() {
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn microphone_sample(&mut self, cx: &mut Context<Self>) {
        if self.live.is_some() {
            return;
        }
        #[cfg(target_os = "macos")]
        if !self.permissions.allows_microphone() {
            self.recheck_permissions(cx);
            return;
        }
        let device = self.audio_settings().input_device.clone();
        let filters = self.audio_settings().processing.microphone;
        let Some(Dialog::SoundCheck(p)) = &mut self.dialog else {
            return;
        };
        if p.testing.is_some() || p.recording.is_some() || p.campaign != self.active {
            return;
        }
        let id = p.id;
        p.discard_sample();
        let test = Arc::new(Progress::default());
        let worker = Arc::clone(&test);
        p.testing = Some(Arc::clone(&test));

        let meters = Arc::clone(&p.meters);
        self.pause_playback();
        self.error = None;
        let job = self.runtime.spawn_blocking(move || {
            audio::test_microphone(device.as_deref(), &worker, &meters)
                .filter(|_| !worker.cancelled())
                .map(|s| s.audition(filters))
        });
        cx.spawn(async move |this, cx| {
            let sample = job.await.ok().flatten();
            let _ = this.update(cx, |v, cx| {
                if let Some(p) = panel(&mut v.dialog, id) {
                    if p.finish_test(&test, v.active, v.live.is_some()) {
                        p.sample = sample;
                        if p.sample.is_none() {
                            v.error = Some(tr("Microphone did not start. Check microphone access and the selected input.").into());
                        }
                    }
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }

    fn listen_sample(&mut self, source: Playback, cx: &mut Context<Self>) {
        let output = self.audio_settings().output_device.clone();
        let Some(Dialog::SoundCheck(p)) = &mut self.dialog else {
            return;
        };
        if (p.player.take().is_none() || source != p.playing)
            && let Some(sample) = (match source {
                Playback::Original => p.sample.as_ref().map(|test| &test.original),
                Playback::Configured => p.sample.as_ref().and_then(|test| test.filtered.as_ref()),
                Playback::Trial => p.comparison.as_ref().and_then(comparison::Trial::output),
            })
        {
            p.playing = source;
            match sample.play(output.as_deref()) {
                Ok(player) => p.player = Some(player),
                Err(_) => self.error = Some(playback_error()),
            }
        }
        cx.notify();
    }

    pub(super) fn sound_check_form(&self, p: &Panel, cx: &Context<Self>) -> Div {
        let mut form = div().flex().flex_col().gap_2();
        if p.campaign != self.active || p.recording != self.live.as_ref().map(|l| l.id) {
            return form.child(tr("Loading…"));
        }
        if let Some(live) = &self.live {
            if live.control.paused {
                return form.child(tr("Paused"));
            }
            form = form.child(p.live_meter(tr("Microphone"), 0));
            if p.array.is_some() {
                form = form.child(p.array_meters());
            }
            if !live.control.solo {
                form = form.child(p.live_meter("Discord", 1)).child(ring_status(p));
            }
            form = form.child(p.reset_peaks_button(cx));
            return form;
        }
        let input = self.audio_settings().input_device.as_ref().map_or_else(
            || tr("System default"),
            |id| {
                self.devices
                    .as_ref()
                    .and_then(|d| d.inputs.get(id))
                    .map_or_else(|| tr("Unavailable"), String::as_str)
            },
        );
        form = form.child(label(tr("Tell everyone before testing. The sample stays in memory until you close Sound Check.")).whitespace_normal());
        #[cfg(target_os = "macos")]
        let allowed = self.permissions.allows_microphone();
        #[cfg(not(target_os = "macos"))]
        let allowed = true;
        #[cfg(target_os = "macos")]
        let access = if allowed {
            tr("Access granted")
        } else if matches!(self.permissions, permissions::Access::Checking) {
            tr("Loading…")
        } else {
            tr("Unavailable")
        };
        #[cfg(not(target_os = "macos"))]
        let access = if p.sample.is_some() {
            tr("Access granted")
        } else {
            tr("Test to check access")
        };
        form = form.child(row(
            tr("Microphone input"),
            format!("{input} · {access}"),
            false,
        ));
        #[cfg(target_os = "macos")]
        {
            form = form.children(self.permission_notice(cx));
        }
        let test = div()
            .flex()
            .items_center()
            .flex_wrap()
            .gap_2()
            .when_some(p.testing.as_ref(), |d, test| {
                let progress = Arc::clone(test);
                let message = if test.cancelled() {
                    tr("Stopping…").to_owned()
                } else {
                    format!("{} · {:.1}/3 s", tr("Speak now…"), test.seconds())
                };
                d.child(label(message)).when(!test.cancelled(), |d| {
                    d.child(button("cancel-sample", tr("Cancel")).on_click(cx.listener(
                        move |_, _, _, cx| {
                            progress.cancel();
                            cx.notify();
                        },
                    )))
                })
            })
            .when(allowed && p.testing.is_none(), |d| {
                d.child(
                    button("sample-mic", tr("Test microphone · 3 s"))
                        .bg(color(ACCENT))
                        .text_color(color(BACKGROUND))
                        .on_click(cx.listener(|v, _, _, cx| v.microphone_sample(cx))),
                )
            })
            .when(p.sample.is_some(), |d| {
                d.child(
                    button(
                        "listen-sample",
                        if p.player.is_some() && p.playing == Playback::Original {
                            tr("Cancel")
                        } else {
                            tr("Listen to test")
                        },
                    )
                    .bg(color(BACKGROUND))
                    .on_click(cx.listener(|v, _, _, cx| v.listen_sample(Playback::Original, cx))),
                )
            });
        let filtered = p.sample.as_ref().and_then(|a| a.filtered.as_ref());
        let test = test.when(filtered.is_some(), |d| {
            d.child(
                button(
                    "listen-filtered",
                    if p.player.is_some() && p.playing == Playback::Configured {
                        tr("Cancel")
                    } else {
                        tr("Listen with filters")
                    },
                )
                .bg(color(BACKGROUND))
                .on_click(cx.listener(|v, _, _, cx| v.listen_sample(Playback::Configured, cx))),
            )
        });
        form = form.child(test).child(meter(
            tr("Microphone"),
            p.sample.as_ref().map(|s| s.original.peak).or(p.levels[0]),
        ));
        if let Some(audition) = &p.sample {
            let sample = &audition.original;
            if let Some(filtered) = filtered {
                form = form.child(meter(tr("Filtered"), Some(filtered.peak)));
            }
            form = form.child(row(
                tr("Voice detected"),
                format!("{:.2} s / 3 s", audition.voiced_seconds),
                false,
            ));
            if sample.peak == 0. {
                form = form.child(
                    label(tr("Silent sample. Check mute and the selected input."))
                        .whitespace_normal(),
                );
            } else if sample.peak >= 0.999 {
                form = form.child(
                    label(tr(
                        "Peak reached full scale. Lower the input level and test again.",
                    ))
                    .text_color(color(DANGER))
                    .whitespace_normal(),
                );
            }
            form = form.child(p.compare_controls(audition, cx));
        }
        if let CaptureState::Sharing(source) = self.capture {
            form = form
                .child(row(
                    "Discord",
                    crate::i18n::tr_format!("Sharing {}", [], tr(source.label())),
                    false,
                ))
                .child(ring_status(p))
                .child(meter("Discord", None));
        } else {
            form = form.child(row(
                "Discord",
                if self.sources.is_empty() {
                    tr("Discord capture unavailable")
                } else {
                    tr("Choose Capture to check speaker rings.")
                },
                false,
            ));
        }
        form = form.child(
            label(tr("Discord audio levels appear after Start transcript.")).whitespace_normal(),
        );
        if let Some(checks) = &p.checks {
            let model = if checks.model {
                self.audio_settings()
                    .model
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            } else {
                tr("Choose a Whisper model in Settings.").into()
            };
            let accelerator = if !cfg!(feature = "live-whisper") {
                tr("This build does not include the Whisper decoder.").into()
            } else if checks.backends.is_empty() {
                crate::i18n::tr_format!(
                    "{} unavailable. Select Auto or CPU in Settings.",
                    [],
                    self.audio_settings().acceleration
                )
            } else if self.audio_settings().acceleration == "Auto" {
                format!("Auto · {}", checks.backends.join(", "))
            } else {
                checks.backends.join(", ")
            };
            form = form.child(row("Whisper", model, !checks.model)).child(row(
                tr("Acceleration"),
                accelerator,
                checks.backends.is_empty(),
            ));
            let space = checks.capacity.map_or_else(
                || tr("Unavailable").to_string(),
                |(bytes, discord, solo)| {
                    crate::i18n::tr_format!(
                        "{} GiB free · Discord ≈ {} h · Mic ≈ {} h",
                        [],
                        format!("{:.1}", bytes as f64 / (1_u64 << 30) as f64),
                        format!("{:.1}", discord as f64 / 60.),
                        format!("{:.1}", solo as f64 / 60.)
                    )
                },
            );
            form = form.child(row(
                tr("Storage"),
                space,
                checks.capacity.is_none_or(|(_, minutes, _)| minutes <= 30),
            ));
            if let Some(campaign) = self.current_campaign() {
                let status = match checks.registered {
                    Some(true) => tr("Registered"),
                    Some(false) => tr("Not registered · Optional"),
                    None => tr("Unavailable"),
                };
                form = form.child(row(
                    tr("Foundry"),
                    format!("{} · {status}", campaign.name),
                    checks.registered.is_none(),
                ));
            } else {
                form = form.child(label(tr("Create or choose a campaign first.")));
            }
        } else {
            form = form.child(label(tr("Loading…")));
        }
        form.child(
            div()
                .flex()
                .gap_2()
                .flex_wrap()
                .when(allowed, |d| {
                    d.child(
                        button("check-again", tr("Recheck"))
                            .bg(color(BACKGROUND))
                            .on_click(cx.listener(|v, _, _, cx| v.show_sound_check(cx))),
                    )
                })
                .child(
                    button(
                        "sound-settings",
                        format!("{} → {}", tr("Settings"), tr("Audio")),
                    )
                    .bg(color(BACKGROUND))
                    .on_click(cx.listener(|v, _, _, cx| v.settings_at(SettingsPage::Audio, cx))),
                ),
        )
    }
}

fn ring_status(p: &Panel) -> Div {
    let (text, warning) = p
        .rings
        .clone()
        .unwrap_or_else(|| (tr("Loading…").into(), false));
    row(tr("Speaker rings"), text, warning)
}

fn rings(activity: Option<&Activity>, roster: &[String]) -> (String, bool) {
    let Some(activity) = activity.filter(|a| a.recent()) else {
        return (
            tr("No recent frames. Restore Discord or share again.").into(),
            true,
        );
    };
    // A frame from just before a campaign switch can still be fresh. Do
    // not surface a previous roster's label in the newly selected campaign.
    let active = activity
        .names
        .iter()
        .filter(|name| roster.is_empty() || roster.contains(name))
        .map(String::as_str)
        .collect::<Vec<_>>();
    if active.is_empty() {
        (
            tr("Keep names visible and ask someone to speak.").into(),
            false,
        )
    } else {
        (active.join(", "), false)
    }
}

fn playback_error() -> String {
    tr("Could not play audio. Reconnect the output or choose another in Settings.").into()
}

fn row(name: &'static str, text: impl Into<SharedString>, warning: bool) -> Div {
    div()
        .flex()
        .flex_none()
        .gap_2()
        .items_start()
        .child(label(name).w(px(145.)).flex_none().whitespace_normal())
        .child(
            label(text)
                .text_color(color(if warning { DANGER } else { TEXT }))
                .flex_1()
                .min_w_0()
                .whitespace_normal(),
        )
}

fn level_text(level: Option<f32>) -> String {
    match level.map(|p| 20. * p.log10()) {
        None => "—".into(),
        Some(db) if !db.is_finite() => "−∞ dBFS".into(),
        Some(db) => format!("{db:.1} dBFS"),
    }
}

fn meter(name: &'static str, level: Option<f32>) -> Div {
    let db = level.map(|p| 20. * p.log10());
    let text = level_text(level);
    div()
        .flex()
        .gap_2()
        .items_center()
        .flex_none()
        .child(label(name).w(px(110.)))
        .child(
            div()
                .flex_1()
                .bg(color(BACKGROUND))
                .rounded_md()
                .h(px(8.))
                .child(
                    div()
                        .h_full()
                        .rounded_md()
                        .w(gpui::relative(
                            (1. + db.unwrap_or(-60.) / 60.).clamp(0., 1.),
                        ))
                        .bg(color(if level.is_some_and(|p| p >= 0.999) {
                            DANGER
                        } else {
                            ACCENT
                        })),
                ),
        )
        .child(label(text).w(px(92.)).text_right())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_result_is_bound_to_one_live_request_campaign_and_idle_panel() {
        let mut panel = Panel::default();
        let campaign = Some(Uuid::new_v4());
        panel.campaign = campaign;
        let start = |p: &mut Panel| {
            let test = Arc::new(Progress::default());
            p.testing = Some(Arc::clone(&test));
            test
        };
        let cancelled = start(&mut panel);
        cancelled.cancel();
        assert!(!panel.finish_test(&cancelled, campaign, false));
        assert!(panel.testing.is_none());
        let stale = start(&mut panel);
        panel.discard_sample();
        assert!(stale.cancelled());
        let current = start(&mut panel);
        assert!(!panel.finish_test(&stale, campaign, false));
        assert!(panel.finish_test(&current, campaign, false));
        assert!(!panel.finish_test(&current, campaign, false));
        let changed = start(&mut panel);
        assert!(!panel.finish_test(&changed, None, false));
        let recording = start(&mut panel);
        assert!(!panel.finish_test(&recording, campaign, true));
    }

    #[test]
    fn closing_cancels_sample_and_reopen_rejects_previous_result() {
        let cancel = Arc::new(Progress::default());
        let mut old = Panel::default();
        old.id = Uuid::new_v4();
        old.testing = Some(Arc::clone(&cancel));
        let id = old.id;
        let mut dialog = Some(Dialog::SoundCheck(Box::new(old)));
        assert!(panel(&mut dialog, id).is_some());
        dialog = Some(Dialog::SoundCheck(Box::default()));
        assert!(cancel.cancelled());
        assert!(panel(&mut dialog, id).is_none());
    }

    #[test]
    fn only_recent_eligible_rings_are_displayed() {
        let mut activity = Activity {
            observed: Some(Instant::now()),
            names: BTreeSet::from(["Aster".into()]),
            ignored_active: true,
        };
        assert_eq!(rings(Some(&activity), &[]), ("Aster".into(), false));
        let previous = rings(Some(&activity), &["Briar".into()]);
        activity.names.clear();
        assert_eq!(previous, rings(Some(&activity), &[]));
        assert_eq!(
            rings(Some(&activity), &[]),
            rings(
                Some(&Activity {
                    observed: activity.observed,
                    ..Activity::default()
                }),
                &[]
            )
        );
        activity.names.insert("Aster".into());
        activity.observed = Some(Instant::now() - Duration::from_secs(2));
        assert_eq!(rings(Some(&activity), &[]), rings(None, &[]));
        assert!(rings(None, &[]).1);
    }
}
