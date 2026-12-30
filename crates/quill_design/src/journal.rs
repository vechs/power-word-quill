//! Journal presentation shared by desktop and browser hosts.
// Compile only the portable data definitions. Pulling in the complete sync
// crate here would add native TLS and transport dependencies to browser WASM.
#[path = "../../quill_sync/src/knowledge/inline.rs"]
mod inline;
#[path = "../../quill_sync/src/knowledge/preview.rs"]
mod preview;
pub use preview::preview_text;
#[path = "../../quill_sync/src/knowledge/collections.rs"]
pub mod rules;
pub use inline::inline_links;

use crate::{Glyph, contrast, knowledge::collection_glyph, mix};
pub use rules::{CATEGORIES, COLLECTIONS, ClaimStatus, collection_tint};

/// Logical pixels for the full Journal collection index.
pub const INDEX_WIDTH: f32 = 235.;
/// Logical pixels for the narrow collection index.
pub const COMPACT_WIDTH: f32 = 188.;
/// Present discussion and sources below the article at smaller widths.
pub const INLINE_ASIDE: f32 = 900.;
/// Width of the discussion and source inspector.
pub const ASIDE_WIDTH: f32 = 308.;
/// Maximum width of the reading column.
pub const ARTICLE_WIDTH: f32 = 818.;
/// Article heading size before zoom.
pub const TITLE_SIZE: f32 = 36.;
/// Vertical space for each collection row.
pub const ROW_HEIGHT: f32 = 37.;

/// Virtual collection outside the category counts. A map is still one entry.
pub const ATLAS: usize = COLLECTIONS.len();
/// Supported magnifications for an uncropped map.
pub const MAP_ZOOM: [u8; 3] = [1, 2, 3];
/// Location covers qualify as maps even before the first pin is placed.
/// Earlier scene imports used the plural display label as their category.
pub fn location(category: &str) -> bool {
    matches!(category, "Location" | "Locations")
}

/// Localisable section labels in classification order.
pub const NAMES: [&str; COLLECTIONS.len()] = [
    "Sessions",
    "Characters",
    "Monsters",
    "Lore",
    "Locations",
    "Factions",
    "Items",
    "Quests",
    "Timeline",
    "Notebook",
];

/// Notebook covers both handouts and notes, even if a category is present.
pub fn collection_index(knowledge: bool, category: &str) -> usize {
    if !knowledge {
        return CATEGORIES.len();
    }
    match rules::collection_index(if location(category) {
        "Location"
    } else {
        category
    }) {
        i if i < CATEGORIES.len() => i,
        _ => 3, // A legacy claim can never enter the Notebook filter.
    }
}

/// Translation key for the collection heading.
pub fn collection_name(index: usize) -> &'static str {
    NAMES.get(index).copied().unwrap_or("Notebook")
}

/// Readable collection tint on the current surface.
pub fn collection_ink(index: usize, background: u32, text: u32) -> u32 {
    let tint = collection_tint(index);
    if contrast(tint, background) < 4.5 {
        mix(tint, text, 70)
    } else {
        tint
    }
}

/// Summary for one row, computed only from authorised, filtered entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CollectionRow {
    /// Translation key for the label.
    pub label: &'static str,
    /// Shared action symbol.
    pub glyph: Glyph,
    /// Entries that match the current query and state.
    pub count: usize,
}

impl CollectionRow {
    /// Use `None` to represent the entire Journal.
    pub fn new(filter: Option<usize>, counts: &[usize; COLLECTIONS.len()]) -> Self {
        if let Some(i) = filter.filter(|&i| i < counts.len()) {
            let label = collection_name(i);
            Self {
                label,
                glyph: collection_glyph(label),
                count: counts[i],
            }
        } else {
            Self {
                label: "All entries",
                glyph: Glyph::Folder,
                count: counts.iter().sum(),
            }
        }
    }
}

/// Keep the current item if visible, otherwise show the first matching entry.
pub fn selection<T: Copy + PartialEq>(entries: &[T], current: Option<T>) -> Option<T> {
    current
        .filter(|key| entries.contains(key))
        .or_else(|| entries.first().copied())
}

/// Collapse the selected section on a second click unless a search is active.
pub fn show_entries(expanded: bool, query: &str, reading: bool) -> bool {
    reading && (expanded || !query.trim().is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collection_order_and_counts_include_notes_but_never_legacy_claims_as_notes() {
        let mut counts = [0; COLLECTIONS.len()];
        for (i, category) in CATEGORIES.iter().enumerate() {
            assert_eq!(collection_index(true, category), i);
            counts[i] += 1;
            assert_eq!(
                CollectionRow::new(Some(i), &counts).glyph,
                collection_glyph(category)
            );
        }
        assert_eq!(
            collection_index(true, "Locations"),
            collection_index(true, "Location")
        );
        counts[collection_index(false, "Lore")] += 1;
        counts[collection_index(true, "Notebook")] += 1;
        assert_eq!(CollectionRow::new(None, &counts).count, 11);
        assert_eq!(CollectionRow::new(Some(3), &counts).count, 2);
        assert_eq!(CollectionRow::new(Some(9), &counts).count, 1);
        assert_eq!(selection(&[1, 2], Some(3)), Some(1));
        assert_eq!(selection(&[], Some(1)), None);
        assert!(show_entries(false, "test", true));
        assert!(!show_entries(true, "", false));
    }
}
