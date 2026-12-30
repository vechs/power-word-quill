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
}

impl Provider {
    /// Return an opaque grouping key, never a title or a cross-world identity.
    #[must_use]
    pub fn book(self, id: &str) -> Option<&str> {
        match self {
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
