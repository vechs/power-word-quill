//! Literal dialogue replacements, indexed by occurrence and grouped by row.
//! Byte ranges refer to the original text, including after Unicode case folding.
use crate::StorageResult;
use regex::RegexBuilder;
use std::ops::Range;
use uuid::Uuid;

/// Literal occurrences indexed against the original dialogue.
#[derive(Default)]
pub struct Matches {
    rows: Vec<Row>,
    hits: Vec<(usize, Range<usize>)>,
}

debug_summary!(Matches, "rows" => rows.len(), "hits" => hits.len());

struct Row {
    session: Uuid,
    id: Uuid,
    text: String,
    hits: Range<usize>,
}

/// A single entry edit, even when several matches occur in the row.
#[derive(Debug)]
pub struct Change {
    /// Session owning the entry.
    pub session: Uuid,
    /// Entry to edit.
    pub id: Uuid,
    /// Original text used to detect stale edits.
    pub before: String,
    /// Proposed dialogue.
    pub after: String,
}

impl Matches {
    /// Find occurrences in a sequence of session IDs, entry IDs and dialogue.
    ///
    /// # Errors
    /// Returns an error if the escaped search pattern exceeds the regex engine's limits.
    pub fn scan<'a>(
        entries: impl Iterator<Item = (Uuid, Uuid, &'a str)>,
        find: &str,
        match_case: bool,
    ) -> StorageResult<Self> {
        Self::scan_with(find, match_case, |add| {
            for (session, id, text) in entries {
                add(session, id, text);
            }
            Ok(())
        })
    }

    /// Stream borrowed dialogue from a cursor. Only matching rows are retained.
    ///
    /// # Errors
    /// Fails on invalid search patterns or if the cursor cannot finish.
    pub fn scan_with(
        find: &str,
        match_case: bool,
        visit: impl FnOnce(&mut dyn FnMut(Uuid, Uuid, &str)) -> StorageResult<()>,
    ) -> StorageResult<Self> {
        let mut result = Self::default();
        if find.is_empty() {
            return Ok(result);
        }
        let pattern = RegexBuilder::new(&regex::escape(find))
            .case_insensitive(!match_case)
            .build()?;
        visit(&mut |session, id, text| {
            let start = result.hits.len();
            let index = result.rows.len();
            result
                .hits
                .extend(pattern.find_iter(text).map(|found| (index, found.range())));
            if result.hits.len() != start {
                result.rows.push(Row {
                    session,
                    id,
                    text: text.to_owned(),
                    hits: start..result.hits.len(),
                });
            }
        })?;
        Ok(result)
    }

    /// Count individual occurrences.
    pub fn count(&self) -> usize {
        self.hits.len()
    }
    /// Count distinct matching rows.
    pub fn entries(&self) -> usize {
        self.rows.len()
    }

    /// Return the entry ID and text before, within and after the indexed occurrence.
    pub fn preview(&self, hit: usize) -> Option<(Uuid, &str, &str, &str)> {
        let (index, range) = self.hits.get(hit)?;
        let row = &self.rows[*index];
        Some((
            row.id,
            &row.text[..range.start],
            &row.text[range.clone()],
            &row.text[range.end..],
        ))
    }

    fn render(&self, row: &Row, range: Range<usize>, replacement: &str) -> String {
        let mut after = String::new();
        let mut start = 0;
        for (_, span) in &self.hits[range] {
            after.push_str(&row.text[start..span.start]);
            after.push_str(replacement);
            start = span.end;
        }
        after.push_str(&row.text[start..]);
        after
    }

    /// Preview all replacements in the row containing this occurrence.
    pub fn preview_all(&self, hit: usize, replacement: &str) -> Option<String> {
        let row = &self.rows[self.hits.get(hit)?.0];
        Some(self.render(row, row.hits.clone(), replacement))
    }

    // None selects every occurrence. Emit at most one edit per affected row.
    /// Prepare edits for one occurrence or all occurrences, grouped by row.
    ///
    /// # Errors
    /// Rejects replacements that would leave a transcript entry blank.
    pub fn changes(&self, hit: Option<usize>, replacement: &str) -> StorageResult<Vec<Change>> {
        let mut changes = Vec::new();
        for row in &self.rows {
            let range = match hit {
                Some(i) if !row.hits.contains(&i) => continue,
                Some(i) => i..i + 1,
                None => row.hits.clone(),
            };
            let after = self.render(row, range, replacement);
            if after == row.text {
                continue;
            }
            if after.trim().is_empty() {
                return Err(crate::invalid(
                    "A replacement would empty a transcript entry. Edit or bin that entry separately.",
                ));
            }
            changes.push(Change {
                session: row.session,
                id: row.id,
                before: row.text.clone(),
                after,
            });
        }
        Ok(changes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_errors_discard_partial_replace_previews() {
        let result = Matches::scan_with("lamp", false, |add| {
            add(Uuid::nil(), Uuid::nil(), "Lamp");
            Err(crate::invalid("interrupted scan"))
        });
        assert!(result.is_err());
    }

    #[test]
    fn occurrences_are_literal_unicode_safe_and_consolidated() -> StorageResult<()> {
        let id = Uuid::new_v4();
        let entries = [
            (Uuid::new_v4(), id, "✦ É. é.!"),
            (Uuid::new_v4(), Uuid::new_v4(), "É. Éx"),
        ];
        let hits = Matches::scan(entries.into_iter(), "é.", false)?;
        assert_eq!((hits.count(), hits.entries()), (3, 2));
        assert_eq!(hits.preview(1), Some((id, "✦ É. ", "é.", "!")));
        assert_eq!(hits.changes(Some(1), "$1")?[0].after, "✦ É. $1!");
        let all = hits.changes(None, "Éclair")?;
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].after, "✦ Éclair Éclair!");
        assert_eq!(all[1].after, "Éclair Éx");
        assert_eq!(Matches::scan(entries.into_iter(), "é.", true)?.count(), 1);
        assert_eq!(Matches::scan(entries.into_iter(), "", false)?.count(), 0);
        assert!(Matches::scan(entries.into_iter(), "É. Éx", true)?
            .changes(None, "")
            .is_err());
        Ok(())
    }
}
