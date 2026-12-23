//! Optional spelling suggestions learned from one campaign's manual edits.
//! The file stays alongside the local archive and outside the transfer index.
use super::{distance, terms, Entry, Suggestion};
use crate::{archive, StorageResult};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    path::Path,
};
use uuid::Uuid;

const FILE: &str = "learned-corrections.json";

#[derive(Serialize, Deserialize)]
struct Observation {
    session: Uuid,
    from: String,
    to: String,
    rejected: bool,
}

/// Private evidence, keyed by entry so re-editing a line cannot inflate a count.
#[derive(Default, Serialize, Deserialize)]
pub struct Memory {
    /// Whether to collect new edits and suggest matches in local review.
    pub enabled: bool,
    examples: BTreeMap<Uuid, Observation>,
}

debug_summary!(Memory, "enabled" => enabled, "examples" => examples.len());

/// One spelling pair in the campaign settings inspector.
pub struct Rule {
    /// Lowercase words to match at word boundaries.
    pub from: String,
    /// User-supplied replacement with its original capitalisation.
    pub to: String,
    /// Number of independent edits.
    pub edits: usize,
    /// Number of times the reviewer chose to keep the original wording.
    pub rejections: usize,
    /// True for an unambiguous pair with enough supporting examples.
    pub active: bool,
}

debug_summary!(Rule, "edits" => edits, "rejections" => rejections);

impl Memory {
    /// Missing files opt out, including in new campaigns.
    ///
    /// # Errors
    /// Fails if the campaign's learning file cannot be read or decoded.
    pub fn load(folder: &Path) -> StorageResult<Self> {
        let value = archive::read_json(&folder.join(FILE))?;
        Ok(serde_json::from_value::<Option<Self>>(value)?.unwrap_or_default())
    }

    /// Save the campaign's preferences and examples together.
    ///
    /// # Errors
    /// Fails if the learning file cannot be encoded or atomically replaced.
    pub fn save(&self, folder: &Path) -> StorageResult<()> {
        archive::write_json(&folder.join(FILE), &serde_json::to_value(self)?)
    }

    /// Summarise exact pairs. Never choose between competing spellings.
    pub fn rules(&self) -> Vec<Rule> {
        let mut pairs = BTreeMap::new();
        for example in self.examples.values() {
            let counts = pairs
                .entry(&example.from)
                .or_insert_with(BTreeMap::new)
                .entry(&example.to)
                .or_insert((0usize, 0usize));
            if example.rejected {
                counts.1 += 1;
            } else {
                counts.0 += 1;
            }
        }
        let mut rules = Vec::new();
        for (from, options) in pairs {
            let unique = options.values().filter(|(edits, _)| *edits > 0).count() == 1;
            for (to, (edits, rejections)) in options {
                rules.push(Rule {
                    from: from.clone(),
                    to: to.clone(),
                    edits,
                    rejections,
                    active: self.enabled && unique && edits.saturating_sub(rejections) >= 2,
                });
            }
        }
        rules
    }

    /// Forget an individual spelling pair and its past dismissals.
    pub fn forget(&mut self, from: &str, to: &str) {
        self.examples.retain(|_, e| e.from != from || e.to != to);
    }

    /// Forget all examples while preserving the opt-in setting.
    pub fn clear(&mut self) {
        self.examples.clear();
    }

    fn matcher(&self) -> BTreeMap<String, String> {
        if !self.enabled {
            return BTreeMap::new();
        }
        self.rules()
            .into_iter()
            .filter(|r| r.active)
            .map(|r| (r.from, r.to))
            .collect()
    }
}

/// Remember a short spelling change only after its single-entry edit was saved.
/// No full transcript sentences or voice data are needed.
///
/// # Errors
/// Fails if the local learning file cannot be read or updated.
pub fn record_edit(
    folder: &Path,
    session: Uuid,
    id: Uuid,
    before: &str,
    after: &str,
) -> StorageResult<()> {
    if before == after {
        return Ok(());
    }
    let mut memory = Memory::load(folder)?;
    if !memory.enabled {
        return Ok(());
    }
    let removed = memory.examples.remove(&id).is_some();
    if let Some((from, to)) = spelling_change(before, after) {
        memory.examples.insert(
            id,
            Observation {
                session,
                from,
                to,
                rejected: false,
            },
        );
    } else if !removed {
        return Ok(());
    }
    memory.save(folder)
}

pub(crate) fn purge(
    folder: &Path,
    sessions: &HashSet<Uuid>,
    deleted: &HashSet<Uuid>,
) -> StorageResult<()> {
    let mut memory = Memory::load(folder)?;
    let count = memory.examples.len();
    memory
        .examples
        .retain(|id, e| !sessions.contains(&e.session) && !deleted.contains(id));
    if memory.examples.len() != count {
        memory.save(folder)?;
    }
    Ok(())
}

fn term_span<'a>(text: &'a str, words: &[(usize, &str)]) -> Option<(usize, &'a str)> {
    if words.is_empty() || words.len() > 3 {
        return None;
    }
    let start = words.first()?.0;
    let (offset, last) = words.last()?;
    let term = &text[start..offset + last.len()];
    // Reject digits, punctuation, sentence boundaries and arbitrary rewrites.
    (term.len() <= 96
        && term
            .chars()
            .all(|c| c.is_alphabetic() || matches!(c, ' ' | '’' | '\'')))
    .then_some((start, term))
}

fn spelling_change(before: &str, after: &str) -> Option<(String, String)> {
    let a: Vec<_> = terms(before).collect();
    let b: Vec<_> = terms(after).collect();
    let left = a.iter().zip(&b).take_while(|(x, y)| x.1 == y.1).count();
    let right = a[left..]
        .iter()
        .rev()
        .zip(b[left..].iter().rev())
        .take_while(|(x, y)| x.1 == y.1)
        .count();
    let (i, old) = term_span(before, &a[left..a.len() - right])?;
    let (j, new) = term_span(after, &b[left..b.len() - right])?;
    if before[..i] != after[..j] || before[i + old.len()..] != after[j + new.len()..] {
        return None;
    }
    let old = old.to_lowercase();
    let folded = new.to_lowercase();
    let first = old.replace(' ', "");
    let second = folded.replace(' ', "");
    let len = first.chars().count().min(second.chars().count());
    if len < 4 || old == folded || distance(&first, &second) > len.div_ceil(3).min(3) {
        return None;
    }
    Some((old, new.to_owned()))
}

/// Precompute a lookup once per review scan, not once per word.
pub(super) struct Matcher {
    active: BTreeMap<String, String>,
    starts: HashSet<String>,
    memory: Memory,
}

impl Matcher {
    pub(super) fn load(folder: &Path) -> Self {
        // A broken optional sidecar must not block ordinary local review.
        // Opening the campaign editor surfaces the read error.
        let memory = Memory::load(folder).unwrap_or_default();
        let active = memory.matcher();
        let starts = active
            .keys()
            .filter_map(|key| key.split_whitespace().next().map(str::to_owned))
            .collect();
        Self {
            active,
            starts,
            memory,
        }
    }

    pub(super) fn suggest(
        &self,
        entry: &Entry,
        tokens: &[String],
        reasons: &mut Vec<String>,
    ) -> Option<Suggestion> {
        // Reuse the scan's existing folded words. Most lines have no candidate
        // and need neither another tokenisation nor any substring allocations.
        if self.active.is_empty()
            || self.memory.examples.contains_key(&entry.id)
            || !tokens.iter().any(|word| self.starts.contains(word))
        {
            return None;
        }
        let words: Vec<_> = terms(&entry.text).collect();
        for (i, token) in tokens.iter().enumerate() {
            if !self.starts.contains(token) {
                continue;
            }
            for width in (1..=3.min(words.len() - i)).rev() {
                let Some((at, original)) = term_span(&entry.text, &words[i..i + width]) else {
                    continue;
                };
                let from = original.to_lowercase();
                let Some(to) = self.active.get(&from) else {
                    continue;
                };
                let mut replacement = entry.text.clone();
                replacement.replace_range(at..at + original.len(), to);
                reasons.push(format!("Learned spelling “{original}” → “{to}”"));
                return Some(Suggestion {
                    original: entry.clone(),
                    replacement,
                    learned: Some((from, to.clone())),
                });
            }
        }
        None
    }
}

impl Suggestion {
    /// Count one explicit rejection per entry against a learned spelling.
    /// Ordinary campaign vocabulary suggestions never train the matcher.
    ///
    /// # Errors
    /// Fails when the learning file cannot be read or updated.
    pub fn reject_learned(&self, folder: &Path) -> StorageResult<()> {
        let Some((from, to)) = &self.learned else {
            return Ok(());
        };
        let mut memory = Memory::load(folder)?;
        if !memory.enabled
            || !memory
                .examples
                .values()
                .any(|e| e.from == *from && e.to == *to)
        {
            return Ok(());
        }
        memory.examples.insert(
            self.original.id,
            Observation {
                session: self.original.session,
                from: from.clone(),
                to: to.clone(),
                rejected: true,
            },
        );
        memory.save(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review;

    fn entry(text: &str) -> Entry {
        Entry {
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            time: 0.,
            table_overlap: false,
            speaker: "You".into(),
            actor: None,
            text: text.into(),
            duration_ms: Some(2_000),
        }
    }

    fn proposal(folder: &Path, line: &Entry) -> StorageResult<Option<Suggestion>> {
        let findings = review::scan(
            folder,
            std::slice::from_ref(line),
            &[],
            &[],
            &Default::default(),
        )?;
        Ok(findings.into_iter().find_map(|item| item.suggestion))
    }

    fn train(folder: &Path, line: &Entry) -> StorageResult<()> {
        record_edit(
            folder,
            line.session,
            line.id,
            &line.text,
            "Ask Captain Lark!",
        )
    }

    #[test]
    fn opt_in_is_local_and_needs_two_distinct_manual_edits() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path();
        let a = entry("Ask Captain Lock!");
        let b = entry("Ask Captain Lock!");
        let candidate = entry("Élan — unlocked, “LOCK”. lock?");
        train(folder, &a)?;
        assert!(!folder.join(FILE).exists());
        let mut memory = Memory::load(folder)?;
        memory.enabled = true;
        memory.save(folder)?;
        train(folder, &a)?;
        train(folder, &a)?;
        assert_eq!(Memory::load(folder)?.rules()[0].edits, 1);
        assert!(proposal(folder, &candidate)?.is_none());
        train(folder, &b)?;
        assert!(!std::fs::read_to_string(folder.join(FILE))?.contains("Captain"));
        assert!(proposal(&folder.join("other"), &candidate)?.is_none());
        let suggestion = proposal(folder, &candidate)?.expect("learned spelling");
        assert_eq!(
            suggestion.replacement_for(&candidate),
            Some("Élan — unlocked, “Lark”. lock?")
        );
        let mut changed = candidate.clone();
        changed.text.push('!');
        assert!(suggestion.replacement_for(&changed).is_none());
        suggestion.reject_learned(folder)?;
        suggestion.reject_learned(folder)?;
        assert_eq!(Memory::load(folder)?.rules()[0].rejections, 1);
        let fresh = entry("Lock");
        assert!(proposal(folder, &fresh)?.is_none());
        train(folder, &entry("Ask Captain Lock!"))?;
        assert!(proposal(folder, &fresh)?.is_some());
        assert!(proposal(folder, &candidate)?.is_none());
        let mut memory = Memory::load(folder)?;
        memory.enabled = false;
        memory.save(folder)?;
        assert!(proposal(folder, &fresh)?.is_none());
        memory.clear();
        memory.save(folder)?;
        assert!(Memory::load(folder)?.rules().is_empty());
        Ok(())
    }

    #[test]
    fn ambiguity_disables_a_pair_until_forgotten_and_purges_follow_the_bin() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path();
        let mut memory = Memory::load(folder)?;
        memory.enabled = true;
        memory.save(folder)?;
        let a = entry("Ask Captain Lock!");
        let b = entry("Ask Captain Lock!");
        train(folder, &a)?;
        train(folder, &b)?;
        let c = entry("Lock");
        record_edit(folder, c.session, c.id, "Lock", "Luck")?;
        let fresh = entry("Lock");
        assert!(proposal(folder, &fresh)?.is_none());
        let mut memory = Memory::load(folder)?;
        memory.forget("lock", "Luck");
        memory.save(folder)?;
        assert!(proposal(folder, &fresh)?.is_some());
        purge(folder, &HashSet::from([a.session]), &HashSet::new())?;
        assert!(proposal(folder, &fresh)?.is_none());
        purge(folder, &HashSet::new(), &HashSet::from([b.id]))?;
        assert!(Memory::load(folder)?.rules().is_empty());
        Ok(())
    }

    #[test]
    fn learns_only_short_spelling_changes_without_surrounding_rewrites() {
        assert_eq!(
            spelling_change("At Silver Shore!", "At Silvershore!"),
            Some(("silver shore".into(), "Silvershore".into()))
        );
        for (old, new) in [
            ("hi", "High"),
            ("Near", "near"),
            ("The bridge", "The bridge!"),
            ("Ask Captain Lock!", "Ask Captain Lark."),
            ("Lock", "Whispered"),
            ("One 2", "One 3"),
            ("Knock. Lock", "Knack. Luck"),
            ("Lock", "Lock now"),
            ("Now Lock", "Lock"),
        ] {
            assert!(spelling_change(old, new).is_none(), "{old} / {new}");
        }
    }
}
