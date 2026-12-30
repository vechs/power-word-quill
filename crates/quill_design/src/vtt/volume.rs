//! Compendium page boundaries in a single authorised block list. A page
//! starts at the injected title heading, including when two titles match.
use serde_json::Value;

/// Validate relay offsets before desktop converts block indices to visual rows.
#[must_use]
pub fn valid_page_starts(
    starts: &[usize],
    blocks: usize,
    is_heading: impl Fn(usize) -> bool,
) -> bool {
    (2..=blocks).contains(&starts.len())
        && blocks <= 2048
        && starts[0] == 0
        && starts.windows(2).all(|pair| pair[0] < pair[1])
        && starts.iter().all(|&i| i < blocks && is_heading(i))
}

/// Borrow one zero-based page from a combined, live pack journal. Never
/// reconstruct boundaries by searching the plain-text fallback for titles.
#[must_use]
pub fn inline_page(doc: &Value, page: usize) -> Option<&[Value]> {
    if doc["kind"] != "journal" || !doc["page"].is_null() || !doc["pageCount"].is_null() {
        return None;
    }
    let blocks = doc["blocks"].as_array()?;
    let offsets = doc["pages"].as_array()?;
    if offsets.len() > 2048 || page >= offsets.len() {
        return None;
    }
    let starts = offsets
        .iter()
        .map(|v| usize::try_from(v.as_u64()?).ok())
        .collect::<Option<Vec<_>>>()?;
    if !valid_page_starts(&starts, blocks.len(), |i| blocks[i]["kind"] == "heading") {
        return None;
    }
    let end = starts.get(page + 1).copied().unwrap_or(blocks.len());
    blocks.get(starts[page]..end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_display_the_selected_page_even_for_duplicate_titles() {
        let mut book = json!({"kind":"journal", "pages":[0,2],
            "blocks":[{"kind":"heading"},{"kind":"table"},{"kind":"heading"}]});
        assert_eq!(inline_page(&book, 0).expect("first page").len(), 2);
        assert_eq!(inline_page(&book, 1).expect("second page").len(), 1);
        assert!(inline_page(&book, 2).is_none());
        book["page"] = json!(1);
        assert!(inline_page(&book, 0).is_none());
        book["page"] = Value::Null;
        for bad in [
            json!([]),
            json!([0]),
            json!([1, 2]),
            json!([0, 1]),
            json!([0, 2, 2]),
            json!([0, 3]),
            json!([0, -1]),
            json!([0, 4294967298_u64]),
        ] {
            book["pages"] = bad;
            assert!(inline_page(&book, 0).is_none());
        }
    }
}
