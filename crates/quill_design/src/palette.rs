//! Cache palettes so transcript renders don't repeat the contrast calculations.
use serde::{Deserialize, Serialize};
/// RGB values in the same order as the bundled palettes: paper, text, die, quill.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomTheme {
    /// Colours for dark surfaces.
    pub dark: [u32; 4],
    /// Colours for light surfaces.
    pub light: [u32; 4],
}

impl Default for CustomTheme {
    fn default() -> Self {
        let [dark, light] = crate::preferences::DEFAULT_COLOURS;
        Self { dark, light }
    }
}

impl CustomTheme {
    /// The four source colours for this appearance.
    pub fn colours(self, light: bool) -> [u32; 4] {
        if light { self.light } else { self.dark }
    }
}

use std::{cell::Cell, sync::OnceLock};

/// Stable preference key for the user palette.
pub const CUSTOM: &str = "Custom";

/// Parse a six-digit RGB value with an optional leading hash.
pub fn parse_hex(raw: &str) -> Option<u32> {
    let raw = raw.trim();
    let value = raw.strip_prefix('#').unwrap_or(raw);
    if value.len() != 6 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(value, 16).ok()
}

// Paper, body text, die, quill. Keep the original artwork colours for the
// mark. Small text and actions get a contrast-adjusted ink where necessary.
#[derive(Clone, Copy, Debug)]
struct Inks(u32, u32, u32, u32);

const fn dark(die: u32, quill: u32) -> Inks {
    Inks(0x232522, 0xf8f6eb, die, quill)
}
const fn light(die: u32, quill: u32) -> Inks {
    Inks(0xf9f8f4, 0x252530, die, quill)
}

// Names are stable local settings values. Classic themes use their paired
// palettes (e.g. Mocha / Latte and Dracula / Alucard).
const BUILTINS: &[(&str, Inks, Inks)] = &[
    (
        "Original Gold",
        Inks(0x281925, 0xfff4dc, 0xffd66b, 0xffefac),
        Inks(0xfff8e9, 0x321e2e, 0x603454, 0xa36911),
    ),
    (
        "Moonmint",
        dark(0x91dfba, 0x91dfba),
        light(0x176448, 0x176448),
    ),
    (
        "Gilded Grove",
        dark(0x91dfba, 0xffc47a),
        light(0x15563e, 0xa3631b),
    ),
    (
        "Frost Rune",
        dark(0x78b7f4, 0xdbf8ff),
        light(0x235b9d, 0x147e94),
    ),
    (
        "Starweaver",
        dark(0xbea1ff, 0xffe29b),
        light(0x583894, 0x95660d),
    ),
    (
        "Phoenix Down",
        dark(0xff806c, 0xffdbb9),
        light(0xa53326, 0xb45723),
    ),
    (
        "Verdant Seal",
        dark(0x76cca9, 0xb4f0bc),
        light(0x124c3f, 0x16815f),
    ),
    (
        "Royal Script",
        dark(0xb1a4ff, 0xe4a1fa),
        light(0x352661, 0x8240a2),
    ),
    (
        "Dragonblood",
        dark(0xf68ca3, 0xf5af60),
        light(0x841e34, 0xa55c19),
    ),
    (
        "Deepwater",
        dark(0x8db9e9, 0x6adddc),
        light(0x183656, 0x007c87),
    ),
    (
        "Iron Gall",
        dark(0xdde0e8, 0xdde0e8),
        light(0x252530, 0x252530),
    ),
    (
        "Catppuccin",
        Inks(0x1e1e2e, 0xcdd6f4, 0xcba6f7, 0xf5c2e7),
        Inks(0xeff1f5, 0x4c4f69, 0x8839ef, 0xea76cb),
    ),
    (
        "Dracula",
        Inks(0x282a36, 0xf8f8f2, 0xbd93f9, 0xff79c6),
        Inks(0xfffbeb, 0x1f1f1f, 0x644ac9, 0xa3144d),
    ),
    (
        "Gruvbox",
        Inks(0x282828, 0xebdbb2, 0xfabd2f, 0xfe8019),
        Inks(0xfbf1c7, 0x3c3836, 0xb57614, 0xaf3a03),
    ),
    (
        "Tokyo Night",
        Inks(0x1a1b26, 0xc0caf5, 0x7aa2f7, 0x7dcfff),
        Inks(0xe1e2e7, 0x3760bf, 0x2e7de9, 0x007197),
    ),
    (
        "Solarized",
        Inks(0x002b36, 0x93a1a1, 0x268bd2, 0x2aa198),
        Inks(0xfdf6e3, 0x586e75, 0x268bd2, 0x2aa198),
    ),
    (
        "Everforest",
        Inks(0x2d353b, 0xd3c6aa, 0xa7c080, 0xdbbc7f),
        Inks(0xfdf6e3, 0x5c6a72, 0x8da101, 0x35a77c),
    ),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
/// Semantic colours in packed sRGB (0xRRGGBB). Use accent and secondary for readable ink.
pub struct Palette {
    /// Canvas.
    pub paper: u32,
    /// D20 artwork.
    pub die: u32,
    /// Quill artwork.
    pub quill: u32,
    /// Navigation surface.
    pub sidebar: u32,
    /// Raised surface.
    pub panel: u32,
    /// Dividers.
    pub border: u32,
    /// Body text.
    pub text: u32,
    /// Secondary text.
    pub muted: u32,
    /// Primary actions.
    pub accent: u32,
    /// Secondary actions.
    pub secondary: u32,
    /// Warnings.
    pub danger: u32,
    /// Selected row surface.
    pub selected: u32,
    /// Foundry events.
    pub foundry: u32,
    /// Encounter events.
    pub encounter: u32,
    /// Text highlight background.
    pub highlight: u32,
}

/// Mix two RGB colours, clamping the share of the second colour to 0–100 percent.
pub fn mix(a: u32, b: u32, amount: u32) -> u32 {
    let amount = amount.min(100);
    let blend = |shift: u32| {
        (((a >> shift & 255) * (100 - amount) + (b >> shift & 255) * amount + 50) / 100) << shift
    };
    blend(16) | blend(8) | blend(0)
}

/// Convert the low byte from sRGB to linear intensity.
pub fn linear(n: u32) -> f32 {
    let x = (n & 255) as f32 / 255.;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}

fn luminance(c: u32) -> f32 {
    linear(c >> 16) * 0.2126 + linear(c >> 8) * 0.7152 + linear(c) * 0.0722
}

/// Relative luminance contrast ratio between two opaque colours.
pub fn contrast(a: u32, b: u32) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

impl Palette {
    /// CSS custom property declarations for a DOM fallback or browser host.
    /// The caller chooses the selector. Only known names and RGB values are emitted.
    pub fn css_variables(self) -> String {
        use std::fmt::Write;
        let mut css = String::new();
        for (key, value) in [
            ("paper", self.paper),
            ("die", self.die),
            ("quill", self.quill),
            ("sidebar", self.sidebar),
            ("panel", self.panel),
            ("border", self.border),
            ("text", self.text),
            ("muted", self.muted),
            ("accent", self.accent),
            ("secondary", self.secondary),
            ("danger", self.danger),
            ("selected", self.selected),
            ("foundry", self.foundry),
            ("encounter", self.encounter),
            ("highlight", self.highlight),
        ] {
            write!(css, "--pwq-{key}:#{:06x};", value & 0xffffff).expect("write to string");
        }
        css
    }

    /// High-contrast variant for the selected appearance.
    pub fn high_contrast(light: bool) -> Self {
        // Keep selected rows discernible without relying on accent hue alone.
        let mut p = if light {
            Self::new(
                Inks(0xffffff, 0x000000, 0x002689, 0x590070),
                true,
                Some(0x800000),
            )
        } else {
            Self::new(
                Inks(0x000000, 0xffffff, 0xffea4b, 0x83ffff),
                false,
                Some(0xffadad),
            )
        };
        p.muted = p.text;
        p.foundry = p.secondary;
        p.encounter = p.accent;
        p
    }

    /// Animated accent palette at a fractional turn.
    pub fn disco(self, phase: f32, light: bool) -> Self {
        let rainbow = |offset: f32| {
            let channel = |shift: f32| {
                let wave = ((phase + offset + shift) * std::f32::consts::TAU).cos();
                if light {
                    (95. + 95. * wave) as u32
                } else {
                    (182. + 73. * wave) as u32
                }
            };
            channel(0.) << 16 | channel(-1. / 3.) << 8 | channel(1. / 3.)
        };
        Self::new(
            Inks(self.paper, self.text, rainbow(0.), rainbow(0.25)),
            light,
            Some(self.danger),
        )
    }

    /// Aurora accent palette.
    pub fn aurora(light: bool) -> Self {
        static PAIR: OnceLock<[Palette; 2]> = OnceLock::new();
        PAIR.get_or_init(|| {
            [
                Self::new(Inks(0x0d192b, 0xe7f8ff, 0x78f1c3, 0xdc9cff), false, None),
                Self::new(Inks(0xeaf7f7, 0x172743, 0x00675e, 0x7632a6), true, None),
            ]
        })[usize::from(light)]
    }

    /// Arcade accent palette.
    pub fn arcade(light: bool) -> Self {
        let inks = if light {
            Inks(0xfff3cd, 0x251a51, 0x7322ac, 0xac143f)
        } else {
            Inks(0x141335, 0xfff6df, 0x5df7e9, 0xffcf54)
        };
        Self::new(inks, light, None)
    }

    fn new(Inks(paper, body, die, quill): Inks, light: bool, warning: Option<u32>) -> Self {
        let (ink, page) = if light { (0, 0xffffff) } else { (0xffffff, 0) };
        // A user-provided Base16 palette may be low contrast. Keep all surfaces
        // on the same side of the foreground contrast threshold.
        let adjust = |value, towards, against| {
            (0..=100)
                .step_by(2)
                .map(|p| mix(value, towards, p))
                .find(|&candidate| contrast(candidate, against) >= 4.5)
                .unwrap_or(towards)
        };
        let surface = |c| adjust(c, page, ink);
        let paper = surface(paper);
        let tint = mix(body, die, 32);
        let sidebar = surface(mix(paper, tint, 5));
        let panel = surface(mix(paper, tint, 9));
        let border = surface(mix(paper, tint, 17));
        let selected = surface(mix(paper, die, if light { 12 } else { 18 }));
        let worst = [paper, sidebar, panel, border, selected]
            .into_iter()
            .min_by(|a, b| contrast(*a, ink).total_cmp(&contrast(*b, ink)))
            .unwrap_or(paper);
        let readable = |color| adjust(color, ink, worst);
        let text = readable(body);
        let highlight = (0..=36)
            .rev()
            .map(|p| mix(paper, quill, p))
            .find(|&c| contrast(text, c) >= 4.5)
            .unwrap_or(paper);
        Self {
            paper,
            die,
            quill,
            sidebar,
            panel,
            border,
            selected,
            text,
            highlight,
            muted: readable(mix(paper, body, 72)),
            accent: readable(die),
            secondary: readable(quill),
            danger: readable(warning.unwrap_or(if light { 0x9e2d21 } else { 0xffb8b0 })),
            foundry: readable(if light { 0x8d4812 } else { 0xffc47a }),
            encounter: readable(if light { 0x125b97 } else { 0x97caff }),
        }
    }
}

#[derive(Clone, Copy, Debug)]
/// Paired dark and light palettes.
pub struct Theme {
    /// Stable display name used by saved preferences.
    pub name: &'static str,
    dark: Palette,
    light: Palette,
    /// Only the system theme has a preferred appearance.
    pub preferred_light: Option<bool>,
}

impl Theme {
    /// Resolve the active appearance.
    pub fn palette(&self, light: bool) -> Palette {
        if light { self.light } else { self.dark }
    }

    fn stylix(value: &str) -> Option<Self> {
        let data: serde_json::Value = serde_json::from_str(value).ok()?;
        let hex = |key: &str| parse_hex(data.get(key)?.as_str()?);
        let (paper, body, accent, quill) = (
            hex("base00")?,
            hex("base05")?,
            hex("base0D")?,
            hex("base0E")?,
        );
        let preferred = luminance(paper) > luminance(body);
        let [dark, light] = [false, true].map(|light| {
            let inks = if light == preferred {
                Inks(paper, body, accent, quill)
            } else {
                let adapt = |c| mix(c, paper, 45);
                Inks(body, paper, adapt(accent), adapt(quill))
            };
            Palette::new(inks, light, hex("base08"))
        });
        Some(Self {
            name: "Stylix",
            dark,
            light,
            preferred_light: Some(preferred),
        })
    }
}

// The desktop requests the active theme on every frame. Rebuild the paired
// palettes only when a complete HEX value changes, including during preview.
/// Derive accessible tokens from editable source colours.
pub fn custom(colours: CustomTheme) -> Theme {
    thread_local! {
        static CACHE: Cell<Option<(CustomTheme, Theme)>> = const { Cell::new(None) };
    }
    if let Some((previous, theme)) = CACHE.get()
        && previous == colours
    {
        return theme;
    }
    let build = |light| {
        let [paper, text, die, quill] = colours.colours(light);
        Palette::new(Inks(paper, text, die, quill), light, None)
    };
    let theme = Theme {
        name: CUSTOM,
        dark: build(false),
        light: build(true),
        preferred_light: None,
    };
    CACHE.set(Some((colours, theme)));
    theme
}

/// Initialise the palette catalogue once, before creating the first view.
/// Hosts own discovery of any optional Base16 customisation.
pub fn initialise_themes(base16: Option<&str>) -> &'static [Theme] {
    static THEMES: OnceLock<Vec<Theme>> = OnceLock::new();
    THEMES.get_or_init(|| {
        let system = base16.and_then(Theme::stylix);
        system
            .into_iter()
            .chain(BUILTINS.iter().map(|&(name, dark, light)| Theme {
                name,
                dark: Palette::new(dark, false, None),
                light: Palette::new(light, true, None),
                preferred_light: None,
            }))
            .collect()
    })
}

/// Current catalogue. Standalone previews use the bundled themes by default.
pub fn themes() -> &'static [Theme] {
    initialise_themes(None)
}

/// Original Gold, independent of the system theme.
pub fn original_gold(light: bool) -> Palette {
    themes()
        .iter()
        .find(|t| t.name == "Original Gold")
        .expect("built-in theme")
        .palette(light)
}

/// Resolve saved preferences and the preferred appearance on first launch.
pub fn resolve(name: &str, light: bool, colours: CustomTheme) -> (Theme, bool) {
    if name == CUSTOM {
        return (custom(colours), light);
    }
    let theme = themes()
        .iter()
        .find(|t| t.name == name)
        .unwrap_or_else(|| &themes()[0]);
    let light = if name.is_empty() {
        theme.preferred_light.unwrap_or(light)
    } else {
        light
    };
    (*theme, light)
}

impl crate::preferences::Preferences {
    /// Resolve the signed-in user's appearance for the current frame.
    pub fn palette(&self) -> Palette {
        if self.contrast {
            return Palette::high_contrast(self.light);
        }
        let [dark, light] = self.custom;
        resolve(&self.theme, self.light, CustomTheme { dark, light })
            .0
            .palette(self.light)
    }

    /// Index used by the shared swatches and classification rail.
    pub fn vision_profile(&self) -> usize {
        crate::transcript::PROFILES
            .iter()
            .position(|key| *key == self.vision)
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_uses_the_same_resolved_inks_and_surfaces() {
        for light in [true, false] {
            let p = original_gold(light);
            let css = p.css_variables();
            assert_eq!(css.matches("--pwq-").count(), 15);
            assert!(css.contains(&format!("--pwq-text:#{:06x};", p.text)));
            assert!(css.contains(&format!("--pwq-panel:#{:06x};", p.panel)));
        }
    }

    #[test]
    fn high_contrast_controls_and_labels_reach_seven_to_one() {
        for light in [true, false] {
            let p = Palette::high_contrast(light);
            for surface in [p.paper, p.sidebar, p.panel, p.selected, p.border] {
                for ink in [
                    p.text,
                    p.muted,
                    p.accent,
                    p.secondary,
                    p.danger,
                    p.foundry,
                    p.encounter,
                ] {
                    assert!(contrast(ink, surface) >= 7., "{ink:x} against {surface:x}");
                }
            }
        }
    }

    #[test]
    fn hex_requires_six_rgb_digits_with_an_optional_hash() {
        assert_eq!(parse_hex("  #12aBc0  "), Some(0x12abc0));
        assert_eq!(parse_hex("000005"), Some(5));
        for invalid in [
            "",
            "#",
            "#fff",
            "#00000",
            "#12345678",
            "##abcdef",
            "+abcdef",
            "+12345",
            "12 345",
            "é1234",
            "00G00G",
        ] {
            assert_eq!(parse_hex(invalid), None);
        }
    }

    #[test]
    fn custom_preview_updates_only_the_edited_mode_and_can_be_reverted() {
        let original = CustomTheme::default();
        let mut edited = original;
        edited.dark[2] = 0x70c1fa;
        let initial = custom(original);
        let (preview, light) = resolve(CUSTOM, false, edited);
        assert!(!light);
        assert_eq!(preview.name, CUSTOM);
        assert_eq!(preview.dark.die, 0x70c1fa);
        assert_eq!(preview.light, initial.light);
        assert_eq!(custom(original).dark, initial.dark);
    }

    #[test]
    fn both_modes_keep_inks_readable_and_marks_distinct() {
        let mut names = std::collections::HashSet::new();
        for theme in themes()
            .iter()
            .copied()
            .chain([custom(CustomTheme::default())])
        {
            assert!(names.insert(theme.name));
            for (light, p) in [(true, theme.light), (false, theme.dark)] {
                assert_eq!(luminance(p.paper) > luminance(p.text), light);
                for bg in [p.paper, p.sidebar, p.panel, p.selected, p.border] {
                    for fg in [
                        p.text,
                        p.muted,
                        p.accent,
                        p.secondary,
                        p.danger,
                        p.encounter,
                        p.foundry,
                    ] {
                        assert!(
                            contrast(bg, fg) >= 4.5,
                            "{} {light} {bg:x} {fg:x}",
                            theme.name
                        );
                    }
                }
                assert!(contrast(p.text, p.highlight) >= 4.5);
            }
        }
        assert_eq!(BUILTINS.len() + 1, 18); // Six complete rows with Custom.
        let colours = CustomTheme::default();
        assert_eq!(resolve("Moonmint", false, colours).0.dark.die, 0x91dfba);
        assert_eq!(
            resolve("Royal Script", true, colours).0.light.quill,
            0x8240a2
        );
        assert_eq!(resolve("missing", true, colours).0.name, themes()[0].name);
    }
    #[test]
    fn stylix_reads_hex_and_supports_the_opposite_mode() {
        let raw = r##"{"base00":"#fcfafa","base05":"181818","base0D":"0000AA","base0E":"a02543"}"##;
        let theme = Theme::stylix(raw).expect("valid Stylix palette");
        assert_eq!(theme.preferred_light, Some(true));
        assert_eq!(theme.light.paper, 0xfcfafa);
        assert_eq!(theme.dark.paper, 0x181818);
        assert_eq!(theme.light.die, 0xaa);
        assert!(Theme::stylix(&raw.replace("181818", "nothex")).is_none());
        assert!(Theme::stylix("{}").is_none());
    }
}
