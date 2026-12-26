//! Portable Find grammar and evaluator, shared with the WebAssembly reader.
//! No archive, native database or GPUI dependencies.
#[path = "concepts.rs"]
pub(super) mod concepts;
#[path = "parser.rs"]
mod parser;

use super::TAGS;
use chrono::NaiveDate;

/// Canonical field names shown in Find. The alias `color` is also accepted.
pub const KEYWORDS: &[&str] = &[
    "concept",
    "workspace",
    "title",
    "topic",
    "speaker",
    "actor",
    "tag",
    "source",
    "session",
    "chapter",
    "scene",
    "reference",
    "has",
    "is",
    "colour",
    "confidence",
    "before",
    "after",
];

pub(crate) const COLOURS: &[&str] = &[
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

pub(super) enum Filter {
    Text(String),
    Concept(&'static [&'static str]),
    Workspace(String),
    Title(String),
    Topic(String),
    Speaker(String),
    Actor(String),
    Assigned(NameField),
    Member(NameField, NameList),
    Tag(String),
    Chapter(String),
    Scene(String),
    Session(String),
    Microphone(bool),
    Tagged,
    Reference(Option<String>),
    Flagged,
    After(NaiveDate),
    Before(NaiveDate),
    Highlight,
    Colour(Option<u8>),
    Reviewed(bool),
    Confidence(Comparison, f32),
}

pub(super) enum NameField {
    Speaker,
    Actor,
}

impl NameField {
    fn value<'a>(&self, row: &Candidate<'a>) -> Option<&'a str> {
        match self {
            Self::Speaker => Some(row.speaker),
            Self::Actor => row.actor,
        }
        .filter(|s| !s.trim().is_empty())
    }
}

pub(super) enum NameList {
    Gm,
    Speakers,
    Roster,
    Actors,
}

pub(super) enum Comparison {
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
    pub(super) chapters: bool,
    pub(super) reviews: bool,
}

impl Filter {
    pub(super) fn matches_workspace(
        &self,
        workspace: &str,
        title: Option<&str>,
        topics: &[String],
    ) -> bool {
        match self {
            Self::Workspace(name) => workspace == name,
            Self::Title(term) => title.is_some_and(|title| title.contains(term)),
            Self::Topic(term) => topics.iter().any(|s| s.to_lowercase() == *term),
            _ => false,
        }
    }

    fn parse(text: &str, needs: &mut Needs) -> Option<Self> {
        let (field, value) = text.split_once(':').unwrap_or(("", text));
        let filter = match field {
            "concept" => Filter::Concept(concepts::resolve(value)?),
            "workspace"
                if matches!(
                    value,
                    "sessions" | "notebook" | "knowledge" | "references" | "foundry" | "comments"
                ) =>
            {
                Filter::Workspace(value.into())
            }
            "title" if !value.is_empty() => Filter::Title(value.into()),
            "topic" if !value.is_empty() => Filter::Topic(value.into()),
            "speaker" if !value.is_empty() => Filter::Speaker(value.into()),
            "actor" if !value.is_empty() => Filter::Actor(value.into()),
            "tag" => {
                let tag = value
                    .strip_prefix('[')
                    .and_then(|s| s.strip_suffix(']'))
                    .unwrap_or(value);
                if !TAGS.contains(&tag) {
                    return None;
                }
                Filter::Tag(tag.into())
            }
            "after" => Filter::After(value.parse().ok()?),
            "before" => Filter::Before(value.parse().ok()?),
            "has" if value == "highlight" => Filter::Highlight,
            "has" if value == "actor" => Filter::Assigned(NameField::Actor),
            "has" if value == "tag" => Filter::Tagged,
            "has" if value == "reference" => Filter::Reference(None),
            "reference" if !value.is_empty() => Filter::Reference(Some(value.into())),
            "source" if matches!(value, "microphone" | "speaker") => {
                Filter::Microphone(value == "microphone")
            }
            "session" if !value.is_empty() => Filter::Session(value.into()),
            "is" if value == "flagged" => Filter::Flagged,
            "colour" | "color" if value == "theme" => Filter::Colour(None),
            "colour" | "color" => {
                // Picker numbers start at one. Stored colours and named filters start at zero.
                let index = if value.starts_with(|c: char| c.is_ascii_digit() && c != '0') {
                    let number = value.parse::<usize>().ok()?;
                    (1..=COLOURS.len())
                        .contains(&number)
                        .then_some(number - 1)?
                } else {
                    COLOURS.iter().position(|&c| c == value)?
                };
                Filter::Colour(Some(u8::try_from(index).ok()?))
            }
            "is" if matches!(value, "reviewed" | "unreviewed") => {
                needs.reviews = true;
                Filter::Reviewed(value == "reviewed")
            }
            "chapter" | "scene" if !value.is_empty() => {
                needs.chapters = true;
                if field == "chapter" {
                    Filter::Chapter(value.into())
                } else {
                    Filter::Scene(value.into())
                }
            }
            "confidence" => Comparison::parse(value)?,
            _ if KEYWORDS.contains(&field) => return None,
            _ => Filter::Text(text.into()),
        };
        Some(filter)
    }
}

/// Syntax diagnostics contain no user-provided text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyntaxError {
    /// A filter has an invalid value or malformed quoting.
    InvalidFilter,
    /// A group or operand is empty.
    MissingTerm,
    /// A group has an unmatched opening or closing parenthesis.
    Parenthesis,
    /// A quoted phrase has no closing quote.
    Quote,
    /// The query exceeds the supported group depth.
    NestingLimit,
}

pub(super) enum Expression {
    Test(Filter),
    All(Vec<Expression>),
    Any(Vec<Expression>),
    Not(Box<Expression>),
}

impl Expression {
    pub(super) fn matches(&self, test: &mut impl FnMut(&Filter) -> bool) -> bool {
        match self {
            Self::Test(filter) => test(filter),
            Self::All(terms) => terms.iter().all(|term| term.matches(test)),
            Self::Any(terms) => terms.iter().any(|term| term.matches(test)),
            Self::Not(term) => !term.matches(test),
        }
    }
}

/// Compiled predicates in a single Find expression.
pub struct Query {
    pub(super) root: Expression,
    pub(super) needs: Needs,
    usage: Usage,
}

#[derive(Default)]
struct Usage {
    lists: bool,
    flags: bool,
    references: bool,
    sessions: bool,
}

impl Default for Query {
    fn default() -> Self {
        Self {
            root: Expression::All(Vec::new()),
            needs: Needs::default(),
            usage: Usage::default(),
        }
    }
}

/// Search fields that are portable between a desktop row and a browser copy.
pub(super) struct Candidate<'a> {
    pub session_name: &'a str,
    pub body: &'a str,
    pub speaker: &'a str,
    pub actor: Option<&'a str>,
    pub tag: Option<&'a str>,
    pub day: Option<NaiveDate>,
    pub microphone: Option<bool>,
    pub chapter: Option<&'a str>,
    pub scene: Option<&'a str>,
    pub reviewed: Option<bool>,
    pub flagged: bool,
}

impl Query {
    /// Compile a case-insensitive Find expression with NOT, AND and OR in decreasing precedence.
    ///
    /// # Errors
    /// Returns a syntax diagnostic if any branch is invalid, even an unreachable one.
    pub fn compile(input: &str) -> Result<Self, SyntaxError> {
        parser::compile(input)
    }

    /// Whether matching requires a snapshot of campaign and session names.
    pub fn uses_lists(&self) -> bool {
        self.usage.lists
    }

    /// Whether the complete Review Queue should be scanned before matching.
    pub fn uses_flags(&self) -> bool {
        self.usage.flags
    }

    /// Whether this expression uses a named reference or a citation predicate.
    pub fn uses_references(&self) -> bool {
        self.usage.references
    }

    /// Whether this expression uses a session name.
    pub fn uses_sessions(&self) -> bool {
        self.usage.sessions
    }

    /// Non-empty only if matching needs an archive lookup.
    pub fn needs(&self) -> Option<Needs> {
        (self.needs != Needs::default()).then_some(self.needs)
    }

    pub(super) fn evaluate(
        &self,
        row: &Candidate<'_>,
        mut text: impl FnMut(&str) -> bool,
        colours: &(impl Iterator<Item = Option<u8>> + Clone),
        mut reference: impl FnMut(Option<&str>) -> bool,
        member: impl Fn(&NameList, &str) -> bool,
        confidence: impl Fn() -> Option<f32>,
    ) -> bool {
        self.root.matches(&mut |filter| match filter {
            Filter::Text(needle) => text(needle),
            Filter::Concept(terms) => concepts::position(row.body, terms).is_some(),
            Filter::Workspace(_) | Filter::Title(_) | Filter::Topic(_) => {
                filter.matches_workspace("sessions", None, &[])
            }
            Filter::Speaker(name) => row.speaker.to_lowercase() == *name,
            Filter::Actor(name) => row.actor.is_some_and(|s| s.to_lowercase() == *name),
            Filter::Assigned(field) => field.value(row).is_some(),
            Filter::Member(field, list) => field.value(row).is_some_and(|name| member(list, name)),
            Filter::Chapter(name) => row.chapter == Some(name),
            Filter::Scene(name) => row.scene == Some(name),
            Filter::Session(name) => row.session_name.trim().to_lowercase() == name.trim(),
            Filter::Microphone(mic) => row.microphone == Some(*mic),
            Filter::Tagged => row
                .tag
                .is_some_and(|tag| !tag.is_empty() && tag != "unclassified"),
            Filter::Reference(name) => row.tag.is_some() && reference(name.as_deref()),
            Filter::Flagged => row.flagged,
            Filter::Tag(tag) => row.tag == Some(tag),
            Filter::After(day) => row.day.is_some_and(|d| d >= *day),
            Filter::Before(day) => row.day.is_some_and(|d| d < *day),
            Filter::Highlight => colours.clone().next().is_some(),
            Filter::Colour(colour) => colours.clone().any(|c| c == *colour),
            Filter::Reviewed(done) => row.reviewed == Some(*done),
            Filter::Confidence(op, limit) => {
                confidence().is_some_and(|value| op.test(value, *limit))
            }
        })
    }
}
