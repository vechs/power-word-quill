//! Optional spelling suggestions learned from one campaign's explicit corrections.
//! The file stays alongside the local archive and outside the transfer index.
use super::{distance, terms, Entry, Suggestion};
use crate::{archive, StorageResult};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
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
    // Older observations were exclusively hand edits or rejections.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    accepted: bool,
}

/// Private evidence, keyed by entry so re-editing a line cannot inflate a count.
#[derive(Default, Serialize, Deserialize)]
pub struct Memory {
    /// Whether to collect new edits and suggest matches in local review.
    pub enabled: bool,
    examples: BTreeMap<Uuid, Observation>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    paused: BTreeSet<(String, String)>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pronunciations: BTreeSet<(String, String)>,
}

debug_summary!(Memory, "enabled" => enabled, "examples" => examples.len());

/// One spelling pair in the campaign settings inspector.
pub struct Rule {
    /// Lowercase words to match at word boundaries.
    pub from: String,
    /// User-supplied replacement with its original capitalisation.
    pub to: String,
    /// A manually entered pronunciation may be used without prior examples.
    pub pronunciation: bool,
    /// Number of independent edits.
    pub edits: usize,
    /// Explicit approvals in the local Review Queue, counted separately from edits.
    pub accepted: usize,
    /// Number of times the reviewer chose to keep the original wording.
    pub rejections: usize,
    /// User suspension retains evidence until resumed or forgotten.
    pub paused: bool,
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

    /// Add a deliberately spelled-out pronunciation, without training the decoder.
    /// Refuse duplicate entries, empty words or more than three words on either side.
    pub fn add_pronunciation(&mut self, heard: &str, written: &str) -> bool {
        let heard = heard.trim().to_lowercase();
        let written = written.trim();
        let valid = |s: &str| {
            s.len() <= 96
                && s.split(' ').all(|w| w.chars().any(char::is_alphabetic))
                && term_span(s, &terms(s).collect::<Vec<_>>()) == Some((0, s))
        };
        self.enabled
            && valid(&heard)
            && valid(written)
            && heard != written.to_lowercase()
            && self.pronunciations.insert((heard, written.to_owned()))
    }

    // Include only deliberate pronunciations. Neither the local learning
    // switch nor observed examples are portable evidence.
    pub(crate) fn approved(&self) -> StorageResult<serde_json::Value> {
        let mut pairs = serde_json::Map::new();
        for pair in &self.pronunciations {
            let key = serde_json::to_string(pair)?;
            pairs.insert(key, serde_json::Value::Bool(self.paused.contains(pair)));
        }
        Ok(serde_json::Value::Object(pairs))
    }

    pub(crate) fn replace_approved(
        mut self,
        folder: &Path,
        body: &serde_json::Value,
    ) -> StorageResult<()> {
        let invalid = || crate::invalid("Invalid spelling list");
        let mut checked = Self {
            enabled: true,
            ..Self::default()
        };
        for (key, pause) in body.as_object().ok_or_else(invalid)? {
            let (heard, written): (String, String) = serde_json::from_str(key)?;
            if !checked.add_pronunciation(&heard, &written) {
                return Err(invalid());
            }
            checked.set_paused(&heard, &written, pause.as_bool().ok_or_else(invalid)?);
        }
        if checked.approved()? != *body {
            return Err(invalid());
        }
        self.paused
            .retain(|pair| !self.pronunciations.contains(pair));
        self.pronunciations = checked.pronunciations;
        self.paused.extend(checked.paused);
        self.save(folder)
    }

    fn contains(&self, pair: &(String, String)) -> bool {
        self.pronunciations.contains(pair)
            || self
                .examples
                .values()
                .any(|e| e.from == pair.0 && e.to == pair.1)
    }

    /// Summarise exact pairs. Never choose between competing spellings.
    pub fn rules(&self) -> Vec<Rule> {
        let mut pairs = BTreeMap::new();
        for example in self.examples.values() {
            let counts = pairs
                .entry(&example.from)
                .or_insert_with(BTreeMap::new)
                .entry(&example.to)
                .or_insert((0usize, 0usize, 0usize, false));
            if example.rejected {
                counts.1 += 1;
            } else if example.accepted {
                counts.2 += 1;
            } else {
                counts.0 += 1;
            }
        }
        for (from, to) in &self.pronunciations {
            pairs.entry(from).or_default().entry(to).or_default().3 = true;
        }
        let mut rules = Vec::new();
        for (from, options) in pairs {
            let unique = options
                .values()
                .filter(|(edits, _, accepted, pronunciation)| {
                    edits + accepted > 0 || *pronunciation
                })
                .count()
                == 1;
            for (to, (edits, rejections, accepted, pronunciation)) in options {
                let key = (from.clone(), to.clone());
                let paused = self.paused.contains(&key);
                // Approval of a prompted suggestion carries half the weight of
                // an independent correction. One dismissal cancels a full edit.
                let supported =
                    (pronunciation && rejections == 0) || edits + accepted / 2 >= rejections + 2;
                rules.push(Rule {
                    from: key.0,
                    to: key.1,
                    pronunciation,
                    edits,
                    accepted,
                    rejections,
                    paused,
                    active: self.enabled && !paused && unique && supported,
                });
            }
        }
        rules
    }

    /// Suspend or resume one pair without losing its evidence.
    pub fn set_paused(&mut self, from: &str, to: &str, paused: bool) {
        let key = (from.to_owned(), to.to_owned());
        if !paused {
            self.paused.remove(&key);
        } else if self.contains(&key) {
            self.paused.insert(key);
        }
    }

    /// Forget an individual spelling pair and its past dismissals.
    pub fn forget(&mut self, from: &str, to: &str) {
        self.examples.retain(|_, e| e.from != from || e.to != to);
        self.pronunciations
            .remove(&(from.to_owned(), to.to_owned()));
        self.set_paused(from, to, false);
    }

    /// Forget all examples while preserving the opt-in setting.
    pub fn clear(&mut self) {
        self.examples.clear();
        self.pronunciations.clear();
        self.paused.clear();
    }

    fn prune_pauses(&mut self) {
        if !self.paused.is_empty() {
            let retained: HashSet<_> = self.examples.values().map(|e| (&e.from, &e.to)).collect();
            self.paused.retain(|pair| {
                self.pronunciations.contains(pair) || retained.contains(&(&pair.0, &pair.1))
            });
        }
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
    let removed = memory.examples.remove(&id);
    if let Some((from, to)) = spelling_change(before, after) {
        // Undoing this entry's own correction must not teach the inverse.
        if removed.as_ref().is_some_and(|old| {
            !old.rejected && old.to.to_lowercase() == from && old.from == to.to_lowercase()
        }) {
            memory.prune_pauses();
            return memory.save(folder);
        }
        memory.examples.insert(
            id,
            Observation {
                session,
                from,
                to,
                rejected: false,
                accepted: false,
            },
        );
    } else if removed.is_none() {
        return Ok(());
    }
    memory.prune_pauses();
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
        memory.prune_pauses();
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

/// Small English sound key for local lookups only. A match still needs an
/// unambiguous learned correction, similar spelling and independent context.
fn sound_key(text: &str) -> Option<String> {
    if !text.is_ascii() || !(5..=96).contains(&text.len()) {
        return None;
    }
    let mut key = String::new();
    let mut letters = text.bytes().peekable();
    while let Some(ch) = letters.next() {
        let next = match ch {
            b'p' if letters.next_if_eq(&b'h').is_some() => 'f',
            b'c' if matches!(letters.peek(), Some(b'e' | b'i' | b'y')) => 's',
            b'c' | b'k' | b'q' => 'k',
            b'f' | b'v' => 'f',
            b't' | b'd' => 't',
            b's' | b'z' => 's',
            b'a' | b'e' | b'i' | b'o' | b'u' | b'y' | b' ' | b'\'' => continue,
            b'a'..=b'z' => char::from(ch),
            _ => return None,
        };
        if !key.ends_with(next) {
            key.push(next);
        }
    }
    (key.len() >= 3).then_some(key)
}

impl Rule {
    /// Smoothed support on a 0–100 scale. This is a ranking heuristic, not
    /// a speech recognition probability. Prompted approvals count half as much.
    pub fn score(&self) -> usize {
        let support = 2 + 2 * self.edits + self.accepted + 4 * usize::from(self.pronunciation);
        100 * support / (support + 2 + 2 * self.rejections)
    }
}

struct Candidate {
    rule: Rule,
    target: String,
}

struct Match<'a> {
    rule: &'a Rule,
    original: &'a str,
    at: usize,
    score: usize,
    phonetic: bool,
    nearby: bool,
    on_stage: bool,
    in_scene: bool,
    known: bool,
}

/// Lookups are built once per scan. Each session has its own current cast.
#[derive(Default)]
pub(super) struct Matcher {
    exact: HashMap<String, Candidate>,
    sounds: HashMap<String, Option<String>>,
    known: HashSet<String>,
    casts: HashMap<Uuid, HashSet<String>>,
    scenes: HashMap<Uuid, Uuid>,
    participants: HashMap<(Uuid, Uuid), HashSet<String>>,
    blocked: HashSet<String>,
    seen: HashSet<Uuid>,
}

impl Matcher {
    pub(super) fn load<'a>(folder: &Path, vocabulary: impl Iterator<Item = &'a str>) -> Self {
        // A broken optional sidecar must not block ordinary local review.
        // Opening the campaign editor surfaces the read error.
        let memory = Memory::load(folder).unwrap_or_default();
        let mut lookup = Self::default();
        if !memory.enabled {
            return lookup;
        }
        let mut supported_sources = HashSet::new();
        for rule in memory.rules() {
            let conflict = (rule.pronunciation || rule.edits + rule.accepted > 0)
                && !supported_sources.insert(rule.from.clone());
            if rule.paused || conflict || rule.rejections > 0 {
                lookup.blocked.insert(rule.from.clone());
            }
            if !rule.active {
                continue;
            }
            if let Some(key) = sound_key(&rule.from) {
                // Avoid picking arbitrarily when spellings sound alike.
                lookup
                    .sounds
                    .entry(key)
                    .and_modify(|hit| *hit = None)
                    .or_insert_with(|| Some(rule.from.clone()));
            }
            lookup.exact.insert(
                rule.from.clone(),
                Candidate {
                    target: rule.to.to_lowercase(),
                    rule,
                },
            );
        }
        lookup
            .blocked
            .retain(|from| !lookup.exact.contains_key(from));
        lookup.seen.extend(memory.examples.into_keys());
        if !lookup.exact.is_empty() {
            lookup.known.extend(vocabulary.map(str::to_lowercase));
            if let Ok(Some(cast)) = archive::read_json(&folder.join("Cast.json"))
                .and_then(|v| Ok(serde_json::from_value::<Option<crate::actors::Cast>>(v)?))
            {
                for (session, names) in cast.stages {
                    lookup.casts.insert(
                        session,
                        names.iter().flat_map(|n| super::tokens(n)).collect(),
                    );
                }
            }
        }
        lookup
    }

    /// Explicit scene markers bound nearby evidence and let a participant
    /// mentioned earlier than the one-minute context still support a spelling.
    pub(super) fn index_scenes(
        &mut self,
        folder: &Path,
        sessions: &HashMap<Uuid, Vec<usize>>,
        entries: &[Entry],
    ) {
        // Reference evidence also needs scene boundaries when learning is off.
        for (&session, indices) in sessions {
            let Ok(notes) = crate::chapters::Notes::read(&archive::package(folder, session)) else {
                continue;
            };
            if notes.markers.is_empty() {
                continue;
            }
            let anchors: HashSet<_> = notes.markers.iter().map(|m| m.line).collect();
            let mut scene = None;
            for &index in indices {
                let line = &entries[index];
                if anchors.contains(&line.id) {
                    scene = Some(line.id);
                }
                if let Some(id) = scene {
                    self.scenes.insert(line.id, id);
                    if let Some(actor) = &line.actor {
                        self.participants
                            .entry((session, id))
                            .or_default()
                            .extend(super::tokens(actor));
                    }
                }
            }
        }
    }

    pub(super) fn scene(&self, entry: Uuid) -> Option<Uuid> {
        self.scenes.get(&entry).copied()
    }

    pub(super) fn active(&self) -> bool {
        !self.exact.is_empty()
    }

    /// Keep ordinary vocabulary matching from overriding a paused or rejected rule.
    pub(super) fn blocked(&self, from: &str) -> bool {
        self.blocked.contains(from)
    }

    pub(super) fn suggest(
        &self,
        entry: &Entry,
        nearby_word: impl Fn(&str) -> bool,
        nearby_actor: impl Fn(&str) -> bool,
        reasons: &mut Vec<String>,
    ) -> Option<Suggestion> {
        if self.exact.is_empty() || self.seen.contains(&entry.id) {
            return None;
        }
        let words: Vec<_> = terms(&entry.text).collect();
        let mut best: Option<Match> = None;
        for i in 0..words.len() {
            for width in (1..=3.min(words.len() - i)).rev() {
                let Some((at, original)) = term_span(&entry.text, &words[i..i + width]) else {
                    continue;
                };
                let from = original.to_lowercase();
                if self.blocked(&from) {
                    continue;
                }
                let (candidate, phonetic) = if let Some(exact) = self.exact.get(&from) {
                    (exact, false)
                } else {
                    let Some(Some(key)) = sound_key(&from).and_then(|key| self.sounds.get(&key))
                    else {
                        continue;
                    };
                    let candidate = &self.exact[key];
                    if from == candidate.target
                        || self.known.contains(&from)
                        || from.len().abs_diff(key.len()) > 2
                        || distance(&from, key) > 2
                    {
                        continue;
                    }
                    (candidate, true)
                };
                let target = &candidate.target;
                let nearby = target.split_whitespace().all(&nearby_word);
                let on_stage = self
                    .casts
                    .get(&entry.session)
                    .is_some_and(|cast| target.split_whitespace().all(|s| cast.contains(s)))
                    || target.split_whitespace().all(&nearby_actor);
                let in_scene = self
                    .scenes
                    .get(&entry.id)
                    .and_then(|id| self.participants.get(&(entry.session, *id)))
                    .is_some_and(|actors| target.split_whitespace().all(|s| actors.contains(s)));
                let known = self.known.contains(target);
                if phonetic && !(nearby || on_stage || in_scene) {
                    continue;
                }
                let base = candidate.rule.score();
                let score = (base
                    + 8 * usize::from(nearby)
                    + 6 * usize::from(on_stage)
                    + 10 * usize::from(in_scene)
                    + 4 * usize::from(known))
                .min(99)
                .saturating_sub(15 * usize::from(phonetic));
                if best
                    .as_ref()
                    .is_none_or(|m| (!phonetic, score) > (!m.phonetic, m.score))
                {
                    best = Some(Match {
                        rule: &candidate.rule,
                        original,
                        at,
                        score,
                        phonetic,
                        nearby,
                        on_stage,
                        in_scene,
                        known,
                    });
                }
            }
        }
        let Match {
            rule,
            original,
            at,
            score,
            phonetic,
            nearby,
            on_stage,
            in_scene,
            known,
        } = best?;
        let mut replacement = entry.text.clone();
        replacement.replace_range(at..at + original.len(), &rule.to);
        reasons.push(format!("Learned spelling “{original}” → “{}”", rule.to));
        reasons.push(format!("Spelling score {score}%"));
        for (include, label) in [
            (rule.pronunciation, "Pronunciation"),
            (phonetic, "Similar sound"),
            (nearby, "Nearby mention"),
            (on_stage || in_scene, "Scene participant"),
            (known, "Campaign vocabulary"),
        ] {
            if include {
                reasons.push(label.into());
            }
        }
        Some(Suggestion {
            original: entry.clone(),
            replacement,
            learned: Some((rule.from.clone(), rule.to.clone())),
        })
    }
}

impl Suggestion {
    /// Record explicit decisions only. Replaying a click cannot inflate support.
    ///
    /// # Errors
    /// Fails when the learning file cannot be read or updated.
    pub fn record_feedback(&self, folder: &Path, accepted: bool) -> StorageResult<()> {
        let mut memory = Memory::load(folder)?;
        if !memory.enabled || memory.examples.contains_key(&self.original.id) {
            return Ok(());
        }
        let pair = if let Some(pair) = &self.learned {
            // A stale queue must never recreate a forgotten rule.
            if memory.paused.contains(pair) || !memory.contains(pair) {
                return Ok(());
            }
            Some(pair.clone())
        } else {
            spelling_change(&self.original.text, &self.replacement)
        };
        let Some((from, to)) = pair else {
            return Ok(());
        };
        memory.examples.insert(
            self.original.id,
            Observation {
                session: self.original.session,
                from,
                to,
                rejected: !accepted,
                accepted,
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
            multiple_speakers: false,
            confidence: None,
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
        suggestion.record_feedback(folder, false)?;
        suggestion.record_feedback(folder, false)?;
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
    fn legacy_evidence_acceptance_pause_and_reversal_are_independent() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path();
        let first = entry("Lock");
        let second = entry("Lock");
        let observation = serde_json::json!({
            "session":first.session, "from":"lock", "to":"Lark", "rejected":false
        });
        archive::write_json(
            &folder.join(FILE),
            &serde_json::json!({
                "enabled": true, "examples":{(first.id): observation, (second.id): observation}
            }),
        )?;
        let candidate = entry("Ask Lock!");
        let before = Memory::load(folder)?.rules()[0].score();
        let approval = proposal(folder, &candidate)?.expect("legacy pair");
        approval.record_feedback(folder, true)?;
        approval.record_feedback(folder, true)?;
        let mut memory = Memory::load(folder)?;
        assert!(memory.rules()[0].score() > before);
        assert_eq!(memory.rules()[0].accepted, 1);
        memory.set_paused("lock", "Lark", true);
        memory.save(folder)?;
        assert!(proposal(folder, &entry("Lock"))?.is_none());
        memory = Memory::load(folder)?;
        assert!(memory.rules()[0].paused);
        memory.set_paused("lock", "Lark", false);
        memory.save(folder)?;
        assert!(proposal(folder, &entry("Lock"))?.is_some());
        record_edit(
            folder,
            candidate.session,
            candidate.id,
            "Ask Lark!",
            "Ask Lock!",
        )?;
        let rules = Memory::load(folder)?.rules();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].accepted, 0);
        assert_eq!(rules[0].score(), before);
        Ok(())
    }

    #[test]
    fn phonetic_variants_need_support_in_the_same_scene() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path();
        Memory {
            enabled: true,
            ..Default::default()
        }
        .save(folder)?;
        let candidate = entry("Arrive at Selver Shore.");
        for _ in 0..2 {
            record_edit(
                folder,
                candidate.session,
                Uuid::new_v4(),
                "Silver Shore",
                "Silvershore",
            )?;
        }
        let check = |context: &Entry| {
            let results = review::scan(
                folder,
                &[candidate.clone(), context.clone()],
                &[],
                &[],
                &Default::default(),
            )?;
            Ok::<_, Box<dyn std::error::Error>>(
                results.into_iter().find(|item| item.id == candidate.id),
            )
        };
        let mut context = entry("Silvershore.");
        assert!(check(&context)?.is_none());
        context.session = candidate.session;
        context.time = 61.;
        assert!(check(&context)?.is_none());
        context.time = -40.;
        let result = check(&context)?.expect("same location nearby");
        assert!(result.reasons.iter().any(|s| s == "Nearby mention"));
        assert!(result.reasons.iter().any(|s| s == "Similar sound"));
        assert_eq!(
            result
                .suggestion
                .expect("sound alike")
                .replacement_for(&candidate),
            Some("Arrive at Silvershore.")
        );
        context.text = "Who?".into();
        context.actor = Some("Silvershore".into());
        assert!(check(&context)?.is_some());
        crate::actors::state(folder, Some(Uuid::new_v4()), None, "add", "Silvershore", "")?;
        assert!(proposal(folder, &candidate)?.is_none());
        crate::actors::state(
            folder,
            Some(candidate.session),
            None,
            "import",
            "Silvershore",
            "",
        )?;
        assert!(proposal(folder, &candidate)?.is_some());
        let mut correct = entry("Silvershore");
        correct.session = candidate.session;
        assert!(proposal(folder, &correct)?.is_none());
        Ok(())
    }

    #[test]
    fn dismissing_a_campaign_spelling_blocks_repetition_until_forgotten() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path();
        Memory {
            enabled: true,
            ..Default::default()
        }
        .save(folder)?;
        let check = || {
            let results = review::scan(
                folder,
                &[entry("Cameros!")],
                &[],
                &["Cameron".into()],
                &Default::default(),
            )?;
            Ok::<_, Box<dyn std::error::Error>>(
                results.into_iter().find_map(|item| item.suggestion),
            )
        };
        check()?
            .expect("ordinary campaign term")
            .record_feedback(folder, false)?;
        assert!(check()?.is_none());
        let mut memory = Memory::load(folder)?;
        assert_eq!(memory.rules()[0].rejections, 1);
        memory.forget("cameros", "Cameron");
        memory.save(folder)?;
        assert!(check()?.is_some());
        Ok(())
    }

    #[test]
    fn pronunciation_requires_review_and_can_be_paused_or_forgotten() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path();
        let mut memory = Memory::default();
        assert!(!memory.add_pronunciation("Show vahn", "Siobhan"));
        memory.enabled = true;
        for invalid in [
            "",
            "'''",
            "One two three four",
            "with! punctuation",
            "124",
            "Siobhan",
        ] {
            assert!(!memory.add_pronunciation(invalid, "Siobhan"));
        }
        assert!(memory.add_pronunciation("Show vahn", "Siobhan"));
        assert!(!memory.add_pronunciation("SHOW VAHN", "Siobhan"));
        memory.save(folder)?;
        let candidate = entry("Ask Show Vahn first.");
        let result = proposal(folder, &candidate)?.expect("explicit pronunciation");
        assert_eq!(
            result.replacement_for(&candidate),
            Some("Ask Siobhan first.")
        );
        assert_eq!(candidate.text, "Ask Show Vahn first.");
        memory.set_paused("show vahn", "Siobhan", true);
        memory.save(folder)?;
        assert!(proposal(folder, &candidate)?.is_none());
        memory.set_paused("show vahn", "Siobhan", false);
        memory.save(folder)?;
        result.record_feedback(folder, false)?;
        assert!(proposal(folder, &entry("Show Vahn"))?.is_none());
        memory = Memory::load(folder)?;
        assert_eq!(memory.rules()[0].rejections, 1);
        memory.forget("show vahn", "Siobhan");
        memory.save(folder)?;
        result.record_feedback(folder, true)?;
        assert!(Memory::load(folder)?.rules().is_empty());
        Ok(())
    }

    #[test]
    fn marked_scenes_rank_participants_without_leaking_across_boundaries() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let folder = temp.path();
        let mut memory = Memory {
            enabled: true,
            ..Default::default()
        };
        assert!(memory.add_pronunciation("Shore", "Shaur"));
        assert!(memory.add_pronunciation("Lock", "Lark"));
        memory.save(folder)?;
        let line = entry("Shore and Lock");
        let mut before = entry("Earlier.");
        before.session = line.session;
        before.time = -121.;
        before.actor = Some("Lark".into());
        let mut after = entry("Later.");
        after.session = line.session;
        after.time = 1.;
        after.actor = Some("Shaur".into());
        let package = archive::package(folder, line.session);
        std::fs::create_dir_all(&package)?;
        archive::write_json(
            &package.join("chapters.json"),
            &serde_json::json!({"markers":[
                {"id":Uuid::new_v4(), "lineID":before.id, "kind":"scene", "title":"Arrival"},
                {"id":Uuid::new_v4(), "lineID":after.id, "kind":"chapter", "title":"Departure"}
            ]}),
        )?;
        let findings = review::scan(
            folder,
            &[before, line.clone(), after],
            &[],
            &[],
            &Default::default(),
        )?;
        let result = findings
            .into_iter()
            .find(|f| f.id == line.id)
            .expect("ranked");
        assert_eq!(
            result
                .suggestion
                .expect("participant")
                .replacement_for(&line),
            Some("Shore and Lark")
        );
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
