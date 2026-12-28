//! The same ten sticky note inks and reset action for pointer, keyboard and touch.
use super::{INKS, SWATCHES, strongest};

/// Number of columns in the fixed-colour grid.
pub const SWATCH_COLUMNS: usize = 5;
/// Stable one-based IDs. Zero follows the theme and is displayed below the grid.
pub const SWATCH_ROWS: [[u8; SWATCH_COLUMNS]; 2] = [[1, 2, 3, 4, 5], [6, 7, 8, 9, 10]];
/// Desktop hit target at 100% zoom.
pub const SWATCH_SIZE: f32 = 32.;
/// Names for search and assistive labels, in portable storage order.
pub const SWATCH_LABELS: [&str; INKS.len() + 1] = [
    "Theme quill",
    "Yellow",
    "Orange",
    "Red",
    "Pink",
    "Purple",
    "Indigo",
    "Blue",
    "Turquoise",
    "Green",
    "Lime",
];

/// A fixed colour with a high-contrast selected mark and optional numeric cue.
#[derive(Clone, Copy, Debug)]
pub struct Swatch {
    /// Stable portable number, independent of the user's palette.
    pub number: u8,
    /// Opaque sRGB colour.
    pub fill: u32,
    /// Ink for the number or check mark.
    pub foreground: u32,
    /// Use for low-contrast borders against the host surface.
    pub outline: Option<u32>,
    /// The current display profile uses labels as well as colour.
    pub numbered: bool,
}

impl Swatch {
    /// Resolve a numbered ink against the active display profile and backdrop.
    /// The theme reset and unknown numbers have no fixed swatch.
    pub fn new(number: u8, profile: usize, surface: u32) -> Option<Self> {
        let palette = SWATCHES.get(profile).unwrap_or(&INKS);
        let fill = *palette.get(usize::from(number.checked_sub(1)?))?;
        Some(Self {
            number,
            fill,
            foreground: strongest(fill),
            outline: (crate::contrast(fill, surface) < 3.).then(|| strongest(surface)),
            numbered: profile != 0 && profile < SWATCHES.len(),
        })
    }
}

/// Move the picker focus without selecting or applying a colour.
/// Both GPUI and browser key names are accepted.
pub fn swatch_destination(index: usize, key: &str) -> usize {
    const LAST: usize = INKS.len();
    let index = index.min(LAST);
    match key {
        "home" | "pageup" | "Home" | "PageUp" => 1,
        "end" | "pagedown" | "End" | "PageDown" => 0,
        "left" | "ArrowLeft" if index == 0 => LAST,
        "left" | "ArrowLeft" => index - 1,
        "right" | "ArrowRight" => (index + 1) % (LAST + 1),
        "up" | "ArrowUp" if index == 0 => SWATCH_COLUMNS + 1,
        "up" | "ArrowUp" => index.saturating_sub(SWATCH_COLUMNS),
        "down" | "ArrowDown" if index == 0 => 1,
        "down" | "ArrowDown" if index <= SWATCH_COLUMNS => index + SWATCH_COLUMNS,
        "down" | "ArrowDown" => 0,
        _ => index,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_profile_retains_the_same_number_order_contrast_and_shortcuts() {
        assert_eq!(
            SWATCH_ROWS.into_iter().flatten().collect::<Vec<_>>(),
            (1..=10).collect::<Vec<_>>()
        );
        for (profile, palette) in SWATCHES.iter().enumerate() {
            for number in SWATCH_ROWS.into_iter().flatten() {
                let index = usize::from(number);
                for surface in [0x281925, 0xffffff] {
                    let chip = Swatch::new(number, profile, surface).expect("fixed swatch");
                    assert_eq!(chip.fill, palette[index - 1]);
                    assert_eq!(chip.numbered, profile != 0);
                    assert!(crate::contrast(chip.foreground, chip.fill) >= 4.5);
                    assert!(crate::contrast(chip.outline.unwrap_or(chip.fill), surface) >= 3.);
                }
                for (key, dom) in [
                    ("up", "ArrowUp"),
                    ("left", "ArrowLeft"),
                    ("right", "ArrowRight"),
                    ("down", "ArrowDown"),
                ] {
                    assert_eq!(
                        swatch_destination(index, key),
                        swatch_destination(index, dom)
                    );
                }
            }
        }
        assert!(Swatch::new(0, 0, 0).is_none());
        assert!(Swatch::new(11, 0, 0).is_none());
    }
}
