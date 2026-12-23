use super::*;
use gpui::{Bounds, PathBuilder, canvas, fill, point, size};

// Each rune is a stroke through a 3-by-5 grid, starting at the top left.
// Keeping both alphabets here avoids relying on OS font coverage.
const RUNES: [&str; 26] = [
    "maig", "maegiokg", "cka", "amcgmo", "maigc", "macg", "aomc", "amioc", "bn", "cfkg", "mgcgo",
    "mae", "maieco", "maoc", "kegik", "macig", "kmcgk", "macgio", "cekio", "gbihn", "amco", "ankc",
    "amgeoc", "agbim", "ahchm", "ackmo",
];
const PIXELS: [[u8; 5]; 26] = [
    [14, 17, 31, 17, 17],
    [30, 17, 30, 17, 30],
    [15, 16, 16, 16, 15],
    [30, 17, 17, 17, 30],
    [31, 16, 30, 16, 31],
    [31, 16, 30, 16, 16],
    [15, 16, 23, 17, 15],
    [17, 17, 31, 17, 17],
    [14, 4, 4, 4, 14],
    [7, 2, 2, 18, 12],
    [17, 18, 28, 18, 17],
    [16, 16, 16, 16, 31],
    [17, 27, 21, 17, 17],
    [17, 25, 21, 19, 17],
    [14, 17, 17, 17, 14],
    [30, 17, 30, 16, 16],
    [14, 17, 21, 18, 13],
    [30, 17, 30, 18, 17],
    [15, 16, 14, 1, 30],
    [31, 4, 4, 4, 4],
    [17, 17, 17, 17, 14],
    [17, 17, 17, 10, 4],
    [17, 17, 21, 27, 17],
    [17, 10, 4, 10, 17],
    [17, 10, 4, 4, 4],
    [31, 2, 4, 8, 31],
];

fn draw(text: &str, arcade: bool, heading: bool, bounds: Bounds<Pixels>, w: &mut Window) {
    let width = bounds.size.width.as_f32();
    let line = bounds.size.height.as_f32();
    let step = (width / text.len() as f32).min(line * if heading { 0.59 } else { 0.42 });
    let height = (step * if arcade { 1.42 } else { 1.55 }).min(line * 0.71);
    let left = if heading {
        0.
    } else {
        (width - step * text.len() as f32) * 0.5
    };
    let origin = bounds.origin + point(px(left), px((line - height) * 0.5));
    let ink = w.text_style().color;
    let mut lines = PathBuilder::stroke(px((step * 0.12).max(1.)));
    for (i, b) in text.bytes().enumerate() {
        if !b.is_ascii_alphabetic() {
            continue;
        }
        let letter = (b.to_ascii_lowercase() - b'a') as usize;
        let start = origin + point(px(step * i as f32), px(0.));
        if arcade {
            for (row, bits) in PIXELS[letter].iter().enumerate() {
                for col in 0..5 {
                    if bits & (16 >> col) != 0 {
                        let p = start
                            + point(
                                px(step * (col as f32 + 0.5) / 6.),
                                px(height * row as f32 / 5.),
                            );
                        w.paint_quad(fill(
                            Bounds::new(p, size(px(step / 6.), px(height / 5.))),
                            ink,
                        ));
                    }
                }
            }
        } else {
            for (j, n) in RUNES[letter].bytes().enumerate() {
                let v = n - b'a';
                let p = start
                    + point(
                        px(step * (0.16 + f32::from(v % 3) * 0.34)),
                        px(height * f32::from(v / 3) * 0.25),
                    );
                if j == 0 {
                    lines.move_to(p);
                } else {
                    lines.line_to(p);
                }
            }
        }
    }
    if !arcade && let Ok(path) = lines.build() {
        w.paint_path(path, ink);
    }
}

impl Magic {
    // Retain the original accessible string and its size, including on hover.
    // Only fixed UI labels go through this function.
    pub(in crate::ui) fn lettering(&self, text: &'static str) -> AnyElement {
        self.inscription(text, false)
    }

    fn inscription(&self, text: &'static str, heading: bool) -> AnyElement {
        if !text.is_ascii() || !matches!(self.active, Some(Spell::Runes | Spell::Arcade)) {
            return text.into_any_element();
        }
        let arcade = self.active == Some(Spell::Arcade);
        div()
            .relative()
            .group("inscription")
            .child(
                div()
                    .opacity(0.)
                    .group_hover("inscription", |s| s.opacity(1.))
                    .child(text),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .group_hover("inscription", |s| s.opacity(0.))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |b, _, w, _| draw(text, arcade, heading, b, w),
                        )
                        .size_full(),
                    ),
            )
            .into_any_element()
    }
}

impl Desktop {
    pub(in crate::ui) fn section_title(&self, title: &'static str) -> Div {
        heading_style().child(
            div()
                .id(title)
                .role(Role::Heading)
                .aria_level(2)
                .child(self.magic.inscription(title, true)),
        )
    }
}
