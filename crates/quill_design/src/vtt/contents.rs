//! A bounded reader outline. No provider fetches or persistent index.
use super::{Books, inline_page};
use serde_json::Value;

/// One visible batch of journal page links, in provider order.
#[derive(Debug, PartialEq, Eq)]
pub struct Contents {
    /// Zero-based batch, clamped after filtering.
    pub batch: usize,
    /// Number of matching batches.
    pub batches: usize,
    /// One-based ordinal and visible title. A number alone is sufficient for
    /// a large journal when only the current page has been authorised.
    pub links: Vec<(usize, String)>,
}

impl Contents {
    /// Limit each render to a short, keyboard-traversable list.
    pub const SIZE: usize = 10;

    /// Match only the open book. Directory indices, UUIDs and nested document
    /// bodies must not become search labels.
    #[must_use]
    pub fn for_book(
        books: &Books,
        docs: &[Value],
        selected: usize,
        doc: &Value,
        query: &str,
        batch: usize,
    ) -> Option<Self> {
        let row = docs.get(selected)?;
        if row["kind"] != "journal"
            || row["uuid"].as_str()?.is_empty()
            || row["uuid"] != doc["uuid"]
        {
            return None;
        }
        let query = query.trim().to_lowercase();
        let mut matches = Vec::new();
        let mut push = |n: usize, title: &str| {
            let name: String = title.trim().chars().take(128).collect();
            if query.is_empty() || n.to_string() == query || name.to_lowercase().contains(&query) {
                matches.push((n, name));
            }
        };
        if let Some(page) = books.page(selected) {
            let mut index = books.destination(selected, 1)?;
            for n in 1..=page.count {
                let row = docs.get(index)?;
                push(n, row["name"].as_str().unwrap_or_default());
                if n < page.count {
                    index = books.page(index)?.next?;
                }
            }
        } else if let Some(offsets) = doc["pages"].as_array() {
            // Validates the complete boundary list once, including every heading.
            inline_page(doc, 0)?;
            let blocks = doc["blocks"].as_array()?;
            for (i, offset) in offsets.iter().enumerate() {
                let heading = blocks.get(usize::try_from(offset.as_u64()?).ok()?)?;
                let title = heading["runs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .take(32)
                    .filter_map(|run| run["text"].as_str())
                    .flat_map(str::chars)
                    .take(128)
                    .collect::<String>();
                push(i + 1, &title);
            }
        } else {
            let total = usize::try_from(doc["pageCount"].as_u64()?).ok()?;
            let page = usize::try_from(doc["page"].as_u64()?).ok()?;
            if !(2..=10_000).contains(&total) || !(1..=total).contains(&page) {
                return None;
            }
            for n in 1..=total {
                push(
                    n,
                    if n == page {
                        doc["pageName"].as_str().unwrap_or_default()
                    } else {
                        ""
                    },
                );
            }
        }
        let batches = matches.len().div_ceil(Self::SIZE);
        let batch = batch.min(batches.saturating_sub(1));
        Some(Self {
            batch,
            batches,
            links: matches
                .into_iter()
                .skip(batch * Self::SIZE)
                .take(Self::SIZE)
                .collect(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn inline_contents_use_only_page_headings_and_never_plain_body_text() {
        let docs = [json!({"uuid":"book","kind":"journal"})];
        let mut book = json!({"uuid":"book","kind":"journal","pages":[0,2],"blocks":[
            {"kind":"heading","runs":[{"text":"The "},{"text":"Bell"}]},
            {"kind":"paragraph","runs":[{"text":"Hidden"}]},
            {"kind":"heading","runs":[{"text":"Bell"}]}]});
        let read =
            |doc: &Value, q: &str| Contents::for_book(&Books::default(), &docs, 0, doc, q, 0);
        assert_eq!(
            read(&book, "bell").expect("contents").links,
            [(1, "The Bell".into()), (2, "Bell".into())]
        );
        assert!(read(&book, "hidden").expect("filtered").links.is_empty());
        book["pages"] = json!([0, 1]);
        assert!(read(&book, "").is_none());
        let remote =
            json!({"uuid":"book","kind":"journal","page":12,"pageCount":14,"pageName":"Sea"});
        let batch =
            Contents::for_book(&Books::default(), &docs, 0, &remote, "", 500).expect("last");
        assert_eq!(batch.batch, 1);
        assert_eq!(batch.links.len(), 4);
        assert_eq!(batch.links[1], (12, "Sea".into()));
        assert_eq!(
            read(&remote, "13").expect("match").links,
            [(13, String::new())]
        );
    }
}
