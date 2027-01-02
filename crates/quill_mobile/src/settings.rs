//! Keep the saved device defaults separate from the server appearance. The same swatch numbers work on desktop.
use super::*;

pub(super) const VISION: [&str; 5] = [
    "Standard",
    "Deuteranopia",
    "Tritanopia",
    "Protanopia",
    "Monochrome",
];
use quill_design::transcript::{SWATCH_ROWS, SWATCHES, Swatch};

/// Presentation options for this device only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub(super) vision: usize,
    pub(super) zoom: usize,
    pub(super) theme: usize,
    pub(super) light: bool,
    pub(super) contrast: bool,
    pub(super) follow: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            vision: 0,
            zoom: 0,
            theme: 0,
            light: false,
            contrast: false,
            follow: true,
        }
    }
}

impl Preferences {
    #[cfg(any(target_os = "android", test))]
    pub(super) fn encode(self) -> i32 {
        self.zoom as i32
            | ((self.vision as i32) << 8)
            | (i32::from(!self.follow) << 16)
            | ((self.theme as i32) << 17)
            | (i32::from(self.light) << 23)
            | (i32::from(self.contrast) << 24)
    }

    #[cfg(any(target_os = "android", test))]
    pub(super) fn decode(bits: i32) -> Self {
        Self {
            zoom: (bits as usize & 0xff).min(6),
            vision: ((bits >> 8) as usize & 0xff).min(VISION.len() - 1),
            theme: ((bits >> 17) as usize & 63).min(quill_design::themes().len()),
            light: bits & (1 << 23) != 0,
            contrast: bits & (1 << 24) != 0,
            follow: bits & (1 << 16) == 0,
        }
    }

    pub(super) fn text_size(self) -> f32 {
        16. + self.zoom as f32 * 2.
    }

    pub(super) fn colour(self, number: u8) -> u32 {
        match number {
            n @ 1..=10 => SWATCHES[self.vision][usize::from(n - 1)],
            _ if self.vision == 4 => colours().text,
            _ => colours().secondary,
        }
    }
}

impl Reader {
    pub(super) fn save_settings(&mut self) {
        #[cfg(target_os = "android")]
        android::save(self.prefs);
        self.transcript
            .remeasure_items(0..self.transcript.item_count());
    }

    pub(super) fn setting_toggle(
        id: &'static str,
        name: &'static str,
        active: bool,
    ) -> gpui::Stateful<Div> {
        let p = colours();
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(name)
            .aria_toggled(active.into())
            .min_h(px(metrics::TOUCH))
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .rounded_lg()
            .bg(rgb(p.panel))
            .child(div().flex_1().min_w_0().child(name))
            .child(
                div()
                    .w(px(42.))
                    .h(px(24.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(3.))
                    .rounded_full()
                    .bg(rgb(if active { p.accent } else { p.border }))
                    .when(active, |v| v.justify_end())
                    .child(div().size(px(18.)).rounded_full().bg(rgb(if active {
                        p.paper
                    } else {
                        p.muted
                    }))),
            )
    }

    pub(super) fn settings(&self, cx: &Context<Self>) -> Div {
        if self.server_presentation() != Some(quill_design::plugins::Presentation::Modal)
            && let Some(form) = self.plugin_form(cx)
        {
            return form;
        }
        let p = self.display();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .child(
                card()
                    .flex_row()
                    .items_center()
                    .py_1()
                    .px_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(p.text_size()))
                            .child(tr("Transcript text zoom")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap_1()
                            .child(
                                Self::button("smaller", "−", false, cx, |r| {
                                    r.prefs.zoom = r.prefs.zoom.saturating_sub(1);
                                    r.save_settings();
                                })
                                .aria_label(tr("Zoom out")),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .text_color(rgb(colours().muted))
                                    .child(gpui::text!(format!(
                                        "{}%",
                                        (p.text_size() * 6.25).round() as usize
                                    ))),
                            )
                            .child(
                                Self::button("larger", "+", false, cx, |r| {
                                    r.prefs.zoom = (r.prefs.zoom + 1).min(6);
                                    r.save_settings();
                                })
                                .aria_label(tr("Zoom in")),
                            ),
                    ),
            )
            .child(
                Self::setting_toggle("follow-setting", tr("Follow live"), p.follow).on_click(
                    cx.listener(|s, _, _, cx| {
                        s.prefs.follow = !s.prefs.follow;
                        if s.session().is_some_and(|session| session.live) {
                            s.transcript.set_follow_mode(if s.prefs.follow {
                                FollowMode::Tail
                            } else {
                                FollowMode::Normal
                            });
                        }
                        s.save_settings();
                        cx.notify();
                    }),
                ),
            )
            .child(self.appearance_settings(cx))
            .child(
                card()
                    .child(gpui::text!(tr("Sticky note colours")))
                    .children(SWATCH_ROWS.map(|row| {
                        div()
                            .flex()
                            .gap_1()
                            .children(row.into_iter().filter_map(|number| {
                                let palette = colours();
                                let chip = Swatch::new(number, p.vision, palette.panel)?;
                                Some(
                                    Controls::new(palette, 1.25)
                                        .swatch(chip, false)
                                        .flex_1()
                                        .h(px(26.)),
                                )
                            }))
                    })),
            )
            .child(label(format!(
                "Power Word Quill   ·   Android {}",
                option_env!("PWQ_ANDROID_RELEASE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
            )))
    }

    pub(super) fn swatches(
        &self,
        mut sheet: Div,
        current: u8,
        cx: &Context<Self>,
        choose: fn(&mut Self, u8),
    ) -> Div {
        let palette = colours();
        let controls = Controls::new(palette, 1.25);
        let vision = self.display().vision;
        for row in SWATCH_ROWS {
            sheet = sheet.child(div().flex().children(row.into_iter().filter_map(|number| {
                let chip = Swatch::new(number, vision, palette.panel)?;
                Some(
                    div()
                        .id(("swatch", usize::from(number)))
                        .role(Role::Button)
                        .aria_label(format!("{} {number}", tr("Sticky note colour")))
                        .aria_selected(number == current)
                        .flex_1()
                        .h(px(quill_design::metrics::TOUCH))
                        .p(px(3.))
                        .child(controls.swatch(chip, number == current).size_full())
                        .on_click(cx.listener(move |reader, _, _, cx| {
                            choose(reader, number);
                            cx.notify();
                        })),
                )
            })));
        }
        sheet
    }

    fn choose(&mut self, number: u8) {
        if let Some(Dialog::Colour(id)) = self.dialog.take()
            && let Some(client) = &self.client
            && self
                .state
                .lines
                .iter()
                .flat_map(|line| &line.notes)
                .any(|note| note.id == id)
        {
            client.set_colour(&id, number);
        }
    }

    pub(super) fn modal(&self, dialog: &Dialog, cx: &Context<Self>) -> impl IntoElement + use<> {
        let mut sheet = card().max_w(px(360.)).w_full().gap_2();
        match dialog {
            Dialog::Correction(editor) => sheet = self.correction_sheet(sheet, editor, cx),
            Dialog::Forget => {
                sheet = sheet.child(title(if self.remote {"Sign out of PWQ Server?"} else {"Forget desktop?"}))
                    .child(label(if self.remote {"This clears the saved server token, downloads and server note colours from your phone. Your Local Sync pairing stays intact."} else {"This removes the pairing, saved sessions and local colours from this phone."}))
                    .child(Self::button("confirm", "Forget and clear", true, cx, |s| {
                        s.dialog = None;
                        if let Some(client) = &s.client { client.forget(); }
                    }));
            }
            Dialog::Colour(id) => {
                let current = self
                    .state
                    .lines
                    .iter()
                    .flat_map(|line| &line.notes)
                    .find(|note| note.id == *id)
                    .map_or(0, |note| note.colour);
                sheet = sheet
                    .child(title(tr("Sticky note colour")))
                    .child(label(tr("Private on this device")));
                sheet = self.swatches(sheet, current, cx, Self::choose);
                if let Some(draft) = self.state.highlight_correction(id) {
                    let colour = draft.colour().unwrap_or_default();
                    let choice = if colour == 0 {
                        tr("Theme quill").to_owned()
                    } else {
                        colour.to_string()
                    };
                    let target = id.clone();
                    sheet = sheet
                        .child(label(format!(
                            "{} · {} {choice}",
                            tr("Server copy"),
                            tr("Colour")
                        )))
                        .child(Self::button(
                            "edit-server-note",
                            format!("{} · {}", tr("Edit entry"), tr("Server copy")),
                            false,
                            cx,
                            move |s| {
                                if let Some(draft) = s.state.highlight_correction(&target) {
                                    s.open_correction(draft, None);
                                }
                            },
                        ));
                }
                sheet = sheet.child(Self::button(
                    "theme",
                    if self.remote {
                        tr("Use server colour")
                    } else {
                        tr("Use desktop colour")
                    },
                    false,
                    cx,
                    |s| s.choose(0),
                ));
            }
        }
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x100b13d0))
            .p_3()
            .child(
                div()
                    .id("sheet")
                    .max_h_full()
                    .w_full()
                    .max_w(px(360.))
                    .overflow_y_scroll()
                    .child(
                        sheet.when(!matches!(dialog, Dialog::Correction(_)), |view| {
                            view.child(Self::button(
                                "cancel-dialog",
                                tr("Cancel"),
                                false,
                                cx,
                                |s| s.dialog = None,
                            ))
                        }),
                    ),
            )
    }
}
