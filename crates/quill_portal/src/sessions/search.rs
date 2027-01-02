//! Campaign queries and saved searches. Restrict navigation to currently
//! authorised catalogue entries, including after a permission change.
use super::*;
mod home;

#[derive(Default)]
pub(super) struct Search {
    results: Value,
    saved: Value,
    ticket: String,
    query: String,
    signature: Vec<Value>,
}
impl App {
    pub(super) fn search_scope(&self) -> impl Iterator<Item = &Value> + Clone {
        arr(&self.catalog, "sessions").iter().filter(|v| {
            v["campaign_id"] == self.selected["campaign_id"]
                && v["notebook"] != true
                && if self.tab == "Audio" {
                    v["access"]["audio"] != false
                } else {
                    v["access"]["transcript"] != false
                        && (self.tab != "Jobs"
                            || (v["access"]["edit"] != false && v["access"]["copy"] != false))
                }
        })
    }
    pub(super) fn session_picker(&self) -> Node {
        let options = self
            .search_scope()
            .map(|v| (s(v, "id").to_owned(), s(v, "name").to_owned()))
            .collect();
        select("session-picker", s(&self.selected, "id"), options)
            .hint("Session")
            .action("s:session")
    }

    pub(super) fn switch_session(&mut self, id: &str) {
        if self.demo
            || !matches!(
                self.tab.as_str(),
                "Transcript" | "Foundry" | "Audio" | "Jobs"
            )
            || !self.modal.is_empty()
            || self.selected["id"] == id
        {
            return;
        }
        let selected = self.search_scope().find(|v| v["id"] == id).cloned();
        if let Some(session) = selected {
            let tab = self.tab.clone();
            self.select_session(session);
            self.go(&tab);
        }
    }

    pub(crate) fn search_signature(&self) -> Vec<Value> {
        self.search_scope()
            .map(|v| json!([v["id"], v["revision"], v["access"]["revision"]]))
            .collect()
    }
    fn search_session(&self, hit: &Value) -> Option<&Value> {
        let key = format!("{}/{}", s(&self.selected, "campaign_id"), s(hit, "session"));
        self.search_scope().find(|v| v["id"] == key)
    }
    pub(super) fn current_search(&self) -> bool {
        self.sessions.search.results.is_object()
            && self.search_signature() == self.sessions.search.signature
    }
    pub(super) fn search_modal(&self) -> Node {
        if self.modal == "s:query-delete" {
            return sheet(
                "Remove saved search?",
                vec![
                    text("p", self.get("query")),
                    command("Remove", "s:query-confirm"),
                ],
            );
        }
        let search = &self.sessions.search;
        let mut view = vec![
            row(vec![
                self.session_find(),
                command("Search", "s:query-run")
                    .class("primary")
                    .glyph("search"),
                command("Save current search", "s:query-save").glyph("bookmark"),
            ]),
            command("Find in this session", "s:query-local"),
            caption(
                "small",
                "Type ? for filters · OR · -speaker:\"…\" · actor:\"…\" · session:\"…\" · chapter:\"…\" · scene:\"…\" · source:microphone · is:flagged · tag:ic · has:highlight · colour:1",
            ),
        ];
        if !rows(&search.saved).is_empty() {
            let mut options = vec![("".into(), "Saved searches".into())];
            options.extend(
                rows(&search.saved)
                    .iter()
                    .map(|v| (s(v, "id").into(), s(v, "query").into())),
            );
            view.push(row(vec![
                select("saved", self.get("saved"), options).action("s:query-select"),
                command("Remove", "s:query-delete")
                    .glyph("delete")
                    .disabled(self.get("saved").is_empty()),
            ]));
        }
        if search.results.is_object() && self.search_signature() == search.signature {
            let matches = arr(&search.results, "rows");
            view.push(text(
                "strong",
                format!("{} results on this page · {}", matches.len(), search.query),
            ));
            if matches.is_empty() {
                view.push(caption("small", "No matches."));
            }
            for (i, hit) in matches.iter().enumerate() {
                if let Some(session) = self.search_session(hit) {
                    let title = format!(
                        "{} · {} · {}",
                        s(session, "name"),
                        s(hit, "time"),
                        s(hit, "speaker")
                    );
                    view.push(group(
                        "card",
                        vec![
                            button(title, format!("s:query-open:{i}")),
                            text("p", s(hit, "text")),
                        ],
                    ));
                }
            }
            if search.results["more"] == true {
                view.push(command("Next", "s:query-next").glyph("next"));
            }
        }
        sheet("Search campaign", view)
    }

    pub(super) fn search_action(&mut self, cmd: &str, index: usize, value: &str) {
        if self.demo || self.tab != "Transcript" || self.selected["access"]["transcript"] == false {
            return;
        }
        let path = format!(
            "{}/campaigns/{}/search",
            self.root(),
            s(&self.selected, "campaign_id")
        );
        let saved = format!("{path}es");
        if matches!(cmd, "query" | "query-return") {
            self.open_session("s:query");
            self.sessions.find = Default::default();
            if cmd == "query-return" && self.current_search() {
                self.set("query", self.sessions.search.query.clone());
            } else {
                self.set("query", self.sessions.query.clone());
                self.sessions.search = Search::default();
            }
            self.request("s:query-saved", "GET", &saved, Value::Null);
            return;
        }
        if !self.session_current() || !self.modal.starts_with("s:query") {
            return;
        }
        let selected = rows(&self.sessions.search.saved)
            .iter()
            .find(|q| q["id"] == self.get("saved"));
        match cmd {
            "query-local" => {
                let query = self.get("query").to_string();
                self.close();
                self.sessions_action("s:search", &query);
            }
            "query-run" | "query-select" | "query-next" => {
                let mut body = json!({});
                let query = match cmd {
                    "query-next" => {
                        let Some(after) = arr(&self.sessions.search.results, "rows").last() else {
                            return;
                        };
                        body["after"] = json!([after["session"], after["ordinal"]]);
                        self.sessions.search.query.clone()
                    }
                    "query-select" => {
                        let Some(entry) = selected.filter(|v| v["id"] == value) else {
                            return;
                        };
                        s(entry, "query").to_owned()
                    }
                    _ => {
                        self.set("saved", "");
                        self.get("query").trim().to_owned()
                    }
                };
                if query.is_empty() {
                    self.notice = "Enter a search query.".into();
                    return;
                }
                self.sessions.find = Default::default();
                self.set("query", &query);
                body["query"] = json!(&query);
                let ticket = format!("s:query-results:{}", self.uid());
                self.sessions.search.ticket = ticket.clone();
                self.sessions.search.signature = self.search_signature();
                self.sessions.search.query = query;
                self.sessions.search.results = Value::Null;
                self.request(&ticket, "POST", &path, body);
            }
            "query-save" if !self.get("query").trim().is_empty() => self.request(
                "s:query-updated",
                "POST",
                &saved,
                json!({"query":self.get("query").trim()}),
            ),
            "query-delete" if selected.is_some() => self.modal = "s:query-delete".into(),
            "query-confirm" if self.modal == "s:query-delete" => {
                if let Some(entry) = selected {
                    self.request(
                        "s:query-updated",
                        "DELETE",
                        &format!("{saved}/{}", s(entry, "id")),
                        Value::Null,
                    );
                }
            }
            "query-open" if self.search_signature() == self.sessions.search.signature => {
                let hit = &self.sessions.search.results["rows"][index];
                if let Some(session) = self.search_session(hit) {
                    let target = s(hit, "line").to_owned();
                    if session["id"] == self.selected["id"] {
                        self.close();
                    } else {
                        let session = session.clone();
                        let search = std::mem::take(&mut self.sessions.search);
                        self.select_session(session);
                        self.go("Transcript");
                        self.sessions.search = search;
                    }
                    self.sessions.jump = target;
                }
            }
            _ => {}
        }
    }

    pub(super) fn search_reply(&mut self, tag: &str, data: Value) {
        if !self.modal.starts_with("s:query") || !self.session_current() {
            return;
        }
        match tag {
            "s:query-updated" => {
                self.modal = "s:query".into();
                self.set("saved", "");
                let path = format!(
                    "{}/campaigns/{}/searches",
                    self.root(),
                    s(&self.selected, "campaign_id")
                );
                self.request("s:query-saved", "GET", &path, Value::Null);
            }
            "s:query-saved" => self.sessions.search.saved = data,
            _ if self.sessions.search.ticket == tag
                && self.sessions.search.signature == self.search_signature() =>
            {
                self.sessions.search.results = data
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picker_only_switches_to_readable_sessions_in_this_campaign() {
        let mut app = App {
            tab: "Transcript".into(),
            selected: json!({"campaign_id":"c","id":"c/a"}),
            catalog: json!({"sessions":[
                {"id":"c/a","campaign_id":"c","name":"A"},
                {"id":"c/n","campaign_id":"c","notebook":true},
                {"id":"c/r","campaign_id":"c","access":{"transcript":false}},
                {"id":"d/a","campaign_id":"d"},
                {"id":"c/b","campaign_id":"c","name":"B"}
            ]}),
            ..Default::default()
        };
        assert_eq!(app.session_picker().options.len(), 2);
        for id in ["c/n", "c/r", "d/a", "c/missing"] {
            app.switch_session(id);
            assert_eq!(app.selected["id"], "c/a");
        }
        app.sessions.query = "temporary".into();
        app.switch_session("c/b");
        assert_eq!(app.selected["id"], "c/b");
        assert!(app.sessions.query.is_empty());
    }

    #[test]
    fn campaign_find_shares_completions_and_reopens_only_authorised_results() {
        let mut app = App {
            tab: "Transcript".into(),
            selected: json!({"campaign_id":"c","id":"c/s"}),
            catalog: json!({"sessions":[{"campaign_id":"c","id":"c/s","name":"Fog"}]}),
            ..Default::default()
        };
        app.search_action("query", 0, "");
        app.find_input("input", "?");
        assert!(
            !app.session_find()
                .options
                .iter()
                .any(|o| o.value == "confidence:")
        );
        app.find_input("input", "session:");
        app.find_input("choose", "0");
        assert_eq!(app.get("query"), r#"session:"Fog""#);
        app.find_input("enter", "");
        let tag = app.sessions.search.ticket.clone();
        app.search_reply(&tag, json!({"rows":[{"session":"s","line":"a"}]}));
        app.sessions.audio = json!({"at":39});
        app.search_action("query-open", 0, "");
        assert!(app.current_search());
        assert_eq!(app.sessions.audio["at"], 39);
        app.search_action("query-return", 0, "");
        assert_eq!(app.get("query"), r#"session:"Fog""#);
        app.catalog["sessions"][0]["access"] = json!({"transcript":false});
        assert!(!app.current_search());
    }
    #[test]
    fn late_queries_and_revoked_readers_cannot_repopulate_search() {
        let mut app = App {
            tab: "Transcript".into(),
            selected: json!({"campaign_id":"c","id":"c/s"}),
            catalog: json!({"sessions":[{"campaign_id":"c","id":"c/s","revision":"2"}]}),
            ..App::default()
        };
        app.search_action("query", 0, "");
        app.set("query", "river");
        app.search_action("query-run", 0, "");
        let first = app.sessions.search.ticket.clone();
        app.set("query", "blue");
        app.search_action("query-run", 0, "");
        let second = app.sessions.search.ticket.clone();
        let results = json!({"rows":[{"session":"s","line":"l","text":"old"}]});
        app.search_reply(&first, results.clone());
        assert!(app.sessions.search.results.is_null());
        app.catalog["sessions"][0]["access"] = json!({"transcript":false});
        app.search_reply(&second, results);
        assert!(app.sessions.search.results.is_null());
    }
}
