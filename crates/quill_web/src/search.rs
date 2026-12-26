//! Adapt the current in-memory transcript to the same predicate as desktop Find.
//! The browser never submits the query to the share server.
use super::feed::{Entry, Feed, TAGS};
use super::query::{
    COLOURS, Candidate, Expression, Filter, KEYWORDS, NameList, Query, SyntaxError,
};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeSet, HashSet};

#[derive(Default)]
pub(super) struct Search {
    pub title: String,
    pub references: bool,
    details: Option<Details>,
    flags: Option<Vec<bool>>,
}

#[derive(Deserialize)]
struct Details {
    lists: Lists,
    rows: Vec<Annotation>,
}

#[derive(Deserialize)]
struct Lists {
    gm: HashSet<String>,
    speakers: HashSet<String>,
    actors: HashSet<String>,
    roster: HashSet<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Annotation {
    chapter: Option<String>,
    scene: Option<String>,
    reviewed: Option<bool>,
    references: Vec<(String, String)>,
    colours: Vec<Option<u8>>,
}

pub(super) struct Fields {
    pub mean: Option<f32>,
    pub revised: bool,
    day: Option<NaiveDate>,
    microphone: Option<bool>,
    event_kind: Option<String>,
}

impl Fields {
    pub fn new(row: &Value) -> Self {
        Self {
            mean: row["confidence"]
                .as_f64()
                .filter(|n| (0.0..=1.0).contains(n))
                .map(|n| n as f32),
            day: row["day"].as_str().and_then(|s| s.parse().ok()),
            microphone: match row["source"].as_str() {
                Some("microphone" | "Microphone") => Some(true),
                Some("speaker" | "Discord") => Some(false),
                _ => None,
            },
            event_kind: row["foundry"]["kind"]
                .as_str()
                .map(|s| s.replace('_', " ").to_lowercase()),
            revised: false,
        }
    }

    pub fn words(&mut self, words: &Value) {
        let (sum, count) = words
            .as_array()
            .into_iter()
            .flatten()
            .filter(|w| w["corrected"] != true)
            .filter_map(|w| w["confidence"].as_f64())
            .filter(|v| (0.0..=1.0).contains(v))
            .fold((0.0, 0_u32), |(sum, count), v| {
                (sum + f64::from(v as f32), count + 1)
            });
        self.mean = (count > 0).then(|| (sum / f64::from(count)) as f32);
    }
}

impl Expression {
    fn contains(&self, predicate: fn(&Filter) -> bool) -> bool {
        match self {
            Self::Test(f) => predicate(f),
            Self::Any(group) | Self::All(group) => {
                group.iter().any(|expr| expr.contains(predicate))
            }
            Self::Not(expr) => expr.contains(predicate),
        }
    }
}

impl Feed {
    // Even negated and optional branches must wait for their inputs. A public
    // JSONL may be missing evidence that only a hosted session can provide.
    pub fn requirements(&self, input: &str, hosted: bool) -> Result<(bool, bool), &'static str> {
        let query = Query::compile(input).map_err(|error| match error {
            SyntaxError::InvalidFilter => "Check search syntax",
            SyntaxError::MissingTerm => "Missing search term",
            SyntaxError::Parenthesis => "Unmatched parenthesis",
            SyntaxError::Quote => "Unclosed quote",
            SyntaxError::NestingLimit => "Too many nested groups",
        })?;
        let annotations = query.uses_lists()
            || query.uses_references()
            || query.needs().is_some()
            || query
                .root
                .contains(|f| matches!(f, Filter::Highlight | Filter::Colour(_)));
        if !hosted
            && (annotations
                || query.uses_flags()
                || query.uses_sessions()
                || (query
                    .root
                    .contains(|f| matches!(f, Filter::After(_) | Filter::Before(_)))
                    && self.rows.iter().all(|r| r.fields.day.is_none()))
                || (query.root.contains(|f| matches!(f, Filter::Microphone(_)))
                    && self.rows.iter().all(|r| r.fields.microphone.is_none())))
        {
            return Err("Open this session from Power Word Quill to use this filter.");
        }
        // Free text can also match an active citation title or heading.
        Ok((
            hosted
                && (annotations
                    || (self.search.references
                        && query.root.contains(|f| matches!(f, Filter::Text(_))))),
            query.uses_flags(),
        ))
    }

    pub fn matching(&self, from: usize, query: &Query, tag: &str) -> impl Iterator<Item = usize> {
        self.rows
            .iter()
            .enumerate()
            .skip(from)
            .filter_map(move |(i, row)| {
                let classification = (!row.event).then_some(TAGS[row.tag]);
                if !tag.is_empty() && classification != Some(tag) {
                    return None;
                }
                let empty = Annotation::default();
                let details = self.search.details.as_ref();
                let note = details.and_then(|data| data.rows.get(i)).unwrap_or(&empty);
                let fields = &row.fields;
                let candidate = Candidate {
                    body: &row.text,
                    speaker: &row.speaker,
                    actor: (!row.actor.is_empty()).then_some(row.actor.as_str()),
                    tag: classification,
                    day: fields.day,
                    microphone: fields.microphone.filter(|_| !row.event),
                    session_name: &self.search.title,
                    chapter: note.chapter.as_deref(),
                    scene: note.scene.as_deref(),
                    reviewed: note.reviewed.map(|v| v && !fields.revised),
                    flagged: !fields.revised
                        && self.search.flags.as_ref().and_then(|flags| flags.get(i)) == Some(&true),
                };
                let references = if row.text_edited {
                    &[][..]
                } else {
                    &note.references
                };
                query
                    .evaluate(
                        &candidate,
                        |needle| text_match(row, needle, references),
                        &note.colours.iter().copied().filter(|_| !row.text_edited),
                        |name| {
                            references
                                .iter()
                                .any(|(title, _)| name.is_none_or(|n| title.to_lowercase() == n))
                        },
                        |list, name| {
                            details.is_some_and(|d| {
                                let names = match list {
                                    NameList::Speakers => &d.lists.speakers,
                                    NameList::Roster => &d.lists.roster,
                                    NameList::Actors => &d.lists.actors,
                                    NameList::Gm => &d.lists.gm,
                                };
                                names.contains(&name.trim().to_lowercase())
                            })
                        },
                        || fields.mean.filter(|_| !row.event),
                    )
                    .then_some(i)
            })
    }

    pub fn suggestions(&self, field: &str) -> Vec<&str> {
        match field {
            "?" => KEYWORDS.to_vec(),
            "concept" => super::query::concepts::CONCEPTS
                .iter()
                .map(|terms| terms[0])
                .collect(),
            "colour" | "color" => COLOURS.to_vec(),
            "tag" => TAGS.to_vec(),
            "speaker" => unique(self.rows.iter().map(|row| row.speaker.as_str())),
            "actor" => unique(self.rows.iter().map(|row| row.actor.as_str())),
            "session" if !self.search.title.is_empty() => vec![&self.search.title],
            _ => {
                let Some(details) = &self.search.details else {
                    return Vec::new();
                };
                match field {
                    "chapter" => unique(details.rows.iter().filter_map(|a| a.chapter.as_deref())),
                    "scene" => unique(details.rows.iter().filter_map(|a| a.scene.as_deref())),
                    "reference" => unique(
                        details
                            .rows
                            .iter()
                            .flat_map(|a| a.references.iter().map(|r| r.0.as_str())),
                    ),
                    _ => Vec::new(),
                }
            }
        }
    }
}

fn unique<'a>(values: impl Iterator<Item = &'a str>) -> Vec<&'a str> {
    values
        .filter(|v| !v.trim().is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

fn text_match(row: &Entry, needle: &str, references: &[(String, String)]) -> bool {
    [&row.text, &row.speaker, &row.actor]
        .iter()
        .any(|s| s.to_lowercase().contains(needle))
        || (row.event
            && ("foundryvtt".contains(needle)
                || row
                    .fields
                    .event_kind
                    .as_ref()
                    .is_some_and(|s| s.contains(needle))))
        || references.iter().any(|(title, heading)| {
            title.to_lowercase().contains(needle) || heading.to_lowercase().contains(needle)
        })
}

impl Search {
    pub fn attach(&mut self, text: &str, count: usize, flags: bool) -> Option<()> {
        if text.len() > 32 << 20 {
            return None;
        }
        if flags {
            let values: Vec<bool> = serde_json::from_str(text).ok()?;
            if values.len() != count {
                return None;
            }
            self.flags = Some(values);
        } else {
            let data: Details = serde_json::from_str(text).ok()?;
            if data.rows.len() != count {
                return None;
            }
            self.details = Some(data);
        }
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FEED: &str = concat!(
        r#"{"seq":1,"type":"speech","start_ms":0,"day":"2026-10-01","source":"microphone","speaker":"Robin Lee","actor":"Lark","tag":"ic","text":"The harbour lights","confidence":0.45}"#,
        "\n",
        r#"{"seq":2,"type":"speech","start_ms":80,"day":"2026-11-01","source":"speaker","speaker":"Taylor","text":"Two lights"}"#,
        "\n",
        r#"{"seq":3,"type":"foundry","start_ms":100,"day":"2026-11-01","foundry":{"kind":"round_start","text":"Round 2","user":"Taylor"}}"#,
        "\n"
    );
    const DETAILS: &str = r#"{
        "lists":{"gm":["robin lee"],"speakers":["robin lee","taylor"],"actors":["lark"],"roster":[]},
        "rows":[
          {"chapter":"the crossing","scene":"watch","colours":[null,2],"reviewed":true,"references":[["Sailing","Navigation"]]},
          {"chapter":"the crossing","reviewed":false,"colours":[9]},
          {}
        ]}"#;

    fn session() -> Feed {
        let mut feed = Feed::begin_snapshot(FEED).expect("hosted rows");
        feed.search.title = "The Ferry".into();
        feed.search.attach(DETAILS, 3, false).expect("annotations");
        feed.search
            .attach("[false,true,false]", 3, true)
            .expect("flags");
        feed
    }

    fn matches(feed: &Feed, input: &str) -> Vec<usize> {
        feed.matching(0, &Query::compile(input).expect("valid Find"), "")
            .collect()
    }

    #[test]
    fn every_keyword_uses_the_current_visible_row_and_desktop_syntax() {
        let feed = session();
        assert_eq!(feed.suggestions("?"), KEYWORDS);
        assert!(feed.suggestions("concept").contains(&"travel"));
        assert_eq!(matches(&feed, "concept:travel speaker:\"Robin Lee\""), [0]);
        assert_eq!(feed.suggestions("speaker"), ["Robin Lee", "Taylor"]);
        assert_eq!(feed.suggestions("scene"), ["watch"]);
        assert_eq!(feed.suggestions("reference"), ["Sailing"]);
        for input in [
            r#"speaker:(@gm "Other") AND actor:"Lark""#,
            r#"speaker:"Robin Lee" has:actor actor:*"#,
            "actor IN actors AND actor NOT IN roster",
            "actor:@actors -actor:@roster speaker:@speakers",
            "tag:(ic narration) AND NOT (source:speaker OR tag:ooc)",
            "after:2026-10-01 before:2026-11-01 source:microphone",
            r#"session:"the ferry" chapter:"The Crossing" scene:Watch"#,
            "has:highlight colour:theme color:3 colour:red",
            "is:reviewed -is:flagged has:tag",
            "confidence:<0.65 confidence:>=0.4",
            "has:reference reference:Sailing navigation",
            "harbour lights",
        ] {
            assert_eq!(matches(&feed, input), [0], "{input}");
        }
        for input in [
            "tag:unclassified",
            "is:unreviewed",
            "source:speaker",
            "colour:10",
            "is:flagged",
        ] {
            assert_eq!(matches(&feed, input), [1], "{input}");
        }
        assert_eq!(matches(&feed, "foundryvtt"), [2]);
        assert_eq!(matches(&feed, "round start"), [2]);
        assert_eq!(matches(&feed, "speaker:Taylor"), [1, 2]);
        assert_eq!(
            feed.matching(0, &Query::compile("lights").expect("valid"), "ic")
                .collect::<Vec<_>>(),
            [0]
        );
    }

    #[test]
    fn plans_load_all_branches_but_never_require_private_metadata_for_basic_fields() {
        let mut feed = session();
        assert_eq!(feed.requirements("river", true), Ok((false, false)));
        feed.search.references = true;
        assert_eq!(feed.requirements("river", true), Ok((true, false)));
        for input in [
            "speaker:Taylor",
            "source:microphone",
            "after:2026-09-01",
            "confidence:<0.5",
            "tag:ic has:actor",
        ] {
            assert_eq!(feed.requirements(input, false), Ok((false, false)));
        }
        for input in [
            "-has:reference",
            "actor:@actors",
            "chapter:boat",
            "colour:red",
            "is:reviewed",
        ] {
            assert!(feed.requirements(input, false).is_err());
            assert_eq!(feed.requirements(input, true), Ok((true, false)));
        }
        assert_eq!(feed.requirements("is:flagged", true), Ok((false, true)));
        assert_eq!(
            feed.requirements("tag:ic OR -(scene:watch is:flagged)", true),
            Ok((true, true))
        );
        assert!(feed.requirements("tag:ic OR (speaker:", true).is_err());
        assert_eq!(
            feed.requirements("actor:\"Lark", true),
            Err("Unclosed quote")
        );
        assert!(feed.search.attach("[]", 3, true).is_none());
        assert!(feed.search.attach(DETAILS, 2, false).is_none());
        assert_eq!(matches(&feed, "scene:watch OR is:flagged"), [0, 1]);
        assert!(!feed.original.contains("Sailing"));
    }

    #[test]
    fn edits_refresh_names_and_discard_stale_evidence() {
        let mut feed = session();
        assert_eq!(
            feed.edit(0, "Taylor", "Pilot", "The harbour lights", "narration"),
            Some(true)
        );
        assert_eq!(
            matches(
                &feed,
                "actor:Pilot speaker:Taylor tag:narration is:unreviewed"
            ),
            [0]
        );
        assert!(matches(&feed, "speaker:@gm OR actor:@actors OR is:reviewed").is_empty());
        assert_eq!(matches(&feed, "confidence:<0.6 reference:Sailing"), [0]);
        assert_eq!(
            feed.edit(0, "Taylor", "Pilot", "The river", "narration"),
            Some(true)
        );
        assert!(matches(&feed, "confidence:<0.6 OR reference:Sailing OR colour:red").is_empty());
        assert_eq!(matches(&feed, "river scene:watch"), [0]);
        let plain = Feed::parse(concat!(
            r#"{"seq":1,"type":"speech","start_ms":0,"text":"A B","speaker":"Sam","words":[{"text":"A","confidence":0.4},{"text":"B","confidence":0.9,"corrected":true}]}"#, "\n"
        ).into()).expect("public feed");
        assert_eq!(matches(&plain, "confidence:=0.4"), [0]);
        assert!(plain.requirements("-source:speaker", false).is_err());
        assert_eq!(plain.requirements("river", false), Ok((false, false)));
    }
}
