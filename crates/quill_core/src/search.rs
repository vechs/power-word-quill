//! Structured local transcript filters. Parsing does not touch the archive.
//! Chapter anchors and review decisions are loaded only for queries that use them.

use crate::{archive, chapters, review, timing::Word, StorageResult};
use chrono::NaiveDate;
use std::{
    collections::{BTreeMap, HashMap},
    path::Path,
};
use uuid::Uuid;

const COLOURS: &[&str] = &[
    "yellow",
    "orange",
    "red",
    "pink",
    "purple",
    "indigo",
    "blue",
    "turquoise",
    "green",
    "lime",
];

enum Filter {
    Text(String),
    Speaker(String),
    Actor(String),
    Tag(String),
    Chapter(String),
    After(NaiveDate),
    Before(NaiveDate),
    Highlight,
    Colour(Option<u8>),
    Reviewed(bool),
    Confidence(Comparison, f32),
}

enum Comparison {
    Less,
    AtMost,
    Equal,
    AtLeast,
    Greater,
}

impl Comparison {
    fn parse(value: &str) -> Option<Filter> {
        for (prefix, op) in [
            ("<=", Self::AtMost),
            (">=", Self::AtLeast),
            ("<", Self::Less),
            (">", Self::Greater),
            ("=", Self::Equal),
            ("", Self::Equal),
        ] {
            if let Some(number) = value.strip_prefix(prefix) {
                let limit: f32 = number.parse().ok()?;
                return (0.0..=1.0)
                    .contains(&limit)
                    .then_some(Filter::Confidence(op, limit));
            }
        }
        None
    }

    fn test(&self, value: f32, limit: f32) -> bool {
        match self {
            Self::Less => value < limit,
            Self::AtMost => value <= limit,
            Self::Equal => value == limit,
            Self::AtLeast => value >= limit,
            Self::Greater => value > limit,
        }
    }
}

/// Campaign metadata needed by this filter.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Needs {
    chapters: bool,
    reviews: bool,
}

/// Compiled predicates in a single Find expression.
#[derive(Default)]
pub struct Query {
    terms: Vec<(bool, Filter)>,
    needs: Needs,
}

debug_summary!(Query, "terms" => terms.len());

impl Query {
    /// Compile a user query. Incomplete or invalid filters never broaden a search.
    pub fn parse(input: &str) -> Option<Self> {
        let input = input.trim().to_lowercase();
        let mut result = Self::default();
        let mut token = String::new();
        let mut quoted = false;
        let mut literal = None;
        let mut chars = input.chars().peekable();
        while let Some(ch) = chars.next() {
            match ch {
                '"' => {
                    if !quoted && literal.is_none() && (token.is_empty() || token == "-") {
                        literal = Some(token == "-");
                    }
                    quoted = !quoted;
                }
                '\\' if quoted && matches!(chars.peek(), Some('"' | '\\')) => {
                    token.push(chars.next()?)
                }
                _ if ch.is_whitespace() && !quoted => {
                    result.push(&token, literal)?;
                    token.clear();
                    literal = None;
                }
                _ => token.push(ch),
            }
        }
        if quoted {
            return None;
        }
        result.push(&token, literal)?;
        // Keep the historic substring behaviour for plain multiword Find.
        if !input.contains('"')
            && result.terms.len() > 1
            && result
                .terms
                .iter()
                .all(|term| matches!(term, (false, Filter::Text(_))))
        {
            result.terms = vec![(false, Filter::Text(input))];
        }
        result
            .terms
            .sort_by_key(|(_, term)| matches!(term, Filter::Text(_)));
        Some(result)
    }

    fn push(&mut self, token: &str, literal: Option<bool>) -> Option<()> {
        if let Some(negative) = literal {
            let phrase = &token[usize::from(negative)..];
            if phrase.trim().is_empty() {
                return None;
            }
            self.terms.push((negative, Filter::Text(phrase.to_owned())));
            return Some(());
        }
        if token.is_empty() {
            return Some(());
        }
        let negative = token.starts_with('-') && token.len() > 1;
        let text = &token[usize::from(negative)..];
        let (field, value) = text.split_once(':').unwrap_or(("", text));
        let filter = match field {
            "speaker" if !value.is_empty() => Filter::Speaker(value.into()),
            "actor" if !value.is_empty() => Filter::Actor(value.into()),
            "tag" => {
                let tag = value
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .unwrap_or(value);
                if !crate::classification::TAGS.contains(&tag) {
                    return None;
                }
                Filter::Tag(tag.into())
            }
            "after" => Filter::After(value.parse().ok()?),
            "before" => Filter::Before(value.parse().ok()?),
            "has" if value == "highlight" => Filter::Highlight,
            "colour" | "color" if value == "theme" => Filter::Colour(None),
            "colour" | "color" => Filter::Colour(Some(
                u8::try_from(COLOURS.iter().position(|&c| c == value)?).ok()?,
            )),
            "is" if matches!(value, "reviewed" | "unreviewed") => {
                self.needs.reviews = true;
                Filter::Reviewed(value == "reviewed")
            }
            "chapter" if !value.is_empty() => {
                self.needs.chapters = true;
                Filter::Chapter(value.into())
            }
            "confidence" => Comparison::parse(value)?,
            "speaker" | "actor" | "has" | "is" | "chapter" => return None,
            _ => Filter::Text(text.into()),
        };
        self.terms.push((negative, filter));
        Some(())
    }

    /// Non-empty only if matching needs an archive lookup.
    pub fn needs(&self) -> Option<Needs> {
        (self.needs != Needs::default()).then_some(self.needs)
    }

    /// Test one visible row. Free text and highlights are evaluated lazily.
    pub fn matches(
        &self,
        row: &Row<'_>,
        mut text: impl FnMut(&str) -> bool,
        colours: &(impl Iterator<Item = Option<u8>> + Clone),
    ) -> bool {
        self.terms.iter().all(|(negative, filter)| {
            let hit = match filter {
                Filter::Text(needle) => text(needle),
                Filter::Speaker(name) => row.speaker.to_lowercase() == *name,
                Filter::Actor(name) => row.actor.is_some_and(|s| s.to_lowercase() == *name),
                Filter::Chapter(name) => row.chapter == Some(name),
                Filter::Tag(tag) => row.tag == Some(tag),
                Filter::After(day) => row.day >= *day,
                Filter::Before(day) => row.day < *day,
                Filter::Highlight => colours.clone().next().is_some(),
                Filter::Colour(colour) => colours.clone().any(|c| c == *colour),
                Filter::Reviewed(done) => row.reviewed == Some(*done),
                Filter::Confidence(op, limit) => {
                    !row.words.is_empty()
                        && op.test(
                            (row.words
                                .iter()
                                .map(|w| f64::from(w.confidence))
                                .sum::<f64>()
                                / row.words.len() as f64) as f32,
                            *limit,
                        )
                }
            };
            *negative != hit
        })
    }
}

/// Searchable fields of one timeline row, with no copies of transcript text.
pub struct Row<'a> {
    /// Speaker as currently displayed.
    pub speaker: &'a str,
    /// Current character assignment.
    pub actor: Option<&'a str>,
    /// Canonical classification, absent for events.
    pub tag: Option<&'a str>,
    /// Local date of this entry.
    pub day: NaiveDate,
    /// Active lower-case chapter title.
    pub chapter: Option<&'a str>,
    /// Whether the current version was reviewed, absent for events.
    pub reviewed: Option<bool>,
    /// Original or updated word confidences.
    pub words: &'a [Word],
}

impl std::fmt::Debug for Row<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Row")
            .field("words", &self.words.len())
            .finish_non_exhaustive()
    }
}

/// A read-only metadata snapshot shared across edits to a search query.
#[derive(Default)]
pub struct Index {
    reviewed: BTreeMap<Uuid, review::Reviewed>,
    chapters: HashMap<(Uuid, Uuid), String>,
}

debug_summary!(Index, "reviewed" => reviewed.len(), "chapters" => chapters.len());

impl Index {
    /// Load only the data needed for the active filters.
    ///
    /// # Errors
    /// Returns a storage error if a requested marker or review file cannot be read.
    pub fn load(folder: &Path, sessions: &[Uuid], needs: Needs) -> StorageResult<Self> {
        let mut index = Self::default();
        if needs.reviews {
            index.reviewed = review::reviewed(folder)?;
        }
        if needs.chapters {
            for &session in sessions {
                let notes = chapters::Notes::read(&archive::package(folder, session))?;
                for marker in notes.markers.into_iter().filter(|m| m.kind == "chapter") {
                    index
                        .chapters
                        .insert((session, marker.line), marker.title.to_lowercase());
                }
            }
        }
        Ok(index)
    }

    /// Return the chapter beginning at this anchor, if any.
    pub fn chapter(&self, session: Uuid, id: Uuid) -> Option<&str> {
        self.chapters.get(&(session, id)).map(String::as_str)
    }

    /// A decision applies only to the exact speaker, actor and text version.
    pub fn reviewed(&self, id: Uuid, speaker: &str, actor: Option<&str>, text: &str) -> bool {
        self.reviewed
            .get(&id)
            .is_some_and(|r| r.matches(speaker, actor, text))
    }
}

/// Read a campaign's own saved expressions, newest first.
///
/// # Errors
/// Returns an error when the file cannot be read or contains malformed data.
pub fn saved(folder: &Path) -> StorageResult<Vec<String>> {
    Ok(
        serde_json::from_value::<Option<Vec<String>>>(archive::read_json(
            &folder.join("saved-searches.json"),
        )?)?
        .unwrap_or_default(),
    )
}

/// Add or remove an expression without touching the transcript journal.
///
/// # Errors
/// Rejects incomplete searches and reports any file read or write errors.
pub fn set_saved(folder: &Path, expression: &str, save: bool) -> StorageResult<()> {
    let expression = expression.trim();
    let mut queries = saved(folder)?;
    queries.retain(|query| query != expression);
    if save {
        if expression.is_empty() || Query::parse(expression).is_none() {
            return Err(crate::invalid("Check search syntax"));
        }
        queries.insert(0, expression.to_owned());
    }
    archive::write_json(
        &folder.join("saved-searches.json"),
        &serde_json::to_value(queries)?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_match(input: &str, tag: &str, words: &[Word]) -> bool {
        let row = Row {
            speaker: "Robin",
            actor: Some("Captain Lark"),
            tag: Some(tag),
            day: "2026-10-01".parse().expect("date"),
            chapter: Some("the crossing"),
            reviewed: Some(false),
            words,
        };
        Query::parse(input).expect("valid expression").matches(
            &row,
            |s| "the harbour search party spoke to captain lark".contains(s),
            &[None, Some(0), Some(7)].into_iter(),
        )
    }

    #[test]
    fn filters_combine_with_quotes_negation_and_partial_free_text() {
        for query in [
            r#"speaker:"Robin" actor:"Captain Lark""#,
            r#"after:2026-10-01 before:2026-12-01 "harbour""#,
            r#"chapter:"The Crossing" -speaker:"Taylor""#,
            "has:highlight colour:yellow colour:theme -colour:lime",
            "COLOR:Turquoise -is:reviewed",
            r#""Harbour search" "Lark""#,
            "speaker:ROBIN -actor:Lark",
        ] {
            assert!(test_match(query, "ic", &[]), "{query}");
        }
        for query in [
            "actor:captain",
            "-speaker:Robin",
            "is:reviewed",
            "before:2026-10-01",
            "confidence:<0.65",
            "after:2026-10-02",
            "harbour captain",
            "colour:green",
        ] {
            assert!(!test_match(query, "ic", &[]), "{query}");
        }
    }

    #[test]
    fn quoted_operators_are_plain_text() {
        for (input, literal, negative) in [
            (r#""-tag:ic""#, "-tag:ic", false),
            (r#"-"actor:Robin""#, "actor:robin", true),
            (r#""say \"ahoy\"""#, "say \"ahoy\"", false),
        ] {
            let query = Query::parse(input).expect("literal query");
            assert!(
                matches!(&query.terms[0], (neg, Filter::Text(text)) if *neg == negative && text == literal)
            );
        }
        assert!(Query::parse(r#""""#).is_none());
    }

    #[test]
    fn confidence_is_the_mean_of_known_words() {
        let mut word = Word {
            text: "Ship".into(),
            confidence: 0.4,
            start_ms: 0,
            end_ms: 20,
        };
        let first = word.clone();
        word.confidence = 0.8;
        let words = [first, word];
        assert!(test_match(
            "is:unreviewed confidence:<0.65 confidence:>=0.60",
            "ic",
            &words
        ));
        assert!(!test_match("confidence:<0.5", "ic", &words));
    }

    #[test]
    fn every_classification_is_searchable_and_invalid_filters_fail_closed() {
        for tag in ["ic", "ooc", "narration", "rules", "table", "unclassified"] {
            assert!(test_match(&format!("tag:{tag}"), tag, &[]));
            assert!(!test_match(&format!("-tag:[{tag}]"), tag, &[]));
        }
        for bad in [
            "tag:unknown",
            "colour:nonsense",
            "after:2026-02-29",
            "is:",
            "confidence:>1.1",
            "confidence:NaN",
            "actor:\"unfinished",
        ] {
            assert!(Query::parse(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn saved_expressions_are_local_deduplicated_and_removable() -> StorageResult<()> {
        let campaign = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        let folder = campaign.path();
        set_saved(folder, " tag:ic ", true)?;
        set_saved(folder, "tag:ooc", true)?;
        set_saved(folder, "tag:ic", true)?;
        assert_eq!(saved(folder)?, ["tag:ic", "tag:ooc"]);
        assert!(saved(other.path())?.is_empty());
        set_saved(folder, "tag:ic", false)?;
        assert!(set_saved(folder, "tag:bad", true).is_err());
        assert_eq!(saved(folder)?, ["tag:ooc"]);
        Ok(())
    }
}
