//! Per-session intelligence requests and review decisions.
use super::*;
const SPONSORS: [(&str, &str); 3] = [("gm", "GM"), ("editor", "Editor"), ("owner", "Owner")];
impl App {
    fn may_sponsor(&self) -> bool {
        self.workspace["role"] == "owner" && self.sessions.reviews["managed"] == true
    }
    fn sponsor_checked(&self, role: &str) -> bool {
        self.fields.get(&format!("sponsor-{role}")).map_or_else(
            || {
                arr(&self.sessions.reviews, "sponsor_roles")
                    .iter()
                    .any(|v| v == role)
            },
            |v| v == "true",
        )
    }
    pub(super) fn chosen_tags(&self) -> Vec<&'static str> {
        TAGS.iter()
            .filter_map(|(key, _)| (self.get(key) == "true").then_some(*key))
            .collect()
    }
    pub(super) fn review_modal(&self) -> Node {
        if self.modal == "s:review-confirm" {
            return sheet(
                "Confirm review",
                vec![
                    text("p", self.get("summary")),
                    command("Confirm", "s:review-send").class("primary"),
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
            labelled(
                "Processing",
                select("location", self.get("location"), locations),
            ),
            labelled(
                "Question (optional)",
                field("search", "question", self.get("question")),
            ),
        ];
        if !self.get("question").trim().is_empty() {
            parts.push(indicator(
                "earlier",
                "Include matching dialogue from other sessions",
                self.get("earlier") == "true",
            ));
        }
        let expanded = self.get("filter-tags") == "true";
        parts.push(
            button(
                format!("Classifications · {} of {}", tags.len(), TAGS.len()),
                "s:review-filter",
            )
            .glyph(if expanded {
                quill_design::Glyph::ChevronDown.path()
            } else {
                quill_design::Glyph::ChevronRight.path()
            })
            .checked(expanded),
        );
        if expanded {
            parts.push(row(TAGS
                .iter()
                .map(|(key, title)| indicator(key, title, tags.contains(key)))
                .collect()));
        }
        let chosen = arr(&self.transcript, "lines")
            .iter()
            .filter(|line| {
                !foundry(line)
                    && !s(line, "text").trim().is_empty()
                    && tags.contains(&line["tag"].as_str().unwrap_or("unclassified"))
            })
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
            command("Refresh", "s:review-refresh").glyph("refresh"),
        ]));
        if self.may_sponsor() {
            let mut roles = vec![caption("strong", "Sponsor reviews")];
            for (role, name) in SPONSORS {
                roles.push(indicator(
                    &format!("sponsor-{role}"),
                    name,
                    self.sponsor_checked(role),
                ));
            }
            roles.push(command("Save", "s:review-sponsor"));
            parts.push(row(roles));
        }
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
                header.push(command("Cancel", format!("s:review-cancel:{i}")));
            } else {
                if run["status"] == "failed" {
                    header.push(command("Retry", format!("s:review-retry:{i}")));
                }
                header.push(command("Delete", format!("s:review-delete:{i}")).glyph("delete"));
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
                        command("Save material", format!("s:review-approve:{key}")).glyph("accept"),
                        command("Reject", format!("s:review-reject:{key}")),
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
                        card.push(caption("small", "Other session"));
                    }
                }
                parts.push(group("card", card));
            }
        }
        sheet("Campaign intelligence", parts)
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
        if cmd == "review-filter" && self.modal == "s:reviews" {
            self.set("filter-tags", self.get("filter-tags") != "true");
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
            if body["roles"].is_array() {
                if self.may_sponsor() {
                    self.request(
                        "s:reviewed",
                        "PUT",
                        &format!("{}/intelligence-sponsor", self.root()),
                        body.clone(),
                    );
                }
                return;
            }
            if let Some(id) = body["review_id"].as_str() {
                path.push('/');
                path.push_str(id);
            }
            self.request("s:reviewed", "POST", &path, body["change"].clone());
            return;
        }
        if self.modal != "s:reviews" {
            return;
        }
        let (summary, change) = if cmd == "review-sponsor" && self.may_sponsor() {
            let roles = SPONSORS
                .into_iter()
                .filter_map(|(role, _)| self.sponsor_checked(role).then_some(role))
                .collect::<Vec<_>>();
            (
                String::from("Change workspace funding and cancel queued sponsored reviews?"),
                json!({"roles":roles}),
            )
        } else if cmd == "review-start" {
            let question = self.get("question").trim();
            let tags = self.chosen_tags();
            let location = self.get("location");
            let scope = if !question.is_empty() && self.get("earlier") == "true" {
                "including matching dialogue from other sessions"
            } else {
                "from this session"
            };
            if tags.is_empty() {
                return;
            }
            (
                format!(
                    "Send dialogue classified {} {scope} for processing via {location}?",
                    tags.iter()
                        .map(|tag| classification(tag))
                        .collect::<Vec<_>>()
                        .join(", ")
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sponsorship_needs_workspace_ownership_at_confirmation() {
        let mut app = App {
            workspace: json!({"role":"owner"}),
            transcript: json!({"version":3}),
            ..App::default()
        };
        app.open_session("s:reviews");
        app.sessions.reviews = json!({"version":3,"managed":true,"sponsor_roles":["gm"]});
        app.set("sponsor-editor", true);
        app.review_action("review-sponsor", "");
        assert!(app.effects.is_empty());
        app.workspace["role"] = json!("gm");
        app.review_action("review-send", "");
        assert!(app.effects.is_empty());
        app.workspace["role"] = json!("owner");
        app.review_action("review-send", "");
        assert_eq!(app.effects[0]["body"], json!({"roles":["gm","editor"]}));
    }
}
