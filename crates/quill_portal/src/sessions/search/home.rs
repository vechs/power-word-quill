//! Campaign Home only indexes the current authorised snapshot. Transcript
//! results are paged by the server and discarded on navigation or grant changes.
use super::*;

impl App {
    pub(crate) fn clear_home_search(&mut self) {
        self.sessions.search = Search::default();
    }
    pub(crate) fn home_searching(&self) -> bool {
        !self.sessions.search.query.is_empty()
    }
    fn home_query(&self) -> &str {
        self.fields
            .get("home-query")
            .unwrap_or(&self.sessions.search.query)
    }

    fn home_current(&self) -> bool {
        self.logged_in
            && !self.demo
            && self.tab == "Home"
            && self.selected["campaign_id"].is_string()
    }
    pub(crate) fn home_reply(&mut self, tag: &str, data: Value) {
        if self.home_current()
            && self.sessions.search.ticket == tag
            && self.sessions.search.signature == self.search_signature()
        {
            self.sessions.search.results = data;
            self.sessions.search.ticket.clear();
        }
    }

    pub(crate) fn home_action(&mut self, action: &str) {
        if !self.home_current() || !self.modal.is_empty() {
            return;
        }
        if let Some(id) = action.strip_prefix("home:material:") {
            if let Some(item) = self
                .items
                .iter()
                .find(|m| m["id"] == id && m["local"] != true)
            {
                if item["kind"] == "knowledge" {
                    self.open_journal(id);
                } else {
                    self.open_note(id);
                }
            }
            return;
        }
        if let Some(i) = action
            .strip_prefix("home:hit:")
            .and_then(|i| i.parse::<usize>().ok())
        {
            let hit = &self.sessions.search.results["rows"][i];
            if self.current_search()
                && let Some(session) = self.search_session(hit).cloned()
            {
                let target = s(hit, "line").to_owned();
                self.select_session(session);
                self.go("Transcript");
                self.sessions.jump = target;
            }
            return;
        }
        let mut body = json!({});
        let query = match action {
            "home:clear" => {
                self.set("home-query", "");
                self.clear_home_search();
                return;
            }
            "home:more" => {
                self.set("home-limit", self.home_limit().saturating_add(12));
                return;
            }
            "home:run" => self.home_query().trim().to_owned(),
            "home:next"
                if self.current_search() && self.sessions.search.results["more"] == true =>
            {
                let Some(hit) = arr(&self.sessions.search.results, "rows").last() else {
                    return;
                };
                body["after"] = json!([hit["session"], hit["ordinal"]]);
                self.sessions.search.query.clone()
            }
            _ => return,
        };
        self.clear_home_search();
        if query.is_empty() {
            return;
        }
        self.set("home-query", &query);
        self.sessions.search.query = query.clone();
        if self.campaign_paused() || self.search_scope().next().is_none() {
            return;
        }
        let ticket = format!("home:result:{}", self.uid());
        self.sessions.search.ticket = ticket.clone();
        self.sessions.search.signature = self.search_signature();
        body["query"] = json!(query);
        body["documents"] = json!(true);
        let path = format!(
            "{}/campaigns/{}/search",
            self.root(),
            s(&self.selected, "campaign_id")
        );
        self.request(&ticket, "POST", &path, body);
    }

    pub(crate) fn home_search(&self) -> Node {
        let mut controls = vec![
            field("search", "home-query", self.home_query()).hint("Search this campaign"),
            command("Search", "home:run")
                .class("primary")
                .glyph("search"),
        ];
        if self.home_searching() {
            controls.push(command("Clear", "home:clear"));
        }
        let mut view = vec![row(controls)];
        if !self.home_searching() {
            view.push(caption(
                "small",
                "Find shared notes, knowledge, sessions and dialogue.",
            ));
            return group("card home-search", view);
        }
        view.push(text(
            "strong",
            format!("Results for “{}”", self.sessions.search.query),
        ));
        let q = self.sessions.search.query.to_lowercase();
        let documents = arr(&self.sessions.search.results, "documents");
        let mut links = self
            .items
            .iter()
            .filter(|m| {
                m["local"] != true
                    && (crate::notebook::matches_query(m, &q)
                        || (self.current_search() && documents.contains(&m["id"])))
            })
            .map(|m| {
                button(
                    format!("{} · {}", s(m, "title"), s(m, "kind")),
                    format!("home:material:{}", s(m, "id")),
                )
                .class("home-link")
            })
            .chain(
                self.search_scope()
                    .filter(|v| s(v, "name").to_lowercase().contains(&q))
                    .map(|v| {
                        button(
                            format!(
                                "{} · {}",
                                s(v, "name"),
                                if self.pending_offline(s(v, "id")) {
                                    "Session · Offline changes"
                                } else {
                                    "Session"
                                }
                            ),
                            format!("a:session:{}", s(v, "id")),
                        )
                        .class("home-link")
                    }),
            );
        view.push(caption("h2", "Writing and sessions"));
        view.extend(links.by_ref().take(self.home_limit()));
        if links.next().is_some() {
            view.push(command("Show more", "home:more"));
        }
        if view.len() == 3 {
            view.push(caption("small", "No matching titles or shared writing."));
        }
        if self.current_search() {
            view.push(caption("h2", "Dialogue"));
            let hits = arr(&self.sessions.search.results, "rows");
            if hits.is_empty() {
                view.push(caption("small", "No matching dialogue."));
            }
            for (i, hit) in hits.iter().enumerate() {
                if let Some(session) = self.search_session(hit) {
                    view.push(
                        button(
                            format!(
                                "{} · {} · {}\n{}",
                                s(session, "name"),
                                s(hit, "time"),
                                s(hit, "speaker"),
                                s(hit, "text")
                            ),
                            format!("home:hit:{i}"),
                        )
                        .class("home-link"),
                    );
                }
            }
            if self.sessions.search.results["more"] == true {
                view.push(command("Next dialogue results", "home:next").glyph("next"));
            }
        }
        group("card home-search", view)
    }

    fn home_limit(&self) -> usize {
        self.get("home-limit")
            .parse()
            .unwrap_or(8)
            .clamp(8, 100_000)
    }

    pub(crate) fn campaign_inbox(&self, invite: bool) -> Option<Node> {
        let mut links = vec![caption("h2", "Inbox")];
        if invite {
            links.push(command("Review invitation", "a:review"));
        }
        if self.editor() {
            for session in self.search_scope().filter(|v| {
                v["access"]["copy"] != false
                    && v["access"]["edit"] != false
                    && self.pending_offline(s(v, "id"))
            }) {
                let action = if self.campaign_paused() {
                    "x:status".to_owned()
                } else {
                    format!("a:session:{}", s(session, "id"))
                };
                links.push(
                    button(format!("{} · Offline changes", s(session, "name")), action)
                        .class("home-link")
                        .glyph(quill_design::Glyph::CloudOffline.path()),
                );
                if links.len() > self.home_limit() + 1 {
                    links.truncate(self.home_limit() + 1);
                    links.push(command("Show more", "home:more"));
                    return Some(group("card", links));
                }
            }
        }
        for item in self.items.iter().filter(|m| m["local"] != true) {
            let id = s(item, "id");
            let title = s(item, "title");
            if self.workspace["user_id"].is_string()
                && self.owned_note(item)
                && let Some(n) = item["pending_edits"].as_u64().filter(|n| *n > 0)
            {
                links.push(
                    button(
                        format!("{title} · Proposed edits · {n}"),
                        format!("n:review:{id}"),
                    )
                    .class("home-link"),
                );
            }
            if let Some(n) = item["unread"].as_u64().filter(|n| *n > 0) {
                let alerts = arr(item, "alerts");
                let mention = alerts.iter().find(|a| a["mention"] == true);
                let label = if mention.is_some() {
                    "Mentioned you"
                } else {
                    "Unread replies"
                };
                let mut action = format!("n:discussion:{id}");
                if let Some(seq) = mention
                    .or_else(|| alerts.first())
                    .and_then(|a| a["seq"].as_u64())
                {
                    action.push_str(&format!(":{seq}"));
                }
                links.push(button(format!("{title} · {label} · {n}"), action).class("home-link"));
            }
            if links.len() > self.home_limit() + 1 {
                links.truncate(self.home_limit() + 1);
                links.push(command("Show more", "home:more"));
                break;
            }
        }
        (links.len() > 1).then(|| group("card", links))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn has(node: &Node, a: &str) -> bool {
        node.action == a || node.children.iter().any(|c| has(c, a))
    }
    #[test]
    fn home_rechecks_grants_and_excludes_local_notes() {
        let mut app = App {
            logged_in: true,
            tab: "Home".into(),
            workspace: json!({"id":"w","role":"editor","user_id":"me"}),
            selected: json!({"campaign_id":"c","id":"c/s"}),
            catalog: json!({"sessions":[{"campaign_id":"c","id":"c/s","name":"Tide","revision":"1"}]}),
            items: vec![
                json!({"id":"note","kind":"note","title":"Tide","version":1,"author":"me","pending_edits":2,"unread":1,"alerts":[{"seq":4,"mention":true,"id":"a"}]}),
                json!({"local":true,"title":"Tide","id":"private"}),
                json!({"id":"indexed","kind":"note","title":"Anchor","version":2}),
            ],
            ..Default::default()
        };
        let home = app.accounts_view();
        assert!(has(&home, "n:review:note"));
        assert!(has(&home, "n:discussion:note:4"));
        app.action("n:discussion:note:4", "");
        assert_eq!(app.modal, "n:discussion");
        app.close();
        app.set("home-query", "Older");
        app.action("home:run", "");
        let superseded = app.sessions.search.ticket.clone();
        app.set("home-query", "Tide");
        app.home_action("home:run");
        let ticket = app.sessions.search.ticket.clone();
        assert_ne!(ticket, superseded);
        app.reply(
            &superseded,
            json!({"rows":[{"session":"s","line":"x","text":"Older"}]}),
        );
        assert!(!app.current_search());
        app.home_reply(
            &ticket,
            json!({"documents":["indexed","private","unknown"],"rows":[{"session":"s","line":"a","text":"Tide"}]}),
        );
        let results = app.accounts_view();
        assert!(has(&results, "home:material:note"));
        assert!(has(&results, "home:material:indexed"));
        assert!(!has(&results, "home:material:unknown"));
        assert!(!has(&results, "home:material:private"));
        assert!(has(&results, "home:hit:0"));
        app.catalog["sessions"][0]["access"]["transcript"] = json!(false);
        app.items.clear();
        assert!(!has(&app.accounts_view(), "home:hit:0"));
        app.home_action("home:hit:0");
        app.home_action("home:material:note");
        assert_eq!(app.tab, "Home");
        app.action("home:clear", "");
        app.set("home-query", "Tide");
        app.action("home:run", "");
        assert!(app.sessions.search.ticket.is_empty());
        assert!(app.home_searching());
        app.go("Notebook");
        assert!(!app.home_searching());
    }
}
