//! Display preferences are device-local. The same swatch numbers work on desktop.
use super::*;

const VISION: [&str; 5] = [
    "Standard",
    "Deuteranopia",
    "Tritanopia",
    "Protanopia",
    "Monochrome",
];
const INKS: [u32; 10] = [
    0xffcf45, 0xff903d, 0xfa5667, 0xf767b5, 0xaf83ff, 0x758dff, 0x41aeff, 0x21c6ce, 0x38c58a,
    0x97cb48,
];
const SWATCHES: [[u32; 10]; VISION.len()] = [
    INKS,
    [
        0xfff454, 0xffab1f, 0xc8651b, 0xffc0b8, 0xb271b0, 0x5266b0, 0x1795fe, 0x77d5fc, 0x2c7f59,
        0x99b57f,
    ],
    [
        0xffcf73, 0xff9768, 0xd44155, 0xb3a2e1, 0xb4719c, 0x51629d, 0x1b93b3, 0x63cbda, 0x785a0d,
        0x97fcc5,
    ],
    [
        0xfbf45b, 0xfac587, 0xcf713e, 0xffc2e9, 0xc295f2, 0x6560ac, 0x1f76fe, 0xa4ffdd, 0x33b0a0,
        0xada91f,
    ],
    [
        0xfdfdfd, 0x999999, 0x353535, 0xd6d6d6, 0x717171, 0x141414, 0xbababa, 0x535353, 0xeaeaea,
        0x858585,
    ],
];

/// Presentation options for this device only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preferences {
    pub(super) vision: usize,
    zoom: usize,
    pub(super) follow: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            vision: 0,
            zoom: 0,
            follow: true,
        }
    }
}

impl Preferences {
    #[cfg(any(target_os = "android", test))]
    pub(super) fn encode(self) -> i32 {
        self.zoom as i32 | ((self.vision as i32) << 8) | (i32::from(!self.follow) << 16)
    }

    #[cfg(any(target_os = "android", test))]
    pub(super) fn decode(bits: i32) -> Self {
        Self {
            zoom: (bits as usize & 0xff).min(6),
            vision: ((bits >> 8) as usize & 0xff).min(VISION.len() - 1),
            follow: bits & (1 << 16) == 0,
        }
    }

    pub(super) fn text_size(self) -> f32 {
        16. + self.zoom as f32 * 2.
    }

    pub(super) fn colour(self, number: u8) -> u32 {
        match number {
            n @ 1..=10 => SWATCHES[self.vision][usize::from(n - 1)],
            _ if self.vision == 4 => INK,
            _ => QUILL,
        }
    }
}

impl Reader {
    fn save_settings(&mut self) {
        #[cfg(target_os = "android")]
        android::save(self.prefs);
        self.transcript
            .remeasure_items(0..self.transcript.item_count());
    }

    pub(super) fn settings(&self, cx: &Context<Self>) -> Div {
        let p = self.prefs;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                card()
                    .child(gpui::text!(tr("Transcript text zoom")))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                Self::button("smaller", "−", false, cx, |r| {
                                    r.prefs.zoom = r.prefs.zoom.saturating_sub(1);
                                    r.save_settings();
                                })
                                .aria_label(tr("Zoom out")),
                            )
                            .child(div().text_size(px(14.)).text_color(rgb(MUTED)).child(
                                gpui::text!(format!(
                                    "{}%",
                                    (p.text_size() * 6.25).round() as usize
                                )),
                            ))
                            .child(
                                Self::button("larger", "+", false, cx, |r| {
                                    r.prefs.zoom = (r.prefs.zoom + 1).min(6);
                                    r.save_settings();
                                })
                                .aria_label(tr("Zoom in")),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(p.text_size()))
                            .text_color(rgb(QUILL))
                            .child(gpui::text!(tr("Reading preview"))),
                    ),
            )
            .child(Self::button(
                "follow-setting",
                format!(
                    "{} · {}",
                    tr("Follow live"),
                    tr(if p.follow { "On" } else { "Off" })
                ),
                false,
                cx,
                |s| {
                    s.prefs.follow = !s.prefs.follow;
                    if s.session().is_some_and(|session| session.live) {
                        s.transcript.set_follow_mode(if s.prefs.follow {
                            FollowMode::Tail
                        } else {
                            FollowMode::Normal
                        });
                    }
                    s.save_settings();
                },
            ))
            .child(
                card()
                    .child(gpui::text!(tr("Sticky note colours")))
                    .child(
                        Self::button("vision", tr(VISION[p.vision]), true, cx, |s| {
                            s.prefs.vision = (s.prefs.vision + 1) % VISION.len();
                            s.save_settings();
                        })
                        .aria_label(format!(
                            "{} · {}",
                            tr("Colour vision"),
                            tr(VISION[p.vision])
                        ))
                        .aria_description(tr("Tap the profile to cycle colour vision options.")),
                    )
                    .child(
                        div().flex().gap_1().children(
                            SWATCHES[p.vision]
                                .iter()
                                .map(|c| div().flex_1().h(px(20.)).rounded_sm().bg(rgb(*c))),
                        ),
                    )
                    .child(label(tr("Tap the profile to cycle colour vision options."))),
            )
            .child(Self::button(
                "open-sync",
                tr("Local Sync"),
                false,
                cx,
                |s| s.goto(Page::Sync),
            ))
            .child(Self::button(
                "open-server",
                tr("PWQ Server"),
                false,
                cx,
                |s| s.goto(Page::Server),
            ))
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
        for row in 0..2 {
            sheet = sheet.child(div().flex().gap_1().children((1..=5).map(|col| {
                let number = row * 5 + col;
                let c = self.prefs.colour(number);
                let light = ((c >> 16) * 299 + (c >> 8 & 255) * 587 + (c & 255) * 114) > 128000;
                div()
                    .id(("swatch", usize::from(number)))
                    .role(Role::Button)
                    .aria_label(format!("{} {number}", tr("Sticky note colour")))
                    .aria_selected(number == current)
                    .flex_1()
                    .h(px(48.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(c))
                    .rounded_md()
                    .text_color(rgb(if light { 0 } else { 0xffffff }))
                    .when(number == current, |d| {
                        d.border_2().border_color(rgb(INK)).child("✓")
                    })
                    .when(self.prefs.vision != 0, |d| d.child(number.to_string()))
                    .on_click(cx.listener(move |reader, _, _, cx| {
                        choose(reader, number);
                        cx.notify();
                    }))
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
