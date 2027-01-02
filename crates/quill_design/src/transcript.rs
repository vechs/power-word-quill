//! Shared speech grouping, classification and annotation presentation.
//! All offsets passed to the painter are UTF-8 byte offsets.
/// Text to show instead of advancing the clock during a playback stall.
pub const BUFFERING_LABEL: &str = "Buffering…";

/// Transport feedback before the recording clock is usable. The host
/// retains the upload identity and grants, and passes presentation facts only.
pub const fn playback_status(
    failed: bool,
    opening: bool,
    active: bool,
    buffering: bool,
    timed: bool,
) -> Option<&'static str> {
    if opening {
        Some("Loading…")
    } else if failed {
        Some("Unavailable")
    } else if !active {
        Some("Ready")
    } else if buffering {
        Some(BUFFERING_LABEL)
    } else if !timed {
        Some("Loading…")
    } else {
        None
    }
}

use std::ops::Range;

mod export;
pub use export::ExportInventory;
mod swatches;
pub use swatches::*;

/// One visible row. Hosts check session identity and chapter breaks before grouping.
#[derive(Clone, Copy, Debug)]
pub struct TranscriptRow<'a> {
    /// Speaker from this session's authorised transcript.
    pub speaker: &'a str,
    /// Role attributed to the speaker, if any.
    pub actor: Option<&'a str>,
    /// A non-editable event always gets its own row.
    pub event: bool,
    /// Classification code, independent of speaker and actor.
    pub tag: &'a str,
}

impl TranscriptRow<'_> {
    /// Whether two neighbours within one session share a speaker panel.
    pub fn continues(self, previous: Self) -> bool {
        !self.event
            && !previous.event
            && self.speaker == previous.speaker
            && self.actor == previous.actor
    }
}

/// Maximum visible duration in the phone waveform after playback starts.
pub const PHONE_WAVE_SECONDS: u32 = 30;

/// Classification order and default labels. Hosts translate the labels.
pub const TAGS: [(&str, &str); 6] = [
    ("ic", "In Character"),
    ("ooc", "Out of Character"),
    ("narration", "Narration"),
    ("rules", "Rules"),
    ("table", "Table Talk"),
    ("unclassified", "Unclassified"),
];

/// Unknown or missing codes always mean unclassified.
pub fn tag_index(key: &str) -> usize {
    TAGS.iter()
        .position(|(v, _)| *v == key)
        .unwrap_or(TAGS.len() - 1)
}

/// Default label for an entry, including legacy untagged entries.
pub fn tag_label(key: &str) -> &'static str {
    TAGS[tag_index(key)].1
}

/// Stable preference order for the display palettes.
pub const PROFILES: [&str; 5] = ["", "deuteranopia", "tritanopia", "protanopia", "monochrome"];

/// Classification swatches in TAGS order.
// Keep the order in classification::TAGS. The presets are display palettes,
// checked for separation under simulated colour vision deficiencies in tests.
pub const TABS: [[u32; 6]; PROFILES.len()] = [
    [0xff666d, 0xffd458, 0x50d597, 0x62afff, 0xbb8aff, 0xffffff],
    [0xe4772e, 0xfdda37, 0x44d8d5, 0x4995ee, 0xa7486e, 0xffffff],
    [0xf74042, 0xfec45c, 0x44dfaf, 0x3288ae, 0xb577b6, 0xffffff],
    [0xff7b18, 0xf6fd43, 0x68d09e, 0x3969ce, 0xdc98ff, 0xffffff],
    [0x181818, 0xd0d0d0, 0x484848, 0xa0a0a0, 0x737373, 0xffffff],
];

/// Default sticky note colours.
// Indices are persisted in highlights.json and portable archives. None follows the theme.
pub const INKS: [u32; 10] = [
    0xffcf45, 0xff903d, 0xfa5667, 0xf767b5, 0xaf83ff, 0x758dff, 0x41aeff, 0x21c6ce, 0x38c58a,
    0x97cb48,
];

/// Sticky note display swatches in the same order as INKS.
pub const SWATCHES: [[u32; 10]; PROFILES.len()] = [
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

/// Maximum contrast foreground for an opaque background.
// At least one of black or white always exceeds 4.5:1 against an opaque fill.
pub fn strongest(background: u32) -> u32 {
    if crate::contrast(0, background) >= crate::contrast(0xffffff, background) {
        0
    } else {
        0xffffff
    }
}

/// Keep small labels readable on both light and dark backgrounds.
pub fn readable(base: u32, surface: u32) -> u32 {
    if crate::contrast(base, surface) >= 4.5 {
        return base;
    }
    let target = strongest(surface);
    (1..20)
        .map(|step| crate::mix(base, target, step * 5))
        .find(|&ink| crate::contrast(ink, surface) >= 4.5)
        .unwrap_or(target)
}

/// Maximum tint percentage preserving body text contrast.
// The tint is painted over both glyphs and paper in the read-only transcript,
// but underneath all text in a note card. Reduce opacity before losing contrast.
pub fn tint(base: u32, surface: u32, text: u32, over_text: bool) -> u32 {
    let max = if over_text { 26 } else { 14 };
    (1..=max)
        .rev()
        .find(|&alpha| {
            let fg = if over_text {
                crate::mix(text, base, alpha)
            } else {
                text
            };
            crate::contrast(fg, crate::mix(surface, base, alpha)) >= 4.55
        })
        .unwrap_or(0)
}

/// Paint overlapping marks once with the most recent swatch.
// Resolve overlapping notes once, so the newest colour wins without layering opacity.
pub fn visible_spans<T: Copy>(spans: Vec<(Range<usize>, T)>) -> Vec<(Range<usize>, T)> {
    if spans.len() < 2 {
        return spans;
    }
    let mut edges: Vec<_> = spans.iter().flat_map(|(r, _)| [r.start, r.end]).collect();
    edges.sort_unstable();
    edges.dedup();
    edges
        .windows(2)
        .filter_map(|w| {
            let (_, c) = spans.iter().rev().find(|(r, _)| r.contains(&w[0]))?;
            Some((w[0]..w[1], *c))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_of_actor_and_events_break_panels_but_tag_changes_do_not() {
        let first = TranscriptRow {
            speaker: "Alex",
            actor: Some("Robin"),
            event: false,
            tag: "ic",
        };
        assert!(
            TranscriptRow {
                tag: "ooc",
                ..first
            }
            .continues(first)
        );
        assert!(
            !TranscriptRow {
                actor: None,
                ..first
            }
            .continues(first)
        );
        assert!(
            !TranscriptRow {
                speaker: "Mara",
                ..first
            }
            .continues(first)
        );
        assert!(
            !TranscriptRow {
                event: true,
                ..first
            }
            .continues(first)
        );
        assert_eq!(tag_label(""), "Unclassified");
    }

    #[test]
    fn overlapping_sticky_notes_paint_the_last_colour_once() {
        assert_eq!(
            visible_spans(vec![(0..10, 1), (2..6, 2)]),
            vec![(0..2, 1), (2..6, 2), (6..10, 1)]
        );
    }
}

/// Move one clip boundary by a tenth of a second. Preserve the other boundary
/// exactly so advancing one point cannot move a previously approved timestamp.
pub fn nudge_clip(start: f64, end: f64, duration: f64, edge: &str) -> Option<(f64, f64)> {
    if !duration.is_finite() || !(0. <= start && start < end && end <= duration) {
        return None;
    }
    let step = |v: f64, by: f64| ((v * 1000.).round() + by) / 1000.;
    let (a, b) = match edge {
        "a-" => (step(start, -100.).max(0.), end),
        "a+" => (step(start, 100.), end),
        "b-" => (start, step(end, -100.)),
        "b+" => (start, step(end, 100.).min(duration)),
        _ => return None,
    };
    (a < b && (a, b) != (start, end)).then_some((a, b))
}

#[test]
fn clip_adjustments_cannot_reverse_or_escape_the_current_recording() {
    assert_eq!(nudge_clip(0.032, 0.2012, 1., "a-"), Some((0., 0.2012)));
    assert_eq!(nudge_clip(0.7, 0.999, 1., "b+"), Some((0.7, 1.)));
    for action in ["a+", "b-", "unknown"] {
        assert_eq!(nudge_clip(0.1, 0.2, 1., action), None);
    }
    assert_eq!(nudge_clip(0.1, 0.3, 0.2, "a-"), None);
    assert_eq!(nudge_clip(0.1, 0.3, f64::NAN, "a-"), None);
}
