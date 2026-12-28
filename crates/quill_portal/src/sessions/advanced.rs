//! Compile the desktop Find expression once for a single authorised transcript.
//! Do not equate an unavailable roster or revoked metadata with an empty set.
use super::*;
use std::collections::HashMap;
#[path = "../../../quill_core/src/search/query.rs"]
mod query;
pub(super) use query::{COLOURS, KEYWORDS, Query, concepts::CONCEPTS};
use query::{Candidate, Expression, Filter, SyntaxError};
const TAGS: [&str; 6] = {
    let mut tags = [""; 6];
    let mut index = 0;
    while index < tags.len() {
        tags[index] = dialogue::TAGS[index].0;
        index += 1;
    }
    tags
};

#[derive(Default)]
struct Marker {
    chapter: Option<String>,
    scene: Option<String>,
    flagged: bool,
}

fn available(expr: &Expression, lines: &[Value], dated: bool) -> bool {
    match expr {
        Expression::Any(branches) | Expression::All(branches) => {
            branches.iter().all(|e| available(e, lines, dated))
        }
        Expression::Not(child) => available(child, lines, dated),
        Expression::Test(f) => match f {
            Filter::Title(_) | Filter::Topic(_) => false,
            Filter::Before(_) | Filter::After(_) => {
                dated
                    || lines
                        .iter()
                        .any(|v| s(v, "day").parse::<jiff::civil::Date>().is_ok())
            }
            Filter::Confidence(..) => lines.iter().any(|v| v["confidence"].is_number()),
            _ => true,
        },
    }
}

pub(super) struct Find<'a> {
    query: Query,
    markers: HashMap<&'a str, Marker>,
    chapter: Option<String>,
    scene: Option<String>,
    references: Vec<(String, String)>,
    name: &'a str,
    demo_day: Option<jiff::civil::Date>,
}

impl<'a> Find<'a> {
    pub(super) fn compile(app: &'a App) -> Result<Self, &'static str> {
        let query = Query::compile(&app.sessions.query).map_err(|err| match err {
            SyntaxError::InvalidFilter => "Check search syntax",
            SyntaxError::MissingTerm => "Missing search term",
            SyntaxError::Parenthesis => "Unmatched parenthesis",
            SyntaxError::Quote => "Unclosed quote",
            SyntaxError::NestingLimit => "Too many nested groups",
        })?;
        let name = s(&app.selected, "name");
        let demo_day = app
            .demo
            .then(|| s(&app.transcript, "recording_date").parse().ok())
            .flatten();
        let annotations = &app.sessions.markers;
        let refs = &app.transcript["references"];
        if query.uses_lists()
            || (query.uses_sessions() && name.is_empty())
            || (query.uses_references() && (!app.can_copy_session() || !refs.is_array()))
            || query.needs().is_some_and(|n| n.reviews)
            || !available(
                &query.root,
                arr(&app.transcript, "lines"),
                demo_day.is_some(),
            )
        {
            return Err("This session does not share the data required by that filter.");
        }
        let mut markers = HashMap::new();
        if query.uses_flags() || query.needs().is_some_and(|n| n.chapters) {
            if annotations["version"] != app.transcript["version"]
                || !annotations["annotations"].is_array()
            {
                return Err("This filter requires current session annotations.");
            }
            for annotation in arr(annotations, "annotations") {
                let marker = markers
                    .entry(s(annotation, "line"))
                    .or_insert_with(Marker::default);
                match s(annotation, "kind") {
                    "chapter" => marker.chapter = Some(s(annotation, "title").to_lowercase()),
                    "scene" => marker.scene = Some(s(annotation, "title").to_lowercase()),
                    "flag" => marker.flagged |= annotation["resolved"] != true,
                    _ => {}
                }
            }
        }
        let mut references = vec![];
        if query.uses_references() {
            for reference in arr(&app.transcript, "references") {
                let title = s(reference, "name").to_lowercase();
                for article in arr(reference, "articles")
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.is_empty())
                {
                    references.push((title.clone(), article.to_lowercase()));
                }
            }
        }
        Ok(Self {
            query,
            markers,
            chapter: None,
            scene: None,
            references,
            demo_day,
            name,
        })
    }

    // Always advance the chapter and scene before evaluating the row, even
    // when a later filter removes this boundary from the rendered page.
    pub(super) fn matches(&mut self, line: &Value, text: impl FnMut(&str) -> bool) -> bool {
        let marker = self.markers.get(s(line, "id"));
        if let Some(m) = marker {
            if m.chapter.is_some() {
                self.chapter.clone_from(&m.chapter);
                self.scene = None;
            }
            if m.scene.is_some() {
                self.scene.clone_from(&m.scene);
            }
        }
        let event = foundry(line);
        let body = s(line, "text");
        let microphone = match s(line, "source") {
            "Microphone" | "microphone" if !event => Some(true),
            "Discord" | "speaker" if !event => Some(false),
            _ => None,
        };
        let row = Candidate {
            body,
            speaker: s(line, "speaker"),
            actor: line["actor"].as_str().filter(|n| !n.is_empty()),
            tag: (!event).then(|| TAGS[quill_design::transcript::tag_index(s(line, "tag"))]),
            day: s(line, "day").parse().ok().or(self.demo_day),
            microphone,
            session_name: self.name,
            chapter: self.chapter.as_deref(),
            scene: self.scene.as_deref(),
            reviewed: None,
            flagged: marker.is_some_and(|m| m.flagged),
        };
        // Wire format uses 0 for theme and 1 through 10 for palette chips.
        let colours = arr(line, "notes").iter().map(|note| {
            note["colour"]
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .and_then(|v| v.checked_sub(1))
        });
        let mut lower = None;
        self.query.evaluate(
            &row,
            text,
            &colours,
            |name| {
                let normalized = lower.get_or_insert_with(|| body.to_lowercase());
                self.references.iter().any(|(title, article)| {
                    name.is_none_or(|n| title == n) && normalized.contains(article.as_str())
                })
            },
            |_, _| false,
            || {
                line["confidence"]
                    .as_f64()
                    .filter(|n| (0.0..=1.0).contains(n))
                    .map(|n| n as f32)
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App {
            tab: "Transcript".into(),
            selected: json!({"name":"The crossing"}),
            transcript: json!({"version":1,"references":[{"name":"Coast","articles":["Beacon Hill"]}],
            "lines":[
                {"id":"a","speaker":"Taylor","actor":"Keeper","tag":"ic","text":"Beacon Hill","source":"Microphone","notes":[{"colour":1}]},
                {"id":"b","speaker":"Robin","tag":"rules","text":"Let's check","source":"Discord","notes":[{"colour":0}]},
                {"id":"c","speaker":"Robin","tag":"ooc","source":"Discord","text":"Catch a ferry","confidence":0.4,"day":"2026-10-18"}
            ]}),
            ..Default::default()
        };
        app.sessions.markers = json!({"version":1,"annotations":[
            {"line":"a","kind":"scene","title":"The harbour"},
            {"line":"a","kind":"chapter","title":"Port"},
            {"line":"b","kind":"flag","resolved":false},
            {"line":"c","kind":"chapter","title":"Beach"}
        ]});
        app
    }

    fn selected(app: &mut App, query: &str) -> Vec<String> {
        app.sessions_action("s:search", query);
        let mut filter = Find::compile(app).expect("valid expression");
        arr(&app.transcript, "lines")
            .iter()
            .filter(|line| {
                filter.matches(line, |word| s(line, "text").to_lowercase().contains(word))
            })
            .map(|line| s(line, "id").to_owned())
            .collect()
    }

    #[test]
    fn grammar_matches_wire_fields_and_one_based_highlights() {
        let mut app = app();
        assert_eq!(
            selected(
                &mut app,
                r#"session:"The crossing" (actor:Keeper OR tag:(rules ooc)) -speaker:Taylor"#
            ),
            ["b", "c"]
        );
        assert_eq!(
            selected(
                &mut app,
                "reference:Coast has:highlight colour:yellow source:microphone"
            ),
            ["a"]
        );
        assert_eq!(selected(&mut app, "colour:1"), ["a"]);
        assert_eq!(selected(&mut app, "source:speaker colour:theme"), ["b"]);
        assert_eq!(
            selected(&mut app, "confidence:<0.65 after:2026-10-18 ferry"),
            ["c"]
        );
    }

    #[test]
    fn marker_ranges_start_on_the_anchor_and_reset_with_the_next_chapter() {
        let mut app = app();
        assert_eq!(
            selected(&mut app, r#"scene:"The harbour" chapter:port"#),
            ["a", "b"]
        );
        assert_eq!(selected(&mut app, r#"is:flagged -tag:ic"#), ["b"]);
    }

    #[test]
    fn negation_cannot_turn_unavailable_private_fields_into_matches() {
        let mut app = app();
        app.selected["access"] = json!({"copy":false});
        app.sessions.markers["version"] = json!(2);
        for query in [
            "-actor:@roster",
            "speaker:@gm OR tag:rules",
            "-has:reference",
            "-is:flagged",
            "-scene:Port",
            "-is:reviewed",
            "tag:(ic",
        ] {
            app.sessions_action("s:search", query);
            assert!(Find::compile(&app).is_err(), "{query}");
        }
    }
}
