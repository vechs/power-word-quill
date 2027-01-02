//! Campaign navigation. Recording, playback and draft owners outlive the mounted page.
use super::*;

pub(super) use quill_design::navigation::Destination as Workspace;

#[derive(Default)]
pub(super) struct Timer {
    since: Option<Instant>,
    base: Duration,
    seconds: u64,
}

impl Timer {
    pub(super) fn start(&mut self, anchor: Instant, paused: bool) {
        self.since = (!paused).then_some(anchor);
    }
    pub(super) fn pause(&mut self, paused: bool, at: Instant) {
        if paused {
            if let Some(since) = self.since.take() {
                self.base += at.saturating_duration_since(since);
            }
        } else {
            self.since.get_or_insert(at);
        }
        self.tick(at);
    }
    pub(super) fn elapsed(&self, at: Instant) -> Duration {
        self.since.map_or(self.base, |since| {
            self.base + at.saturating_duration_since(since)
        })
    }
    pub(super) fn tick(&mut self, at: Instant) -> bool {
        let elapsed = self.elapsed(at);
        let previous = self.seconds;
        self.seconds = elapsed.as_secs();
        previous != self.seconds
    }
}

struct ReturnPoint {
    campaign: Option<Uuid>,
    session: Option<Uuid>,
    workspace: Workspace,
    page: Page,
    tools: bool,
    inspector: Page,
    assistant: bool,
    search: String,
    applied: String,
    find_result: Option<Uuid>,
    follow: bool,
    anchor: Option<(Uuid, gpui::Pixels)>,
    focus: Option<FocusHandle>,
    review: Option<ReviewQueue>,
}

#[derive(Default)]
pub(super) struct Navigation {
    source: Option<Box<ReturnPoint>>,
    pub(super) pending_link: Option<library::PendingLink>,
    pub(super) tools: bool,
    pub(super) offer_undo: bool,
    pub(super) offset: Option<(Uuid, gpui::Pixels)>,
    pub(super) focus: Option<FocusHandle>,
}

impl Navigation {
    pub(super) fn forget_source(&mut self) {
        self.source = None;
        self.offer_undo = false;
        self.offset = None;
    }
}

impl Desktop {
    pub(super) fn reset_workspace(&mut self, cx: &mut Context<Self>) {
        if self.server_plugin_workspace().is_some() {
            self.dialog = None;
        }
        self.plugins.workspace = None;
        self.nav = Navigation::default();
        self.campaign_search = None;
        self.workspace = Workspace::Sessions;
        self.page = Page::Transcript;
        self.inspector = Page::Reference;
        self.review_queue = None;
        self.reference_reader = Default::default();
        self.chapters.clear_snapshot();
        self.world = Default::default();
        self.server.clear_confirmation();
        self.materials = Default::default();
        self.jump_target = None;
        self.find = Default::default();
        self.set_search("", cx);
    }

    pub(super) fn review_visible(&self) -> bool {
        self.workspace == Workspace::Sessions && self.review_queue.is_some()
    }

    pub(super) fn go_to(&mut self, target: Workspace, cx: &mut Context<Self>) {
        if target != self.workspace && self.wizard_navigation_guarded() {
            return;
        }
        if target == Workspace::Wizard && self.workspace != target && !self.start_wizard(cx) {
            return;
        }
        if self.workspace == Workspace::Foundry && target != Workspace::Foundry {
            self.world.leave();
        }
        if self.workspace == Workspace::Wizard && target != self.workspace {
            self.leave_wizard();
        }
        self.nav.pending_link = None;
        self.hide_campaign_search();
        if self.server_plugin_workspace().is_some() {
            self.dialog = None;
        }
        self.plugins.workspace = None;
        self.workspace = target;
        self.menu = None;
        self.highlight_menu = None;
        self.block_keys.cancel_prefix();
        self.insert_hover = None;
        self.tag_hover = None;
        cx.notify();
    }

    pub(super) fn open_world(&mut self, cx: &mut Context<Self>) {
        self.go_to(Workspace::Foundry, cx);
    }
    pub(super) fn open_notebook(&mut self, cx: &mut Context<Self>) {
        self.go_to(Workspace::Notebook, cx);
    }
    pub(super) fn open_knowledge(&mut self, cx: &mut Context<Self>) {
        self.go_to(Workspace::Knowledge, cx);
    }

    pub(super) fn workspace_tabs(&self, window: &Window, cx: &Context<Self>) -> Div {
        // Collapse to recognisable icons before translated tab names crowd
        // the live timer. Keep a named tab and tooltip in both layouts.
        let wizard = self.workspace == Workspace::Wizard || self.wizard_available();
        let compact = window.viewport_size().width
            < ui_px(if wizard { 1330. } else { 1160. }) + self.plugin_nav_width();
        let foundry = self.workspace == Workspace::Foundry || self.world_available() || wizard;
        div()
            .flex_1()
            .relative()
            .min_w_0()
            .flex()
            .items_center()
            .child(
                div()
                    .id("workspaces")
                    .role(Role::TabList)
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_1()
                    .children(
                        quill_design::navigation::campaign_destinations(true, foundry, wizard).map(
                            |target| {
                                let id = match target {
                                    Workspace::Sessions => "sessions-tab",
                                    Workspace::Notebook => "notebook-tab",
                                    Workspace::Knowledge => "knowledge-tab",
                                    Workspace::Foundry => "foundry-tab",
                                    Workspace::Wizard => "wizard-tab",
                                };
                                let icon = target.icon().path();
                                let current = self.server_plugin_workspace().is_none()
                                    && self.plugins.workspace.is_none()
                                    && self.workspace == target;
                                let name = tr(target.title());
                                let view = cx.weak_entity();
                                let tint = if current { ACCENT } else { MUTED };
                                control(id)
                                    .role(Role::Tab)
                                    .aria_label(name)
                                    .aria_selected(current)
                                    .min_w_0()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .h(px(titlebar::ROW_HEIGHT))
                                    .rounded_none()
                                    .border_b_2()
                                    .border_color(color(if current { ACCENT } else { BACKGROUND }))
                                    .bg(color(BACKGROUND))
                                    .text_color(color(tint))
                                    .font_weight(if current {
                                        gpui::FontWeight::SEMIBOLD
                                    } else {
                                        gpui::FontWeight::NORMAL
                                    })
                                    .child(glyph(icon, if compact { 18. } else { 16. }, tint))
                                    .when(!compact, |b| {
                                        b.child(div().min_w_0().truncate().child(name))
                                    })
                                    .tooltip(move |_, cx| {
                                        let hint = view.upgrade().map_or_else(
                                            || name.to_owned(),
                                            |v| {
                                                shortcuts::workspace_hint(
                                                    &v.read(cx).settings,
                                                    Some(target),
                                                    name,
                                                )
                                            },
                                        );
                                        cx.new(|_| ReferenceTooltip(hint)).into()
                                    })
                                    .on_click(cx.listener(move |v, _, window, cx| {
                                        window.focus(&v.focus, cx);
                                        v.go_to(target, cx);
                                    }))
                            },
                        ),
                    )
                    .children(self.device_plugin_links(quill_design::plugins::Slot::Navbar, cx))
                    .when(self.active.is_some(), |d| {
                        d.child(self.campaign_search_button(cx))
                    }),
            )
    }

    pub(super) fn recording_bar(
        &self,
        live: &ActiveRecording,
        window: &Window,
        cx: &Context<Self>,
    ) -> Div {
        use quill_design::{Glyph, navigation::RecordingBar};

        let id = live.id;
        let paused = live.control.paused;
        let bar = RecordingBar::new(live.timer.seconds, paused);
        let toggle = if paused {
            quick::Action::Resume
        } else {
            quick::Action::Pause
        };
        let tint = if paused { MUTED } else { DANGER };
        let help = tr("Return to live session");
        let height = ui_px(28.);
        let border = color(tint).alpha(0.55);
        let segment = |id, icon: Glyph, title: &'static str| {
            controls()
                .tinted_icon_button(id, title, icon.path(), theme::active().text)
                .rounded_none()
                .h(height)
                .w(ui_px(32.))
                .flex()
                .items_center()
                .justify_center()
                .border_l_1()
                .border_color(border)
                .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.into())).into())
        };
        let timer = control("live-session")
            .aria_label(format!("{} {} · {help}", tr(bar.status), bar.clock))
            .flex()
            .items_center()
            .gap_1()
            .h(height)
            .rounded_none()
            .bg(gpui::transparent_black())
            .flex_none()
            .child(
                div()
                    .flex_none()
                    .size(px(8.))
                    .rounded_full()
                    .bg(color(tint)),
            )
            .when(window.viewport_size().width >= ui_px(1260.), |button| {
                button.child(tr(bar.status))
            })
            .child(
                div()
                    .font_family(if cfg!(target_os = "macos") {
                        "Menlo"
                    } else if cfg!(target_os = "windows") {
                        "Consolas"
                    } else {
                        "DejaVu Sans Mono"
                    })
                    .text_size(ui_px(12.))
                    .child(bar.clock),
            )
            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(help.into())).into())
            .on_click(cx.listener(move |v, _, window, cx| {
                if !v.live.as_ref().is_some_and(|l| l.id == id && l.started) {
                    return;
                }
                v.go_to(Workspace::Sessions, cx);
                v.review_queue = None;
                v.selection = Default::default();
                v.pick_session(Some(id), cx);
                v.set_search("", cx);
                v.jump_target = None;
                v.follow_live = true;
                v.timeline.follow_pending = true;
                window.focus(&v.focus, cx);
            }));
        div()
            .flex_none()
            .flex()
            .items_center()
            .rounded_md()
            .overflow_hidden()
            .border_1()
            .border_color(border)
            .bg(color(tint).alpha(0.08))
            .child(timer)
            .child(
                segment("pause-capture", bar.toggle.1, tr(bar.toggle.0))
                    .on_click(cx.listener(move |v, _, _, cx| v.capture_action(id, toggle, cx))),
            )
            .child(
                segment("stop", Glyph::Stop, tr("Stop recording")).on_click(cx.listener(
                    move |v, _, _, cx| {
                        if v.live.as_ref().is_some_and(|l| l.id == id && !l.stopping) {
                            v.stop_recording(cx);
                        }
                    },
                )),
            )
    }

    pub(super) fn session_tools(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap_1()
            .child(
                tool_button("chapters-tool", "bookmark.svg", tr("Chapters")).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.assistant.open = false;
                        v.nav.tools = true;
                        v.inspector = Page::Curate;
                        v.load_chapters(cx);
                        cx.notify();
                    },
                )),
            )
            .child(
                tool_button("session-tools", "tools.svg", tr("Session tools"))
                    .aria_toggled((self.nav.tools && !self.assistant.open).into())
                    .on_click(cx.listener(|v, _, window, cx| {
                        v.nav.tools = v.assistant.open || !v.nav.tools;
                        v.assistant.open = false;
                        window.focus(&v.focus, cx);
                        cx.notify();
                    })),
            )
    }

    pub(super) fn cite_buttons(&self, id: Uuid, cx: &Context<Self>) -> Div {
        div().flex().items_center().children(
            [
                (false, "note.svg", tr("New note from this line")),
                (true, "knowledge.svg", tr("New claim from this line")),
            ]
            .into_iter()
            .map(|(claim, icon, name)| {
                tool_button(SharedString::from(format!("cite-{claim}-{id}")), icon, name).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if let Some(line) = v.line(id).map(|l| l.into_owned()) {
                            v.note_from_line(&line, claim, cx);
                        }
                    }),
                )
            }),
        )
    }

    pub(super) fn remember_source(&mut self, cx: &Context<Self>) {
        if self.nav.source.is_some() && self.workspace == Workspace::Sessions {
            return;
        }
        let top = self.transcript_scroll.logical_scroll_top();
        self.nav.source = Some(Box::new(ReturnPoint {
            campaign: self.active,
            session: self.session,
            workspace: self.workspace,
            page: self.page,
            tools: self.nav.tools,
            inspector: self.inspector,
            assistant: self.assistant.open,
            search: self.search.read(cx).as_str().to_owned(),
            applied: self.find.applied.clone(),
            find_result: self.find_result,
            follow: self.follow_live,
            anchor: self
                .timeline
                .rows
                .get(top.item_ix)
                .map(|r| (r.id, top.offset_in_item)),
            focus: self.nav.focus.clone(),
            review: self.review_queue.take(),
        }));
    }

    pub(super) fn jump_to_entry(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let Some(session) = self.line(id).map(|line| line.session).filter(|_| {
            self.transcript
                .as_ref()
                .is_some_and(|t| !t.binned.contains(&id))
        }) else {
            self.inform(tr("Source unavailable").to_owned(), cx);
            return;
        };
        self.remember_source(cx);
        self.go_to(Workspace::Sessions, cx);
        self.selection = Default::default();
        self.page = Page::Transcript;
        if self.session != Some(session) {
            self.session = Some(session);
            self.select_recording(cx);
            if self.inspector == Page::Curate {
                self.load_chapters(cx);
            }
        }
        self.seek_entry(id, cx);
    }

    fn return_to_source(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(point) = self.nav.source.take().filter(|p| p.campaign == self.active) else {
            return;
        };
        self.go_to(point.workspace, cx);
        self.page = point.page;
        self.nav.tools = point.tools;
        self.inspector = point.inspector;
        self.assistant.open = point.assistant;
        self.review_queue = point.review;
        if self.session != point.session {
            self.session = point.session;
            self.select_recording(cx);
            if self.inspector == Page::Curate {
                self.load_chapters(cx);
            }
        }
        self.set_search(&point.search, cx);
        self.find.applied = point.applied;
        self.find_result = point.find_result;
        self.nav.offset = point.anchor;
        self.jump_target = point.anchor.map(|(id, _)| id);
        self.follow_live = point.follow;
        self.timeline.follow_pending = false;
        let focus = point.focus.unwrap_or_else(|| self.focus.clone());
        window.on_next_frame(move |window, cx| window.focus(&focus, cx));
        cx.notify();
    }

    pub(super) fn source_bar(&self, cx: &Context<Self>) -> Option<Div> {
        let point = self.nav.source.as_ref()?;
        let title = if point.workspace == Workspace::Sessions && point.review.is_some() {
            tr("Review Queue")
        } else if point.assistant {
            tr("Assistant")
        } else if point.workspace == Workspace::Sessions && point.tools {
            match point.inspector {
                Page::Highlights => tr("Highlights"),
                Page::Reference => tr("References"),
                Page::Actors => tr("Actors"),
                _ => tr("Curate"),
            }
        } else {
            tr(point.workspace.title())
        };
        Some(
            div()
                .flex_none()
                .px_4()
                .pt_2()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    control("return-source")
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(glyph("back.svg", 14., ACCENT))
                        .child(title)
                        .on_click(cx.listener(|v, _, w, cx| v.return_to_source(w, cx))),
                )
                .child(label(tr("Source transcript"))),
        )
    }

    pub(super) fn workspace_escape(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        match self.workspace {
            Workspace::Foundry => self.world_escape(cx),
            Workspace::Wizard => self.wizard_escape(cx),
            Workspace::Sessions
                if self.nav.source.is_some()
                    && self.highlight_menu.is_none()
                    && !self.selection.active() =>
            {
                self.return_to_source(window, cx);
                true
            }
            _ => false,
        }
    }

    pub(super) fn review_evidence(&self, queue: &ReviewQueue, cx: &Context<Self>) -> Option<Div> {
        let id = queue.selected?;
        let data = self.transcript.as_ref()?;
        let i = *self.timeline.by_id.get(&id)?;
        let session = data.header(i)?.session;
        let lines = (i.saturating_sub(2)..=i.saturating_add(2))
            .filter_map(|index| data.cached(index))
            .filter(|l| l.session == session && !data.binned.contains(&l.id))
            .map(|l| {
                let active = l.id == id;
                div()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .rounded_md()
                    .bg(color(if active { PANEL } else { BACKGROUND }))
                    .when(active, |r| r.border_l_2().border_color(color(ACCENT)))
                    .child(label(format!(
                        "{}   ·   {}",
                        store::clock(l.time),
                        l.speaker
                    )))
                    .child(
                        div()
                            .whitespace_normal()
                            .text_size(px(14. * self.timeline.text_scale()))
                            .child(l.text.clone()),
                    )
            });
        Some(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_2()
                .border_l_1()
                .border_color(color(BORDER))
                .pl_4()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(heading(tr("Context")).flex_1())
                        .child(
                            button("review-transcript", tr("View in transcript"))
                                .on_click(cx.listener(move |v, _, _, cx| v.jump_to_entry(id, cx))),
                        )
                        .child(
                            tool_button("edit-reviewed-line", "edit.svg", tr("Edit entry"))
                                .on_click(
                                    cx.listener(move |v, _, window, cx| {
                                        v.open_edit(id, window, cx)
                                    }),
                                ),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("evidence-{id}")))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(lines),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn elapsed_recording_time_excludes_pauses_and_supports_long_sessions() {
        let mut timer = Timer::default();
        let now = Instant::now();
        timer.start(now, false);
        timer.pause(true, now + Duration::from_secs(23));
        assert!(!timer.tick(now + Duration::from_secs(50)));
        timer.pause(false, now + Duration::from_secs(60));
        assert!(timer.tick(now + Duration::from_secs(60 + 45_000)));
        assert_eq!(timer.seconds, 45_023);
    }
}
