//! Model replies can propose text and classifications, never access or publication.
use super::{citations, unfence, CATEGORIES};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
/// A proposal awaiting human review. Source references are bound locally.
pub struct Claim {
    /// Journal category or a one-line Correction or Highlight proposal.
    pub category: String,
    /// Short, plain title.
    pub title: String,
    /// A single claim, correction rationale or exact quotation.
    pub text: String,
    /// Unverified, theory, statement or contradictory. Never confirmed by a model.
    pub status: String,
    /// Opaque authorised evidence IDs, in order of citation.
    pub sources: Vec<String>,
    /// Optional proposed classification.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    /// Optional proposed actor for in-character material.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actor: Option<String>,
    /// Optional sticky note swatch from one to ten.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub colour: Option<u8>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    claims: Vec<Proposed>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Proposed {
    category: String,
    title: String,
    text: String,
    status: String,
    sources: Vec<usize>,
    tag: Option<String>,
    actor: Option<String>,
    colour: Option<u8>,
}

fn plain(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max
        && !value.contains(['<', '>', '`'])
        && !value.contains("](")
        && !value.contains("![")
        && !value.chars().any(char::is_control)
}

impl Proposed {
    fn resolve(self, sources: &[String]) -> Result<Claim, &'static str> {
        let correction = self.category == "Correction";
        let highlight = self.category == "Highlight";
        if !(correction || highlight || CATEGORIES.contains(&self.category.as_str()))
            || !plain(&self.title, 240)
            || !plain(&self.text, 4096)
            || !matches!(
                self.status.as_str(),
                "unverified" | "statement" | "theory" | "contradictory"
            )
            || ((correction || highlight) && self.sources.len() != 1)
            || correction != (self.tag.is_some() || self.actor.is_some())
            || highlight != self.colour.is_some()
            || self.colour.is_some_and(|n| !(1..=10).contains(&n))
            || self.tag.as_deref().is_some_and(|s| {
                !matches!(
                    s,
                    "ic" | "ooc" | "rules" | "table" | "narration" | "unclassified"
                )
            })
            || self.actor.as_deref().is_some_and(|s| {
                !plain(s, 200) || self.tag.as_deref().is_some_and(|tag| tag != "ic")
            })
        {
            return Err("Invalid intelligence claim");
        }
        Ok(Claim {
            category: self.category,
            title: self.title.trim().to_owned(),
            text: self.text.trim().to_owned(),
            status: self.status,
            sources: citations(&self.sources, 1, sources)?,
            tag: self.tag,
            actor: self.actor,
            colour: self.colour,
        })
    }
}

/// Check the entire reply before returning any proposals.
///
/// # Errors
/// Rejects oversized or malformed replies, unsupported statuses or edits and
/// citations outside this exact batch.
pub fn parse(text: &str, sources: &[String]) -> Result<Vec<Claim>, &'static str> {
    let mut seen = HashSet::new();
    if text.len() > 524288
        || sources.is_empty()
        || sources.len() > 128
        || sources.iter().any(|id| id.is_empty() || !seen.insert(id))
    {
        return Err("Invalid model reply or source count");
    }
    let reply: Response =
        serde_json::from_str(unfence(text)).map_err(|_| "Invalid intelligence reply")?;
    if reply.claims.len() > 128 {
        return Err("Too many intelligence claims");
    }
    reply
        .claims
        .into_iter()
        .map(|claim| claim.resolve(sources))
        .collect()
}

/// Merge identical journal claims, retaining every distinct citation. Keep
/// contradictions and edits to separate transcript lines independently reviewable.
pub fn deduplicate(claims: Vec<Claim>) -> Vec<Claim> {
    let mut merged: Vec<Claim> = Vec::new();
    let mut indices = HashMap::<_, usize>::new();
    for claim in claims {
        let line = matches!(claim.category.as_str(), "Correction" | "Highlight")
            .then(|| claim.sources.first().cloned());
        let key = (
            claim.category.clone(),
            claim.title.to_lowercase(),
            claim.text.clone(),
            claim.status.clone(),
            line,
            claim.tag.clone(),
            claim.actor.clone(),
            claim.colour,
        );
        if let Some(&i) = indices.get(&key) {
            let old = &mut merged[i];
            let new: Vec<_> = claim
                .sources
                .iter()
                .filter(|s| !old.sources.contains(s))
                .collect();
            if old.sources.len() + new.len() <= 128 {
                old.sources.extend(new.into_iter().cloned());
                continue;
            }
        }
        indices.insert(key, merged.len());
        merged.push(claim);
    }
    merged
}
