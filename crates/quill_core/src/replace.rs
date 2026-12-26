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

/// Flag likely private details in a handout, including links pasted into the
/// preview. This is a local reminder for the reviewer, not a content filter.
/// Do not expose the matched value in diagnostics, exports or telemetry.
pub fn needs_privacy_review(text: &str) -> bool {
    static PATTERN: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(
            r#"(?ix)
            (?:https?|file|pwq|call-notes|obsidian|smb)://
            | pwq-(?:desktop|lan)-v[0-9]+\|
            | [\w.+-]+ @ [\w.-]+ \. [\w-]+
            | (?:/(?:users|home|private|volumes|mnt|tmp)/ | ~/ | [a-z]:[\\/] | \\\\ [^\s\\]+ \\ )
            | \b (?:api[_-]?key|access[_-]?token|refresh[_-]?token|password) ["']? \s* [:=] \s* \S
            | \b bearer \s+ [a-z0-9_.-]{8,}
        "#,
        )
        .expect("valid handout privacy pattern")
    });
    PATTERN.is_match(text)
}

/// Literal, case-insensitive name matches for a reviewed public transcript.
/// Keep the private pattern and any matched strings out of logs and exports.
pub struct NameMask(regex::Regex);

impl std::fmt::Debug for NameMask {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NameMask").finish_non_exhaustive()
    }
}

impl NameMask {
    /// Compile the known labels once, matching longer names before nicknames.
    /// An empty or oversized dictionary leaves review entirely manual.
    pub fn new<'a>(names: impl Iterator<Item = &'a str>) -> Option<Self> {
        let mut names = names
            .map(str::trim)
            .filter(|s| !s.is_empty() && !s.contains(['\n', '\r']))
            .collect::<Vec<_>>();
        names.sort_unstable_by_key(|s| std::cmp::Reverse(s.len()));
        let mut expression = String::new();
        let word = |c: char| c.is_alphanumeric() || c == '_';
        for name in names {
            if !expression.is_empty() {
                expression.push('|');
            }
            if expression.len().saturating_add(name.len()) > 64 * 1024 {
                return None;
            }
            if name.starts_with(word) {
                expression.push_str(r"\b");
            }
            expression.push_str(&regex::escape(name));
            if name.ends_with(word) {
                expression.push_str(r"\b");
            }
        }
        if expression.is_empty() {
            return None;
        }
        RegexBuilder::new(&expression)
            .case_insensitive(true)
            .build()
            .ok()
            .map(Self)
    }

    /// Produce a proposed copy and its match count, keeping generated numbered
    /// speaker labels and all whitespace untouched.
    pub fn preview(&self, text: &str, label: &str) -> (String, usize) {
        let mut output = String::with_capacity(text.len());
        let mut count = 0;
        for line in text.split_inclusive('\n') {
            let mut dialogue = line;
            if let Some((_, rest)) = line
                .strip_prefix(label)
                .and_then(|s| s.strip_prefix(' '))
                .and_then(|s| s.split_once(": "))
                .filter(|(number, _)| {
                    !number.is_empty() && number.bytes().all(|c| c.is_ascii_digit())
                })
            {
                output.push_str(&line[..line.len() - rest.len()]);
                dialogue = rest;
            }
            let mut cursor = 0;
            for hit in self.0.find_iter(dialogue) {
                output.push_str(&dialogue[cursor..hit.start()]);
                output.push_str("[•••]");
                cursor = hit.end();
                count += 1;
            }
            output.push_str(&dialogue[cursor..]);
        }
        (output, count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn privacy_review_handles_pasted_links_paths_and_contact_details() {
        for sample in [
            "Open <pwq://campaign/example>",
            "Join pwq-lan-v1|fixture",
            "pwq-desktop-v1|local",
            "look [here](HTTPS://example.invalid/secret)",
            "file:///example",
            "Mail user+tag@host.example",
            "at /Users/synthetic/Vault",
            "/home/offline/notes",
            r"C:\example\photos",
            r"\\host\share",
            "API_KEY: example",
            "Bearer test-token",
            r#"{"access_token":"fixture"}"#,
        ] {
            assert!(needs_privacy_review(sample));
        }
        for dialogue in [
            "Speaker 1: Let us sail next week.",
            "Robin: I said @everyone, take a look.",
            "Nous avons la clé. Die Tür ist offen.",
            "Find the bearer of the key.",
            "We found 1/2 of the treasure.",
            "Player: password protected.",
        ] {
            assert!(!needs_privacy_review(dialogue));
        }
    }

    #[test]
    fn masks_only_literal_name_mentions_in_dialogue() {
        let mask =
            NameMask::new(["Speaker", "River", "River Song", "Ūna", "山田", "J.R."].into_iter())
                .expect("valid mask");
        let (preview, count) = mask.preview(
            "Speaker 12: Riverbank, RIVER SONG, river, speaker and ūna. ůna.\n山田 J.R. JoRo\n",
            "Speaker",
        );
        assert_eq!(count, 6);
        assert_eq!(
            preview,
            "Speaker 12: Riverbank, [•••], [•••], [•••] and [•••]. ůna.\n[•••] [•••] JoRo\n"
        );
        assert_eq!(mask.preview(&preview, "Speaker"), (preview, 0));
        assert!(NameMask::new(["", " ", "two\nlines"].into_iter()).is_none());
        assert!(NameMask::new(std::iter::once("a".repeat(65537).as_str())).is_none());
    }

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
