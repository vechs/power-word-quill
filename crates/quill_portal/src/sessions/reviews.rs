//! Per-session intelligence requests and review decisions.
use super::*;
impl App {
    fn chosen_tags(&self) -> Vec<&'static str> {
        TAGS.iter()
            .filter_map(|(key, _)| (self.get(key) == "true").then_some(*key))
            .collect()
    }
    pub(super) fn review_modal(&self) -> Node {
        if self.modal == "s:review-confirm" {
            return dialog(
                "Confirm review",
                vec![
                    text("p", self.get("summary")),
                    button("Confirm", "s:review-send").class("primary"),
                ],
            );
        }
        let history = &self.sessions.reviews;
        let mut locations = vec![("workspace".into(), "Workspace worker".into())];
        if history["managed"] == true {
            locations.push((
                "managed".into(),
                format!("My allowance · {} B", history["remaining_bytes"]),
            ));
        }
        if history["sponsored"] == true {
            locations.push((
                "sponsored".into(),
                format!(
                    "Workspace allowance · {} B",
                    history["sponsored_remaining_bytes"]
                ),
            ));
        }
        let tags = self.chosen_tags();
        let mut parts = vec![
            label(
                "Processing",
                select("location", self.get("location"), locations),
            ),
            label(
                "Question (optional)",
                field("textinput", "question", self.get("question")),
            ),
        ];
        if !self.get("question").trim().is_empty() {
            parts.push(indicator(
                "earlier",
                "Include matching dialogue from other sessions",
                self.get("earlier") == "true",
            ));
        }
        parts.push(row(TAGS
            .iter()
            .map(|(key, title)| indicator(key, title, tags.contains(key)))
            .collect()));
        let chosen = arr(&self.transcript, "lines")
            .iter()
            .filter(|line| !foundry(line) && tags.contains(&s(line, "tag")))
            .count();
        parts.push(text("small", format!("{chosen} selected dialogue entries")));
        parts.push(row(vec![
            button(
                if self.get("question").trim().is_empty() {
                    "Review session"
                } else {
                    "Ask"
                },
                "s:review-start",
            )
            .class("primary")
            .disabled(chosen == 0 || history["version"] != self.transcript["version"]),
            button("Refresh", "s:review-refresh").glyph("refresh"),
        ]));
        for (i, run) in arr(history, "runs").iter().enumerate() {
            let mut header = vec![text(
                "strong",
                format!(
                    "{} · {} · {}/{}",
                    s(run, "question"),
                    s(run, "status"),
                    run["completed"],
                    run["total"]
                ),
            )];
            if matches!(s(run, "status"), "running" | "queued") {
                header.push(button("Cancel", format!("s:review-cancel:{i}")));
            } else {
                if run["status"] == "failed" {
                    header.push(button("Retry", format!("s:review-retry:{i}")));
                }
                header.push(button("Delete", format!("s:review-delete:{i}")).glyph("delete"));
            }
            parts.push(row(header));
            for (index, draft) in arr(run, "drafts").iter().enumerate() {
                let key = format!("{i}.{index}");
                let mut card = vec![text(
                    "strong",
                    format!(
                        "{} · {} · {}",
                        s(draft, "category"),
                        s(draft, "status"),
                        s(draft, "decision")
                    ),
                )];
                if draft["decision"] == "pending" {
                    for (name, kind) in [("title", "textinput"), ("text", "textarea")] {
                        let id = format!("{}-{index}-{name}", s(run, "id"));
                        card.push(field(
                            kind,
                            &id,
                            self.fields
                                .get(&id)
                                .map_or_else(|| s(draft, name), String::as_str),
                        ));
                    }
                    card.push(row(vec![
                        button("Save material", format!("s:review-approve:{key}")).glyph("accept"),
                        button("Reject", format!("s:review-reject:{key}")),
                    ]));
                } else {
                    card.push(text("p", s(draft, "title")));
                    card.push(text("p", s(draft, "text")));
                }
                for source in arr(draft, "sources") {
                    if let Some(line) = arr(&self.transcript, "lines")
                        .iter()
                        .find(|l| &l["id"] == source)
                    {
                        card.push(text(
                            "small",
                            format!("{} · {} · {}", s(line, "time"), who(line), s(line, "text")),
                        ));
                    } else {
                        card.push(text("small", "Other session"));
                    }
                }
                parts.push(group("card", card));
            }
        }
        dialog("Campaign intelligence", parts)
    }

    pub(super) fn review_action(&mut self, cmd: &str, arg: &str) {
        if cmd == "reviews" {
            self.open_session("s:reviews");
            self.set("location", "workspace");
            for (key, _) in TAGS {
                self.set(key, "true");
            }
            self.session_get("s:reviews", "/intelligence");
            return;
        }
        if !self.session_current() {
            return;
        }
        if cmd == "review-refresh" {
            self.session_get("s:reviews", "/intelligence");
            return;
        }
        if self.sessions.reviews["version"] != self.transcript["version"] {
            return;
        }
        let mut path = format!("{}/intelligence", self.session_path());
        if cmd == "review-send" && self.modal == "s:review-confirm" {
            let Some(body) = self.sessions.changes.first() else {
                return;
            };
            if let Some(id) = body["review_id"].as_str() {
                path.push('/');
                path.push_str(id);
            }
            self.request("s:reviewed", "POST", &path, body["change"].clone());
            return;
        }
        let (summary, change) = if cmd == "review-start" {
            let question = self.get("question").trim();
            let tags = self.chosen_tags();
            let location = self.get("location");
            (
                format!(
                    "Send dialogue classified {} for processing via {location}?",
                    tags.join(", ")
                ),
                json!({"change":{"operation_id":self.sessions.operation,"tags":tags,"question":question,"location":location,"include_previous":!question.is_empty()&&self.get("earlier")=="true","version":self.sessions.revision}}),
            )
        } else {
            let Some(action) = cmd.strip_prefix("review-") else {
                return;
            };
            let (i, j) = arg.split_once('.').unwrap_or((arg, ""));
            let run = &self.sessions.reviews["runs"][i.parse::<usize>().unwrap_or(usize::MAX)];
            if !run["id"].is_string() {
                return;
            }
            let mut change = json!({"action":action});
            let summary = match action {
                "cancel" => "Cancel this job? The worker may have received its input already.",
                "delete" => "Delete this review?",
                "retry" => "Retry this job?",
                "approve" | "reject" => {
                    let Ok(index) = j.parse::<usize>() else {
                        return;
                    };
                    let draft = &run["drafts"][index];
                    if draft["decision"] != "pending" {
                        return;
                    }
                    change["index"] = json!(index);
                    if action == "approve" {
                        for key in ["title", "text"] {
                            let id = format!("{}-{index}-{key}", s(run, "id"));
                            let value = self
                                .fields
                                .get(&id)
                                .map_or_else(|| s(draft, key), String::as_str);
                            if value.trim().is_empty() {
                                self.notice = "Enter a title and text.".into();
                                return;
                            }
                            change[key] = json!(value);
                        }
                        "Save as unverified Knowledge for only me?"
                    } else {
                        "Reject this suggestion?"
                    }
                }
                _ => return,
            };
            (
                summary.to_owned(),
                json!({"review_id":run["id"],"change":change}),
            )
        };
        self.sessions.changes = vec![change];
        self.set("summary", summary);
        self.modal = "s:review-confirm".into();
    }
}
