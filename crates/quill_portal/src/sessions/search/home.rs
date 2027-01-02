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

    pub(crate) fn can_prepare_session(&self) -> bool {
        self.home_current() && !self.campaign_paused() && self.role() == "owner"
    }

    pub(crate) fn home_action(&mut self, action: &str) {
        if !self.home_current() || !self.modal.is_empty() {
            return;
        }
        if let Some(view @ ("all" | "mentions" | "discussion" | "review" | "drafts")) =
            action.strip_prefix("home:inbox:")
        {
            self.set("home-inbox", view);
            self.set("home-limit", 8);
            return;
        }
        if let Some(id) = action.strip_prefix("home:draft:") {
            if self.writing_drafts().iter().any(|m| m["id"] == id) {
                self.notebook_action(&format!("n:edit:{id}"), "");
            }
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
            "home:prepare" if self.can_prepare_session() => {
                self.new_plan();
                return;
            }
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

    fn incoming_edits(&self, item: &Value) -> u64 {
        if self.workspace["user_id"].is_string() && self.owned_note(item) {
            item["pending_edits"].as_u64().unwrap_or_default()
        } else {
            0
        }
    }

    pub(crate) fn campaign_inbox(&self, invite: bool) -> Option<Node> {
        let paused = self.campaign_paused();
        let items = self.items.iter().filter(|m| !paused && m["local"] != true);
        let mut counts = [0u64; 3];
        for item in items.clone() {
            let unread = item["unread"].as_u64().unwrap_or_default();
            let mentions = item["mentions"].as_u64().unwrap_or_else(|| {
                arr(item, "alerts")
                    .iter()
                    .filter(|a| a["mention"] == true)
                    .count() as u64
            });
            counts[0] += mentions.min(unread);
            counts[1] += unread;
            counts[2] += self.incoming_edits(item);
        }
        let [mentions, discussions, edits] = counts;
        let writing = self.writing_drafts();
        let editor = self.editor();
        let sessions = self.search_scope().filter(|v| {
            editor
                && v["live"] != true
                && v["access"]["copy"] != false
                && v["access"]["edit"] != false
                && self.pending_offline(s(v, "id"))
        });
        let drafts = (writing.len() + sessions.clone().count()) as u64;
        let choices = [
            ("drafts", "Browser drafts", drafts),
            ("mentions", "Mentions", mentions),
            ("discussion", "Discussion", discussions),
            ("review", "Proposals", edits),
        ];
        let active = choices
            .iter()
            .find(|(key, _, n)| *n > 0 && *key == self.get("home-inbox"))
            .map_or("all", |(key, _, _)| *key);
        let mut links = vec![];
        if invite && active == "all" {
            links.push(command("Review invitation", "a:review"));
        }
        let limit = self.home_limit();
        if matches!(active, "all" | "drafts") {
            for session in sessions.take(limit + 1) {
                let action = if paused {
                    "x:status".to_owned()
                } else {
                    format!("a:session:{}", s(session, "id"))
                };
                links.push(
                    button(format!("{} · Offline changes", s(session, "name")), action)
                        .class("home-link")
                        .glyph(quill_design::Glyph::CloudOffline.path()),
                );
            }
            for draft in writing {
                if links.len() > limit {
                    break;
                }
                let kind = if draft["kind"] == "knowledge" {
                    "Knowledge"
                } else {
                    "Notebook"
                };
                links.push(
                    button(
                        format!(
                            "{} · {} · {}",
                            s(draft, "title"),
                            self.message(kind),
                            self.message("Browser draft")
                        ),
                        format!("home:draft:{}", s(draft, "id")),
                    )
                    .class("home-link")
                    .glyph(quill_design::Glyph::CloudOffline.path()),
                );
            }
        }
        for item in items {
            if active == "drafts" || links.len() > limit {
                break;
            }
            let id = s(item, "id");
            let title = s(item, "title");
            let edits = self.incoming_edits(item);
            if edits > 0 && matches!(active, "all" | "review") {
                links.push(
                    button(
                        format!("{title} · Proposed edits · {edits}"),
                        format!("n:review:{id}"),
                    )
                    .class("home-link"),
                );
            }
            if active != "review"
                && let Some(n) = item["unread"].as_u64().filter(|n| *n > 0)
            {
                let alerts = arr(item, "alerts");
                let mention = item
                    .get("first_mention")
                    .filter(|v| v["id"].is_string())
                    .or_else(|| alerts.iter().find(|a| a["mention"] == true));
                if active == "mentions" && mention.is_none() {
                    continue;
                }
                let target = if active == "discussion" {
                    alerts.first()
                } else {
                    mention.or_else(|| alerts.first())
                };
                let label = if target.is_some_and(|a| a["mention"] == true) {
                    "Mentioned you"
                } else {
                    "Discussion"
                };
                let mut action = format!("n:discussion:{id}");
                if let Some(seq) = target.and_then(|a| a["seq"].as_u64()) {
                    action.push_str(&format!(":{seq}"));
                }
                links.push(
                    button(format!("{title} · {label} · {n} unread"), action).class("home-link"),
                );
            }
        }
        if links.is_empty() {
            return None;
        }
        let mut card = vec![caption("h2", "Inbox")];
        if discussions + edits > 0 || drafts > 0 {
            let mut filters = vec![command("All", "home:inbox:all").checked(active == "all")];
            for (key, label, n) in choices {
                if n > 0 {
                    filters.push(
                        button(format!("{label} · {n}"), format!("home:inbox:{key}"))
                            .checked(active == key),
                    );
                }
            }
            card.push(row(filters));
        }
        if active == "drafts" {
            card.push(caption("small", "These drafts are on this browser only. Review changes before publishing. Signing out clears browser drafts."));
        }
        if links.len() > limit {
            links.truncate(limit);
            links.push(command("Show more", "home:more"));
        }
        card.extend(links);
        Some(group("card", card))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn has(node: &Node, a: &str) -> bool {
        node.action == a || node.children.iter().any(|c| has(c, a))
    }
    #[test]
    fn session_preparation_is_a_private_gm_draft_even_with_shared_defaults() {
        let mut app = App {
            logged_in: true,
            tab: "Home".into(),
            workspace: json!({"id":"w","role":"owner","user_id":"me"}),
            selected: json!({"campaign_id":"c","id":"c/s"}),
            catalog: json!({"campaign_roles":{"c":"owner"}}),
            profile: json!({"default_visibility":"campaign"}),
            ..Default::default()
        };
        assert!(has(&app.accounts_view(), "home:prepare"));
        app.action("home:prepare", "");
        assert_eq!(app.modal, "n:edit");
        assert!(app.get("n:text").contains("## Opening scene"));
        assert!(
            !app.effects
                .iter()
                .any(|e| matches!(s(e, "method"), "PUT" | "POST"))
        );
        let tag = app
            .effects
            .iter()
            .map(|e| s(e, "tag"))
            .find(|t| t.contains("n:defaults"))
            .expect("collection")
            .to_owned();
        app.notebook_reply(&tag, json!({"visibility":"campaign","version":3}));
        app.action("n:save", "");
        app.action("n:yes", "");
        let write = app
            .effects
            .iter()
            .find(|e| e["method"] == "PUT")
            .expect("publication");
        assert_eq!(write["body"]["visibility"], "private");
        assert_eq!(write["body"]["tags"], json!(["prep"]));
        assert!(write["body"]["inherit_epoch"].is_null());
        app.close();
        app.catalog["campaign_roles"]["c"] = json!("editor");
        assert!(!has(&app.accounts_view(), "home:prepare"));
        app.action("home:prepare", "");
        assert!(app.modal.is_empty());
    }

    #[test]
    fn inbox_filters_keep_mention_targets_and_review_scope_distinct() {
        let mut app = App {
            logged_in: true,
            tab: "Home".into(),
            workspace: json!({"id":"w","role":"editor","user_id":"me"}),
            selected: json!({"campaign_id":"c","id":"c/s"}),
            catalog: json!({}),
            items: vec![
                json!({"id":"old","kind":"note","version":1,"author":"me","pending_edits":1}),
                json!({"id":"current","kind":"note","version":3,"author":"other","pending_edits":2,
                    "unread":25,"mentions":1,"first_mention":{"id":"m","seq":25,"mention":true},
                    "alerts":[{"id":"a","seq":1,"mention":false}]}),
                json!({"id":"private","local":true,"unread":1,"alerts":[{"id":"p","seq":2}]}),
            ],
            ..Default::default()
        };
        assert!(has(&app.accounts_view(), "home:inbox:mentions"));
        app.action("home:inbox:review", "");
        assert!(has(&app.accounts_view(), "n:review:old"));
        assert!(!has(&app.accounts_view(), "n:review:current"));
        assert!(!has(&app.accounts_view(), "n:discussion:current:25"));
        app.action("home:inbox:discussion", "");
        assert!(has(&app.accounts_view(), "n:discussion:current:1"));
        assert!(!has(&app.accounts_view(), "n:discussion:private:2"));
        app.action("home:inbox:mentions", "");
        assert!(has(&app.accounts_view(), "n:discussion:current:25"));
        assert!(!has(&app.accounts_view(), "n:review:old"));
        app.action("n:discussion:current:25", "");
        assert_eq!(app.modal, "n:discussion");
        app.close();
        app.items.remove(1);
        assert!(!has(&app.accounts_view(), "home:inbox:mentions"));
        app.action("n:discussion:current:25", "");
        assert!(app.modal.is_empty());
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
