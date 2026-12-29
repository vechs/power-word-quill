//! Structured local transcript filters. Parsing does not touch the archive.
//! Chapter anchors and review decisions are loaded only for queries that use them.

mod query;
use crate::classification::TAGS;
use query::concepts;
pub use query::concepts::CONCEPTS;
pub(crate) use query::concepts::{cue as concept_cue, resolve as resolve_concept};
pub(crate) use query::COLOURS;
use query::{Candidate, Comparison, Expression, Filter, NameList};
pub use query::{Needs, Query, SyntaxError, KEYWORDS};
mod plan;
pub use plan::Plan;

use crate::{archive, chapters, review, timing::Word, StorageResult};
use jiff::civil::Date;
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};
use uuid::Uuid;

/// Case-insensitive name sets shared by searches and live appends in one campaign.
#[derive(Default)]
pub struct Lists {
    gm: Option<String>,
    speakers: HashSet<String>,
    roster: HashSet<String>,
    actors: HashMap<Uuid, HashSet<String>>,
}

debug_summary!(Lists, "speakers" => speakers.len(), "roster" => roster.len(), "sessions" => actors.len());

impl Lists {
    /// Snapshot the campaign settings and each session's independent cast.
    pub fn new(campaign: &crate::campaigns::Campaign, cast: &crate::actors::State) -> Self {
        fn names<'a>(values: impl IntoIterator<Item = &'a String>) -> HashSet<String> {
            values
                .into_iter()
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        }
        Self {
            gm: campaign
                .gm
                .as_deref()
                .map(|name| name.trim().to_lowercase()),
            speakers: names(&campaign.channel_members),
            roster: names(campaign.default_actors.values()),
            actors: cast
                .stages
                .iter()
                .map(|(&id, members)| (id, names(members)))
                .collect(),
        }
    }

    fn contains(&self, list: &NameList, session: Uuid, name: &str) -> bool {
        let names = match list {
            NameList::Gm => {
                return self
                    .gm
                    .as_ref()
                    .is_some_and(|gm| *gm == name.trim().to_lowercase())
            }
            NameList::Speakers => &self.speakers,
            NameList::Roster => &self.roster,
            NameList::Actors => {
                let Some(cast) = self.actors.get(&session) else {
                    return false;
                };
                cast
            }
        };
        names.contains(&name.trim().to_lowercase())
    }
}

debug_summary!(Query, "needs" => needs);

/// Escape a literal actor, speaker or chapter value for a Find expression.
pub fn quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Narrow Find to an actor, quoting even names that look like list references.
pub fn with_actor(input: &str, actor: &str) -> String {
    with_filter(input, format!("actor:{}", quote(actor)))
}

/// Append a known English concept to the entire expression, or fill a
/// trailing empty concept filter. Only the editor changes until submission.
pub fn with_concept(input: &str, name: &str) -> Option<String> {
    let canonical = concepts::resolve(name)?.first()?;
    let input = input.trim();
    if input.starts_with("pwq://") {
        return None;
    }
    let value = if input
        .strip_suffix("concept:")
        .is_some_and(|prefix| prefix.is_empty() || prefix.ends_with(char::is_whitespace))
    {
        format!("{input}{canonical}")
    } else {
        with_filter(input, format!("concept:{canonical}"))
    };
    Query::parse(&value).map(|_| value)
}

fn with_filter(input: &str, filter: String) -> String {
    let input = input.trim();
    if input.is_empty() {
        return filter;
    }
    let prefix = match Query::parse(input).map(|query| query.root) {
        Some(Expression::Any(_)) => format!("({input})"),
        Some(Expression::Test(Filter::Text(text)))
            if input.contains(char::is_whitespace) && text == input.to_lowercase() =>
        {
            quote(input)
        }
        _ => input.to_owned(),
    };
    format!("{prefix} {filter}")
}

impl Query {
    /// Compile a user query. Incomplete or invalid filters never broaden a search.
    pub fn parse(input: &str) -> Option<Self> {
        Self::compile(input).ok()
    }

    /// Match one already-authorised record outside the transcript. A missing
    /// field does not satisfy a positive predicate, even under grouped OR.
    pub fn matches_document(
        &self,
        workspace: &str,
        title: &str,
        body: &str,
        topics: &[String],
    ) -> bool {
        let title = title.to_lowercase();
        let body = body.to_lowercase();
        self.root.matches(&mut |filter| match filter {
            Filter::Concept(terms) => {
                concepts::position(&title, terms).is_some()
                    || concepts::position(&body, terms).is_some()
            }
            Filter::Reference(term) => {
                workspace == "references" && term.as_ref().is_none_or(|s| title.contains(s))
            }
            Filter::Text(term) => {
                title.contains(term)
                    || body.contains(term)
                    || topics.iter().any(|s| s.to_lowercase().contains(term))
            }
            _ => filter.matches_workspace(workspace, Some(&title), topics),
        })
    }

    /// Byte offset for a concept hit in the original text. Only positive
    /// filters contribute a preview. Call after matching the whole expression.
    pub fn concept_position(&self, text: &str) -> Option<usize> {
        self.concept_cue(text).map(|(_, range)| range.start)
    }

    /// Return the canonical concept and the exact original byte range of a
    /// positive cue, for explaining an already authorised and matched result.
    pub fn concept_cue(&self, text: &str) -> Option<(&'static str, std::ops::Range<usize>)> {
        fn visit(
            expr: &Expression,
            text: &str,
            negative: bool,
        ) -> Option<(&'static str, std::ops::Range<usize>)> {
            match expr {
                Expression::Test(Filter::Concept(terms)) if !negative => {
                    concepts::cue(text, terms).map(|range| (terms[0], range))
                }
                Expression::Test(_) => None,
                Expression::Not(inner) => visit(inner, text, !negative),
                Expression::All(children) | Expression::Any(children) => {
                    children.iter().find_map(|e| visit(e, text, negative))
                }
            }
        }
        visit(&self.root, text, false)
    }

    /// Find the first positive phrase or concept cue in a matched body.
    /// Map Unicode lowercase expansions back to original UTF-8 boundaries.
    pub fn body_position(&self, text: &str) -> Option<usize> {
        fn literal(expr: &Expression, folded: &str, negative: bool) -> Option<usize> {
            match expr {
                Expression::Test(Filter::Text(term)) if !negative => folded.find(term),
                Expression::Test(_) => None,
                Expression::Not(inner) => literal(inner, folded, !negative),
                Expression::All(children) | Expression::Any(children) => children
                    .iter()
                    .find_map(|child| literal(child, folded, negative)),
            }
        }
        self.concept_position(text).or_else(|| {
            let offset = literal(&self.root, &text.to_lowercase(), false)?;
            let mut folded = 0;
            text.char_indices().find_map(|(original, ch)| {
                folded += ch.to_lowercase().map(char::len_utf8).sum::<usize>();
                (folded > offset).then_some(original)
            })
        })
    }

    /// Test one visible row. Free text and highlights are evaluated lazily.
    pub fn matches(
        &self,
        row: &Row<'_>,
        text: impl FnMut(&str) -> bool,
        colours: &(impl Iterator<Item = Option<u8>> + Clone),
    ) -> bool {
        !self.uses_references() && self.matches_with_references(row, text, colours, |_| false)
    }

    /// Test a visible row, resolving citations on demand. The callback receives
    /// None for an active chip and a lower-case document title for a named query.
    pub fn matches_with_references(
        &self,
        row: &Row<'_>,
        text: impl FnMut(&str) -> bool,
        colours: &(impl Iterator<Item = Option<u8>> + Clone),
        reference: impl FnMut(Option<&str>) -> bool,
    ) -> bool {
        // Missing metadata must not make a negated filter match every row.
        if self.uses_lists() && row.lists.is_none() {
            return false;
        }
        self.evaluate(
            &Candidate {
                session_name: row.session_name,
                body: row.body,
                speaker: row.speaker,
                actor: row.actor,
                tag: row.tag,
                day: Some(row.day),
                microphone: row.tag.map(|_| row.source == "Microphone"),
                chapter: row.chapter,
                scene: row.scene,
                reviewed: row.reviewed,
                flagged: row.flagged,
            },
            text,
            colours,
            reference,
            |list, name| {
                row.lists
                    .is_some_and(|lists| lists.contains(list, row.session, name))
            },
            || {
                row.indexed_confidence
                    .or_else(|| crate::timing::mean_confidence(row.words))
            },
        )
    }
}

/// Searchable fields of one timeline row, with no copies of transcript text.
pub struct Row<'a> {
    /// Visible body for local concept matching.
    pub body: &'a str,
    /// Session owning this row, including in All Sessions.
    pub session: Uuid,
    /// Display name of the session.
    pub session_name: &'a str,
    /// Capture source as stored in the transcript, e.g. Microphone or Discord.
    pub source: &'a str,
    /// Current campaign name sets.
    pub lists: Option<&'a Lists>,
    /// Speaker as currently displayed.
    pub speaker: &'a str,
    /// Current character assignment.
    pub actor: Option<&'a str>,
    /// Canonical classification, absent for events.
    pub tag: Option<&'a str>,
    /// Local date of this entry.
    pub day: Date,
    /// Active lower-case chapter title.
    pub chapter: Option<&'a str>,
    /// Active lower-case scene title.
    pub scene: Option<&'a str>,
    /// Whether the Review Queue currently flags this entry.
    pub flagged: bool,
    /// Whether the current version was reviewed, absent for events.
    pub reviewed: Option<bool>,
    /// Precomputed word mean for lightweight rows without individual timings.
    pub indexed_confidence: Option<f32>,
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
    scenes: HashMap<(Uuid, Uuid), String>,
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
        if needs.chapters && !sessions.is_empty() {
            for (session, marker) in markers(folder, sessions)? {
                index.insert_marker(session, &marker);
            }
        }
        Ok(index)
    }

    /// Read one share's review decisions and markers without building a database.
    ///
    /// # Errors
    /// Returns an error if a review or chapter file cannot be read.
    pub fn session_annotations(folder: &Path, session: Uuid) -> StorageResult<Self> {
        let mut index = Self {
            reviewed: review::reviewed(folder)?,
            ..Self::default()
        };
        for marker in chapters::Notes::read(&archive::package(folder, session))?.markers {
            index.insert_marker(session, &marker);
        }
        Ok(index)
    }

    fn insert_marker(&mut self, session: Uuid, marker: &chapters::Marker) {
        let titles = match marker.kind.as_str() {
            "chapter" => &mut self.chapters,
            "scene" => &mut self.scenes,
            _ => return,
        };
        titles.insert((session, marker.line), marker.title.to_lowercase());
    }

    /// Return the chapter beginning at this anchor, if any.
    pub fn chapter(&self, session: Uuid, id: Uuid) -> Option<&str> {
        self.chapters.get(&(session, id)).map(String::as_str)
    }

    /// Return the scene beginning at this anchor, if any.
    pub fn scene(&self, session: Uuid, id: Uuid) -> Option<&str> {
        self.scenes.get(&(session, id)).map(String::as_str)
    }

    /// A decision applies only to the exact speaker, actor and text version.
    pub fn reviewed(&self, id: Uuid, speaker: &str, actor: Option<&str>, text: &str) -> bool {
        self.reviewed
            .get(&id)
            .is_some_and(|r| r.matches(speaker, actor, text))
    }
}

fn markers(folder: &Path, sessions: &[Uuid]) -> StorageResult<Vec<(Uuid, chapters::Marker)>> {
    if sessions.is_empty() {
        return Ok(Vec::new());
    }
    let cached = match sessions {
        [session] => crate::storage::Index::open_session(folder, *session),
        _ => crate::storage::Index::open(folder),
    }
    .and_then(|idx| idx.markers());
    let mut by_session = match cached {
        Ok(data) => data.into_iter().collect::<HashMap<_, _>>(),
        Err(_) => {
            let mut result = HashMap::new();
            for &id in sessions {
                result.insert(
                    id,
                    chapters::Notes::read(&archive::package(folder, id))?.markers,
                );
            }
            result
        }
    };
    let mut result = Vec::new();
    for &id in sessions {
        if let Some(markers) = by_session.remove(&id) {
            result.extend(markers.into_iter().map(|marker| (id, marker)));
        }
    }
    Ok(result)
}

/// Collect chapter or scene titles for Find suggestions in the selected sessions.
///
/// # Errors
/// Returns a storage error if both the index and the marker file are unavailable.
pub fn marker_names(folder: &Path, sessions: &[Uuid], kind: &str) -> StorageResult<Vec<String>> {
    Ok(markers(folder, sessions)?
        .into_iter()
        .filter_map(|(_, m)| (m.kind == kind).then_some(m.title))
        .collect())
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
            session: Uuid::nil(),
            session_name: "Moonrise",
            body: "The harbour search party spoke to Captain Lark",
            source: "Discord",
            scene: Some("the harbour"),
            flagged: true,
            lists: None,
            speaker: "Robin",
            actor: Some("Captain Lark"),
            tag: Some(tag),
            day: "2026-10-01".parse().expect("date"),
            chapter: Some("the crossing"),
            reviewed: Some(false),
            indexed_confidence: None,
            words,
        };
        Query::parse(input).expect("valid expression").matches(
            &row,
            |s| "the harbour search party spoke to captain lark".contains(s),
            &[None, Some(0), Some(7)].into_iter(),
        )
    }

    #[test]
    fn concept_filters_use_bounded_vocabulary_and_boolean_semantics() {
        assert!(test_match(
            "concept:(travel magic) speaker:Robin",
            "ic",
            &[]
        ));
        assert!(!test_match(
            "concept:healing OR NOT concept:investigation",
            "ic",
            &[]
        ));
        assert!(Query::parse("concept:unknown OR harbour").is_none());
        let query = Query::parse("concept:payment AND NOT concept:combat").expect("concept");
        assert!(query.matches_document("notebook", "Market", "Two coins for the ferry.", &[]));
        assert_eq!(query.concept_position("Two coins for the ferry."), Some(4));
        assert_eq!(query.concept_position("Attack"), None);
        let via_alias = Query::compile(r#"concept:"set sail" NOT concept:stole"#).expect("phrase");
        assert!(via_alias.matches_document("knowledge", "", "FERRY", &[]));
        assert!(!via_alias.matches_document("knowledge", "", "stolen boat", &[]));
        assert_eq!(via_alias.concept_cue("FERRY"), Some(("travel", 0..5)));
        assert_eq!(via_alias.concept_cue("stolen"), None);
        assert!(Query::compile("concept:gold OR sail").is_err());
    }

    #[test]
    fn grouped_values_are_alternatives_within_their_own_field() {
        for query in [
            "tag:(ic ooc narration) -tag:(rules table)",
            "source:(microphone speaker) has:(actor tag)",
            "is:(reviewed flagged) after:(2026-11-30 2026-01-02)",
            "before:(2026-01-01 2026-12-31) colour:(red OR theme)",
            "actor:(Mira \"Captain Lark\") speaker:(Robin Taylor)",
            r#"session:(Moonrise "The Docks") scene:("The Harbour" tower)"#,
            r#"chapter:("The Crossing" "Act 2") (tag:rules OR tag:(ic ooc))"#,
            r#"NOT (source:microphone OR session:("Night shift" Sunday))"#,
        ] {
            assert!(test_match(query, "ic", &[]), "{query}");
        }
        assert!(test_match(
            "confidence:(<0.3 >=0.9)",
            "ic",
            &[Word {
                alternatives: Vec::new(),
                corrected: false,
                text: "Known".into(),
                confidence: 0.95,
                start_ms: 0,
                end_ms: 250,
            }]
        ));
        for query in [
            "source:microphone",
            "tag:(table rules)",
            "session:(midday sunrise)",
            "-speaker:(Robin Taylor)",
            "NOT has:actor",
            "scene:docks",
            "speaker:(Robin Taylor) tag:(rules table)",
        ] {
            assert!(!test_match(query, "ic", &[]), "{query}");
        }
        assert!(!test_match("has:tag", "unclassified", &[]));
        for keyword in KEYWORDS {
            assert!(Query::parse(&format!("{keyword}:")).is_none());
        }
        for query in [
            "tag:()",
            "tag:(ic ooc",
            "tag:(ic OR)",
            "tag:(ic actor:fox)",
            "tag:(ic unknown)",
            "actor:(A (B C))",
            r#"session:(day "unfinished)"#,
            "source:headphones",
            "source:(microphone wrong)",
            "has:(tag mystery)",
            "scene:()",
            "is:(flagged stale)",
        ] {
            assert!(Query::parse(query).is_none(), "{query}");
        }
    }

    #[test]
    fn lookup_requirements_are_collected_across_groups() {
        let query = Query::compile(r#"speaker:(@gm Sam) OR (reference:("Book A" B) AND is:(reviewed flagged)) OR (session:summer scene:docks)"#).expect("groups");
        assert!(
            query.uses_lists()
                && query.uses_flags()
                && query.uses_sessions()
                && query.uses_references()
        );
        assert_eq!(
            query.needs(),
            Some(Needs {
                chapters: true,
                reviews: true
            })
        );
        assert!(!Query::compile(r#"speaker:("@gm" "@speakers")"#)
            .expect("literals")
            .uses_lists());
        assert!(Query::compile("has:(tag reference)")
            .expect("has")
            .uses_references());
    }

    #[test]
    fn adding_a_concept_never_broadens_a_phrase_or_boolean_expression() {
        assert_eq!(with_concept("", "ferry").as_deref(), Some("concept:travel"));
        assert_eq!(
            with_concept("speaker:Robin concept:", "travel").as_deref(),
            Some("speaker:Robin concept:travel")
        );
        let value = with_concept("night OR dawn", "travel").expect("group");
        assert_eq!(value, "(night OR dawn) concept:travel");
        let query = Query::parse(&value).expect("valid");
        assert!(!query.matches_document("knowledge", "", "night", &[]));
        assert!(query.matches_document("knowledge", "", "dawn ferry", &[]));
        assert_eq!(
            with_concept("last crossing", "travel").as_deref(),
            Some(r#""last crossing" concept:travel"#)
        );
        assert!(with_concept("", "gold").is_none());
        assert!(with_concept("title:", "travel").is_none());
        assert!(with_concept("pwq://campaign/abc", "travel").is_none());
        for group in CONCEPTS {
            assert!(with_concept("workspace:knowledge", group[0]).is_some());
        }
    }

    #[test]
    fn actor_button_keeps_phrases_and_limits_every_alternative() {
        let actor = "Captain Lark";
        assert_eq!(with_actor("", actor), r#"actor:"Captain Lark""#);
        assert_eq!(
            with_actor("speaker:Robin", actor),
            r#"speaker:Robin actor:"Captain Lark""#
        );
        assert!(test_match(&with_actor("harbour search", actor), "ic", &[]));
        assert!(!test_match(&with_actor("harbour party", actor), "ic", &[]));
        assert!(!test_match(
            &with_actor("harbour OR tower", "Mira"),
            "ic",
            &[]
        ));
        let special = r#"A \ "B" (OR)"#;
        let query = Query::compile(&with_actor("", special)).expect("escaped actor name");
        assert!(
            matches!(query.root, Expression::Test(Filter::Actor(name)) if name == special.to_lowercase())
        );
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
    fn list_queries_respect_literals_and_fail_closed() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let query = "speaker NOT IN speakers OR (actor IN roster AND actor NOT IN actors)";
        set_saved(dir.path(), query, true)?;
        assert_eq!(saved(dir.path())?, [query]);
        assert!(Query::compile(query).expect("valid lists").uses_lists());
        assert!(!test_match("speaker not in speakers", "ic", &[]));
        for bad in [
            "speaker NOT IN",
            "actor IN",
            "tag:ic OR actor NOT IN missing",
        ] {
            assert_eq!(
                Query::compile(bad).expect_err(bad),
                SyntaxError::InvalidFilter
            );
            assert!(set_saved(dir.path(), bad, true).is_err());
        }
        for literal in [
            r#""speaker not in speakers""#,
            r#"actor:"Not in roster""#,
            "speaker NOT tag:ic",
            "walk in town",
        ] {
            assert!(!Query::compile(literal).expect(literal).uses_lists());
        }
        Ok(())
    }

    #[test]
    fn boolean_precedence_and_nested_groups() {
        for query in [
            "speaker:Robin oR speaker:Taylor AnD tag:rules",
            "speaker:Robin OR speaker:Taylor tag:rules",
            "(speaker:Robin OR speaker:Taylor) tag:ic",
            "speaker:Robin AND(tag:ic OR tag:narration)",
            "speaker:Robin (tag:ic OR tag:narration) -(tag:rules OR is:reviewed)",
            "(speaker:Robin AND (tag:rules OR tag:ic)) OR confidence:<0.5",
            "nOt speaker:Taylor AND NOT(tag:rules OR NOT tag:ic)",
            "NOT NOT tag:ic",
            "harbour AND captain",
            r#"(after:2026-10-01 OR before:2026-09-30) AND -"captain or lark""#,
        ] {
            assert!(test_match(query, "ic", &[]), "{query}");
        }
        for query in [
            "(speaker:Robin OR speaker:Taylor) AND tag:rules",
            "speaker:Taylor OR tag:ic AND NOT has:highlight",
            "NOT speaker:Robin AND tag:rules",
            "NOT (speaker:Taylor OR (tag:ic AND colour:yellow))",
            "-(tag:ic OR tag:rules)",
            "(speaker:Robin OR speaker:Taylor)(tag:rules OR tag:table)",
        ] {
            assert!(!test_match(query, "ic", &[]), "{query}");
        }
    }

    #[test]
    fn field_values_and_quoted_phrases_can_contain_syntax() {
        let query =
            Query::compile(r#"speaker:Or AND actor:"Captain (Red and Blue)" AND "(AND OR NOT)""#)
                .expect("literal names");
        let mut seen = Vec::new();
        assert!(query.root.matches(&mut |filter| {
            seen.push(match filter {
                Filter::Speaker(name) => name.clone(),
                Filter::Actor(name) => name.clone(),
                Filter::Text(text) => text.clone(),
                _ => return false,
            });
            true
        }));
        assert_eq!(seen, ["or", "captain (red and blue)", "(and or not)"]);
    }

    #[test]
    fn boolean_queries_validate_all_branches_but_match_lazily() {
        let query =
            Query::compile(r#"speaker:Robin OR (chapter:"The Crossing" AND NOT is:reviewed)"#)
                .expect("valid expression");
        assert_eq!(
            query.needs(),
            Some(Needs {
                chapters: true,
                reviews: true
            })
        );
        let mut calls = 0;
        assert!(query.root.matches(&mut |_| {
            calls += 1;
            true
        }));
        assert_eq!(calls, 1);
        for (bad, expected) in [
            ("tag:ic OR", SyntaxError::MissingTerm),
            ("AND tag:ic", SyntaxError::MissingTerm),
            ("tag:ic AND OR tag:ooc", SyntaxError::MissingTerm),
            ("tag:ic OR (tag:rules AND)", SyntaxError::MissingTerm),
            ("()", SyntaxError::MissingTerm),
            ("NOT", SyntaxError::MissingTerm),
            ("-", SyntaxError::MissingTerm),
            ("(tag:ic OR tag:ooc", SyntaxError::Parenthesis),
            ("tag:ic)", SyntaxError::Parenthesis),
            ("tag:ic OR tag:bad", SyntaxError::InvalidFilter),
            ("tag:ic OR \"unterminated", SyntaxError::Quote),
        ] {
            assert_eq!(Query::compile(bad).expect_err(bad), expected, "{bad}");
        }
    }

    #[test]
    fn deeply_nested_groups_are_bounded_and_long_operator_runs_are_flat() {
        let nested = format!("{}tag:ic{}", "(".repeat(1024), ")".repeat(1024));
        assert_eq!(
            Query::compile(&nested).expect_err("depth"),
            SyntaxError::NestingLimit
        );
        assert!(test_match(
            &format!("{}tag:ic", "NOT ".repeat(4096)),
            "ic",
            &[]
        ));
        assert!(test_match(
            &format!("{}tag:ic", "tag:rules OR ".repeat(4096)),
            "ic",
            &[]
        ));
    }

    #[test]
    fn quoted_operators_are_plain_text() {
        for (input, literal, negative) in [
            (r#""AND""#, "and", false),
            (r#""-tag:ic""#, "-tag:ic", false),
            (r#"-"actor:Robin""#, "actor:robin", true),
            (r#""say \"ahoy\"""#, "say \"ahoy\"", false),
        ] {
            let query = Query::parse(input).expect("literal query");
            let hit = query.root.matches(&mut |filter| {
                assert!(matches!(filter, Filter::Text(text) if text == literal));
                true
            });
            assert_eq!(hit, !negative);
        }
        assert!(Query::parse(r#""""#).is_none());
    }

    #[test]
    fn confidence_is_the_mean_of_known_words() {
        let mut word = Word {
            alternatives: Vec::new(),
            corrected: false,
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
    fn picker_numbers_and_names_find_the_same_stored_swatches() {
        for (index, name) in COLOURS.iter().enumerate() {
            for field in [format!("colour:{}", index + 1), format!("color:{name}")] {
                let query = Query::parse(&field).expect("valid swatch");
                assert!(
                    query.root.matches(&mut |filter| {
                        matches!(filter, Filter::Colour(Some(id)) if usize::from(*id) == index)
                    }),
                    "{field}"
                );
            }
        }
        assert!(test_match(
            "has:highlight (colour:1 AND color:8) -colour:10",
            "ic",
            &[]
        ));
        for bad in ["0", "11", "01", "+1", "-1", "1.5", "256"] {
            assert!(
                Query::parse(&format!("colour:{bad} OR tag:ic")).is_none(),
                "{bad}"
            );
        }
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
        let expression = "(tag:ic OR tag:narration) AND NOT is:reviewed";
        set_saved(folder, expression, true)?;
        assert!(set_saved(folder, "(tag:ic OR)", true).is_err());
        let queries = saved(folder)?;
        assert_eq!(queries, [expression, "tag:ooc"]);
        assert!(test_match(&queries[0], "ic", &[]));
        Ok(())
    }
}

#[cfg(test)]
mod document_tests {
    use super::*;

    #[test]
    fn documents_share_grouping_and_operators_without_fabricating_transcript_fields() {
        let passes = |q| {
            Query::compile(q).expect("query").matches_document(
                "knowledge",
                "The Harbour",
                "The dusk ferry",
                &["Port".to_owned()],
            )
        };
        assert!(passes(
            "workspace:(notebook knowledge) title:harb topic:port NOT speaker:Finch"
        ));
        assert!(passes("speaker:Robin OR (dusk AND ferry)"));
        assert!(!passes("workspace:comments OR tag:ic"));
        assert!(!passes("harbour dusk"));
        assert!(Query::compile("topic:port OR workspace:secret").is_err());
        assert!(Query::compile("title:").is_err());
    }
    #[test]
    fn excerpts_survive_unicode_case_expansion_and_ignore_exclusions() {
        let text = "İ 港 · FERRY crossed";
        let find = |input| Query::compile(input).expect("query").body_position(text);
        assert_eq!(find("workspace:knowledge ferry"), text.find("FERRY"));
        assert_eq!(find("NOT ferry"), None);
        assert_eq!(find("NOT NOT ferry"), text.find("FERRY"));
        assert_eq!(find("title:ferry"), None);
        assert_eq!(find("\"ferry crossed\""), text.find("FERRY"));
        assert_eq!(find("concept:travel"), text.find("FERRY"));
    }
}
