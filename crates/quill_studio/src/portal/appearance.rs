//! Snapshot only the authorised display values before drawing each frame.
//! Both hosts apply the same palette and device-local text sizes.
use quill_design::{Palette, metrics};
use quill_portal::Controller;
use std::cell::Cell;
#[derive(Clone, Copy, PartialEq)]
struct Appearance {
    mode: usize,
    palette: Palette,
    vision: usize,
    zoom: [u16; 2],
    large: bool,
    reduced: bool,
}
thread_local! {
    static CURRENT:Cell<Appearance>=Cell::new(Appearance{
        mode:0,palette:quill_design::original_gold(false),vision:0,zoom:[100,100],large:false,reduced:false
    });
}
pub(super) fn sync(model: &Controller) -> bool {
    let p = model.preferences();
    let palette = p.palette();
    let next = Appearance {
        mode: if p.contrast { 2 } else { usize::from(p.light) },
        palette,
        vision: p.vision_profile(),
        zoom: model.zoom(),
        large: p.large_tags,
        reduced: p.reduce_motion,
    };
    CURRENT.replace(next) != next
}
pub(super) fn theme() -> usize {
    CURRENT.get().mode
}
pub(super) fn vision_profile() -> usize {
    CURRENT.get().vision
}
pub(super) fn palette() -> Palette {
    CURRENT.get().palette
}
pub(super) fn scale() -> f32 {
    f32::from(CURRENT.get().zoom[0]) / 100.
}
pub(super) fn dialogue() -> f32 {
    metrics::BODY * f32::from(CURRENT.get().zoom[1]) / 100.
}
pub(super) fn large() -> bool {
    CURRENT.get().large
}
pub(super) fn reduced() -> bool {
    CURRENT.get().reduced
}
pub(super) fn css() -> String {
    let scale = scale();
    format!(
        "{}--pwq-body:{}px;--pwq-caption:{}px;--pwq-title:{}px;--pwq-dialogue:{}px;",
        palette().css_variables(),
        metrics::BODY * scale,
        metrics::CAPTION * scale,
        metrics::TITLE * scale,
        dialogue()
    )
}
