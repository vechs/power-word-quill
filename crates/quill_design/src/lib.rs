//! Power Word Quill design tokens and bundled glyphs, independent of the UI runtime.

pub mod board;
pub mod composer;
pub mod find;
mod glyphs;
pub mod graph;
pub mod handout;
pub mod journal;
pub mod knowledge;
pub mod library_path;
pub mod messages;
pub mod navigation;
mod palette;
pub mod pf2e;
pub mod pf2e_catalogue;
pub mod pf2e_editor;
pub mod planning;
pub mod plugins;
pub mod preferences;
pub mod sync;
pub mod timeline;
pub mod tools;
pub mod transcript;
pub mod usage;
pub mod vtt;

pub use glyphs::{Glyph, icons};
pub use palette::*;

/// Logical pixels at 100% scale. Hosts apply text zoom or platform density once.
pub mod metrics {
    /// Smallest width of the interactive Knowledge graph.
    pub const GRAPH_MIN_WIDTH: f32 = 560.;
    /// Compact desktop control height.
    pub const CONTROL: f32 = 26.;
    /// Minimum touch target on Android.
    pub const TOUCH: f32 = 48.;
    /// Standard inline pictogram.
    pub const ICON: f32 = 16.;
    /// Body text.
    pub const BODY: f32 = 14.;
    /// Secondary labels.
    pub const CAPTION: f32 = 12.;
    /// Section heading.
    pub const TITLE: f32 = 22.;
    /// Adjacent controls in a group.
    pub const GAP: f32 = 8.;
    /// Corners on cards and selection surfaces.
    pub const RADIUS: f32 = 6.;
}

/// Resolve the appearance shared by Studio, the Graph and browser styles.
pub fn studio_palette(index: usize) -> Palette {
    match index {
        1 => original_gold(true),
        2 => Palette::high_contrast(false),
        _ => original_gold(false),
    }
}
