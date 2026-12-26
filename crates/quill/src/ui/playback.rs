use super::*;

impl Desktop {
    pub(super) fn play_line(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.play_line_at(id, 0., cx);
    }

    pub(super) fn play_line_at(&mut self, id: Uuid, relative: f64, cx: &mut Context<Self>) {
        let Some(data) = &self.transcript else {
            return;
        };
        let Some(line) = self
            .timeline
            .by_id
            .get(&id)
            .and_then(|&i| data.header(i))
            .filter(|line| line.id == id)
            .or_else(|| data.headers().find(|line| line.id == id))
        else {
            return;
        };
        let session = line.session;
        if self.live.as_ref().is_some_and(|live| live.id == session) {
            self.error = Some(tr("This recording is still being saved.").into());
            cx.notify();
            return;
        }
        let Some(library) = self.library() else {
            return;
        };
        let result = (|| {
            let mut lookup = library.audio_lookup(false);
            let Some((path, offset)) = lookup.locate_header(&line)? else {
                return Err(io::Error::other(tr(
                    "No audio recording is available for this entry.",
                ))
                .into());
            };
            Ok((path.to_owned(), offset))
        })();
        if let Some((path, offset)) = self.result(result, cx) {
            self.pause_playback();
            self.set_recording(session, path, cx);
            self.seek_recording(offset + relative);
            if relative == 0.
                && let Some(p) = &mut self.playback
            {
                p.wave.selected = Some(id);
            }
            self.toggle_playback(cx);
        }
    }

    pub(super) fn set_recording(&mut self, session: Uuid, path: PathBuf, cx: &Context<Self>) {
        if self
            .playback
            .as_ref()
            .is_some_and(|audio| audio.path == path && audio.session == session)
        {
            return;
        }
        let separated = media::track_duration(&path);
        let duration = separated.or_else(|| {
            quill_core::recording::solo_bytes(&path)
                .ok()
                .flatten()
                .map(|bytes| bytes as f64 / 32000.)
        });
        if duration.is_none() {
            // FFmpeg can be slow to inspect compressed recordings. Start
            // playback immediately and populate the scrubber when it returns.
            let source = path.clone();
            let probe = self.runtime.spawn_blocking(move || {
                let duration = media::recording_duration(&source).ok();
                (source, duration)
            });
            cx.spawn(async move |this, cx| {
                if let Ok((source, Some(duration))) = probe.await {
                    let _ = this.update(cx, |view, cx| {
                        if let Some(audio) = &mut view.playback
                            && audio.session == session
                            && audio.path == source
                        {
                            audio.duration = duration;
                            cx.notify();
                        }
                    });
                }
            })
            .detach();
        }
        self.playback = Some(Playback {
            wave: Default::default(),
            speakers: Default::default(),
            separated: separated.is_some(),
            session,
            path,
            duration: duration.unwrap_or(f64::INFINITY),
            position: 0.,
            started: None,
        });
        self.load_speakers(cx);
        self.load_peaks(cx);
    }

    pub(super) fn select_recording(&mut self, cx: &mut Context<Self>) {
        self.load_cast(None, cx);
        self.selection = Default::default();
        self.pause_playback();
        self.playback = None;
        self.ensure_recording(cx);
    }

    pub(super) fn ensure_recording(&mut self, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            self.pause_playback();
            self.playback = None;
            return;
        };
        if self.playback.as_ref().is_some_and(|audio| {
            audio.path.starts_with(&library.folder)
                && self.session.is_none_or(|id| id == audio.session)
        }) {
            return;
        }
        self.pause_playback();
        self.playback = None;
        if let Some(data) = &self.transcript {
            let recording = library.initial_recording(
                data,
                self.session,
                self.live.as_ref().map(|live| live.id),
            );
            if let Some(Some((session, path))) = self.result(recording, cx) {
                self.set_recording(session, path, cx);
            }
        }
    }

    pub(super) fn pause_playback(&mut self) {
        if let Some(playback) = &mut self.playback {
            playback.position = playback.waypoint();
            playback.started = None;
        }
        self.player = None;
    }

    pub(super) fn seek_recording(&mut self, at: f64) {
        if let Some(playback) = &mut self.playback {
            playback.wave.reset_seek();
            playback.position = at.clamp(0., playback.duration);
        }
    }

    pub(super) fn seek_playback_at(&mut self, position: f64, cx: &mut Context<Self>) {
        let playing = self.player.is_some();
        self.pause_playback();
        self.seek_recording(position);
        if playing {
            self.toggle_playback(cx);
        }
        cx.notify();
    }

    pub(super) fn step_playback(&mut self, direction: i32, cx: &mut Context<Self>) {
        if let Some(queue) = &self.review_queue {
            let Some(selected) = queue.selected else {
                return;
            };
            let Some(index) = queue.findings.iter().position(|item| item.id == selected) else {
                return;
            };
            let target = index as i32 + direction;
            if target >= 0
                && let Some(item) = queue.findings.get(target as usize)
            {
                self.select_review(item.id, self.player.is_some(), cx);
            }
            return;
        }
        let (Some(playback), Some(data), Some(library)) =
            (&self.playback, &self.transcript, self.library())
        else {
            return;
        };
        let position = playback.waypoint();
        let mut lookup = library.audio_lookup(false);
        let entries: Vec<_> = data
            .headers()
            .enumerate()
            .filter(|(_, line)| line.session == playback.session && !data.binned.contains(&line.id))
            .filter_map(|(index, line)| {
                lookup
                    .locate_header(&line)
                    .ok()
                    .flatten()
                    .map(|(path, offset)| (index, path == playback.path, offset))
            })
            .collect();
        let current = entries
            .iter()
            .rposition(|(_, same_recording, offset)| *same_recording && *offset <= position + 0.01)
            .map(|i| i as i32)
            .or_else(|| {
                entries
                    .iter()
                    .position(|(_, same_recording, _)| *same_recording)
                    .map(|i| i as i32 - 1)
            });
        let Some(line) = current
            .map(|index| index + direction)
            .filter(|&index| index >= 0)
            .and_then(|index| entries.get(index as usize))
            .and_then(|(index, _, _)| data.header(*index))
        else {
            return;
        };
        let Ok(Some((path, offset))) = lookup.locate_header(&line) else {
            return;
        };
        let (session, id) = (line.session, line.id);
        let playing = self.player.is_some();
        self.pause_playback();
        self.set_recording(session, path.to_owned(), cx);
        self.seek_recording(offset);
        if playing {
            self.toggle_playback(cx);
        }
        self.session = Some(session);
        self.load_cast(None, cx);
        self.seek_entry(id, cx);
    }

    pub(super) fn change_speed(&mut self, delta: i32, cx: &mut Context<Self>) {
        let speed = self.playback_speed.adjusted(delta);
        if speed == self.playback_speed || self.playback.is_none() {
            return;
        }
        let playing = self.player.is_some();
        // Snapshot the recording offset at the old rate before changing tempo.
        self.pause_playback();
        self.playback_speed = speed;
        if playing
            && self
                .playback
                .as_ref()
                .is_some_and(|p| p.position + 0.05 < p.duration)
        {
            self.toggle_playback(cx);
        }
        cx.notify();
    }

    // Space and the transport button express user intent, even while a scrub
    // has temporarily suspended the player. Internal restarts bypass this.
    pub(super) fn toggle_transport(&mut self, cx: &mut Context<Self>) {
        if self.player.is_none()
            && self
                .playback
                .as_mut()
                .is_some_and(|p| p.wave.toggle_pending_resume())
        {
            cx.notify();
            return;
        }
        self.toggle_playback(cx);
    }

    pub(super) fn toggle_playback(&mut self, cx: &mut Context<Self>) {
        let output = self.audio_settings().output_device.clone();
        if self.player.is_some() {
            self.pause_playback();
        } else if let Some(playback) = &mut self.playback {
            if let Some((a, b)) = playback.wave.loop_bounds() {
                if !(a..b).contains(&playback.position) {
                    playback.position = a;
                }
            } else if playback.position + 0.05 >= playback.duration {
                playback.position = 0.;
            }
            if self.devices.as_ref().is_some_and(|d| {
                output
                    .as_ref()
                    .is_some_and(|target| !d.outputs.contains_key(target))
            }) {
                self.error = Some(
                    tr("Selected output unavailable. Choose another output in Settings.").into(),
                );
                cx.notify();
                return;
            }
            let result = media::play(
                &playback.path,
                playback.position,
                output.as_deref(),
                Arc::clone(&self.mixer),
                self.playback_speed,
                playback.speakers.selected.as_deref(),
            );
            self.player = self.result(result, cx);
            if self.player.is_some()
                && let Some(playback) = &mut self.playback
            {
                let start = Instant::now();
                playback.started = Some((start, self.playback_speed));
                cx.spawn(async move |this, cx| {
                    let mut delay = 40;
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(delay))
                            .await;
                        let Ok(Some(next)) = this.update(cx, |v, cx| {
                            let p = v.playback.as_ref()?;
                            if p.started?.0 != start {
                                return None;
                            }
                            let next = p.wave.frame_delay();
                            v.update_playback(cx);
                            Some(next)
                        }) else {
                            break;
                        };
                        delay = next;
                    }
                })
                .detach();
            }
        }
        cx.notify();
    }

    pub(super) fn update_playback(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = &self.playback
            && let Some((a, b)) = p.wave.loop_bounds()
            && p.waypoint() >= b
        {
            self.pause_playback();
            if let Some(p) = &mut self.playback {
                p.position = a;
            }
            self.toggle_playback(cx);
            return;
        }
        if let Some(player) = &mut self.player {
            match player.finished() {
                Ok(false) => {}
                Ok(true) => self.pause_playback(),
                Err(error) => {
                    self.player = None;
                    if let Some(playback) = &mut self.playback {
                        playback.started = None;
                    }
                    self.error = Some(error.to_string());
                }
            }
            cx.notify();
        }
    }

    pub(super) fn jump_to_playback(&mut self, cx: &mut Context<Self>) {
        let (Some(audio), Some(data), Some(library)) =
            (&self.playback, &self.transcript, self.library())
        else {
            return;
        };
        let position = audio.waypoint();
        let mut lookup = library.audio_lookup(false);
        let queued: BTreeMap<_, _> = self
            .review_queue
            .iter()
            .flat_map(|queue| queue.findings.iter())
            .enumerate()
            .map(|(index, item)| (item.id, index))
            .collect();
        let mut review: Option<(Uuid, usize, f64)> = None;
        let mut prior: Option<(Uuid, f64)> = None;
        let mut upcoming: Option<(Uuid, f64)> = None;
        for line in data
            .headers()
            .filter(|line| line.session == audio.session && !data.binned.contains(&line.id))
        {
            if let Ok(Some((path, offset))) = lookup.locate_header(&line) {
                if path != audio.path {
                    continue;
                }
                if offset <= position
                    && let Some(index) = queued.get(&line.id)
                    && review.is_none_or(|(_, _, best)| offset >= best)
                {
                    review = Some((line.id, *index, offset));
                }
                if offset <= position && prior.is_none_or(|(_, best)| offset > best) {
                    prior = Some((line.id, offset));
                } else if offset > position && upcoming.is_none_or(|(_, best)| offset < best) {
                    upcoming = Some((line.id, offset));
                }
            }
        }
        if let Some((id, index, _)) = review
            && let Some(queue) = &mut self.review_queue
        {
            queue.selected = Some(id);
            self.review_scroll.scroll_to_reveal_item(index);
        }
        if let Some((id, _)) = prior.or(upcoming) {
            if self.review_queue.is_none() {
                self.session = Some(audio.session);
                self.load_cast(None, cx);
            }
            self.page = Page::Transcript;
            self.seek_entry(id, cx);
        }
    }

    pub(super) fn set_gain(&self, x: gpui::Pixels, cx: &mut Context<Self>) {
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

    fn gain_control(&self, index: usize, enabled: bool, cx: &Context<Self>) -> Div {
        let levels = *self.mixer.lock().unwrap_or_else(|e| e.into_inner());
        let gain = levels.gain[index];
        let muted = levels.muted[index];
        let name = [tr("Mic"), "Discord"][index];
        let help = match (index, muted) {
            (0, false) => tr("Mute Mic"),
            (0, true) => tr("Unmute Mic"),
            (_, false) => tr("Mute Discord"),
            (_, true) => tr("Unmute Discord"),
        };
        let bounds = Rc::new(Cell::new(gpui::Bounds::default()));
        div()
            .flex()
            .items_center()
            .gap_1()
            .flex_1()
            .min_w(px(190.))
            .child(
                tool_button(
                    ("mute-track", index),
                    if muted { "muted.svg" } else { "volume.svg" },
                    help,
                )
                .tab_stop(enabled)
                .flex()
                .items_center()
                .gap_1()
                .child(label(name))
                .on_click(cx.listener(move |v, _, _, cx| {
                    let mut mixer = v.mixer.lock().unwrap_or_else(|e| e.into_inner());
                    mixer.muted[index] = !mixer.muted[index];
                    cx.notify();
                })),
            )
            .child(
                slider(
                    ("gain-track", index),
                    f32::from(gain) / 100.,
                    muted,
                    Rc::clone(&bounds),
                )
                .when(enabled, |track| track.track_focus(&self.gain_focus[index]))
                .aria_label(crate::i18n::tr_format!("{name} volume", [name]))
                .aria_min_numeric_value(0.)
                .aria_max_numeric_value(100.)
                .aria_numeric_value(f64::from(gain))
                .aria_numeric_value_step(5.)
                .on_key_down(cx.listener(move |v, event: &KeyDownEvent, _, cx| {
                    if event.keystroke.modifiers.modified() {
                        return;
                    }
                    let mut mixer = v.mixer.lock().unwrap_or_else(|e| e.into_inner());
                    let level = &mut mixer.gain[index];
                    *level = match event.keystroke.key.as_str() {
                        "left" | "down" => level.saturating_sub(5),
                        "right" | "up" => level.saturating_add(5).min(100),
                        "home" => 0,
                        "end" => 100,
                        _ => return,
                    };
                    cx.stop_propagation();
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |v, event: &MouseDownEvent, _, cx| {
                        v.gain_drag = Some((index, bounds.get()));
                        v.set_gain(event.position.x, cx);
                    }),
                ),
            )
            .child(
                label(if muted {
                    tr("Muted").into()
                } else {
                    format!("{gain}%")
                })
                .w(px(42.))
                .text_right(),
            )
    }

    pub(super) fn recording_controls(
        &self,
        review: bool,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let playback = self.playback.as_ref()?;
        let position = playback.waypoint();
        let bounds = Rc::new(Cell::new(gpui::Bounds::default()));
        let enabled = self.review_queue.is_some() == review && self.dialog.is_none();
        let (icon, title) = if self.player.is_some() || playback.wave.will_resume() {
            ("pause.svg", tr("Pause recording"))
        } else {
            ("play.svg", tr("Play recording"))
        };
        let rate = format!("{}×", self.playback_speed.multiplier());
        let speed_controls = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(1.))
            .children(
                [
                    (-1, "−", tr("Slower")),
                    (0, rate.as_str(), tr("Reset playback speed")),
                    (1, "+", tr("Faster")),
                ]
                .into_iter()
                .map(|(delta, label, help)| {
                    let available =
                        delta == 0 || self.playback_speed.adjusted(delta) != self.playback_speed;
                    button(("playback-speed", (delta + 1) as usize), label.to_owned())
                        .tab_stop(enabled && available)
                        .aria_label(help)
                        .text_center()
                        .when(delta == 0, |button| {
                            button.w(px(54.)).aria_value(rate.clone())
                        })
                        .when(!available, |button| button.opacity(0.45).cursor_default())
                        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(help.into())).into())
                        .on_click(cx.listener(move |view, _, w, cx| {
                            if !review {
                                w.focus(&view.focus, cx);
                            }
                            view.change_speed(delta, cx)
                        }))
                }),
            );
        let bar = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_2()
            .child(
                tool_button("recording-play", icon, title)
                    .tab_stop(enabled)
                    .on_click(cx.listener(move |view, _, w, cx| {
                        if !review {
                            w.focus(&view.focus, cx);
                        }
                        view.toggle_transport(cx)
                    })),
            )
            .child(
                label(if playback.separated {
                    tr("Recording")
                } else if quill_core::recording::is_microphone(&playback.path) {
                    tr("Microphone")
                } else {
                    tr("Mixed recording")
                })
                .flex_none(),
            )
            .child(label(clock(position)).flex_none())
            .when(playback.duration.is_finite(), |bar| {
                bar.child(
                    slider(
                        "recording-position",
                        (position / playback.duration) as f32,
                        false,
                        Rc::clone(&bounds),
                    )
                    .focusable()
                    .key_context("PlaybackSlider")
                    .tab_stop(enabled)
                    .aria_label(tr("Recording position"))
                    .aria_min_numeric_value(0.)
                    .aria_max_numeric_value(playback.duration)
                    .aria_numeric_value(position)
                    .aria_value(clock(position))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |view, event: &MouseDownEvent, _, cx| {
                            let bounds = bounds.get();
                            if bounds.size.width <= px(0.) {
                                return;
                            }
                            let fraction = (event.position.x - bounds.left()) / bounds.size.width;
                            if let Some(playback) = &view.playback {
                                view.seek_playback_at(playback.duration * f64::from(fraction), cx);
                            }
                        }),
                    ),
                )
                .child(label(clock(playback.duration)).flex_none())
            })
            .child(
                tool_button("jump-playback", "jump.svg", tr("Jump to playback position"))
                    .tab_stop(enabled)
                    .on_click(cx.listener(move |view, _, w, cx| {
                        if !review {
                            w.focus(&view.focus, cx);
                        }
                        view.jump_to_playback(cx)
                    })),
            )
            .child(speed_controls);
        Some(
            div()
                .id(("recording-controls", usize::from(review)))
                .flex_none()
                .flex()
                .flex_col()
                .px_3()
                .py_1()
                .when(playback.separated, |controls| {
                    controls.child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_x_4()
                            .items_center()
                            .when_some(playback.speakers.label(), |row, title| {
                                row.child(
                                    self.picker(
                                        Menu::Listen,
                                        picker_button("playback-track", title.clone())
                                            .aria_label(i18n::tr_format!(
                                                "Listen to · {}",
                                                [],
                                                title
                                            ))
                                            .tab_stop(enabled)
                                            .max_w(px(180.)),
                                        cx,
                                    ),
                                )
                            })
                            .when(playback.speakers.selected.is_none(), |row| {
                                row.child(self.gain_control(0, enabled, cx))
                            })
                            .child(self.gain_control(1, enabled, cx)),
                    )
                })
                .child(bar)
                .when(
                    !review && playback.duration.is_finite() && playback.duration > 0.,
                    |panel| panel.child(self.waveform(playback, cx)),
                ),
        )
    }
}

fn slider(
    id: impl Into<gpui::ElementId>,
    fraction: f32,
    muted: bool,
    bounds: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
) -> Stateful<Div> {
    let fraction = gpui::relative(fraction.clamp(0., 1.));
    let tint = color(if muted { MUTED } else { ACCENT });
    div()
        .id(id)
        .role(Role::Slider)
        .flex_1()
        .min_w(px(44.))
        .relative()
        .h(px(20.))
        .rounded_md()
        .focus_visible(|s| s.bg(color(SELECTED)))
        .cursor_pointer()
        .child(
            gpui::canvas(move |rect, _, _| bounds.set(rect), |_, _, _, _| {})
                .absolute()
                .size_full(),
        )
        .child(
            div()
                .absolute()
                .top(px(8.))
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(color(BORDER))
                .child(div().w(fraction).h_full().rounded_full().bg(tint)),
        )
        .child(
            div()
                .absolute()
                .left(fraction)
                .ml(px(-5.))
                .top(px(5.))
                .size(px(10.))
                .rounded_full()
                .bg(tint),
        )
}

pub(super) fn clock(seconds: f64) -> String {
    let seconds = seconds as u64;
    if seconds >= 3600 {
        format!(
            "{}:{:02}:{:02}",
            seconds / 3600,
            seconds / 60 % 60,
            seconds % 60
        )
    } else {
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_waypoint_is_in_source_seconds_across_rate_changes() {
        let start = Instant::now();
        let mut playback = Playback {
            wave: Default::default(),
            speakers: Default::default(),
            separated: true,
            session: Uuid::nil(),
            path: PathBuf::default(),
            duration: 30.,
            position: 5.,
            started: Some((start, media::Speed::default().adjusted(100))),
        };
        let pause = start + Duration::from_secs(2);
        playback.position = playback.waypoint_at(pause);
        playback.started = None;
        let resume = pause + Duration::from_secs(60);
        assert_eq!(playback.waypoint_at(resume), 21.);
        playback.started = Some((resume, media::Speed::default().adjusted(-100)));
        assert_eq!(playback.waypoint_at(resume + Duration::from_secs(4)), 22.);
        assert_eq!(playback.waypoint_at(resume + Duration::from_secs(80)), 30.);
    }
}
