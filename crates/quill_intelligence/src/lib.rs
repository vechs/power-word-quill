//! Pure campaign evidence planning and review. No credentials, filesystem, storage or I/O.
//! Callers must supply only evidence authorised for this specific run.
#![deny(unsafe_code, missing_docs, missing_debug_implementations)]
#![warn(clippy::missing_errors_doc, clippy::unwrap_used)]

mod claims;
mod plan;
pub mod review;

pub use claims::{deduplicate, parse, Claim};
pub use plan::{plan, synthesis, Batch};

use serde_json::{json, Value};

/// Omit IDs and annotations from model input. The local one-based number
/// only has meaning together with the caller's exact batch manifest.
/// A null number denotes read-only context. Never substitute a local display
/// clock or elapsed recording offset when UTC Unix milliseconds are absent.
pub fn evidence(
    number: Option<usize>,
    utc_ms: Option<i64>,
    speaker: &str,
    actor: Option<&str>,
    tag: &str,
    text: &str,
) -> Value {
    json!([number, utc_ms, speaker, actor, tag, text])
}

/// Project an authorised server speech row for a browser, worker or wizard.
/// Callers own source validation, visibility and version pinning. Never
/// include the source JSON itself in a prompt.
pub fn server_evidence(number: usize, line: &Value) -> Value {
    evidence(
        Some(number),
        line["utc_ms"].as_i64(),
        line["speaker"].as_str().unwrap_or_default(),
        line["actor"].as_str(),
        line["tag"].as_str().unwrap_or("unclassified"),
        line["text"].as_str().unwrap_or_default(),
    )
}

/// Return the original IDs for all and only the numbered sources in a
/// passage. Desktop numbers are session-relative, server numbers batch-relative.
///
/// # Errors
/// Rejects empty, missing and out-of-range citations, including zero.
pub fn citations<T: Clone + Eq>(
    numbers: &[usize],
    first: usize,
    ids: &[T],
) -> Result<Vec<T>, &'static str> {
    if first == 0 || numbers.is_empty() || numbers.len() > ids.len() {
        return Err("Invalid citation count");
    }
    let mut selected = Vec::new();
    for &n in numbers {
        let id = n
            .checked_sub(first)
            .and_then(|i| ids.get(i))
            .ok_or("Invalid citation")?;
        if !selected.contains(id) {
            selected.push(id.clone());
        }
    }
    Ok(selected)
}

/// Extract plain JSON from models that enclose a reply in a Markdown fence.
pub fn unfence(text: &str) -> &str {
    let trimmed = text.trim();
    trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|s| s.strip_suffix("```"))
        .unwrap_or(trimmed)
}

/// The category names exposed by PWQ's journal.
pub const CATEGORIES: [&str; 9] = [
    "Session",
    "Character",
    "Monster",
    "Lore",
    "Location",
    "Faction",
    "Item",
    "Quest",
    "Event",
];

/// Control the size of a compact array of evidence without dropping any row
/// between batches. The first single row may exceed the desktop's soft budget.
#[derive(Debug)]
pub struct EvidenceBudget {
    bytes: usize,
    remaining: usize,
}

impl EvidenceBudget {
    /// Start an empty batch.
    pub fn new(limit: usize) -> Self {
        Self {
            bytes: 0,
            remaining: limit,
        }
    }
    /// Try to append one element, including a separator. On failure start a new batch.
    pub fn admit(&mut self, row: &Value) -> bool {
        let cost = row.to_string().len() + 1;
        if self.bytes > 0 && cost > self.remaining {
            return false;
        }
        self.bytes += cost;
        self.remaining = self.remaining.saturating_sub(cost);
        true
    }
}

/// Select eligible spoken lines from one already-authorised transcript.
/// The caller must still recheck grants and revision at submission. These
/// borrowed rows can include private fields. Use `server_evidence` for preview.
pub fn selected_dialogue<'a, T: AsRef<str>>(
    lines: &'a [Value],
    tags: &'a [T],
) -> impl Iterator<Item = &'a Value> {
    lines.iter().filter(move |line| {
        line["foundry"] != true
            && line["source"] != "Foundry"
            && line["text"]
                .as_str()
                .is_some_and(|text| !text.trim().is_empty())
            && tags
                .iter()
                .any(|t| t.as_ref() == line["tag"].as_str().unwrap_or("unclassified"))
    })
}

/// The input allowance counts UTF-8 dialogue and a trimmed question once.
/// It is independent of model token costs and per-prompt framing.
#[derive(Debug, Clone, Copy)]
pub struct ReviewSize {
    /// Number of selected speech lines.
    pub lines: usize,
    /// Byte reservation for the supplied dialogue and question.
    pub bytes: usize,
}

impl ReviewSize {
    /// Include historical rows only after the server has authorised them.
    pub fn measure<'a>(rows: impl IntoIterator<Item = &'a Value>, question: &str) -> Self {
        rows.into_iter().fold(
            Self {
                lines: 0,
                bytes: question.trim().len(),
            },
            |mut size, row| {
                size.lines += 1;
                size.bytes = size
                    .bytes
                    .saturating_add(row["text"].as_str().map_or(0, str::len));
                size
            },
        )
    }

    /// The complete input must also fit the planner's batch and step limits.
    pub fn too_large(self) -> bool {
        self.bytes > 4 * 1024 * 1024 || self.lines > 32768
    }
}
