use std::collections::HashMap;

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

    /// Resolve a one-based destination within the selected live journal.
    /// Following visible siblings preserves the provider order even for a
    /// filtered directory with interleaved books of the same name.
    #[must_use]
    pub fn destination(&self, mut row: usize, target: usize) -> Option<usize> {
        let mut page = self.page(row)?;
        if !(1..=page.count).contains(&target) {
            return None;
        }
        while page.number != target {
            row = if page.number < target {
                page.next?
            } else {
                page.previous?
            };
            page = self.page(row)?;
        }
        Some(row)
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
        assert_eq!(books.destination(0, 2), Some(3));
        assert_eq!(books.destination(3, 1), Some(0));
        assert_eq!(books.destination(0, 3), None);
        assert_eq!(books.destination(1, 1), None);
        assert_eq!(books.destination(0, 0), None);
        assert_eq!(books.page(1), None);
        assert_eq!(books.page(2), None);
    }
}
