//! Deterministic, extractive review over an already authorised collection.
//! All indices point back to that exact input. No classification changes here.
use std::collections::{HashMap, HashSet, VecDeque};

/// An authorised account, with only the names visible to this reader.
/// Send the original status and citation along with any excerpt displayed.
#[derive(Clone, Copy)]
pub struct Evidence<'a> {
    /// Unique, stable record identity within the collection.
    pub id: &'a str,
    /// Visible subject or title.
    pub title: &'a str,
    /// Ordinary prose, excluding secret blocks.
    pub text: &'a str,
    /// Journal collection.
    pub category: &'a str,
    /// Original claim status in wire format.
    pub status: &'a str,
    /// Explicit alternate names. Pass an empty slice for tool grants.
    pub aliases: &'a [&'a str],
}

impl std::fmt::Debug for Evidence<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Evidence").finish_non_exhaustive()
    }
}

/// A comparison cue, never an instruction to merge or resolve accounts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Relation {
    /// Same subject and wording.
    Duplicate,
    /// Opposing wording or a disputed account.
    Contradiction,
    /// Possible change or further development for one subject.
    Progression,
    /// Distinct titles connected by a supplied alias.
    Alias,
}

/// Two cited accounts to compare.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Insight {
    /// Earlier input index.
    pub first: usize,
    /// Later input index.
    pub second: usize,
    /// Reason to compare.
    pub relation: Relation,
}

/// Ephemeral review of a single authorised snapshot.
#[derive(Default, Debug, Eq, PartialEq)]
pub struct Report {
    /// Up to twelve representative accounts in input order.
    pub recap: Vec<usize>,
    /// Open questions, disputed accounts, promises and quest leads.
    pub unresolved: Vec<usize>,
    /// Possible relationships for human review.
    pub suggestions: Vec<Insight>,
}

fn normalized(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn words(value: &str) -> impl Iterator<Item = &str> {
    value
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
}

fn disputed(status: &str) -> bool {
    matches!(status, "contradiction" | "contradictory")
}

fn completed(body: &str) -> bool {
    !body.contains('?')
        && !words(body).any(|word| matches!(word, "not" | "never" | "if" | "unresolved" | "would"))
        && matches!(
            body.trim_end_matches(['.', '!']),
            "completed"
                | "quest completed"
                | "quest complete"
                | "quest resolved"
                | "quest abandoned"
                | "status: completed"
                | "status: resolved"
                | "status: abandoned"
        )
}

fn open(entry: &Evidence<'_>, body: &str) -> bool {
    if disputed(entry.status) || body.contains('?') || entry.title.contains('?') {
        return true;
    }
    (entry.category == "Quest" && !completed(body))
        || words(body).any(|w| {
            matches!(
                w,
                "missing"
                    | "unknown"
                    | "unresolved"
                    | "unanswered"
                    | "outstanding"
                    | "promise"
                    | "promised"
                    | "pledged"
                    | "swore"
                    | "vowed"
                    | "owed"
                    | "clue"
            )
        })
}

// Restrict polarity comparisons to otherwise identical assertions. Opposite
// words in unrelated sentences about the same subject prove very little.
fn opposed(a: &str, b: &str) -> bool {
    let positive = |word: &str| !matches!(word, "not" | "never");
    if words(a).all(positive) != words(b).all(positive)
        && words(a)
            .filter(|word| positive(word))
            .eq(words(b).filter(|word| positive(word)))
    {
        return true;
    }
    let mut left = words(a);
    let mut right = words(b);
    loop {
        match (left.next(), right.next()) {
            (Some(x), Some(y)) if x == y => continue,
            (Some(x), Some(y)) => {
                return [
                    ("alive", "dead"),
                    ("open", "closed"),
                    ("locked", "unlocked"),
                    ("guilty", "innocent"),
                    ("true", "false"),
                    ("safe", "unsafe"),
                ]
                .iter()
                .any(|&pair| pair == (x, y) || pair == (y, x))
                    && left.eq(right)
            }
            _ => return false,
        }
    }
}

/// Review approved evidence in caller order. Keep differently classified
/// accounts separate even when their wording matches. Blank or ambiguous
/// record identities never serve as citations. Recompute after any change
/// to the visible collection or its grants.
pub fn review(entries: &[Evidence<'_>]) -> Report {
    let mut report = Report::default();
    let mut identities = HashSet::new();
    let ambiguous: HashSet<_> = entries
        .iter()
        .filter_map(|e| (!identities.insert(e.id)).then_some(e.id))
        .collect();
    // A brief interleaving about the same subject need not hide matching
    // evidence. Bound the comparison window per name, even for common titles.
    let mut recent = HashMap::<_, VecDeque<usize>>::new();
    let mut choices = Vec::new();
    let mut bodies = HashMap::new();
    let mut closed_quests = HashMap::new();
    let mut disputed_leads = HashSet::new();

    for (index, entry) in entries.iter().enumerate() {
        if entry.id.trim().is_empty()
            || ambiguous.contains(entry.id)
            || entry.text.trim().is_empty()
        {
            continue;
        }
        let title = normalized(entry.title);
        let body = normalized(entry.text);
        let mut lead = open(entry, &body);
        let mut repeated = false;
        let mut compared = HashSet::new();
        let mut relations = Vec::new();
        let progress = entry.category == "Quest"
            || words(&body).any(|word| {
                matches!(
                    word,
                    "now"
                        | "later"
                        | "then"
                        | "became"
                        | "joined"
                        | "left"
                        | "returned"
                        | "received"
                        | "gave"
                        | "moved"
                        | "acquired"
                        | "completed"
                        | "resolved"
                        | "fulfilled"
                )
            });
        for name in std::iter::once(entry.title).chain(entry.aliases.iter().copied()) {
            let name = normalized(name);
            if name.is_empty() {
                continue;
            }
            let prior = recent.entry((entry.category, name)).or_default();
            if prior.front() == Some(&index) {
                continue;
            }
            for &first in prior.iter() {
                if !compared.insert(first) {
                    continue;
                }
                let previous = &entries[first];
                let before: &String = &bodies[&first];
                let same_title = normalized(previous.title) == title;
                let relation = if before == &body {
                    repeated |= same_title && previous.status == entry.status;
                    Relation::Duplicate
                } else if disputed(entry.status)
                    || disputed(previous.status)
                    || opposed(before, &body)
                {
                    lead = true;
                    disputed_leads.extend([first, index]);
                    Relation::Contradiction
                } else if !same_title {
                    Relation::Alias
                } else if progress {
                    Relation::Progression
                } else {
                    continue;
                };
                // Keep the nearest example of each reason to compare.
                if !relations.contains(&relation) {
                    relations.push(relation);
                    report.suggestions.push(Insight {
                        first,
                        second: index,
                        relation,
                    });
                }
            }
            prior.push_front(index);
            prior.truncate(8);
        }
        // Only a deliberately confirmed, explicit completion for the exact
        // quest title retires an earlier lead. Never hide a disputed account.
        if entry.status == "confirmed"
            && entry.category == "Quest"
            && !title.is_empty()
            && completed(&body)
        {
            closed_quests.insert(title, index);
        }
        bodies.insert(index, body);
        if repeated {
            continue;
        }
        if lead {
            report.unresolved.push(index);
        }
        let priority = match entry.category {
            "Session" => 3,
            "Event" | "Quest" => 2,
            _ => 1,
        };
        choices.push((priority, entry.status == "confirmed", index));
    }
    report.unresolved.retain(|&i| {
        entries[i].category != "Quest"
            || disputed_leads.contains(&i)
            || closed_quests
                .get(&normalized(entries[i].title))
                .is_none_or(|&end| i >= end)
    });
    // Take the most recent narrative records within each priority, then
    // restore the supplied ordering. Preserve statuses and exact evidence.
    choices.sort_unstable();
    report.recap = choices.iter().rev().take(12).map(|&(_, _, i)| i).collect();
    report.recap.sort_unstable();
    report
}
