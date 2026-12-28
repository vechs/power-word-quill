//! Read completion candidates only from the current authorised transcript.
//! Keep partially typed terms separate from the applied query and page.
use super::advanced::{COLOURS, CONCEPTS, KEYWORDS};
use super::*;
use quill_design::find::{completion, keywords, menu_index, term};
use std::collections::BTreeMap;

#[derive(Default)]
pub(super) struct Draft {
    input: Option<String>,
    selected: Option<usize>,
    dismissed: bool,
}

impl App {
    pub(crate) fn reset_find_draft(&mut self) {
        self.sessions.find = Draft::default();
    }

    fn suggests(&self, field: &str) -> bool {
        if self.modal == "s:query" {
            return matches!(
                field,
                "speaker"
                    | "actor"
                    | "tag"
                    | "session"
                    | "has"
                    | "colour"
                    | "source"
                    | "chapter"
                    | "scene"
                    | "is"
            );
        }
        let lines = arr(&self.transcript, "lines");
        match field {
            "title" | "topic" => false,
            "before" | "after" => {
                let dated = |v, key| s(v, key).parse::<jiff::civil::Date>().is_ok();
                self.demo && dated(&self.transcript, "recording_date")
                    || lines.iter().any(|line| dated(line, "day"))
            }
            "confidence" => lines.iter().any(|v| v["confidence"].is_number()),
            "source" => lines.iter().any(|v| {
                matches!(
                    s(v, "source"),
                    "Microphone" | "microphone" | "speaker" | "Discord"
                )
            }),
            "session" => !s(&self.selected, "name").is_empty(),
            "chapter" | "scene" | "is" => {
                self.sessions.markers["version"] == self.transcript["version"]
                    && self.sessions.markers["annotations"].is_array()
            }
            "reference" => self.can_copy_session() && self.transcript["references"].is_array(),
            _ => true,
        }
    }

    fn suggestions(&self, input: &str) -> Vec<(String, String)> {
        if (!self.modal.is_empty() && self.modal != "s:query")
            || self.selected["access"]["transcript"] == false
        {
            return Vec::new();
        }
        if input.trim() == "?" {
            return keywords(
                KEYWORDS
                    .iter()
                    .copied()
                    .filter(|field| self.suggests(field)),
            );
        }
        let Some((field, _, partial)) = term(input) else {
            return Vec::new();
        };
        let field = field.to_ascii_lowercase();
        let field = field.as_str();
        if !self.suggests(field) {
            return Vec::new();
        }
        let partial = partial.to_lowercase();
        let mut options = vec![];
        let mut add = |value: &str, label: &str| {
            if value.to_lowercase().contains(&partial) || label.to_lowercase().contains(&partial) {
                options.push((value.to_owned(), label.to_owned()));
            }
        };
        match field {
            "concept" => {
                for terms in CONCEPTS {
                    add(terms[0], terms[0]);
                }
            }
            "workspace" => add("sessions", "Sessions"),
            "tag" => {
                for (key, label) in TAGS {
                    add(key, label);
                }
            }
            "has" => {
                add("highlight", "Highlights");
                add("actor", "Actor");
                add("tag", "Classification");
                if self.suggests("reference") {
                    add("reference", "References");
                }
            }
            "is" => add("flagged", "Flagged"),
            "colour" | "color" => {
                add("theme", "Theme");
                for (index, label) in COLOURS.iter().enumerate() {
                    add(&(index + 1).to_string(), label);
                }
            }
            "source" => {
                add("microphone", "Microphone");
                add("speaker", "Speaker");
            }
            "confidence" => {
                for value in ["<0.65", "<0.8", ">=0.9"] {
                    add(value, value);
                }
            }
            "before" | "after" => {
                if let Some(day) = self.now.get(..10) {
                    add(day, day);
                }
            }
            "session" if self.modal == "s:query" => {
                for session in self.search_scope().take(512) {
                    let name = s(session, "name");
                    if !name.contains('"') {
                        add(&tools::literal(name), name);
                    }
                }
            }
            "session" => {
                let name = s(&self.selected, "name");
                add(&tools::literal(name), name);
            }
            "actor" | "speaker" | "chapter" | "scene" | "reference" => {
                if field == "actor" && self.modal != "s:query" {
                    add("*", "Any assigned actor");
                }
                // Use already loaded names. Never fetch private rosters or
                // records from another session to complete a server query.
                let (records, key) = match field {
                    "chapter" | "scene" => (arr(&self.sessions.markers, "annotations"), "title"),
                    "reference" => (arr(&self.transcript, "references"), "name"),
                    _ => (arr(&self.transcript, "lines"), field),
                };
                let mut names = BTreeMap::new();
                for record in records {
                    if key == "title" && record["kind"] != field {
                        continue;
                    }
                    let name = s(record, key);
                    if !name.trim().is_empty() && (self.modal != "s:query" || !name.contains('"')) {
                        names.entry(name.to_lowercase()).or_insert(name);
                    }
                }
                for name in names.into_values() {
                    add(&tools::literal(name), name);
                }
            }
            _ => {}
        }
        options.truncate(64);
        options
    }

    pub(super) fn session_find(&self) -> Node {
        let draft = &self.sessions.find;
        let (value, hint, action) = if self.modal == "s:query" {
            (self.get("query"), "Search campaign", "s:query-run")
        } else {
            (
                draft.input.as_deref().unwrap_or(&self.sessions.query),
                "Find dialogue, speakers or actors",
                "s:search",
            )
        };
        let mut input = field("search", "session-filter", value)
            .hint(hint)
            .class("session-find")
            .action(action);
        if draft.input.is_some() && !draft.dismissed {
            input.options = self
                .suggestions(value)
                .into_iter()
                .enumerate()
                .map(|(i, (value, label))| Choice {
                    selected: draft.selected == Some(i),
                    value,
                    label,
                    disabled: false,
                })
                .collect();
        }
        input
    }

    fn type_find(&mut self, value: &str) {
        if self.modal == "s:query" {
            self.set("query", value);
            self.sessions.find = Draft {
                input: Some(value.to_owned()),
                ..Default::default()
            };
            return;
        }
        let pending = value.trim() == "?"
            || term(value).is_some_and(|(_, start, partial)| {
                if !value[..start].ends_with(':') && advanced::Query::compile(value).is_err() {
                    return true;
                }
                let options = self.suggestions(value);
                partial.is_empty()
                    || (!options.is_empty()
                        && !options
                            .iter()
                            .any(|(v, _)| v.trim_matches('"').eq_ignore_ascii_case(partial)))
            });
        if pending {
            self.sessions.find = Draft {
                input: Some(value.into()),
                ..Default::default()
            };
        } else {
            self.sessions_action("s:search", value);
        }
    }

    pub(crate) fn find_input(&mut self, event: &str, value: &str) -> bool {
        if (!self.modal.is_empty() && self.modal != "s:query")
            || self.selected["access"]["transcript"] == false
        {
            return false;
        }
        if event == "input" {
            self.type_find(value);
            return true;
        }
        if self.modal == "s:query" && event == "enter" && self.sessions.find.input.is_none() {
            self.search_action("query-run", 0, "");
            return true;
        }
        let draft = &self.sessions.find;
        let Some(input) = draft.input.as_deref() else {
            return false;
        };
        if event == "dismiss" && !draft.dismissed {
            self.sessions.find.dismissed = true;
            self.sessions.find.selected = None;
            return true;
        }
        let options = self.suggestions(input);
        if matches!(event, "next" | "previous") && !options.is_empty() {
            self.sessions.find.selected =
                Some(menu_index(draft.selected, options.len(), event == "next"));
            self.sessions.find.dismissed = false;
            return true;
        }
        let index = match event {
            "choose" if !draft.dismissed => value.parse().ok(),
            "enter" => draft
                .selected
                .or_else(|| (input.trim() == "?" && !draft.dismissed).then_some(0)),
            _ => return false,
        };
        if let Some((choice, _)) = index.and_then(|i| options.get(i)) {
            let start = term(input).map_or(0, |(_, start, _)| start);
            if let Some(query) = completion(input, start, choice) {
                self.type_find(&query);
                return true;
            }
        } else if event == "enter" && input.trim() != "?" {
            if self.modal == "s:query" {
                self.search_action("query-run", 0, "");
            } else {
                let input = input.to_owned();
                self.sessions_action("s:search", &input);
            }
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> App {
        let mut app = App {
            tab: "Transcript".into(),
            now: "2026-11-01T12:00:00Z".into(),
            transcript: json!({"version":1,"lines":[{"speaker":"A \"B\"","actor":"Sea","tag":"ic","day":"2026-11-01","source":"Discord","confidence":0.6}],"references":[{"name":"Coast"}]}),
            selected: json!({"name":"Fog"}),
            ..Default::default()
        };
        app.sessions.markers = json!({"version":1,"annotations":[{"title":"Light","kind":"chapter"},{"title":"Horn","kind":"scene"}]});
        app
    }

    #[test]
    fn keywords_replace_the_prompt_and_keep_last_results_until_complete() {
        let mut app = fixture();
        assert!(app.find_input("input", "sea"));
        assert!(app.find_input("input", " ? "));
        let choices = app.session_find().options;
        assert_eq!(choices.first().expect("first").value, "concept:");
        assert!(app.find_input("previous", ""));
        assert!(app.session_find().options.last().expect("last").selected);
        assert!(app.find_input("next", ""));
        assert!(app.session_find().options.first().expect("first").selected);
        let actor = choices
            .iter()
            .position(|c| c.value == "actor:")
            .expect("actor");
        assert!(app.find_input("choose", &actor.to_string()));
        assert_eq!(app.sessions.query, "sea");
        assert_eq!(app.session_find().value, "actor:");
        assert!(app.find_input("previous", ""));
        assert!(app.find_input("enter", ""));
        assert_eq!(app.sessions.query, r#"actor:"Sea""#);
        assert!(app.session_find().options.is_empty());
        assert!(app.find_input("input", "speaker:"));
        assert!(app.find_input("choose", "0"));
        assert_eq!(app.sessions.query, r#"speaker:"A \"B\"""#);
        assert!(app.find_input("input", "tag:(ic oo"));
        assert!(app.find_input("choose", "0"));
        assert_eq!(app.session_find().value, "tag:(ic ooc ");
        assert!(app.find_input("dismiss", ""));
        assert!(app.session_find().options.is_empty());
    }

    #[test]
    fn suggestions_only_use_authorised_fields_and_current_metadata() {
        let mut app = fixture();
        assert!(app.find_input("input", "?"));
        for keyword in app.session_find().options {
            let values = app.suggestions(&keyword.value);
            assert!(!values.is_empty(), "{}", keyword.value);
            for (v, _) in values {
                app.sessions.query = format!("{}{v}", keyword.value);
                assert!(
                    advanced::Find::compile(&app).is_ok(),
                    "{}",
                    app.sessions.query
                );
            }
        }
        app.selected["access"] = json!({"copy":false});
        app.sessions.markers["version"] = json!(2);
        app.transcript["lines"] = json!([]);
        for excluded in [
            "title:",
            "topic:",
            "chapter:",
            "scene:",
            "is:",
            "confidence:",
            "before:",
            "after:",
            "reference:",
            "source:",
        ] {
            assert!(
                !app.session_find()
                    .options
                    .iter()
                    .any(|c| c.value == excluded)
            );
            assert!(app.suggestions(excluded).is_empty());
        }
        assert!(!app.suggestions("has:").iter().any(|c| c.0 == "reference"));
        app.selected["access"]["transcript"] = json!(false);
        assert!(app.session_find().options.is_empty());
        assert!(!app.find_input("choose", "0"));
    }
}
