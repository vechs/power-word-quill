//! Knowledge rules shared by the desktop journal and the Android companion.
//! These helpers never send the private document or its links to a peer.
mod comparison;
pub use comparison::changes;
mod collections;
mod inline;
pub use collections::{CATEGORIES, COLLECTIONS, ClaimStatus, collection_index, collection_tint};
pub use inline::inline_links;
use std::ops::Range;

/// Localisable writing prompts for a fresh private entry. Unknown categories
/// keep an empty body rather than silently choosing a different collection.
pub fn outline(category: &str) -> &'static [&'static str] {
    match category {
        "Session" => &["Summary", "Decisions", "Open questions"],
        "Character" => &["Aliases", "Affiliations", "Relationships", "Appearances"],
        "Monster" => &["Description", "Abilities", "Appearances"],
        "Lore" => &["Summary", "History", "Evidence", "Open questions"],
        "Location" => &["Description", "Characters", "Events"],
        "Faction" => &["Leadership", "Members", "Allies and enemies"],
        "Item" => &["Owner", "Acquisition", "Properties"],
        "Quest" => &["Objectives", "Progress", "Rewards"],
        "Event" => &["Participants", "Locations", "Consequences"],
        _ => &[],
    }
}

mod date;
pub use date::valid_date;

/// Resolve Notebook emphasis and translate link offsets from source bytes
/// to visible UTF-8 bytes. Each returned span is bold (true) or italic (false).
pub fn emphasis<K>(
    text: &str,
    links: &mut Vec<(Range<usize>, K)>,
) -> (String, Vec<(Range<usize>, bool)>) {
    let mut spans = vec![];
    let mut output = String::new();
    let mut removed = Vec::new();
    let mut tail = text;
    while let Some(i) = tail.find('*') {
        output.push_str(&tail[..i]);
        tail = &tail[i..];
        let bold = tail.starts_with("**");
        let delim = if bold { "**" } else { "*" };
        let Some((value, rest)) = tail[delim.len()..].split_once(delim) else {
            break;
        };
        if value.is_empty() {
            output.push_str(delim);
            tail = &tail[delim.len()..];
            continue;
        }
        // Link ranges refer to the original UTF-8 text, including Markdown.
        // Track removed ASCII delimiter bytes to keep click targets aligned.
        let start = output.len();
        let marker = text.len() - tail.len();
        removed.extend(marker..marker + delim.len());
        let closing = marker + delim.len() + value.len();
        removed.extend(closing..closing + delim.len());
        output.push_str(value);
        spans.push((start..output.len(), bold));
        tail = rest;
    }
    output.push_str(tail);
    for (link, _) in links.iter_mut() {
        link.start -= removed.partition_point(|&i| i < link.start);
        link.end -= removed.partition_point(|&i| i < link.end);
    }
    links.retain(|(range, _)| !range.is_empty());
    (output, spans)
}

/// First visible line of a Markdown body, bounded by Unicode scalar count.
pub fn preview_text(body: &str, limit: usize) -> String {
    let line = body
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .trim_start_matches(['#', '>', ' ']);
    let visible;
    let line = if line.contains('*') {
        visible = emphasis::<()>(line, &mut Vec::new()).0;
        visible.as_str()
    } else {
        line
    };
    if let Some((end, _)) = line.char_indices().nth(limit) {
        format!("{}…", &line[..end])
    } else {
        line.to_owned()
    }
}

/// Suggest unlinked titles in reading order. The caller supplies only private
/// records in the open campaign. Resolve the longest names and ambiguity before
/// excluding existing links, so "North Pier" never suggests "Pier" by mistake.
pub fn suggested_links<K: Copy + Ord>(
    text: &str,
    entries: &[(&str, K)],
    current: K,
    linked: &[K],
) -> Vec<K> {
    suggested_mentions(text, entries, current, linked)
        .1
        .into_iter()
        .map(|(_, key)| key)
        .collect()
}

/// Return one short passage around each unlinked title, in reading order.
/// Quoted text uses the visible wiki label. Resolve only private entries in
/// the active campaign and keep these excerpts out of shared records.
pub fn mention_excerpts<K: Copy + Ord>(
    body: &str,
    entries: &[(&str, K)],
    current: K,
    linked: &[K],
) -> Vec<(K, String)> {
    let (text, spans) = suggested_mentions(body, entries, current, linked);
    spans
        .into_iter()
        .map(|(range, id)| {
            let start = text[..range.start]
                .char_indices()
                .rev()
                .nth(35)
                .map_or(0, |(i, _)| i);
            let end = text[range.end..]
                .char_indices()
                .nth(36)
                .map_or(text.len(), |(i, _)| i + range.end);
            let excerpt = format!(
                "{}{}“{}”{}{}",
                if start > 0 { "…" } else { "" },
                &text[start..range.start],
                preview_text(&text[range.clone()], 60),
                &text[range.end..end],
                if end < text.len() { "…" } else { "" },
            )
            .replace(['\n', '\r'], " ");
            (id, excerpt)
        })
        .collect()
}

/// Return the rendered draft and the first unlinked occurrence of each unique
/// title or alias in reading order. Ranges refer to UTF-8 bytes after resolving
/// wiki labels. Supply only private records from the active campaign.
pub fn suggested_mentions<K: Copy + Ord>(
    text: &str,
    entries: &[(&str, K)],
    current: K,
    linked: &[K],
) -> (String, Vec<(Range<usize>, K)>) {
    let mut candidates: Vec<_> = entries
        .iter()
        .copied()
        .filter(|(title, _)| !title.trim().is_empty() && text.contains(title))
        .collect();
    if candidates.is_empty() {
        return (text.to_owned(), vec![]);
    }
    candidates.sort_unstable_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.cmp(b)));
    candidates.dedup();
    let mut seen = std::collections::BTreeSet::from_iter(linked.iter().copied());
    seen.insert(current);
    let (rendered, mut spans) = inline_links(text, &candidates);
    spans.retain(|(_, key)| seen.insert(*key));
    (rendered, spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_collection_has_an_outline_except_freeform_notes() {
        assert!(
            CATEGORIES
                .iter()
                .all(|category| outline(category).len() >= 3)
        );
        assert!(outline("Notebook").is_empty());
    }

    #[test]
    fn suggested_mentions_return_the_visible_label_and_one_match_per_record() {
        let titles = [
            ("灯台", 1),
            ("灯台", 1),
            ("Beacon", 1),
            ("Bay", 2),
            ("Bay", 3),
        ];
        let (text, spans) = suggested_mentions("At [[灯台|項目 α]]. Beacon, Bay.", &titles, 4, &[]);
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].1, 1);
        assert_eq!(&text[spans[0].0.clone()], "項目 α");
    }

    #[test]
    fn suggestions_respect_boundaries_aliases_duplicates_and_existing_links() {
        let titles = [
            ("Pier", 1),
            ("North Pier", 2),
            ("Bell", 3),
            ("Bell", 4),
            ("Quay", 5),
            ("灯台", 6),
            ("Beacon", 7),
        ];
        let body =
            "Pierce at North Pier. Bell. [[Bell|Beacon]] [[灯台|Tower]] Quay and Beacon, 灯台.";
        assert_eq!(suggested_links(body, &titles, 5, &[2]), [6, 7]);
        assert_eq!(
            suggested_links("North Pier, Pier. North Pier", &titles, 8, &[]),
            [2, 1]
        );
    }

    #[test]
    fn status_order_and_wire_values_match_existing_records() {
        for (i, status) in ClaimStatus::ALL.into_iter().enumerate() {
            assert_eq!(
                serde_json::to_value(status).expect("serialize status"),
                ClaimStatus::WIRE[i]
            );
            assert_eq!(ClaimStatus::from_label(status.label_key()), status);
            assert_eq!(ClaimStatus::DEFAULTS[status.lane()].lane(), status.lane());
        }
        assert_eq!(ClaimStatus::from_label("missing").lane(), 1);
        assert_eq!(COLLECTIONS[CATEGORIES.len()], "Notebook");
    }

    #[test]
    fn date_rules_validate_leap_years_and_canonical_storage() {
        for invalid in [
            "1900-02-29",
            "2026-02-29",
            "2026-04-31",
            "2026-11-00",
            "2026-13-01",
            "2026-+1-02",
            "2026-1-01",
            "2026-🎲",
        ] {
            assert!(!valid_date(invalid));
        }
        for valid in ["2000-02-29", "2028-02-29", "2026-10-31"] {
            assert!(valid_date(valid));
        }
    }

    #[test]
    fn unclosed_brackets_stay_literal_and_do_not_block_plain_links() {
        let (text, spans) = inline_links("[[Beacon", &[("Beacon", 1)]);
        assert_eq!(text, "[[Beacon");
        assert_eq!(spans, [(2..8, 1)]);
    }

    #[test]
    fn preview_handles_multibyte_ranges_and_markdown() {
        assert_eq!(preview_text("> **日本語** and *stars*", 5), "日本語 a…");
        assert_eq!(preview_text("**Blue** *lights*", 11), "Blue lights");
        assert_eq!(
            preview_text("Unfinished **phrase", 40),
            "Unfinished **phrase"
        );
        assert_eq!(preview_text("\n## 日本語\ntext", 2), "日本…");
    }
}
