use super::*;
use quill_core::spatial::{Room, SizeError};

#[derive(Default, Clone, Copy)]
pub(super) struct Units(pub bool);

impl Units {
    pub(super) fn symbol(self) -> &'static str {
        if self.0 { "in" } else { "cm" }
    }
    pub(super) fn distance(self, cm: f32) -> String {
        let number = if self.0 { cm / 2.54 } else { cm };
        format!("{number:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }
    fn read(self, text: &str, original: f32) -> Option<f32> {
        // Reapplying a rounded display value must not resize the underlying plan.
        if text.trim() == self.distance(original) {
            return Some(original);
        }
        let text = text.trim().replace(',', ".");
        let value = if self.0 {
            let inches = text.trim_end_matches('"').trim_end();
            let value = if let Some((ft, rest)) = inches.split_once('\'') {
                let feet = ft.trim().parse::<f32>().ok()?;
                let extra = if rest.trim().is_empty() {
                    0.
                } else {
                    rest.trim().parse::<f32>().ok()?
                };
                if feet < 0. || !(0. ..12.).contains(&extra) {
                    return None;
                }
                feet * 12. + extra
            } else {
                inches.parse::<f32>().ok()?
            };
            value * 2.54
        } else {
            text.parse::<f32>().ok()?
        };
        (value.is_finite() && value > 0.).then_some(value)
    }
}

pub(super) struct Dimensions {
    fields: [Field; 5],
    snap: bool,
}

fn sizes(layout: &Layout) -> [f32; 5] {
    let [w, d] = layout.table_size();
    [
        w,
        d,
        layout.room.size[0],
        layout.room.size[1],
        layout.room.grid,
    ]
}

impl Editor {
    pub(super) fn preview_grid(&self, cx: &Context<Desktop>) -> Room {
        let mut room = self.layout.room;
        if let Some(edit) = &self.dimensions {
            room.snap = edit.snap;
            if let Some(grid) = self.units.read(edit.fields[4].read(cx).as_str(), room.grid) {
                room.grid = grid;
            }
        }
        room
    }

    pub(super) fn measurements(&self, cx: &Context<Desktop>) -> Div {
        let unit = self.units.symbol();
        let [w, d, r, s, g] = sizes(&self.layout).map(|n| self.units.distance(n));
        let Some(edit) = &self.dimensions else {
            return div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_2()
                .child(
                    button("dimensions", tr("Edit dimensions")).on_click(cx.listener(
                        |v, _, window, cx| {
                            if let Some(Dialog::Room(e)) = &mut v.dialog
                                && e.checking.is_none()
                            {
                                let fields =
                                    sizes(&e.layout).map(|n| field(e.units.distance(n), cx));
                                window.focus(&fields[0].focus_handle(cx), cx);
                                e.heat.draft = None;
                                e.cursor = None;
                                e.view.drag = None;
                                if e.tool == Tool::Pan {
                                    e.tool = Tool::Add;
                                }
                                e.dimensions = Some(Dimensions {
                                    fields,
                                    snap: e.layout.room.snap,
                                });
                                cx.notify();
                            }
                        },
                    )),
                )
                .child(label(crate::i18n::tr_format!(
                    "Table {w} × {d} · Room {r} × {s} · Grid {g} {unit}",
                    [w, d, r, s, g, unit]
                )))
                .child(
                    button("room-snap", tr("Snap to grid"))
                        .aria_selected(self.layout.room.snap)
                        .when(self.layout.room.snap, |b| {
                            b.bg(color(SELECTED)).text_color(color(ACCENT))
                        })
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(Dialog::Room(e)) = &mut v.dialog
                                && e.can_edit_plan()
                            {
                                let before = e.snapshot();
                                e.layout.room.snap = !e.layout.room.snap;
                                e.cursor = None;
                                e.remember(before);
                                cx.notify();
                            }
                        })),
                );
        };
        let titles = [
            tr("Table width"),
            tr("Table depth"),
            tr("Room width"),
            tr("Room depth"),
            tr("Grid spacing"),
        ];
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(titles.into_iter().enumerate().map(|(i, title)| {
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .gap_1()
                            .child(label(format!("{title} ({unit})")))
                            .child(
                                input(("room-size", i), &edit.fields[i], title).capture_action(
                                    cx.listener(|v, _: &gpui_base::input::Enter, _, cx| {
                                        cx.stop_propagation();
                                        v.apply_dimensions(cx);
                                    }),
                                ),
                            )
                    })),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().w(px(200.)).child(
                        option_switch("edit-snap", tr("Snap to grid"), edit.snap).on_click(
                            cx.listener(|v, _, _, cx| {
                                if let Some(Dialog::Room(e)) = &mut v.dialog
                                    && let Some(edit) = &mut e.dimensions
                                {
                                    edit.snap = !edit.snap;
                                    e.cursor = None;
                                    cx.notify();
                                }
                            }),
                        ),
                    ))
                    .child(div().flex_1())
                    .child(button("cancel-sizes", tr("Cancel")).on_click(cx.listener(
                        |v, _, _, cx| {
                            if let Some(Dialog::Room(e)) = &mut v.dialog {
                                e.cursor = None;
                                e.dimensions = None;
                                v.error = None;
                                cx.notify();
                            }
                        },
                    )))
                    .child(
                        button("apply-sizes", tr("Apply dimensions"))
                            .bg(color(ACCENT))
                            .text_color(color(BACKGROUND))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.apply_dimensions(cx);
                            })),
                    ),
            )
            .child(label(tr("Snap applies to new placements and moves.")))
    }

    pub(super) fn reset_view(&mut self) {
        self.view = Default::default();
        self.cursor = None;
        self.heat.invalidate();
        self.tool = Tool::Add;
    }
}

impl Desktop {
    pub(super) fn apply_dimensions(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(Dialog::Room(e)) = &mut self.dialog else {
            return false;
        };
        let Some(edit) = &e.dimensions else {
            return true;
        };
        let mut values = sizes(&e.layout);
        for (number, field) in values.iter_mut().zip(&edit.fields) {
            let Some(n) = e.units.read(field.read(cx).as_str(), *number) else {
                self.error = Some(tr("Enter positive dimensions and grid spacing.").into());
                cx.notify();
                return false;
            };
            *number = n;
        }
        let before = e.snapshot();
        let [w, d, r, s, grid] = values;
        if let Err(err) = e.layout.resize(
            [w, d],
            Room {
                size: [r, s],
                grid,
                snap: edit.snap,
            },
        ) {
            self.error = Some(
                match err {
                    SizeError::Outside => {
                        tr("The room must contain the table, seats, microphone and excluded areas.")
                    }
                    SizeError::Invalid => tr("Enter positive dimensions and grid spacing."),
                }
                .into(),
            );
            cx.notify();
            return false;
        }
        e.remember(before);
        e.dimensions = None;
        e.reset_view();
        self.error = None;
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imperial_fields_support_feet_and_preserve_unmodified_centimetres() {
        let imperial = Units(true);
        assert_eq!(imperial.read("8' 6\"", 0.), imperial.read("102", 0.));
        assert_eq!(imperial.read("8' 12\"", 0.), None);
        assert_eq!(imperial.read("NaN", 0.), None);
        assert_eq!(imperial.read("-1", 0.), None);
        assert_eq!(imperial.read(&imperial.distance(340.), 340.), Some(340.));
        assert_eq!(Units(false).read("170,5", 0.), Some(170.5));
        let settings: Settings = serde_json::from_str("{}").expect("old settings");
        assert!(!settings.imperial_units);
    }
}
