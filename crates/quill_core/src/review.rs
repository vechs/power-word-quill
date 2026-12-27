mod guests;
pub use guests::session_guests;
pub mod learning;

use crate::{archive, references::Library, StorageResult};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque},
    ops::Range,
    path::Path,
};
use uuid::Uuid;

/// Transcript snapshot for local review.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Stable entry identifier.
    pub id: Uuid,
    /// Owning session.
    pub session: Uuid,
    /// Entry time in seconds since the 2001 archive epoch.
    pub time: f64,
    /// Multiple directional candidates in one microphone phrase.
    #[serde(default)]
    pub table_overlap: bool,
    /// Multiple remote speakers contributed to the same phrase.
    #[serde(default)]
    pub multiple_speakers: bool,
    /// Mean decoder confidence, when word alignment is available.
    #[serde(default)]
    pub confidence: Option<f32>,
    /// Attributed speaker.
    pub speaker: String,
    /// Character portrayed by the speaker, if assigned.
    pub actor: Option<String>,
    /// Dialogue to review.
    pub text: String,
    /// Known speech duration in milliseconds.
    pub duration_ms: Option<u64>,
}

#[derive(Deserialize, Serialize, PartialEq)]
pub(crate) struct Reviewed {
    speaker: String,
    actor: Option<String>,
    text: String,
}

impl Reviewed {
    pub(crate) fn matches(&self, speaker: &str, actor: Option<&str>, text: &str) -> bool {
        self.speaker == speaker && self.actor.as_deref() == actor && self.text == text
    }
}

impl From<&Entry> for Reviewed {
    fn from(entry: &Entry) -> Self {
        Self {
            speaker: entry.speaker.clone(),
            actor: entry.actor.clone(),
            text: entry.text.clone(),
        }
    }
}

/// Independent local review signals. One finding can belong to several groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    /// Low mean word confidence from the decoder.
    Confidence,
    /// The speaker could not be identified reliably.
    Speaker,
    /// The assigned actor is outside the known roster.
    Actor,
    /// A spoken citation did not resolve.
    Reference,
    /// Multiple speakers contributed to the same audio.
    Overlap,
    /// Unusual dialogue, repeated phrases or possible spelling corrections.
    Wording,
}

/// Reasons to revisit one entry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    /// Flagged entry identifier.
    pub id: Uuid,
    /// Evidence presented to the reviewer.
    pub reasons: Vec<String>,
    /// Categories independent of translated descriptions.
    #[serde(skip)]
    pub issues: Vec<Issue>,
    /// Mean word confidence. Missing audio evidence stays unknown.
    #[serde(skip)]
    pub confidence: Option<f32>,
    /// Stable chronological position before applying view filters.
    #[serde(skip)]
    pub position: usize,
    /// Approximate time to listen and reach a decision, in seconds.
    #[serde(skip)]
    pub review_seconds: u64,
    // In-memory GPUI edit, separate from the legacy list of display reasons.
    /// Optional correction requiring user approval.
    #[serde(skip)]
    pub suggestion: Option<Suggestion>,
}

/// Contextual correction tied to the original dialogue.
#[derive(Clone, Debug)]
pub struct Suggestion {
    original: Entry,
    replacement: String,
    learned: Option<(String, String)>,
}

impl Suggestion {
    /// Return the proposed text only while the entry still matches.
    pub fn replacement_for(&self, current: &Entry) -> Option<&str> {
        let before = &self.original;
        (before.id == current.id
            && before.session == current.session
            && before.text == current.text
            && before.speaker == current.speaker
            && before.actor == current.actor)
            .then_some(self.replacement.as_str())
    }

    /// Recheck the session journal as well as the displayed version. A review
    /// can stay open while another editor changes, merges or hides this row.
    ///
    /// # Errors
    /// Fails if the entry changed, was hidden or disappeared, or its stored version cannot
    /// be verified.
    pub fn verify(&self, folder: &Path, current: &Entry) -> StorageResult<&str> {
        let stale =
            || crate::invalid("This entry changed or was removed. Refresh the Review Queue.");
        let replacement = self.replacement_for(current).ok_or_else(stale)?;
        let package = archive::package(folder, current.session);
        if crate::bin_cleanup::ids(&package.join("binned-entries.json"))?.contains(&current.id) {
            return Err(stale());
        }
        let row = archive::load_scope(folder, Some(current.session))?
            .into_iter()
            .find(|row| archive::line_id(row, "id") == Some(current.id) && row["foundry"].is_null())
            .ok_or_else(stale)?;
        self.replacement_for(&serde_json::from_value(row)?)
            .ok_or_else(stale)?;
        Ok(replacement)
    }
}

pub(crate) fn reviewed(folder: &Path) -> StorageResult<BTreeMap<Uuid, Reviewed>> {
    let value = archive::read_json(&folder.join("ReviewedEntries.json"))?;
    if value.is_null() {
        Ok(BTreeMap::new())
    } else {
        Ok(serde_json::from_value(value)?)
    }
}

/// Mark this revision of an entry as reviewed.
///
/// # Errors
/// Returns an error if the review history cannot be read or updated.
pub fn mark(folder: &Path, entry: &Entry) -> StorageResult<()> {
    let _edit = archive::session_edit(folder, entry.session)?;
    let mut entries = reviewed(folder)?;
    entries.insert(entry.id, entry.into());
    archive::write_json(
        &folder.join("ReviewedEntries.json"),
        &serde_json::to_value(entries)?,
    )
}

// Bound both the cost of a candidate visit and the number of visits per scan.
const MAX_SPELLING_BYTES: usize = 96;
const SPELLING_CANDIDATES: usize = 1_000_000;

/// Test for exactly one insertion, deletion or substitution of a Unicode scalar.
fn one_edit(first: &str, second: &str) -> bool {
    let mut first = first.chars();
    let mut second = second.chars();
    loop {
        match (first.next(), second.next()) {
            (Some(a), Some(b)) if a == b => {}
            (Some(a), Some(b)) => {
                return first.clone().eq(second.clone())
                    || first.clone().eq(std::iter::once(b).chain(second.clone()))
                    || std::iter::once(a).chain(first).eq(second);
            }
            (Some(_), None) => return first.next().is_none(),
            (None, Some(_)) => return second.next().is_none(),
            (None, None) => return false,
        }
    }
}

// Keep byte positions in the original string. Unicode case folding can change
// byte length, and the same spelling can also appear inside a longer word.
fn terms(text: &str) -> impl Iterator<Item = (usize, &str)> {
    let separator = |ch: char| !ch.is_alphanumeric() && ch != '\'' && ch != '’';
    text.split_inclusive(separator)
        .scan(0, move |offset, part| {
            let start = *offset;
            *offset += part.len();
            Some((start, part.trim_end_matches(separator)))
        })
        .filter(|(_, word)| !word.is_empty())
}

fn tokens(text: &str) -> impl Iterator<Item = String> + '_ {
    terms(text).map(|(_, word)| word.to_lowercase())
}

fn name_key(text: &str) -> String {
    tokens(text).collect::<Vec<_>>().join(" ")
}

// Full edit distance for callers that need more than a one-edit comparison.
pub(crate) fn distance(first: &str, second: &str) -> usize {
    let second: Vec<_> = second.chars().collect();
    let mut row: Vec<_> = (0..=second.len()).collect();
    for (i, ch) in first.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, other) in second.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = (above + 1)
                .min(row[j] + 1)
                .min(previous + usize::from(ch != *other));
            previous = above;
        }
    }
    row[second.len()]
}

#[derive(Default)]
struct SceneContext<'a> {
    words: HashMap<&'a str, Vec<usize>>,
    actors: HashMap<String, Vec<usize>>,
    references: VecDeque<(usize, &'a str, &'a str)>,
    active: BTreeMap<&'a str, VecDeque<(usize, &'a str)>>,
    eviction_order: VecDeque<(usize, &'a str)>,
}

impl SceneContext<'_> {
    // Rows arrive in chronological order, even with interleaved sessions.
    // Visit each reference occurrence twice instead of scanning the library
    // for every unfamiliar word. Keep the original case within this scene.
    fn advance(&mut self, window: &Range<usize>) {
        while let Some((row, word, text)) = self.references.pop_front_if(|item| item.0 < window.end)
        {
            self.active.entry(word).or_default().push_back((row, text));
            self.eviction_order.push_back((row, word));
        }
        while let Some((_, word)) = self
            .eviction_order
            .pop_front_if(|item| item.0 < window.start)
        {
            if let Some(hits) = self.active.get_mut(word) {
                hits.pop_front();
                if hits.is_empty() {
                    self.active.remove(word);
                }
            }
        }
    }
}

fn occurs(positions: &[usize], window: &Range<usize>, exclude: Option<usize>) -> bool {
    let first = positions.partition_point(|&position| position < window.start);
    positions[first..]
        .iter()
        .take_while(|&&position| position < window.end)
        .any(|&position| Some(position) != exclude)
}

// Each list contains at most one occurrence per row, in chronological order.
fn add_occurrence<K: Eq + std::hash::Hash>(
    index: &mut HashMap<K, Vec<usize>>,
    term: K,
    position: usize,
) {
    let positions = index.entry(term).or_default();
    if positions.last() != Some(&position) {
        positions.push(position);
    }
}

/// Find unreviewed entries that warrant a second look.
///
/// # Errors
/// Fails if the stored review state cannot be read or decoded.
pub fn scan(
    folder: &Path,
    entries: &[Entry],
    roster: &[String],
    actors: &[String],
    references: &Library,
) -> StorageResult<Vec<Finding>> {
    scan_with_spelling_budget(
        folder,
        entries,
        roster,
        actors,
        references,
        SPELLING_CANDIDATES,
    )
}

fn scan_with_spelling_budget(
    folder: &Path,
    entries: &[Entry],
    roster: &[String],
    actors: &[String],
    references: &Library,
    mut spelling_budget: usize,
) -> StorageResult<Vec<Finding>> {
    let reviewed = reviewed(folder)?;
    let names: HashSet<_> = roster.iter().map(|name| name_key(name)).collect();
    let actor_names: HashSet<_> = actors.iter().map(|name| name_key(name)).collect();
    let mut vocabulary = BTreeMap::new();
    for term in roster.iter().chain(actors) {
        for (_, word) in terms(term).filter(|(_, word)| word.chars().count() >= 5) {
            vocabulary.entry(word.to_lowercase()).or_insert(word);
        }
    }
    // Reference headings supply the domain vocabulary; surrounding dialogue supplies
    // evidence that a citation or term is relevant to this part of the conversation.
    let mut reference_words = BTreeSet::new();
    let mut reference_names = BTreeSet::new();
    for document in references.documents.iter().filter(|doc| doc.active) {
        for heading in std::iter::once(&document.title)
            .chain(document.sections.iter().map(|section| &section.heading))
        {
            reference_words.extend(tokens(heading).filter(|word| word.chars().count() >= 6));
        }
        for section in &document.sections {
            for word in section.body.split(|ch: char| !ch.is_alphanumeric()) {
                if word.chars().count() >= 6 && word.chars().next().is_some_and(char::is_uppercase)
                {
                    reference_names.insert(word.to_lowercase());
                }
            }
        }
    }
    let words: Vec<Vec<_>> = entries
        .iter()
        .map(|entry| tokens(&entry.text).collect())
        .collect();
    let mut frequency = HashMap::<&str, usize>::new();
    for line in &words {
        for word in line {
            *frequency.entry(word).or_default() += 1;
        }
    }
    let mut ordered: Vec<_> = (0..entries.len()).collect();
    ordered.sort_by(|&a, &b| entries[a].time.total_cmp(&entries[b].time));
    let mut sessions = HashMap::<Uuid, Vec<usize>>::new();
    for &index in &ordered {
        sessions
            .entry(entries[index].session)
            .or_default()
            .push(index);
    }
    let mut learned = learning::Matcher::load(
        folder,
        roster
            .iter()
            .chain(actors)
            .flat_map(|name| terms(name).map(|(_, w)| w))
            .chain(
                reference_words
                    .iter()
                    .chain(&reference_names)
                    .map(String::as_str),
            ),
    );
    if learned.active() || !reference_words.is_empty() || !reference_names.is_empty() {
        learned.index_scenes(folder, &sessions, entries);
    }
    let is_reference =
        |word: &str| reference_words.contains(word) || reference_names.contains(word);
    // Index each occurrence once. Dense windows then need only range lookups,
    // even when nearly every row falls within a minute of the current entry.
    let mut contexts = HashMap::new();
    let mut positions = vec![0; entries.len()];
    let mut duplicates = vec![false; entries.len()];
    for (&session, indices) in &sessions {
        let mut scenes = HashMap::<_, SceneContext>::new();
        let mut previous = HashMap::new();
        for (position, &index) in indices.iter().enumerate() {
            positions[index] = position;
            let entry = &entries[index];
            let current = &words[index];
            // Only adjacent matches can be the closest identical wording.
            if current.len() >= 5 {
                if let Some(other) = previous.insert((entry.speaker.as_str(), current), index) {
                    if (entry.time - entries[other].time).abs() <= 10. {
                        duplicates[index] = true;
                        duplicates[other] = true;
                    }
                }
            }
            if !learned.active() && !current.iter().any(|word| is_reference(word)) {
                continue;
            }
            let scene = scenes.entry(learned.scene(entry.id)).or_default();
            if learned.active() {
                for word in entry.actor.as_deref().into_iter().flat_map(tokens) {
                    add_occurrence(&mut scene.actors, word, position);
                }
            }
            for (word, (_, spelling)) in current.iter().zip(terms(&entry.text)) {
                if is_reference(word) {
                    scene.references.push_back((position, word, spelling));
                }
                if learned.active() {
                    add_occurrence(&mut scene.words, word.as_str(), position);
                }
            }
        }
        contexts.insert(session, scenes);
    }
    let mut guests = HashMap::<Uuid, HashSet<String>>::new();
    let mut findings = Vec::new();
    for index in ordered {
        let entry = &entries[index];
        if reviewed
            .get(&entry.id)
            .is_some_and(|saved| saved.matches(&entry.speaker, entry.actor.as_deref(), &entry.text))
        {
            continue;
        }
        let current = &words[index];
        let mut reasons = Vec::new();
        let mut issues = Vec::new();
        if entry
            .confidence
            .is_some_and(|c| c < crate::timing::UNCERTAIN)
        {
            issues.push(Issue::Confidence);
            reasons.push("Low transcription confidence".into());
        }
        if entry.table_overlap || entry.multiple_speakers {
            issues.push(Issue::Overlap);
        }
        if entry.multiple_speakers {
            reasons.push("Multiple speakers detected".into());
        }
        if entry.table_overlap {
            reasons.push("Overlapping table speech".into());
        }
        let speaker = name_key(&entry.speaker);
        if speaker == "discord speaker" || speaker == "microphone" || speaker.is_empty() {
            issues.push(Issue::Speaker);
            reasons.push("Unidentified speaker".into());
        } else if entry.speaker.contains(" / ")
            || (!names.is_empty()
                && speaker != "you"
                && !names.contains(&speaker)
                && !guests
                    .entry(entry.session)
                    .or_insert_with(|| {
                        session_guests(folder, entry.session)
                            .iter()
                            .map(|s| s.to_lowercase())
                            .collect()
                    })
                    .contains(&entry.speaker.trim().to_lowercase()))
        {
            issues.push(Issue::Speaker);
            reasons.push("Speaker attribution needs checking".into());
        }
        if let Some(actor) = &entry.actor {
            if !actor_names.is_empty() && !actor_names.contains(&name_key(actor)) {
                issues.push(Issue::Actor);
                reasons.push("Actor name differs from the campaign roster".into());
            }
        }
        let before_wording = reasons.len();
        if current.is_empty() {
            reasons.push("Empty transcript".into());
        }
        if entry
            .duration_ms
            .is_some_and(|ms| ms > 0 && current.len() as f64 > 6. * ms as f64 / 1000. + 2.)
        {
            reasons.push("Unusually many words for the recording length".into());
        }
        if current.len() >= 9 {
            let mut phrases = HashMap::new();
            if current.windows(3).any(|phrase| {
                let count = phrases.entry(phrase).or_insert(0);
                *count += 1;
                *count >= 3
            }) {
                reasons.push("Repeated wording may be a recognition error".into());
            }
        }
        let joined_tokens = entry
            .text
            .split_whitespace()
            .filter(|word| {
                let chars: Vec<_> = word.chars().collect();
                chars
                    .windows(2)
                    .any(|pair| pair[0].is_lowercase() && pair[1].is_uppercase())
                    && !vocabulary.contains_key(&word.to_lowercase())
                    && !reference_names.contains(&word.to_lowercase())
            })
            .take(2)
            .count();
        if joined_tokens >= 2 {
            reasons.push("Unexpected joined words or capitalization".into());
        }
        if reasons.len() != before_wording {
            issues.push(Issue::Wording);
        }
        if current.windows(2).any(|pair| {
            matches!(pair[0].as_str(), "article" | "section" | "chapter")
                && reference_words.contains(&pair[0])
                && pair[1].chars().all(|ch| ch.is_ascii_digit())
        }) && references.matches(&entry.text).is_empty()
        {
            issues.push(Issue::Reference);
            reasons.push("Cited number does not match an imported reference".into());
        }
        let before_context = reasons.len();
        let nearby = &sessions[&entry.session];
        let lower = nearby.partition_point(|&i| entries[i].time < entry.time - 60.);
        let upper = nearby.partition_point(|&i| entries[i].time <= entry.time + 60.);
        let window = lower..upper;
        let position = positions[index];
        if duplicates[index] {
            reasons.push("Duplicate wording in nearby entries".into());
        }
        let scene = contexts
            .get_mut(&entry.session)
            .expect("sessions are indexed before review")
            .entry(learned.scene(entry.id))
            .or_default();
        scene.advance(&window);
        let nearby_words = &scene.active;
        let nearby_word = |word: &str| {
            scene
                .words
                .get(word)
                .is_some_and(|rows| occurs(rows, &window, Some(position)))
        };
        let nearby_actor = |word: &str| {
            scene
                .actors
                .get(word)
                .is_some_and(|rows| occurs(rows, &window, None))
        };
        let mut suggestion = learned.suggest(entry, nearby_word, nearby_actor, &mut reasons);
        for (word, (start, original)) in current.iter().zip(terms(&entry.text)) {
            if suggestion.is_some() || spelling_budget == 0 {
                break;
            }
            if word.len() > MAX_SPELLING_BYTES
                || word.chars().count() < 5
                || learned.blocked(word)
                || vocabulary.contains_key(word)
                || reference_words.contains(word)
                || reference_names.contains(word)
                || frequency.get(word.as_str()).copied().unwrap_or(0) > 3
            {
                continue;
            }
            // Reserve enough to establish uniqueness before accepting any match.
            // Charge both candidate sources before filtering. Never suggest
            // a unique match from an incomplete search, even when a later
            // candidate would have been discarded by the length check.
            let visits = vocabulary.len().saturating_add(nearby_words.len());
            let Some(remaining) = spelling_budget.checked_sub(visits) else {
                spelling_budget = 0;
                break;
            };
            spelling_budget = remaining;
            let Some(first) = word.chars().next() else {
                continue;
            };
            let mut alternatives = vocabulary
                .keys()
                .map(String::as_str)
                .chain(nearby_words.iter().filter_map(|(&term, hits)| {
                    hits.iter().any(|&(row, _)| row != position).then_some(term)
                }))
                .filter(|term| {
                    term.starts_with(first)
                        && term.len() <= MAX_SPELLING_BYTES
                        && one_edit(term, word)
                });
            if let Some(alternative) = alternatives.next() {
                if alternatives.all(|other| other == alternative) {
                    // Prefer the campaign spelling, then the spelling actually
                    // used in nearby dialogue supporting this reference term.
                    let spelling = vocabulary
                        .get(alternative)
                        .copied()
                        .or_else(|| {
                            nearby_words
                                .get(alternative)?
                                .iter()
                                .find_map(|&(row, spelling)| (row != position).then_some(spelling))
                        })
                        .unwrap_or(alternative);
                    let mut replacement = entry.text.clone();
                    replacement.replace_range(start..start + original.len(), spelling);
                    suggestion = Some(Suggestion {
                        original: entry.clone(),
                        replacement,
                        learned: None,
                    });
                    reasons.push(format!(
                        "Possible campaign term: “{original}” → “{spelling}”"
                    ));
                    break;
                }
            }
        }
        if !reasons.is_empty() {
            if reasons.len() != before_context && !issues.contains(&Issue::Wording) {
                issues.push(Issue::Wording);
            }
            let listening = entry
                .duration_ms
                .filter(|&ms| ms > 0)
                .unwrap_or_else(|| entry.text.split_whitespace().count() as u64 * 400);
            findings.push(Finding {
                issues,
                position: findings.len(),
                confidence: entry.confidence,
                review_seconds: listening.div_ceil(1000) + 5,
                id: entry.id,
                reasons,
                suggestion,
            });
        }
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_edit_matches_full_distance_for_short_unicode_spellings() {
        let mut words = vec![String::new()];
        for _ in 0..3 {
            words = words
                .iter()
                .flat_map(|prefix| ["", "a", "é", "界"].map(|ch| format!("{prefix}{ch}")))
                .collect();
        }
        for a in &words {
            for b in &words {
                assert_eq!(one_edit(a, b), distance(a, b) == 1, "{a:?}, {b:?}");
            }
        }
    }

    #[test]
    fn spelling_limits_preserve_other_review_findings() -> StorageResult<()> {
        let folder = tempfile::tempdir()?;
        let mut entry = Entry {
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            time: 0.,
            table_overlap: false,
            multiple_speakers: false,
            confidence: Some(0.4),
            speaker: "You".into(),
            actor: None,
            text: "Cameros".into(),
            duration_ms: None,
        };
        let references = Library::default();
        let actors = ["Cameron".into(), "Evelyn".into()];
        let scan_one = |entry: &Entry, actors: &[String], budget| {
            scan_with_spelling_budget(
                folder.path(),
                std::slice::from_ref(entry),
                &[],
                actors,
                &references,
                budget,
            )
        };
        assert!(scan_one(&entry, &actors, 2)?[0].suggestion.is_some());
        // The first match alone looks unique. The second one must not be
        // silently dropped to fit the remaining budget.
        let ambiguous = ["Cameron".into(), "Camerot".into()];
        for budget in [1, 2] {
            assert!(scan_one(&entry, &ambiguous, budget)?[0]
                .suggestion
                .is_none());
        }
        let mut later = entry.clone();
        later.id = Uuid::new_v4();
        later.time = 61.;
        let findings = scan_with_spelling_budget(
            folder.path(),
            &[entry.clone(), later],
            &[],
            &actors,
            &references,
            2,
        )?;
        assert!(findings[0].suggestion.is_some());
        assert!(findings[1].suggestion.is_none());
        assert_eq!(findings[1].issues, [Issue::Confidence]);
        let findings = scan_one(&entry, &actors, 1)?;
        assert!(findings[0].suggestion.is_none());
        assert_eq!(findings[0].issues, [Issue::Confidence]);

        let prefix = "é".repeat(MAX_SPELLING_BYTES / 2);
        entry.text = format!("{prefix}s");
        let findings = scan_one(&entry, &[format!("{prefix}n")], SPELLING_CANDIDATES)?;
        assert!(findings[0].suggestion.is_none());
        assert_eq!(findings[0].issues, [Issue::Confidence]);
        Ok(())
    }

    #[test]
    fn uncertain_attribution_and_decoding_have_independent_evidence() -> StorageResult<()> {
        let folder = tempfile::tempdir()?;
        let entry = Entry {
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            time: 10.,
            table_overlap: false,
            multiple_speakers: true,
            confidence: Some(0.42),
            speaker: "Discord speaker".into(),
            actor: Some("Unknown".into()),
            text: "A quiet harbour.".into(),
            duration_ms: Some(1100),
        };
        let results = scan(
            folder.path(),
            &[entry],
            &[],
            &["Keeper".into()],
            &Library::default(),
        )?;
        assert_eq!(results.len(), 1);
        let item = &results[0];
        assert_eq!(item.confidence, Some(0.42));
        assert_eq!(item.review_seconds, 7);
        for kind in [
            Issue::Confidence,
            Issue::Overlap,
            Issue::Speaker,
            Issue::Actor,
        ] {
            assert!(item.issues.contains(&kind));
        }
        Ok(())
    }

    #[test]
    fn suggestions_replace_one_exact_term_and_require_the_original_version() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let mut entry = Entry {
            table_overlap: false,
            multiple_speakers: false,
            confidence: None,
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            time: 100.,
            speaker: "You".into(),
            actor: None,
            duration_ms: None,
            text: "Élan — xcameroszzz,  “cameros”!\nCameros?".into(),
        };
        let scan_one = |line: &Entry, actors: &[String]| {
            scan(
                tmp.path(),
                std::slice::from_ref(line),
                &[],
                actors,
                &Library::new(vec![]),
            )
        };
        assert!(scan_one(&entry, &["Cameron".into(), "Camerot".into()])?.is_empty());
        let results = scan_one(&entry, &["Cameron".into()])?;
        let proposal = results[0].suggestion.as_ref().expect("review suggestion");
        assert_eq!(
            proposal.replacement_for(&entry),
            Some("Élan — xcameroszzz,  “Cameron”!\nCameros?")
        );
        let mut changed = entry.clone();
        changed.session = Uuid::new_v4();
        assert!(proposal.replacement_for(&changed).is_none());
        changed = entry.clone();
        changed.text.push('!');
        assert!(proposal.replacement_for(&changed).is_none());
        mark(tmp.path(), &entry)?;
        assert!(scan_one(&entry, &["Cameron".into()])?.is_empty());
        entry.actor = Some("Cameron".into());
        assert!(proposal.replacement_for(&entry).is_none());
        assert_eq!(scan_one(&entry, &["Cameron".into()])?.len(), 1);
        Ok(())
    }

    #[test]
    fn reference_spelling_uses_reviewed_dialogue_at_the_window_boundary() -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let caption = tmp.path().join("Rules.md");
        std::fs::write(&caption, "# Silvershore\nReport the facts.")?;
        let references = Library::new(vec![crate::references::Document::import(&caption, None)?]);
        let mut support = Entry {
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            time: 40.,
            table_overlap: false,
            multiple_speakers: false,
            confidence: None,
            speaker: "You".into(),
            actor: None,
            text: "SILVERSHORE".into(),
            duration_ms: None,
        };
        let target = Entry {
            id: Uuid::new_v4(),
            time: 100.,
            text: "Silvershord.".into(),
            ..support.clone()
        };
        mark(tmp.path(), &support)?;
        let check = |support: &Entry| {
            scan(
                tmp.path(),
                &[target.clone(), support.clone()],
                &[],
                &[],
                &references,
            )
        };
        let findings = check(&support)?;
        assert_eq!(findings.len(), 1);
        assert_eq!(
            findings[0]
                .suggestion
                .as_ref()
                .and_then(|s| s.replacement_for(&target)),
            Some("SILVERSHORE.")
        );
        support.time -= 0.5;
        assert!(check(&support)?.is_empty());
        support.time = target.time;
        support.session = Uuid::new_v4();
        assert!(check(&support)?.is_empty());

        // No learned rules are enabled. Scene markers must still separate
        // spellings, including the original capitalization used in the offer.
        support.session = target.session;
        support.time = target.time - 1.;
        let package = archive::prepare_package(tmp.path(), target.session)?;
        archive::write_json(
            &package.join("chapters.json"),
            &serde_json::json!({
                "markers": [{"id":Uuid::new_v4(), "lineID":target.id, "kind":"scene", "title":"Arrival"}]
            }),
        )?;
        assert!(check(&support)?.is_empty());
        let local = Entry {
            id: Uuid::new_v4(),
            text: "Silvershore".into(),
            time: target.time + 1.,
            ..support.clone()
        };
        let findings = scan(
            tmp.path(),
            &[support, target.clone(), local],
            &[],
            &[],
            &references,
        )?;
        assert_eq!(
            findings[0]
                .suggestion
                .as_ref()
                .and_then(|s| s.replacement_for(&target)),
            Some("Silvershore.")
        );
        Ok(())
    }

    #[test]
    fn duplicate_wording_requires_the_same_speaker_and_session_within_ten_seconds(
    ) -> StorageResult<()> {
        let tmp = tempfile::tempdir()?;
        let first = Entry {
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            time: 100.,
            table_overlap: false,
            multiple_speakers: false,
            confidence: None,
            speaker: "You".into(),
            actor: None,
            text: "We should leave the harbour.".into(),
            duration_ms: None,
        };
        let other = |time| Entry {
            id: Uuid::new_v4(),
            time,
            ..first.clone()
        };
        let matching = other(110.);
        let mut different_speaker = other(105.);
        different_speaker.speaker = "Keeper".into();
        let mut different_session = other(105.);
        different_session.session = Uuid::new_v4();
        let expected = [first.id, matching.id];
        let entries = [
            other(121.),
            matching,
            different_speaker,
            first,
            different_session,
        ];
        let findings = scan(tmp.path(), &entries, &[], &[], &Library::default())?;
        assert_eq!(findings.iter().map(|f| f.id).collect::<Vec<_>>(), expected);
        assert!(findings
            .iter()
            .all(|f| f.reasons == ["Duplicate wording in nearby entries"]));
        Ok(())
    }

    #[test]
    fn review_is_chronological_contextual_and_persists_only_the_reviewed_version(
    ) -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let session = Uuid::new_v4();
        let mut older = Entry {
            table_overlap: false,
            multiple_speakers: false,
            confidence: None,
            id: Uuid::new_v4(),
            session,
            time: 100.,
            speaker: "Cameron".into(),
            actor: None,
            text: "Ask Cameros about Article 99.".into(),
            duration_ms: Some(2600),
        };
        let later = Entry {
            table_overlap: false,
            multiple_speakers: false,
            confidence: None,
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            time: 100. + 7. * 24. * 3600.,
            speaker: "Discord speaker".into(),
            actor: None,
            text: "Right.".into(),
            duration_ms: Some(610),
        };
        let caption = temp.path().join("Rules.md");
        std::fs::write(&caption, "# Article 23: Registration\nReport the facts.")?;
        let references = Library::new(vec![crate::references::Document::import(&caption, None)?]);
        let roster = ["Cameron".into()];
        let entries = [later.clone(), older.clone()];
        let findings = scan(temp.path(), &entries, &roster, &[], &references)?;
        assert_eq!(
            findings.iter().map(|item| item.id).collect::<Vec<_>>(),
            [older.id, later.id]
        );
        assert!(findings[0]
            .reasons
            .iter()
            .any(|reason| reason.contains("Cameron")));
        assert!(findings[0]
            .reasons
            .iter()
            .any(|reason| reason.contains("Cited number")));
        assert!(findings[1]
            .reasons
            .iter()
            .any(|reason| reason.contains("Unidentified")));
        mark(temp.path(), &older)?;
        assert_eq!(
            scan(temp.path(), &entries, &roster, &[], &references)?.len(),
            1
        );
        older.text = "Ask Cameros again.".into();
        assert_eq!(
            scan(temp.path(), &[later, older], &roster, &[], &references)?.len(),
            2
        );
        Ok(())
    }
}
