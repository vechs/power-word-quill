use super::*;
use quill_core::spatial::placement::{MIN_DEGREES, Placement};
use std::cell::OnceCell;

#[derive(Default)]
pub(super) struct Heat {
    hidden: bool,
    pub(super) draft: Option<[[f32; 2]; 2]>,
    cache: OnceCell<Rc<Placement>>,
}

impl Heat {
    pub(super) fn invalidate(&mut self) {
        self.cache.take();
        self.draft = None;
    }

    pub(super) fn visible(&self, layout: &Layout) -> Option<Rc<Placement>> {
        (!self.hidden).then(|| Rc::clone(self.cache.get_or_init(|| Rc::new(layout.placement()))))
    }
}

pub(super) fn paint(
    w: &mut Window,
    project: impl Fn([f32; 2]) -> gpui::Point<Pixels>,
    map: Option<&Placement>,
    blocked: &[[[f32; 2]; 2]],
) {
    if let Some(map) = map {
        let max = map.best.map_or(1., |best| best.score).max(0.01);
        for cell in &map.cells {
            let ratio = cell.score / max;
            let tint = if cell.degrees < MIN_DEGREES || ratio < 0.52 {
                0xe24c46
            } else if ratio < 0.7 {
                0xf28a34
            } else if ratio < 0.85 {
                0xedd558
            } else {
                0x41b97b
            };
            let [x, y] = cell.point;
            let r = map.step * 0.465;
            let bounds = Bounds::from_corners(project([x - r, y - r]), project([x + r, y + r]));
            w.paint_quad(gpui::fill(bounds, rgb(tint).alpha(0.82)));
        }
    }
    for &[[x, y], [u, v]] in blocked {
        let a = project([x.min(u), y.min(v)]);
        let b = project([x.max(u), y.max(v)]);
        w.paint_quad(gpui::fill(
            Bounds::from_corners(a, b),
            color(BACKGROUND).alpha(0.92),
        ));
        let mut cross = PathBuilder::stroke(px(1.5));
        cross.move_to(a);
        cross.line_to(point(b.x, a.y));
        cross.line_to(b);
        cross.line_to(point(a.x, b.y));
        cross.close();
        cross.move_to(a);
        cross.line_to(b);
        cross.move_to(point(a.x, b.y));
        cross.line_to(point(b.x, a.y));
        if let Ok(path) = cross.build() {
            w.paint_path(path, color(MUTED));
        }
    }
}

impl Editor {
    pub(super) fn block(&mut self, p: [f32; 2]) {
        if let Some([first, _]) = self.heat.draft {
            if (first[0] - p[0]).abs() >= 3. && (first[1] - p[1]).abs() >= 3. {
                let before = self.snapshot();
                self.layout.blocked.push([first, p]);
                self.remember(before);
            }
        } else {
            self.heat.draft = Some([p, p]);
        }
    }

    pub(super) fn placement_controls(&self, cx: &Context<Desktop>) -> Div {
        let visible = !self.heat.hidden;
        let mut row = div()
            .flex()
            .flex_wrap()
            .gap_1()
            .items_center()
            .child(
                button("room-heat", tr("Heatmap"))
                    .aria_selected(visible)
                    .when(visible, |b| b.bg(color(SELECTED)).text_color(color(ACCENT)))
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(Dialog::Room(e)) = &mut v.dialog {
                            e.heat.hidden = !e.heat.hidden;
                            cx.notify();
                        }
                    })),
            )
            .child(
                button("room-zone", tr("Exclude area"))
                    .when(self.tool == Tool::Exclude, |b| {
                        b.bg(color(SELECTED)).text_color(color(ACCENT))
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(Dialog::Room(e)) = &mut v.dialog
                            && e.checking.is_none()
                        {
                            e.tool = Tool::Exclude;
                            e.heat.draft = None;
                            cx.notify();
                        }
                    })),
            )
            .when(
                !self.layout.blocked.is_empty() || self.heat.draft.is_some(),
                |r| {
                    r.child(
                        button("room-unblock", tr("Undo area")).on_click(cx.listener(
                            |v, _, _, cx| {
                                if let Some(Dialog::Room(e)) = &mut v.dialog
                                    && e.checking.is_none()
                                {
                                    if e.heat.draft.is_none() {
                                        let before = e.snapshot();
                                        e.layout.blocked.pop();
                                        e.remember(before);
                                    }
                                    e.heat.invalidate();
                                    cx.notify();
                                }
                            },
                        )),
                    )
                },
            );
        let mut message = String::new();
        if let Some(map) = self.heat.visible(&self.layout) {
            if let Some(best) = map.best {
                let gap = best.degrees.round() as u32;
                let far = self.units.distance(best.farthest);
                let unit = self.units.symbol();
                let [x, y] = best.point.map(|n| self.units.distance(n));
                message = crate::i18n::tr_format!(
                    "Best · {x}, {y} {unit} · minimum angle {gap}° · farthest seat {far} {unit}",
                    [x, y, unit, gap, far]
                );
                if best.point != self.layout.mic {
                    row = row.child(button("room-accept", tr("Use best position")).on_click(
                        cx.listener(|v, _, _, cx| {
                            if let Some(Dialog::Room(e)) = &mut v.dialog
                                && e.checking.is_none()
                                && let Some(best) = e.heat.visible(&e.layout).and_then(|m| m.best)
                            {
                                e.tool = Tool::Microphone;
                                e.place(best.point);
                                cx.notify();
                            }
                        }),
                    ));
                }
            } else if self.layout.seats.len() >= 2 {
                message = tr("No clear position. Adjust seats or exclusions.").into();
            } else {
                message = tr("Place two or more seats to compare microphone positions.").into();
            }
        }
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(row)
            .when(!message.is_empty(), |d| d.child(label(message)))
            .when(self.tool == Tool::Exclude, |d| {
                d.child(label(tr(
                    "Drag or select opposite corners to exclude a rectangle.",
                )))
            })
    }
}
