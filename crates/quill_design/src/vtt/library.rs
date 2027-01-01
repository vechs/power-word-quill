//! A single level of the GM's Campaign Library. Names are display data only.
//! Indices always refer to the original authorised snapshot, even after sorting.
use crate::{Glyph, knowledge::collection_glyph};
use std::collections::BTreeMap;

/// Category labels and artwork follow Journal where a corresponding type exists.
pub fn creation_category(kind: &str) -> (&'static str, Glyph) {
    match kind {
        "item" => ("Items", collection_glyph("Items")),
        "monster" => ("Monsters", collection_glyph("Monsters")),
        "encounter" => ("Encounters", Glyph::Flag),
        _ => ("Other", Glyph::Note),
    }
}

/// The immediate children of a collection, with recursive folder counts.
#[derive(Default, Debug)]
pub struct CampaignLibrary<'a> {
    /// Child folder labels and count of all their matching descendants.
    pub folders: BTreeMap<&'a str, usize>,
    /// Entries in this folder, grouped by category, sorted by display name.
    pub categories: BTreeMap<&'a str, Vec<usize>>,
}

impl<'a> CampaignLibrary<'a> {
    /// Project a list of (index, collection, type, title) tuples after filtering.
    pub fn at(
        path: &str,
        entries: impl Iterator<Item = (usize, &'a str, &'a str, &'a str)>,
    ) -> Self {
        let mut out = Self::default();
        let mut local = Vec::new();
        for (i, folder, kind, name) in entries {
            if path == folder {
                local.push((name.to_lowercase(), i, kind));
            } else if let Some(relative) = if path.is_empty() {
                Some(folder)
            } else {
                folder.strip_prefix(path).and_then(|s| s.strip_prefix('/'))
            } && let Some(child) = relative.split('/').next()
            {
                *out.folders.entry(child).or_default() += 1;
            }
        }
        local.sort_unstable();
        for (_, i, kind) in local {
            out.categories.entry(kind).or_default().push(i);
        }
        out
    }
}

#[test]
fn folders_respect_segment_boundaries_and_original_indices() {
    let library = CampaignLibrary::at(
        "Pier",
        [
            (2, "Pier", "item", "Token"),
            (3, "Pier/Deep", "item", "Token"),
            (4, "Pier/Deep/Water", "monster", "Eel"),
            (5, "Piers", "item", "Token"),
            (6, "Pier", "item", "astrolabe"),
            (7, "Pier", "item", "Token"),
        ]
        .into_iter(),
    );
    assert_eq!(library.folders, BTreeMap::from([("Deep", 2)]));
    assert_eq!(library.categories["item"], vec![6, 2, 7]);
}
