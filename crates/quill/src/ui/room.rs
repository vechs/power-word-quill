mod dimensions;
mod heat;
mod setup;
mod view;
use super::*;
use gpui::{Bounds, PathBuilder, Pixels, point};
use quill_core::spatial::{Layout, Seat};
use std::sync::atomic::{AtomicBool, Ordering};

const CENTER: [f32; 2] = [300., 150.];

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Add,
    Move(usize),
    Microphone,
    Draw,
    Exclude,
    Pan,
}

struct Snapshot {
    layout: Layout,
    tool: Tool,
}

pub(super) struct Editor {
    campaign: Uuid,
    pub(super) layout: Layout,
    tool: Tool,
    view: view::View,
    units: dimensions::Units,
    dimensions: Option<dimensions::Dimensions>,
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    heat: heat::Heat,
    cursor: Option<[f32; 2]>,
    checking: Option<Arc<AtomicBool>>,
}

impl Drop for Editor {
    fn drop(&mut self) {
        if let Some(check) = &self.checking {
            check.store(true, Ordering::Release);
        }
    }
}

fn preset(index: usize) -> Vec<[f32; 2]> {
    match index {
        0 | 1 => {
            let half = if index == 0 { 170. } else { 85. };
            vec![
                [300. - half, 65.],
                [300. + half, 65.],
                [300. + half, 235.],
                [300. - half, 235.],
            ]
        }
        _ => {
            let sides = if index == 2 { 6 } else { 48 };
            (0..sides)
                .map(|i| {
                    let a = std::f32::consts::TAU * i as f32 / sides as f32;
                    [300. + 95. * a.cos(), 150. + 95. * a.sin()]
                })
                .collect()
        }
    }
}

impl Editor {
    // Store physical edits only. View navigation and pointer previews are transient.
    fn snapshot(&self) -> Snapshot {
        Snapshot {
            layout: self.layout.clone(),
            tool: self.tool,
        }
    }

    fn remember(&mut self, before: Snapshot) {
        if before.layout == self.layout {
            return;
        }
        if self.undo.len() >= 64 {
            self.undo.remove(0);
        }
        self.undo.push(before);
        self.redo.clear();
        self.heat.invalidate();
    }

    pub(super) fn can_edit_plan(&self) -> bool {
        self.dimensions.is_none() && self.checking.is_none()
    }

    pub(super) fn history(&mut self, redo: bool) {
        if self.checking.is_some() || self.dimensions.is_some() {
            return;
        }
        let (from, to) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        if let Some(Snapshot { layout, tool }) = from.pop() {
            if layout.room.size != self.layout.room.size {
                self.view = Default::default();
            }
            to.push(Snapshot {
                layout: std::mem::replace(&mut self.layout, layout),
                tool: self.tool,
            });
            self.heat.invalidate();
            self.cursor = None;
            self.tool = tool;
        }
    }

    pub(super) fn choose_input(&mut self, device: String) {
        if self.checking.is_some() || device == self.layout.device {
            return;
        }
        let before = self.snapshot();
        self.layout.device = device;
        for seat in &mut self.layout.seats {
            seat.calibration = None;
        }
        self.remember(before);
    }

    pub(super) fn assign(&mut self, index: usize, speaker: String) {
        if self.checking.is_none() && index < self.layout.seats.len() {
            let before = self.snapshot();
            self.layout.seats[index].speaker = speaker;
            self.remember(before);
        }
    }

    fn optimise(&mut self, roster: &[String]) -> bool {
        let Some(next) = self.layout.optimise(roster) else {
            return false;
        };
        let old = std::mem::replace(&mut self.layout, next);
        self.remember(Snapshot {
            layout: old,
            tool: self.tool,
        });
        self.reset_view();
        true
    }

    fn place(&mut self, point: [f32; 2]) {
        if self.checking.is_some() {
            return;
        }
        if self.tool == Tool::Exclude {
            self.block(point);
            return;
        }
        let before = self.snapshot();
        match self.tool {
            Tool::Exclude | Tool::Pan => {}
            Tool::Draw => self.layout.outline.push(point),
            Tool::Add => self.layout.seats.push(Seat {
                point,
                speaker: String::new(),
                calibration: None,
            }),
            Tool::Microphone => {
                self.layout.mic = point;
                for seat in &mut self.layout.seats {
                    seat.calibration = None;
                }
                self.tool = Tool::Add;
            }
            Tool::Move(i) => {
                if let Some(seat) = self.layout.seats.get_mut(i) {
                    seat.point = point;
                    seat.calibration = None;
                }
                self.tool = Tool::Add;
            }
        }
        self.remember(before);
    }

    fn map(&self, cx: &Context<Desktop>) -> Stateful<Div> {
        let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let measure = Rc::clone(&bounds);
        let outline = self.layout.outline.clone();
        let heatmap = self.heat.visible(&self.layout);
        let best = heatmap.as_ref().and_then(|map| map.best);
        let mut blocked = self.layout.blocked.clone();
        if let Some(area) = self.heat.draft {
            blocked.push(area);
        }
        let start = Rc::clone(&bounds);
        let drag = Rc::clone(&bounds);
        let room = self.preview_grid(cx);
        let projection = self.view.projection(room);
        let marker = |p: [f32; 2], name: String, tint: Tint| {
            let [x, y] = projection.project(p);
            div()
                .absolute()
                .left(gpui::relative(x))
                .top(gpui::relative(y))
                .ml(px(-11.))
                .mt(px(-11.))
                .size(px(22.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(color(tint))
                .text_color(color(BACKGROUND))
                .text_size(ui_px(12.))
                .child(name)
        };
        div()
            .id("room-map")
            .focusable()
            .tab_stop(true)
            .aria_label(tr("Table layout · Arrow keys to move, Enter to place"))
            .focus_visible(|s| s.border_1().border_color(color(ACCENT)))
            .on_key_down(cx.listener(|v, event: &KeyDownEvent, _, cx| {
                if let Some(Dialog::Room(e)) = &mut v.dialog
                    && e.checking.is_none()
                {
                    let room = e.layout.room;
                    let delta = match event.keystroke.key.as_str() {
                        "up" => [0., -1.],
                        "down" => [0., 1.],
                        "left" => [-1., 0.],
                        "right" => [1., 0.],
                        "enter" if e.tool != Tool::Pan => [0., 0.],
                        _ => return,
                    };
                    if e.tool == Tool::Pan {
                        e.view.nudge(room, delta);
                    } else if e.dimensions.is_none() {
                        let step = if room.snap {
                            room.grid
                        } else if event.keystroke.modifiers.shift {
                            if e.units.0 { 2.54 } else { 1. }
                        } else if e.units.0 {
                            12.7
                        } else {
                            10.
                        };
                        let old = room.place(e.cursor.unwrap_or_else(|| room.center()));
                        let pos = room.place(std::array::from_fn(|i| old[i] + step * delta[i]));
                        if delta == [0., 0.] {
                            e.place(pos);
                        }
                        e.cursor = Some(pos);
                        e.view.reveal(room, pos);
                    }
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .relative()
            .w_full()
            .aspect_ratio(2.)
            .overflow_hidden()
            .flex_none()
            .bg(color(SIDEBAR))
            .rounded_md()
            .child(
                gpui::canvas(
                    move |rect, _, _| measure.set(rect),
                    move |rect, _, w, _| {
                        let project = |p| {
                            let [x, y] = projection.project(p);
                            rect.origin + point(rect.size.width * x, rect.size.height * y)
                        };
                        projection.paint(w, project);
                        if outline.is_empty() {
                            return;
                        }
                        let mut fill = PathBuilder::fill();
                        let mut edge = PathBuilder::stroke(px(2.));
                        for (i, p) in outline.into_iter().enumerate() {
                            if i == 0 {
                                fill.move_to(project(p));
                                edge.move_to(project(p));
                            } else {
                                fill.line_to(project(p));
                                edge.line_to(project(p));
                            }
                            w.paint_quad(gpui::fill(
                                Bounds::new(
                                    project(p) - point(px(2.), px(2.)),
                                    gpui::size(px(4.), px(4.)),
                                ),
                                color(MUTED),
                            ));
                        }
                        fill.close();
                        edge.close();
                        if let Ok(path) = fill.build() {
                            w.paint_path(path, color(SELECTED).alpha(0.65));
                        }
                        heat::paint(w, project, heatmap.as_deref(), &blocked);
                        if let Ok(path) = edge.build() {
                            w.paint_path(path, color(MUTED));
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .when_some(best, |map, spot| {
                map.child(
                    div()
                        .absolute()
                        .left(gpui::relative(projection.project(spot.point)[0]))
                        .top(gpui::relative(projection.project(spot.point)[1]))
                        .ml(px(-15.))
                        .mt(px(-15.))
                        .size(px(30.))
                        .rounded_full()
                        .border_2()
                        .border_color(rgb(0x101719))
                        .child(
                            div()
                                .size_full()
                                .rounded_full()
                                .border_2()
                                .border_color(rgb(0xffffff)),
                        ),
                )
            })
            .child(marker(self.layout.mic, "M".into(), SECONDARY))
            .children(self.layout.seats.iter().enumerate().map(|(i, s)| {
                marker(
                    s.point,
                    (i + 1).to_string(),
                    if s.calibration.is_some() {
                        ACCENT
                    } else {
                        MUTED
                    },
                )
            }))
            .when_some(self.cursor.map(|p| projection.project(p)), |map, [x, y]| {
                map.child(
                    div()
                        .absolute()
                        .left(gpui::relative(x))
                        .top(gpui::relative(y))
                        .ml(px(-14.))
                        .mt(px(-14.))
                        .size(px(28.))
                        .rounded_full()
                        .border_2()
                        .border_color(color(ACCENT)),
                )
            })
            .when_some(self.cursor, |map, [x, y]| {
                map.child(
                    label(format!(
                        "{}, {} {}",
                        self.units.distance(x),
                        self.units.distance(y),
                        self.units.symbol()
                    ))
                    .absolute()
                    .bottom_1()
                    .right_1()
                    .rounded_sm()
                    .px_1()
                    .bg(color(BACKGROUND)),
                )
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, event: &MouseDownEvent, _, cx| {
                    let rect = start.get();
                    if let Some(Dialog::Room(editor)) = &mut v.dialog
                        && rect.size.width > px(0.)
                        && rect.size.height > px(0.)
                    {
                        let p = projection.at(rect, event.position);
                        editor.cursor = None;
                        if editor.tool == Tool::Pan {
                            editor.view.start(event.position);
                        } else if editor.dimensions.is_none() && projection.contains(p) {
                            editor.place(room.place(p));
                        }
                        cx.notify();
                    }
                }),
            )
            .on_mouse_move(cx.listener(move |v, event: &gpui::MouseMoveEvent, _, cx| {
                if let Some(Dialog::Room(e)) = &mut v.dialog {
                    if e.tool == Tool::Pan
                        && event.pressed_button == Some(MouseButton::Left)
                        && e.view.drag.is_some()
                    {
                        e.view.drag_to(room, drag.get(), event.position);
                        cx.notify();
                    } else if e.tool == Tool::Exclude
                        && e.can_edit_plan()
                        && let Some(area) = &mut e.heat.draft
                    {
                        area[1] = room.place(projection.at(drag.get(), event.position));
                        cx.notify();
                    } else if room.snap && e.tool != Tool::Pan {
                        let p = projection.at(drag.get(), event.position);
                        let next = projection.contains(p).then(|| room.place(p));
                        if next != e.cursor {
                            e.cursor = next;
                            cx.notify();
                        }
                    }
                }
            }))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|v, _, _, _| {
                    if let Some(Dialog::Room(e)) = &mut v.dialog {
                        e.view.drag = None;
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |v, event: &gpui::MouseUpEvent, _, cx| {
                    if let Some(Dialog::Room(e)) = &mut v.dialog {
                        e.view.drag = None;
                    }
                    if let Some(Dialog::Room(e)) = &mut v.dialog
                        && e.tool == Tool::Exclude
                        && e.heat.draft.is_some()
                        && e.can_edit_plan()
                    {
                        e.block(room.place(projection.at(bounds.get(), event.position)));
                        cx.notify();
                    }
                }),
            )
    }
}

impl Desktop {
    pub(super) fn open_room(&mut self, cx: &mut Context<Self>) {
        let (Some(library), Some(campaign)) = (self.library(), self.active) else {
            self.error = Some(tr("Create or choose a campaign first.").into());
            cx.notify();
            return;
        };
        let Some(saved) = self.result(
            store::read::<Layout>(&library.folder.join("room-layout.json")),
            cx,
        ) else {
            return;
        };
        let device = saved
            .as_ref()
            .map(|l| &l.device)
            .filter(|id| !id.is_empty())
            .or_else(|| self.audio_settings().input_device.as_ref())
            .cloned()
            .unwrap_or_default();
        let mut layout = saved.unwrap_or_else(|| Layout {
            room: Default::default(),
            device: device.clone(),
            mic: CENTER,
            outline: preset(0),
            blocked: vec![],
            seats: vec![],
        });
        if !layout.room.valid() {
            layout.room = Default::default();
        }
        for seat in &mut layout.seats {
            if layout.device != device {
                seat.calibration = None;
            }
            if self
                .current_campaign()
                .is_none_or(|c| !c.channel_members.contains(&seat.speaker))
            {
                seat.speaker.clear();
            }
        }
        layout.device = device;
        self.error = None;
        self.dialog = Some(Dialog::Room(Box::new(Editor {
            campaign,
            layout,
            tool: Tool::Add,
            cursor: None,
            checking: None,
            heat: Default::default(),
            view: Default::default(),
            units: dimensions::Units(self.settings.imperial_units),
            dimensions: None,
            undo: vec![],
            redo: vec![],
        })));
        cx.notify();
    }

    pub(super) fn save_room(&mut self, start: bool, window: &mut Window, cx: &mut Context<Self>) {
        if !self.apply_dimensions(cx) {
            return;
        }
        let (Some(Dialog::Room(editor)), Some(library), Some(campaign)) =
            (&self.dialog, self.library(), self.current_campaign())
        else {
            return;
        };
        if editor.campaign != campaign.id || editor.checking.is_some() {
            return;
        }
        let layout = editor.layout.clone();
        if start && let Some(issue) = editor.setup_issue(self) {
            self.error = Some(issue);
            cx.notify();
            return;
        }
        if self
            .result(
                store::write(&library.folder.join("room-layout.json"), &layout),
                cx,
            )
            .is_none()
        {
            return;
        }
        self.close_dialog(window, cx);
        self.error = None;
        if start {
            self.begin_recording(true, Some(layout), cx);
        }
        cx.notify();
    }

    fn sound_check(&mut self, i: usize, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if !self.permissions.allows_microphone() {
            self.recheck_permissions(cx);
            return;
        }
        let Some(Dialog::Room(editor)) = &mut self.dialog else {
            return;
        };
        if editor.checking.is_some() || self.live.is_some() {
            return;
        }
        let device = editor.layout.device.clone();
        if let Some(issue) = editor.input_issue(self.devices.as_ref(), self.device_error.is_some())
        {
            self.error = Some(issue.into());
            cx.notify();
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        editor.checking = Some(Arc::clone(&cancel));
        self.error = None;
        self.pause_playback();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let token = Arc::clone(&cancel);
            let result = runtime
                .spawn_blocking(move || media::calibrate(&device, &token))
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |view, cx| {
                let dialog = match view.dialog.as_mut() {
                    Some(Dialog::Shortcuts(guide)) => guide.parent.as_deref_mut(),
                    other => other,
                };
                if let Some(Dialog::Room(editor)) = dialog
                    && editor.checking.as_ref().is_some_and(|a| Arc::ptr_eq(a, &cancel))
                {
                    editor.checking = None;
                    let before = editor.snapshot();
                    editor.layout.seats[i].calibration = result;
                    editor.remember(before);
                    if result.is_none() {
                        view.error = Some(
                            tr("No clear direction. Check the six-channel input and speak alone for three seconds.").into(),
                        );
                    }
                    cx.notify();
                }
            });
        }).detach();
        cx.notify();
    }

    fn optimise_room(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Room(e)) = &mut self.dialog else {
            return;
        };
        if e.checking.is_some() || Some(e.campaign) != self.active || e.dimensions.is_some() {
            return;
        }
        let Some(campaign) = self.campaigns.iter().find(|c| c.id == e.campaign) else {
            return;
        };
        if campaign.channel_members.is_empty() {
            self.error = Some(tr("Add speakers in Campaign Settings.").into());
        } else if e.optimise(&campaign.channel_members) {
            self.error = None;
        } else {
            self.error =
                Some(tr("No clear placement for everyone. Adjust the table or exclusions.").into());
        }
        cx.notify();
    }

    pub(super) fn room_form(&self, e: &Editor, cx: &Context<Self>) -> Div {
        let busy = e.checking.is_some();
        let input = self
            .devices
            .as_ref()
            .and_then(|d| d.inputs.get(&e.layout.device))
            .map_or_else(|| tr("Choose microphone").to_owned(), String::clone);
        let mut form = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.picker(
                Menu::RoomInput,
                control("room-device")
                    .w_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_2()
                    .px_3()
                    .bg(color(BACKGROUND))
                    .border_1()
                    .border_color(color(ACCENT))
                    .aria_label(format!("{} · {input}", tr("Microphone input")))
                    .child(glyph("mic.svg", 17., ACCENT))
                    .child(div().flex_1().min_w_0().truncate().child(input))
                    .child(glyph("chevron-down.svg", 14., ACCENT)),
                cx,
            ))
            .child(label(tr("Multi-microphone array recommended, for best results use a tested microphone from the README")).whitespace_normal())
            .child(label(tr(
                "Click to place seats or draw corners. M marks the microphone.",
            )));
        if self
            .current_campaign()
            .is_none_or(|c| c.channel_members.is_empty())
        {
            form = form.child(label(tr("Add speakers in Campaign Settings.")));
        }
        form = form.child(e.measurements(cx));
        if e.dimensions.is_some() {
            return form.child(e.map(cx));
        }
        let mut tools = div().flex().flex_wrap().gap_1();
        for (index, title) in [
            tr("Rectangle"),
            tr("Square"),
            tr("Hexagon"),
            tr("Circular"),
            tr("Draw"),
            tr("Undo corner"),
            tr("Move mic"),
            tr("Add seat"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = matches!(
                (index, e.tool),
                (4, Tool::Draw) | (6, Tool::Microphone) | (7, Tool::Add)
            );
            tools = tools.child(
                button(("room-tool", index), title)
                    .when(active, |b| b.bg(color(SELECTED)).text_color(color(ACCENT)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(Dialog::Room(e)) = &mut v.dialog
                            && !busy
                        {
                            let before = e.snapshot();
                            e.heat.invalidate();
                            match index {
                                0..=3 => {
                                    let center = e.layout.room.center();
                                    let fit = (e.layout.room.size[0] / 400.)
                                        .min(e.layout.room.size[1] / 240.)
                                        .min(1.);
                                    e.layout.outline = preset(index)
                                        .into_iter()
                                        .map(|p| {
                                            std::array::from_fn(|i| {
                                                center[i] + (p[i] - CENTER[i]) * fit
                                            })
                                        })
                                        .collect();
                                    e.tool = Tool::Add;
                                }
                                4 => {
                                    e.layout.outline.clear();
                                    e.tool = Tool::Draw;
                                }
                                5 if e.tool == Tool::Draw => {
                                    e.layout.outline.pop();
                                }
                                6 => e.tool = Tool::Microphone,
                                7 => e.tool = Tool::Add,
                                _ => {}
                            }
                            e.remember(before);
                            cx.notify();
                        }
                    })),
            );
        }
        form = form
            .child(tools)
            .child(
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_2()
                    .child(e.view_controls(cx))
                    .child(div().flex_1())
                    .children(
                        [
                            (false, tr("Undo"), e.undo.is_empty()),
                            (true, tr("Redo"), e.redo.is_empty()),
                        ]
                        .into_iter()
                        .map(|(redo, title, empty)| {
                            let disabled = busy || empty;
                            button(("room-history", usize::from(redo)), title)
                                .aria_disabled(disabled)
                                .tab_stop(!disabled)
                                .when(disabled, |b| b.opacity(0.45).cursor_default())
                                .when(!disabled, |b| {
                                    b.on_click(cx.listener(move |v, _, _, cx| {
                                        if let Some(Dialog::Room(e)) = &mut v.dialog {
                                            e.history(redo);
                                            v.error = None;
                                            cx.notify();
                                        }
                                    }))
                                })
                        }),
                    )
                    .child(
                        button("optimise-room", tr("Optimise Placements"))
                            .on_click(cx.listener(|v, _, _, cx| v.optimise_room(cx))),
                    ),
            )
            .child(e.placement_controls(cx))
            .child(e.map(cx))
            .when(!busy, |d| d.child(e.setup_status(self)))
            .child(label(if busy {
                tr("Speak now from this seat for three seconds…")
            } else {
                tr("Calibrate each seat alone. Repeat if the microphone moves or turns.")
            }));
        for (i, s) in e.layout.seats.iter().enumerate() {
            let speaker = if s.speaker.is_empty() {
                tr("Speaker").to_string()
            } else {
                s.speaker.clone()
            };
            form = form.child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(label((i + 1).to_string()).w(px(24.)))
                    .child(self.picker(
                        Menu::Seat(i),
                        picker_button(("seat", i), speaker).flex_1(),
                        cx,
                    ))
                    .child(
                        button(("move-seat", i), tr("Move"))
                            .when(e.tool == Tool::Move(i), |b| b.bg(color(SELECTED)))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(Dialog::Room(e)) = &mut v.dialog
                                    && !busy
                                {
                                    e.heat.draft = None;
                                    e.tool = Tool::Move(i);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        button(
                            ("check-seat", i),
                            if s.calibration.is_some() {
                                tr("✓ Recalibrate")
                            } else {
                                tr("Calibrate")
                            },
                        )
                        .on_click(cx.listener(move |v, _, _, cx| v.sound_check(i, cx))),
                    )
                    .child(
                        button(("remove-seat", i), tr("Remove")).on_click(cx.listener(
                            move |v, _, _, cx| {
                                if let Some(Dialog::Room(e)) = &mut v.dialog
                                    && !busy
                                {
                                    let before = e.snapshot();
                                    e.layout.seats.remove(i);
                                    e.remember(before);
                                    e.tool = Tool::Add;
                                    cx.notify();
                                }
                            },
                        )),
                    ),
            );
        }
        form.child(
            div().flex().child(
                button("save-room", tr("Save layout"))
                    .on_click(cx.listener(|v, _, window, cx| v.save_room(false, window, cx))),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Editor {
        Editor {
            campaign: Uuid::new_v4(),
            tool: Tool::Draw,
            cursor: None,
            checking: None,
            heat: Default::default(),
            view: Default::default(),
            units: Default::default(),
            dimensions: None,
            undo: vec![],
            redo: vec![],
            layout: Layout {
                room: Default::default(),
                device: "test".into(),
                mic: CENTER,
                outline: vec![],
                blocked: vec![],
                seats: vec![],
            },
        }
    }

    #[test]
    fn table_input_must_still_exist_even_when_the_saved_id_matches() {
        let mut plan = editor();
        let mut devices = media::Devices::default();
        devices.outputs.insert("test".into(), "Speakers".into());
        assert!(plan.input_issue(None, false).is_some());
        assert!(plan.input_issue(Some(&devices), false).is_some());
        devices.inputs.insert("test".into(), "Array".into());
        assert!(plan.input_issue(Some(&devices), true).is_some());
        assert_eq!(plan.input_issue(Some(&devices), false), None);
        plan.layout.device.clear();
        assert!(plan.input_issue(Some(&devices), false).is_some());
    }

    #[test]
    fn history_restores_drawing_mode_and_discarded_device_calibration() {
        let mut e = editor();
        e.place([50., 60.]);
        e.place([90., 10.]);
        e.history(false);
        assert!(e.tool == Tool::Draw);
        e.place([120., 100.]);
        assert!(e.redo.is_empty());
        assert_eq!(e.layout.outline, [[50., 60.], [120., 100.]]);
        e.tool = Tool::Add;
        e.place([25., 25.]);
        e.assign(0, "Member".into());
        e.layout.seats[0].calibration = Some(
            serde_json::from_value(json!({"delay":[0.,1.,2.,3.],"rms":0.2})).expect("calibration"),
        );
        let original = e.layout.clone();
        e.choose_input("array".into());
        assert!(e.layout.seats[0].calibration.is_none());
        e.history(false);
        assert_eq!(e.layout, original);
        e.history(true);
        assert_eq!(e.layout.device, "array");
        assert!(e.layout.seats[0].calibration.is_none());
    }

    #[test]
    fn optimise_and_undo_preserve_manual_placements_for_all_shapes() {
        let roster: Vec<_> = (1..=6).map(|n| format!("Member {n}")).collect();
        let drawn = vec![
            [125., 90.],
            [360., 70.],
            [465., 130.],
            [430., 225.],
            [210., 200.],
        ];
        for outline in (0..4).map(preset).chain([drawn]) {
            let mut e = editor();
            e.layout.outline = outline;
            e.tool = Tool::Microphone;
            e.place([275., 160.]);
            e.place([110., 160.]);
            let before = serde_json::to_value(&e.layout).expect("manual layout");
            assert!(e.heat.visible(&e.layout).expect("map").best.is_none());
            assert!(e.optimise(&roster));
            assert_eq!(e.layout.seats.len(), roster.len());
            let best = e
                .heat
                .visible(&e.layout)
                .and_then(|m| m.best)
                .expect("updated map");
            assert_eq!(e.layout.mic, best.point);
            assert!(e.optimise(&roster));
            e.history(false);
            assert!(e.heat.visible(&e.layout).expect("map").best.is_none());
            e.history(true);
            assert_eq!(e.layout.seats.len(), roster.len());
            e.history(false);
            assert_eq!(
                serde_json::to_value(&e.layout).expect("restored layout"),
                before
            );
            assert!(e.heat.visible(&e.layout).expect("map").best.is_none());
        }
    }

    #[test]
    fn free_seating_and_off_centre_microphone_are_independent_of_outline() {
        let mut editor = editor();
        for p in [[200., 60.], [420., 70.], [310., 230.]] {
            editor.place(p);
        }
        editor.tool = Tool::Microphone;
        editor.place([380., 110.]);
        editor.place([500., 70.]);
        editor.place([180., 55.]);
        editor.tool = Tool::Move(0);
        editor.place([470., 80.]);
        assert_eq!(editor.layout.outline.len(), 3);
        assert_eq!(editor.layout.seats.len(), 2);
        assert_eq!(editor.layout.seats[0].point, [470., 80.]);
        assert_eq!(editor.layout.mic, [380., 110.]);
        editor.tool = Tool::Exclude;
        let best = editor
            .heat
            .visible(&editor.layout)
            .and_then(|m| m.best)
            .expect("position");
        let [x, y] = best.point;
        editor.place([x - 25., y - 25.]);
        editor.place([x + 25., y + 25.]);
        let updated = editor
            .heat
            .visible(&editor.layout)
            .and_then(|m| m.best)
            .expect("next position");
        assert_ne!(best.point, updated.point);
        assert_eq!(editor.layout.mic, [380., 110.]);
        let saved = serde_json::to_string(&editor.layout).expect("layout");
        let loaded: Layout = serde_json::from_str(&saved).expect("read");
        assert_eq!(loaded.blocked, editor.layout.blocked);
        let token = Arc::new(AtomicBool::new(false));
        editor.checking = Some(Arc::clone(&token));
        editor.place([120., 100.]);
        assert_eq!(editor.layout.seats.len(), 2);
        drop(editor);
        assert!(token.load(Ordering::Acquire));
    }
}
