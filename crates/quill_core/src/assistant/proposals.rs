//! Resolve provider or MCP input into reviewable, immutable snapshots.
//! The registry has no way to accept its own proposals.
use super::{party, Row, PENDING};
use crate::{actors, archive, classification, invalid, search::COLOURS, StorageResult};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{borrow::Borrow, path::Path};
use uuid::Uuid;

/// A proposed mark in the UTF-16 coordinates used by the session archive.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HighlightSuggestion {
    /// Exact excerpt, checked against the original text.
    pub quote: String,
    /// Start of the selected occurrence, in UTF-16 code units.
    pub location: usize,
    /// Zero-based stored swatch, or the theme colour.
    pub colour: Option<u8>,
    /// Optional sticky note shown before acceptance.
    pub note: Option<String>,
}
debug_summary!(HighlightSuggestion, "location" => location, "colour" => colour);

/// A pending change and the exact version that it applies to.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    /// In-memory proposal identity.
    pub id: Uuid,
    /// Target session.
    pub session: Uuid,
    /// Target transcript entry.
    pub line: Uuid,
    /// Original speaker. Proposals never change attribution to another player.
    pub speaker: String,
    /// Original actor assignment.
    pub before_actor: Option<String>,
    /// Original classification.
    pub before_tag: String,
    /// Original transcript.
    pub before: String,
    /// Proposed transcript, unchanged for metadata-only edits.
    pub after: String,
    /// Proposed actor assignment.
    pub actor: Option<String>,
    /// Proposed classification.
    pub tag: String,
    /// Proposed mark, mutually exclusive with edits.
    pub highlight: Option<HighlightSuggestion>,
    /// Explanation to review.
    pub reason: String,
}
debug_summary!(Suggestion, "id" => id, "session" => session, "line" => line);

impl Suggestion {
    /// One append-only journal correction covering every changed field.
    pub fn patch(&self) -> Value {
        let mut patch = json!({"edit_source":"Assistant"});
        if self.after != self.before {
            patch["text"] = json!(self.after);
        }
        if self.actor != self.before_actor {
            patch["actor"] = json!(self.actor);
        }
        if self.tag != self.before_tag {
            patch["tag"] = json!(self.tag);
        }
        patch
    }

    fn duplicate(&self, other: &Self) -> bool {
        self.line == other.line
            && self.session == other.session
            && self.speaker == other.speaker
            && self.before == other.before
            && self.before_actor == other.before_actor
            && self.before_tag == other.before_tag
            && self.after == other.after
            && self.actor == other.actor
            && self.tag == other.tag
            && self.highlight == other.highlight
    }
}

fn highlight(row: &Row, item: &Value) -> Option<HighlightSuggestion> {
    let quote = item["quote"].as_str()?;
    if quote.trim().is_empty() || quote.len() > 8192 {
        return None;
    }
    let mut matches = row.text.match_indices(quote);
    let start = if let Some(value) = item.get("occurrence") {
        let occurrence = usize::try_from(value.as_u64()?).ok()?;
        matches.nth(occurrence.checked_sub(1)?)?.0
    } else {
        let start = matches.next()?.0;
        if matches.next().is_some() {
            return None;
        }
        start
    };
    let colour = match item.get("colour").or_else(|| item.get("color")) {
        None => None,
        Some(value) => {
            let name = if let Some(number) = value.as_u64() {
                number.to_string()
            } else {
                value.as_str()?.trim().to_lowercase()
            };
            if name == "theme" {
                None
            } else {
                let index = COLOURS
                    .iter()
                    .position(|&c| c == name)
                    .or_else(|| name.parse::<usize>().ok()?.checked_sub(1))?;
                if index >= COLOURS.len() {
                    return None;
                }
                Some(index as u8)
            }
        }
    };
    let note = item
        .get("note")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if note.is_some_and(|s| s.len() > 4096) {
        return None;
    }
    Some(HighlightSuggestion {
        quote: quote.to_owned(),
        location: row.text[..start].encode_utf16().count(),
        colour,
        note: note.map(str::to_owned),
    })
}

pub(super) fn propose(
    folder: &Path,
    rows: &[impl Borrow<Row>],
    changes: &Value,
    require_before: bool,
) -> StorageResult<usize> {
    queue(folder, rows, changes, require_before, false)
}

pub(super) fn propose_highlights(
    folder: &Path,
    rows: &[impl Borrow<Row>],
    changes: &Value,
    require_before: bool,
) -> StorageResult<usize> {
    queue(folder, rows, changes, require_before, true)
}

fn queue(
    folder: &Path,
    rows: &[impl Borrow<Row>],
    changes: &Value,
    require_before: bool,
    marks: bool,
) -> StorageResult<usize> {
    let items = changes
        .as_array()
        .ok_or_else(|| invalid("Expected a suggestions array."))?;
    let cast = if !marks && items.iter().any(|item| item["actor"].is_string()) {
        Some((
            party(folder)?,
            actors::state(folder, None, None, "", "", "")?,
        ))
    } else {
        None
    };
    let mut proposed = Vec::new();
    for item in items.iter().take(150) {
        let Some(line) = archive::line_id(item, "line") else {
            continue;
        };
        let Some(row) = rows
            .iter()
            .map(Borrow::borrow)
            .find(|r| r.id == line && r.foundry.is_none())
        else {
            continue;
        };
        if (require_before || item.get("before").is_some())
            && item["before"].as_str() != Some(&row.text)
        {
            continue;
        }
        let mut suggestion = Suggestion {
            id: Uuid::new_v4(),
            session: row.session,
            line,
            speaker: row.speaker.clone(),
            before_actor: row.actor.clone(),
            before_tag: row.tag.clone(),
            before: row.text.clone(),
            actor: row.actor.clone(),
            tag: row.tag.clone(),
            after: row.text.clone(),
            highlight: None,
            reason: item["reason"]
                .as_str()
                .unwrap_or_default()
                .chars()
                .take(500)
                .collect(),
        };
        if marks {
            let Some(mark) = highlight(row, item) else {
                continue;
            };
            suggestion.highlight = Some(mark);
        } else {
            if !classification::valid(item) {
                continue;
            }
            if let Some(tag) = item["tag"].as_str() {
                suggestion.tag = tag.to_owned();
            }
            if let Some(after) = item.get("after") {
                let Some(text) = after.as_str() else { continue };
                if text != row.text {
                    if text.trim().is_empty() || text.len() > 8192 {
                        continue;
                    }
                    suggestion.after = text.trim().to_owned();
                }
            }
            if let Some(actor) = item.get("actor") {
                let Some(name) = actor.as_str() else { continue };
                if row.actor.as_deref() != Some(name) {
                    // A guessed name must not replace a deliberate choice or add to the cast.
                    if row.actor.is_some() || suggestion.tag != "ic" {
                        continue;
                    }
                    let Some((campaign, cast)) = &cast else {
                        continue;
                    };
                    let choices = campaign.as_ref().map_or_else(
                        || cast.shared_actors([row.session]),
                        |c| cast.picker_actors([row.session], c),
                    );
                    let normalized = name.trim().to_lowercase();
                    let Some(canonical) =
                        choices.into_iter().find(|a| a.to_lowercase() == normalized)
                    else {
                        continue;
                    };
                    suggestion.actor = Some(canonical);
                }
            }
            if suggestion.before == suggestion.after
                && suggestion.before_actor == suggestion.actor
                && suggestion.before_tag == suggestion.tag
            {
                continue;
            }
        }
        proposed.push(suggestion);
    }
    let mut pending = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let list = pending.entry(folder.into()).or_default();
    let before = list.len();
    for suggestion in proposed {
        if !list.iter().any(|other| suggestion.duplicate(other)) {
            list.push(suggestion);
        }
    }
    Ok(list.len() - before)
}
