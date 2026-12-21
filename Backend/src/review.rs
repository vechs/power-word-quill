use crate::{archive, references::Library, StorageResult};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    path::Path,
};
use uuid::Uuid;

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: Uuid,
    pub session: Uuid,
    pub time: f64,
    pub speaker: String,
    pub actor: Option<String>,
    pub text: String,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub id: Uuid,
    pub reasons: Vec<String>,
}

pub(crate) fn reviewed(folder: &Path) -> StorageResult<BTreeMap<Uuid, Reviewed>> {
    let value = archive::read_json(&folder.join("ReviewedEntries.json"))?;
    if value.is_null() {
        Ok(BTreeMap::new())
    } else {
        Ok(serde_json::from_value(value)?)
    }
}

pub fn mark(folder: &Path, entry: &Entry) -> StorageResult<()> {
    let mut entries = reviewed(folder)?;
    entries.insert(entry.id, entry.into());
    archive::write_json(
        &folder.join("ReviewedEntries.json"),
        &serde_json::to_value(entries)?,
    )
}

fn tokens(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|ch: char| !ch.is_alphanumeric() && ch != '\'' && ch != '’')
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

fn name_key(text: &str) -> String {
    tokens(text).collect::<Vec<_>>().join(" ")
}

// A bounded edit distance identifies likely spelling or phonetic substitutions
// near campaign-specific names, without treating unfamiliar dialogue as incorrect.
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

pub fn scan(
    folder: &Path,
    entries: &[Entry],
    roster: &[String],
    actors: &[String],
    references: &Library,
) -> StorageResult<Vec<Finding>> {
    let reviewed = reviewed(folder)?;
    let names: HashSet<_> = roster.iter().map(|name| name_key(name)).collect();
    let actor_names: HashSet<_> = actors.iter().map(|name| name_key(name)).collect();
    let mut vocabulary = BTreeSet::<String>::new();
    for term in roster.iter().chain(actors) {
        vocabulary.extend(tokens(term).filter(|word| word.chars().count() >= 5));
    }
    // Reference headings supply the domain vocabulary; surrounding dialogue supplies
    // evidence that a citation or term is relevant to this part of the conversation.
    let mut reference_words = BTreeSet::new();
    let mut reference_names = HashSet::new();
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
        let speaker = name_key(&entry.speaker);
        if speaker == "discord speaker" || speaker == "microphone" || speaker.is_empty() {
            reasons.push("Unidentified speaker".into());
        } else if entry.speaker.contains(" / ")
            || (!names.is_empty() && speaker != "nettle" && !names.contains(&speaker))
        {
            reasons.push("Speaker attribution needs checking".into());
        }
        if let Some(actor) = &entry.actor {
            if !actor_names.is_empty() && !actor_names.contains(&name_key(actor)) {
                reasons.push("Actor name differs from the campaign roster".into());
            }
        }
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
                    && !vocabulary.contains(&word.to_lowercase())
                    && !reference_names.contains(&word.to_lowercase())
            })
            .take(2)
            .count();
        if joined_tokens >= 2 {
            reasons.push("Unexpected joined words or capitalization".into());
        }
        if current.windows(2).any(|pair| {
            matches!(pair[0].as_str(), "article" | "section" | "chapter")
                && reference_words.contains(&pair[0])
                && pair[1].chars().all(|ch| ch.is_ascii_digit())
        }) && references.matches(&entry.text).is_empty()
        {
            reasons.push("Cited number does not match an imported reference".into());
        }
        let nearby = &sessions[&entry.session];
        let lower = nearby.partition_point(|&i| entries[i].time < entry.time - 60.);
        let upper = nearby.partition_point(|&i| entries[i].time <= entry.time + 60.);
        let context = &nearby[lower..upper];
        if current.len() >= 5
            && context.iter().any(|&i| {
                i != index
                    && (entries[i].time - entry.time).abs() <= 10.
                    && entries[i].speaker == entry.speaker
                    && words[i] == *current
            })
        {
            reasons.push("Duplicate wording in nearby entries".into());
        }
        let nearby_words: HashSet<_> = context
            .iter()
            .filter(|&&i| i != index)
            .flat_map(|&i| words[i].iter().map(String::as_str))
            .collect();
        for word in current {
            let length = word.chars().count();
            if length < 5
                || vocabulary.contains(word)
                || reference_words.contains(word)
                || reference_names.contains(word)
                || frequency.get(word.as_str()).copied().unwrap_or(0) > 3
            {
                continue;
            }
            let mut alternatives = vocabulary
                .iter()
                .map(String::as_str)
                .chain(nearby_words.iter().copied().filter(|term| {
                    reference_words.contains(*term) || reference_names.contains(*term)
                }))
                .filter(|term| {
                    term.starts_with(word.chars().next().unwrap())
                        && term.chars().count().abs_diff(length) <= 1
                        && distance(term, word) == 1
                });
            if let Some(alternative) = alternatives.next() {
                if alternatives.all(|other| other == alternative) {
                    reasons.push(format!(
                        "Possible campaign term: “{word}” → “{alternative}”"
                    ));
                    break;
                }
            }
        }
        if !reasons.is_empty() {
            findings.push(Finding {
                id: entry.id,
                reasons,
            });
        }
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_is_chronological_contextual_and_persists_only_the_reviewed_version(
    ) -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let session = Uuid::new_v4();
        let mut older = Entry {
            id: Uuid::new_v4(),
            session,
            time: 100.,
            speaker: "Grimnar".into(),
            actor: None,
            text: "Ask Grimnah about Article 99.".into(),
            duration_ms: Some(2600),
        };
        let later = Entry {
            id: Uuid::new_v4(),
            session: Uuid::new_v4(),
            time: 100. + 7. * 24. * 3600.,
            speaker: "Discord speaker".into(),
            actor: None,
            text: "Right.".into(),
            duration_ms: Some(610),
        };
        let caption = temp.path().join("Rules.md");
        std::fs::write(&caption, "# Article 23: Concealment\nReport the facts.")?;
        let references = Library::new(vec![crate::references::Document::import(&caption, None)?]);
        let roster = ["Grimnar".into()];
        let entries = [later.clone(), older.clone()];
        let findings = scan(temp.path(), &entries, &roster, &[], &references)?;
        assert_eq!(
            findings.iter().map(|item| item.id).collect::<Vec<_>>(),
            [older.id, later.id]
        );
        assert!(findings[0]
            .reasons
            .iter()
            .any(|reason| reason.contains("grimnar")));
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
        older.text = "Ask Grimnah again.".into();
        assert_eq!(
            scan(temp.path(), &[later, older], &roster, &[], &references)?.len(),
            2
        );
        Ok(())
    }
}
