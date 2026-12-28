//! Contrast and non-colour cues for classifications and highlight choices.
//! Only display inks change. IDs, translated names and search terms stay stable.
use super::*;

pub(super) const PROFILES: [&str; 5] =
    ["", "deuteranopia", "tritanopia", "protanopia", "monochrome"];

pub(super) fn profile_name(id: &str) -> &'static str {
    match id {
        "deuteranopia" => tr("Deuteranopia"),
        "tritanopia" => tr("Tritanopia"),
        "protanopia" => tr("Protanopia"),
        "monochrome" => tr("Monochrome"),
        _ => tr("Standard"),
    }
}

pub(super) fn raw(ink: gpui::Rgba) -> u32 {
    u32::from(ink) >> 8
}

// At least one of black or white always exceeds 4.5:1 against an opaque fill.
fn strongest(background: u32) -> u32 {
    if palette::contrast(0, background) >= palette::contrast(0xffffff, background) {
        0
    } else {
        0xffffff
    }
}

pub(super) fn on_fill(fill: gpui::Rgba) -> gpui::Rgba {
    rgb(strongest(raw(fill)))
}

pub(super) fn readable(base: u32, surface: u32) -> u32 {
    if palette::contrast(base, surface) >= 4.5 {
        return base;
    }
    let target = strongest(surface);
    (1..20)
        .map(|step| palette::mix(base, target, step * 5))
        .find(|&ink| palette::contrast(ink, surface) >= 4.5)
        .unwrap_or(target)
}

// Delineate pale swatches on light themes and dark swatches on dark themes.
pub(super) fn swatch(fill: gpui::Rgba, surface: gpui::Rgba) -> Div {
    div()
        .flex()
        .items_center()
        .justify_center()
        .bg(fill)
        .text_color(on_fill(fill))
        .when(palette::contrast(raw(fill), raw(surface)) < 3., |s| {
            s.border_1().border_color(on_fill(surface))
        })
}

// The tint is painted over both glyphs and paper in the read-only transcript,
// but underneath all text in a note card. Reduce opacity before losing contrast.
pub(super) fn tint(base: u32, surface: u32, text: u32, over_text: bool) -> u32 {
    let max = if over_text { 26 } else { 14 };
    (1..=max)
        .rev()
        .find(|&alpha| {
            let fg = if over_text {
                palette::mix(text, base, alpha)
            } else {
                text
            };
            palette::contrast(fg, palette::mix(surface, base, alpha)) >= 4.55
        })
        .unwrap_or(0)
}

pub(super) fn preview() -> Div {
    let surface = color(BACKGROUND);
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(setting_row(
            tr("Classification"),
            div().flex().justify_end().gap_1().children(
                quill_core::classification::TAGS
                    .into_iter()
                    .enumerate()
                    .map(|(index, tag)| {
                        let title = tags::name(tag);
                        tags::tab(index, surface)
                            .rounded(px(2.))
                            .id(("tag-sample", index))
                            .w(px(32.))
                            .h(px(18.))
                            .aria_label(title)
                            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.into())).into())
                    }),
            ),
        ))
        .child(setting_row(
            tr("Highlights"),
            div().flex().flex_wrap().justify_end().gap_1().children(
                highlights::colours()
                    .into_iter()
                    .skip(1)
                    .enumerate()
                    .map(|(index, title)| {
                        highlights::sample(index, surface)
                            .id(("note-sample", index))
                            .size(px(22.))
                            .aria_label(title)
                            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.into())).into())
                    }),
            ),
        ))
        .child(
            label(tr(
                "These colours and markers apply to tags and highlights.",
            ))
            .whitespace_normal(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use palette::{Palette, contrast, mix};

    #[test]
    fn controls_labels_and_tinted_passages_retain_contrast() {
        let custom = palette::custom(store::CustomTheme {
            dark: [0x777777; 4],
            light: [0x777777; 4],
        });
        for light in [false, true] {
            for theme in palette::themes()
                .iter()
                .map(|t| t.palette(light))
                .chain([Palette::high_contrast(light), custom.palette(light)])
            {
                for (tabs, notes) in tags::TABS.iter().zip(highlights::SWATCHES) {
                    for &fill in tabs.iter().chain(&notes) {
                        assert!(contrast(fill, strongest(fill)) >= 4.5);
                    }
                    for surface in [theme.panel, theme.selected] {
                        for &fill in tabs {
                            assert!(contrast(readable(fill, surface), surface) >= 4.5);
                        }
                        for base in notes.into_iter().chain([theme.quill, theme.text]) {
                            let opacity = tint(base, surface, theme.text, true);
                            let bg = mix(surface, base, opacity);
                            assert!(contrast(mix(theme.text, base, opacity), bg) >= 4.5);
                            assert!(contrast(readable(base, bg), bg) >= 3.);
                            let card = mix(
                                theme.sidebar,
                                base,
                                tint(base, theme.sidebar, theme.text, false),
                            );
                            for ink in [
                                theme.text,
                                readable(base, card),
                                readable(theme.muted, card),
                            ] {
                                assert!(contrast(ink, card) >= 4.5);
                            }
                        }
                    }
                }
            }
        }
    }

    // Machado et al. (2009), severity 1.0, linear sRGB. Simulation belongs in
    // the tests only. These are approximations, particularly for tritan vision.
    type Matrix = [[f32; 3]; 3];
    const MODELS: [(&str, Matrix); 3] = [
        (
            "deuteranopia",
            [
                [0.367322, 0.860646, -0.227968],
                [0.280085, 0.672501, 0.047413],
                [-0.011820, 0.042940, 0.968881],
            ],
        ),
        (
            "tritanopia",
            [
                [1.255528, -0.076749, -0.178779],
                [-0.078411, 0.930809, 0.147602],
                [0.004733, 0.691367, 0.303900],
            ],
        ),
        (
            "protanopia",
            [
                [0.152286, 1.052583, -0.204868],
                [0.114503, 0.786281, 0.099216],
                [-0.003882, -0.048116, 1.051998],
            ],
        ),
    ];

    fn simulate(fill: u32, matrix: Matrix) -> [f32; 3] {
        let [r, g, b] = [fill >> 16, fill >> 8, fill].map(quill_design::linear);
        matrix.map(|[x, y, z]| (x * r + y * g + z * b).clamp(0., 1.))
    }

    fn oklab([r, g, b]: [f32; 3]) -> [f32; 3] {
        let l = (0.4122215 * r + 0.5363325 * g + 0.051446 * b).cbrt();
        let m = (0.2119035 * r + 0.6806995 * g + 0.107397 * b).cbrt();
        let s = (0.0883025 * r + 0.2817188 * g + 0.6299787 * b).cbrt();
        [
            0.2104543 * l + 0.7936178 * m - 0.0040721 * s,
            1.9779985 * l - 2.4285922 * m + 0.4505937 * s,
            0.025904 * l + 0.7827718 * m - 0.8086758 * s,
        ]
    }

    #[test]
    fn adapted_swatches_do_not_collapse_under_simulation() {
        // Distances are regression bounds for our palettes, not WCAG thresholds.
        for (id, matrix) in MODELS {
            let i = PROFILES.iter().position(|&s| s == id).expect("profile");
            for (swatches, min) in [
                (&tags::TABS[i][..], 0.17),
                (&highlights::SWATCHES[i][..], 0.12),
            ] {
                for (j, &fill) in swatches.iter().enumerate() {
                    let rgb = simulate(fill, matrix);
                    let [r, g, b] = rgb;
                    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05;
                    let ratio = if strongest(fill) == 0 {
                        y / 0.05
                    } else {
                        1.05 / y
                    };
                    assert!(ratio >= 4.5, "{id} {fill:x} marker contrast {ratio}");
                    let [l, a, b] = oklab(rgb);
                    for &other in &swatches[..j] {
                        let [l2, a2, b2] = oklab(simulate(other, matrix));
                        let delta = (l - l2).hypot(a - a2).hypot(b - b2);
                        assert!(delta >= min, "{id} {fill:x} and {other:x} distance {delta}");
                    }
                }
            }
        }
    }
}
