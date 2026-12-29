//! Apply desktop Find to published fields of the visible transcript only.
use super::{Line, actor};
use quill_design::transcript::{TAGS as CLASSIFICATIONS, tag_index};

#[path = "../../../quill_core/src/search/query.rs"]
mod query;
use query::{Candidate, Expression, Filter, Query, SyntaxError};

const TAGS: [&str; CLASSIFICATIONS.len()] = {
    let mut keys = [""; CLASSIFICATIONS.len()];
    let mut i = 0;
    while i < keys.len() {
        keys[i] = CLASSIFICATIONS[i].0;
        i += 1;
    }
    keys
};

pub(super) fn tag(line: &Line) -> &'static str {
    TAGS[tag_index(&line.tag)]
}

// Validate every branch before matching. A missing field must not turn a
// negation into a match, even if another branch can satisfy the query.
fn available(expr: &Expression, sources: bool) -> bool {
    match expr {
        Expression::All(parts) | Expression::Any(parts) => {
            parts.iter().all(|e| available(e, sources))
        }
        Expression::Not(child) => available(child, sources),
        Expression::Test(Filter::Microphone(_)) => sources,
        Expression::Test(filter) => matches!(
            filter,
            Filter::Text(_)
                | Filter::Concept(_)
                | Filter::Speaker(_)
                | Filter::Actor(_)
                | Filter::Assigned(_)
                | Filter::Tag(_)
                | Filter::Tagged
                | Filter::Highlight
                | Filter::Colour(_)
                | Filter::Session(_)
                | Filter::Workspace(_)
        ),
    }
}

pub(super) struct Find<'a> {
    query: Query,
    session: &'a str,
}

impl<'a> Find<'a> {
    pub(super) fn compile(
        input: &str,
        session: &'a str,
        sources: bool,
    ) -> Result<Self, &'static str> {
        if input.len() > 512 {
            return Err("Text is too long.");
        }
        let query = Query::compile(input).map_err(|error| match error {
            SyntaxError::InvalidFilter => "Check search syntax",
            SyntaxError::MissingTerm => "Missing search term",
            SyntaxError::Parenthesis => "Unmatched parenthesis",
            SyntaxError::Quote => "Unclosed quote",
            SyntaxError::NestingLimit => "Too many nested groups",
        })?;
        if query.uses_lists()
            || query.uses_flags()
            || query.uses_references()
            || query.needs().is_some()
            || (query.uses_sessions() && session.trim().is_empty())
            || !available(&query.root, sources)
        {
            return Err("Search unavailable");
        }
        Ok(Self { query, session })
    }

    pub(super) fn matches(&self, line: &Line) -> bool {
        let row = Candidate {
            session_name: self.session,
            body: &line.text,
            speaker: line.speaker.trim(),
            actor: actor(line),
            tag: Some(tag(line)),
            day: None,
            microphone: line.microphone,
            chapter: None,
            scene: None,
            reviewed: None,
            flagged: false,
        };
        // Use only published swatches (zero is theme), never phone overrides.
        let colours = line.notes.iter().map(|n| n.colour.checked_sub(1));
        let mut lower = None;
        self.query.evaluate(
            &row,
            |word| {
                lower
                    .get_or_insert_with(|| line.text.to_lowercase())
                    .contains(word)
            },
            &colours,
            |_| false,
            |_, _| false,
            || None,
        )
    }
}
