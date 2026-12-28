use quill_design::{
    Palette, mix,
    transcript::{PROFILES, SWATCHES, TABS, readable, tag_index, tint},
};
use quill_portal::Node;

// The server uses 1–10 for sticky notes and 0 for the theme quill.
// A card and its inline excerpt should always use the same tint.
pub(super) fn sticky_colours(n: &Node, p: Palette) -> (u32, u32) {
    let profile = super::vision_profile();
    let ink = n
        .value
        .parse::<usize>()
        .ok()
        .and_then(|v| v.checked_sub(1))
        .and_then(|i| SWATCHES[profile].get(i))
        .copied()
        .unwrap_or_else(|| {
            if PROFILES[profile] == "monochrome" {
                p.text
            } else {
                p.quill
            }
        });
    let bg = mix(p.panel, ink, tint(ink, p.panel, p.text, false));
    (readable(ink, bg), bg)
}

pub(super) fn classification(n: &Node, p: Palette) -> u32 {
    readable(TABS[super::vision_profile()][tag_index(&n.value)], p.panel)
}
