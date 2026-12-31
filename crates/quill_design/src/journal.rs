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

/// Describe the result of a library read without disclosing hidden titles or counts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LibraryNotice {
    /// The host is still loading the authorised collection.
    Loading,
    /// The host has no current collection.
    Unavailable,
    /// Nothing visible and creation is permitted.
    Empty,
    /// Nothing visible and creation is unavailable.
    ReadOnly,
    /// A query or filter suppressed every visible result.
    Filtered,
}

impl LibraryNotice {
    /// Fixed localisable copy paired with a shared glyph.
    pub const fn presentation(self) -> (&'static str, Glyph) {
        match self {
            Self::Loading => ("Loading campaign entries…", Glyph::Clock),
            Self::Unavailable => (
                "Campaign entries are unavailable. Check your connection and access.",
                Glyph::CloudOffline,
            ),
            Self::Empty => ("No visible entries yet.", Glyph::Book),
            Self::ReadOnly => (
                "No entries are visible to you in this campaign.",
                Glyph::Lock,
            ),
            Self::Filtered => ("No matching materials.", Glyph::Search),
        }
    }
}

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

/// Keep a bounded return trail. Following a visited map truncates a cycle.
/// Hosts must first resolve the path against the current authorised collection.
pub fn visit_map<T: Eq>(path: &mut Vec<T>, target: T) {
    if let Some(at) = path.iter().position(|item| *item == target) {
        path.truncate(at + 1);
    } else {
        path.push(target);
        if path.len() > 16 {
            path.drain(..path.len() - 16);
        }
    }
}

#[test]
fn map_history_bounds_and_shortens_cycles() {
    let mut trail = Vec::new();
    for i in 0..20 {
        visit_map(&mut trail, i);
    }
    assert_eq!(trail.len(), 16);
    visit_map(&mut trail, 6);
    assert_eq!(trail, [4, 5, 6]);
}

/// Visible labels belong to the document text. Unlike a private pin, an
/// annotation has no identity, destination, permission or relationship.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapAnnotation<'a> {
    /// Percentage from the left edge of the cover.
    pub x: u8,
    /// Percentage from the top edge of the cover.
    pub y: u8,
    /// Display-only text supplied by the author.
    pub label: &'a str,
}

/// Read only explicit, standalone directives from the current public body.
/// Leave unrecognised lines in the text, including fenced code examples.
pub fn map_annotations(body: &str) -> impl Iterator<Item = MapAnnotation<'_>> {
    indexed_annotations(body).map(|(_, point)| point)
}

/// Replace only rendered markers with blank lines, preserving code samples,
/// unsupported syntax and the boundaries between adjacent Markdown blocks.
pub fn map_prose(body: &str) -> std::borrow::Cow<'_, str> {
    let mut markers = indexed_annotations(body).map(|(i, _)| i).peekable();
    if markers.peek().is_none() {
        return std::borrow::Cow::Borrowed(body);
    }
    let mut prose = String::with_capacity(body.len());
    for (index, line) in body.split_inclusive('\n').enumerate() {
        if markers.next_if_eq(&index).is_some() {
            prose.push('\n');
        } else {
            prose.push_str(line);
        }
    }
    std::borrow::Cow::Owned(prose)
}

fn indexed_annotations(body: &str) -> impl Iterator<Item = (usize, MapAnnotation<'_>)> {
    fn percent(value: &str) -> Option<u8> {
        let value = value.trim();
        if value.len() > 3 || !value.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        value.parse().ok().filter(|p| *p <= 100)
    }
    let mut fence = None;
    body.lines()
        .enumerate()
        .filter_map(move |(index, line)| {
            if let Some(marker) = fence {
                if line.trim().starts_with(marker) {
                    fence = None;
                }
                return None;
            }
            fence = ["```", "~~~"]
                .into_iter()
                .find(|marker| line.trim().starts_with(marker));
            let (point, label) = line.strip_prefix("@map(")?.split_once(") ")?;
            let (x, y) = point.split_once(',')?;
            let label = label.trim();
            if label.is_empty() || label.chars().count() > 80 || label.chars().any(char::is_control)
            {
                return None;
            }
            Some((
                index,
                MapAnnotation {
                    x: percent(x)?,
                    y: percent(y)?,
                    label,
                },
            ))
        })
        .take(32)
}

#[test]
fn annotation_coordinates_are_bounded_and_only_read_from_explicit_body_lines() {
    let body = "@map(0, 100) Beacon\n@map(1, 2) \n@map(+10,40) Stop\n@map(101,0) Stop\n```\n@map(3,4) Code\n```\n# @map(4,4) Header";
    assert_eq!(
        map_annotations(body).collect::<Vec<_>>(),
        [MapAnnotation {
            x: 0,
            y: 100,
            label: "Beacon"
        }]
    );
    assert_eq!(
        map_annotations(&"@map(20,30) Point\n".repeat(50)).count(),
        32
    );
}

#[test]
fn visible_map_never_hides_code_or_undrawn_markers() {
    let example = "~~~\n@map(10,30) Sample\n~~~\n";
    let pin = "@map(10,30) Bay\n";
    let body = format!("{example}{}", pin.repeat(33));
    assert_eq!(
        map_prose(&body),
        format!("{example}{}{pin}", "\n".repeat(32))
    );
}

/// Stage a public map annotation. Re-parse the result so a marker cannot be
/// hidden by a code fence or silently exceed the reader's marker limit.
pub fn place_marker(body: &str, position: &str, name: &str) -> Option<String> {
    let name = name.trim();
    if position.contains(char::is_control)
        || position.contains(')')
        || name.contains(char::is_control)
    {
        return None;
    }
    let sep = if body.ends_with('\n') || body.is_empty() {
        ""
    } else {
        "\n"
    };
    let next = format!("{body}{sep}@map({position}) {name}");
    let last = next.lines().count().checked_sub(1)?;
    (indexed_annotations(&next).last()?.0 == last).then_some(next)
}

/// Drop the chosen rendered marker. Keep duplicate labels, code and line endings intact.
pub fn remove_marker(body: &str, index: usize) -> Option<String> {
    let line = indexed_annotations(body).nth(index)?.0;
    let mut next = String::with_capacity(body.len());
    for (i, s) in body.split_inclusive('\n').enumerate() {
        if i != line {
            next.push_str(s);
        } else if s.ends_with('\n') {
            next.push('\n');
        }
    }
    Some(next)
}

#[test]
fn marker_authoring_obeys_reader_boundaries() {
    let body = "~~~\n@map(0,0) North\n~~~\n@map(0,0) North\n";
    let next = place_marker(body, "100,100", "North").expect("add");
    assert_eq!(remove_marker(&next, 1).as_deref(), Some(body));
    for (xy, label) in [
        ("50,101", "Dock"),
        ("1,2) hello", "Dock"),
        ("1,2", "a\nb"),
        ("0,0", ""),
    ] {
        assert!(place_marker(body, xy, label).is_none());
    }
    assert!(place_marker("~~~", "50,50", "Dock").is_none());
    assert!(place_marker(&body.repeat(32), "50,50", "Dock").is_none());
}
