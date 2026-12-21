use super::*;

// GPUI renders this single-window app, including tooltip views, on the UI thread.
thread_local! { static LIGHT: Cell<bool> = const { Cell::new(false) }; }

pub(super) fn apply(light: bool) {
    LIGHT.set(light);
}

#[derive(Clone, Copy)]
pub(super) struct Tint(u32, u32);

pub(super) const BACKGROUND: Tint = Tint(0x141917, 0xf7faf8);
pub(super) const SIDEBAR: Tint = Tint(0x1a211e, 0xe7efea);
pub(super) const PANEL: Tint = Tint(0x212b26, 0xffffff);
pub(super) const BORDER: Tint = Tint(0x35423b, 0xcdded5);
pub(super) const TEXT: Tint = Tint(0xeaf0ec, 0x162b22);
pub(super) const MUTED: Tint = Tint(0xa6b6ad, 0x486355);
pub(super) const GREEN: Tint = Tint(0xa9debf, 0x146347);
pub(super) const DANGER: Tint = Tint(0xffc2b4, 0x9e2d21);
pub(super) const ACCENT_HOVER: Tint = Tint(0xc6ead6, 0x104d36);
pub(super) const SELECTED: Tint = Tint(0x254737, 0xd8f1e3);
pub(super) const FOUNDRY: Tint = Tint(0xffc47a, 0x8d4812);
pub(super) const ENCOUNTER: Tint = Tint(0x97caff, 0x125b97);
pub(super) const HIGHLIGHT: Tint = Tint(0x486d57, 0xafdec6);

pub(super) fn color(tint: Tint) -> gpui::Rgba {
    gpui::rgb(if LIGHT.get() { tint.1 } else { tint.0 })
}

impl Desktop {
    pub(super) fn theme_toggle(&self, cx: &Context<Self>) -> Stateful<Div> {
        let light = self.settings.light_mode;
        let target = if light {
            "Switch to dark mode"
        } else {
            "Switch to light mode"
        };
        div()
            .id("theme-switch")
            .role(Role::Button)
            .aria_label(target)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .ml_2()
            .w(px(50.))
            .p(px(3.))
            .flex()
            .when(light, |track| track.justify_end())
            .rounded_full()
            .bg(color(BORDER))
            .border_1()
            .border_color(color(MUTED))
            .hover(|style| style.border_color(color(GREEN)))
            .focus_visible(|style| style.border_color(color(GREEN)))
            .child(
                div()
                    .size(px(21.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(color(GREEN))
                    .child(
                        gpui::svg()
                            .path(if light { "sun.svg" } else { "moon.svg" })
                            .size(px(15.))
                            .text_color(color(BACKGROUND)),
                    ),
            )
            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(target.into())).into())
            .on_click(cx.listener(|view, _, _, cx| {
                view.settings.light_mode = !view.settings.light_mode;
                view.result(view.settings.save(), cx);
                cx.notify();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(tint: Tint) -> f32 {
        let c = color(tint);
        let linear = |x: f32| {
            if x <= 0.04045 {
                x / 12.92
            } else {
                ((x + 0.055) / 1.055).powf(2.4)
            }
        };
        linear(c.red) * 0.2126 + linear(c.green) * 0.7152 + linear(c.blue) * 0.0722
    }

    #[test]
    fn both_palettes_keep_text_legible() {
        for light in [true, false] {
            apply(light);
            for background in [BACKGROUND, SIDEBAR, PANEL, SELECTED] {
                for text in [TEXT, MUTED, GREEN, DANGER, ENCOUNTER] {
                    let a = luminance(background);
                    let b = luminance(text);
                    assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 4.5);
                }
            }
        }
    }
}
