//! Common swatch face for the desktop picker, browser canvas and Android.
use super::*;
use quill_design::transcript::Swatch;

impl Controls {
    /// The host supplies its own hit target, focus state and accessible name.
    pub fn swatch(self, chip: Swatch, selected: bool) -> Div {
        div()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(chip.fill))
            .rounded(px(4.))
            .text_color(rgb(chip.foreground))
            .when_some(chip.outline, |face, ink| {
                face.border_1().border_color(rgb(ink))
            })
            .when(chip.numbered, |face| {
                face.font_weight(gpui::FontWeight::BOLD)
                    .text_size(px(12. * self.scale))
                    .line_height(px(14. * self.scale))
                    .child(chip.number.to_string())
            })
            .when(selected, |face| {
                if chip.numbered {
                    face.child(
                        div()
                            .absolute()
                            .top(px(-3.))
                            .right(px(-3.))
                            .rounded_full()
                            .bg(rgb(self.palette.panel))
                            .child(self.glyph(Glyph::Check.path(), 12., self.palette.text)),
                    )
                } else {
                    face.child(self.glyph(Glyph::Check.path(), 18., chip.foreground))
                }
            })
    }
}
