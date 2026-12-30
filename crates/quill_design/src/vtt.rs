//! Presentation of an already authorised campaign directory. The host chooses
//! a provider per campaign and owns all credentials, permissions and page reads.
use std::collections::HashMap;

/// Accept only a live continuation from the response to this exact request.
/// Never derive cursors from document IDs or retain them across a refresh.
#[must_use]
pub fn directory_page(expected: &str, echo: &str, next: &str, truncated: bool) -> bool {
    fn valid(token: &str) -> bool {
        token.len() == 64
            && token
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    }
    echo == expected
        && (echo.is_empty() || valid(echo))
        && (next.is_empty() || truncated && valid(next) && echo != next)
}

#[cfg(test)]
#[test]
fn directory_pages_require_fresh_continuations() {
    let c = "b".repeat(64);
    assert!(directory_page("", "", &c, true));
    assert!(directory_page(&c, &c, "", false));
    assert!(!directory_page(&c, "", "", false));
    assert!(!directory_page(&c, &c, &c, true));
    assert!(!directory_page("", "", "short", true));
    assert!(!directory_page("", "", &c, false));
}

/// Protocol adapter, independent of the ruleset (e.g. PF2e).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    /// Foundry world documents. Compendium entries have their own inline pages.
    Foundry,
    /// A private, read-only preview of selected character labels.
    Owlbear,
}

impl Provider {
    /// Return an opaque grouping key, never a title or a cross-world identity.
    #[must_use]
    pub fn book(self, id: &str) -> Option<&str> {
        match self {
            Self::Owlbear => None,
            Self::Foundry => {
                let (book, page) = id.split_once(".JournalEntryPage.")?;
                let entry = book.strip_prefix("JournalEntry.")?;
                (!entry.is_empty()
                    && !entry.contains('.')
                    && !page.is_empty()
                    && !page.contains('.'))
                .then_some(book)
            }
        }
    }

    /// Campaign role only. The server rechecks membership and plan on each call.
    #[must_use]
    pub fn offers_wizard(self, role: &str) -> bool {
        match self {
            Self::Owlbear => false,
            Self::Foundry => role == "gm",
        }
    }
}

/// Positions in the current directory, never saved across refreshes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Page {
    /// One-based ordinal among visible pages.
    pub number: usize,
    /// Number of visible siblings including the current page.
    pub count: usize,
    /// Prior directory row, if any.
    pub previous: Option<usize>,
    /// Next directory row, if any.
    pub next: Option<usize>,
}

/// Multi-page navigation. Only numeric row references survive construction.
#[derive(Default, Debug)]
pub struct Books(HashMap<usize, Page>);

impl Books {
    /// Index visible journal rows once, preserving provider order across filters.
    #[must_use]
    pub fn index<'a>(provider: Provider, rows: impl Iterator<Item = (usize, &'a str)>) -> Self {
        let mut books = HashMap::<_, Vec<usize>>::new();
        for (row, id) in rows {
            if let Some(key) = provider.book(id) {
                books.entry(key).or_default().push(row);
            }
        }
        let mut result = Self::default();
        for pages in books.values().filter(|pages| pages.len() > 1) {
            for (i, &row) in pages.iter().enumerate() {
                result.0.insert(
                    row,
                    Page {
                        number: i + 1,
                        count: pages.len(),
                        previous: i.checked_sub(1).map(|n| pages[n]),
                        next: pages.get(i + 1).copied(),
                    },
                );
            }
        }
        result
    }

    /// Single-page documents need no controls.
    #[must_use]
    pub fn page(&self, row: usize) -> Option<Page> {
        self.0.get(&row).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_scoped_to_a_provider_book_in_directory_order() {
        let books = Books::index(
            Provider::Foundry,
            [
                "JournalEntry.a.JournalEntryPage.z",
                "JournalEntry.b.JournalEntryPage.z",
                "Compendium.pack.books.JournalEntry.a.JournalEntryPage.z",
                "JournalEntry.a.JournalEntryPage.b",
            ]
            .into_iter()
            .enumerate(),
        );
        assert_eq!(books.page(0).and_then(|p| p.next), Some(3));
        assert_eq!(books.page(3).and_then(|p| p.previous), Some(0));
        assert_eq!(books.page(1), None);
        assert_eq!(books.page(2), None);
        assert!(!Provider::Foundry.offers_wizard("owner"));
        assert!(Provider::Foundry.offers_wizard("gm"));
    }
}

/// Read a small, explicitly pasted selection. Do not interpret raw scene data,
/// URLs, IDs or arbitrary metadata as a document. The preview is never synced.
#[must_use]
pub fn owlbear_selection(input: &str) -> Option<Vec<String>> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Selection {
        provider: String,
        version: u8,
        labels: Vec<String>,
    }
    if input.len() > 65536 {
        return None;
    }
    let data: Selection = serde_json::from_str(input).ok()?;
    (data.provider == "owlbear"
        && data.version == 1
        && (1..=100).contains(&data.labels.len())
        && data.labels.iter().all(|label| {
            !label.trim().is_empty()
                && label.chars().count() <= 100
                && !label.contains(char::is_control)
        }))
    .then_some(data.labels)
}

#[test]
fn foreign_tokens_have_no_document_authority() {
    assert_eq!(
        Provider::Owlbear.book("JournalEntry.A.JournalEntryPage.B"),
        None
    );
    assert!(!Provider::Owlbear.offers_wizard("gm"));
    let mut sample = serde_json::json!({"provider":"owlbear","version":1,"labels":["Mira","Mira"]});
    assert_eq!(
        owlbear_selection(&sample.to_string())
            .expect("labels")
            .len(),
        2
    );
    sample["secret"] = serde_json::json!("hidden");
    assert!(owlbear_selection(&sample.to_string()).is_none());
    assert!(owlbear_selection(&" ".repeat(65537)).is_none());
}
