//! Per-session intelligence requests and review decisions.
use super::*;
use quill_intelligence::{ReviewSize, selected_dialogue, server_evidence};

fn run_usage(app: &App, run: &Value) -> Option<Node> {
    let mut usage = vec![];
    if let Some(bytes) = run["bytes"].as_u64() {
        usage.push(app.message_with("{} B input", &[&bytes]));
    }
    if let (Some(input), Some(output)) =
        (run["input_tokens"].as_u64(), run["output_tokens"].as_u64())
        && (input > 0 || output > 0)
    {
        usage.push(app.message_with("{} input tokens · {} output tokens", &[&input, &output]));
    }
    (!usage.is_empty()).then(|| text("small", usage.join(" · ")))
}

const SPONSORS: [(&str, &str); 2] = [("owner", "Owner"), ("editor", "Editor")];
impl App {
    pub(crate) fn review_readable(&self) -> bool {
        self.can_copy_session()
            && ((self.worker_access() && self.transcript["version"] == self.job_version())
                || (self.role() == "player"
                    && self.selected["access"]["edit"] != false
                    && self.selected["live"] != true
                    && self.selected["access"]["transcript"] != false))
    }
    pub(crate) fn review_interval(&self) -> u32 {
        if arr(&self.sessions.reviews, "runs")
            .iter()
            .any(|run| matches!(s(run, "status"), "running" | "queued"))
        {
            5_000
        } else {
            60_000
        }
    }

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
    pub(super) fn classification_choices(&self, action: &str) -> Node {
        group(
            "row classification-options",
            TAGS.iter()
                .map(|(key, title)| {
                    label(
                        title,
                        field("checkbox", key, "")
                            .checked(self.get(key) == "true")
                            .action(action),
                    )
                })
                .collect(),
        )
    }

    fn review_size(&self, tags: &[&str]) -> ReviewSize {
        ReviewSize::measure(
            selected_dialogue(arr(&self.transcript, "lines"), tags),
            self.get("question"),
        )
    }

    fn review_label(&self, size: ReviewSize) -> String {
        let label = if self.get("earlier") == "true" && !self.get("question").trim().is_empty() {
            "Selected lines · {} · at least {} B input"
        } else {
            "Selected lines · {} · {} B input"
        };
        self.message_with(label, &[&size.lines, &size.bytes])
    }

    fn review_sample(&self, tags: &[&str]) -> Node {
        let mut sample = vec![caption(
            "small",
            "First three matches. Each request numbers its own lines. Audio, notes and server IDs are excluded.",
        )];
        for (index, line) in selected_dialogue(arr(&self.transcript, "lines"), tags)
            .take(3)
            .enumerate()
        {
            let json = server_evidence(index + 1, line).to_string();
            let end = json.char_indices().nth(240).map(|(i, _)| i);
            sample.push(text(
                "p",
                end.map_or_else(|| json.clone(), |i| format!("{}…", &json[..i])),
            ));
        }
        group("card", sample)
    }

    fn review_issue(&self, size: ReviewSize) -> Option<&'static str> {
        if self.offline_waiting() {
            Some("Review your offline corrections before sending the server transcript.")
        } else if self.get("question").trim().len() > 4096 {
            Some("Shorten the question to 4096 bytes or fewer.")
        } else if size.too_large() {
            Some("Select fewer classifications or review a smaller range.")
        } else if size.lines == 0 {
            Some("Select a classification with spoken dialogue.")
        } else {
            None
        }
    }

    pub(super) fn review_modal(&self) -> Node {
        if !self.review_readable() || !self.session_current() {
            return sheet(
                "Campaign intelligence",
                vec![caption(
                    "p",
                    "Reopen the current transcript to check access and revision.",
                )],
            );
        }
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
        if self.role() == "player" {
            locations.clear();
            if history["sponsored"] != true {
                return sheet(
                    "Campaign intelligence",
                    vec![caption(
                        "p",
                        "Ask the workspace owner for a sponsored review budget.",
                    )],
                );
            }
        }
        if self.role() != "player" && history["managed"] == true {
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
        if !arr(history, "models").is_empty()
            && (history["managed"] == true || history["sponsored"] == true)
        {
            let mut options = vec![("".into(), "Any eligible worker".into())];
            options.extend(
                arr(history, "models")
                    .iter()
                    .filter_map(Value::as_str)
                    .map(|m| (m.into(), m.into())),
            );
            parts.push(labelled(
                "Managed model",
                select("managed-model", self.get("managed-model"), options),
            ));
        }
        if !self.get("question").trim().is_empty() {
            parts.push(indicator(
                "earlier",
                "Include matching dialogue from other sessions",
                self.get("earlier") == "true",
            ));
        }
        if !self.get("question").trim().is_empty() && self.get("earlier") == "true" {
            parts.push(caption("small","Search all permitted completed sessions by character, speaker and dialogue. Include earlier names in your question. Up to 96 matching lines from 24 other sessions may be sent."));
        }
        let expanded = self.get("filter-tags") == "true";
        parts.push(disclosure(
            format!("Classifications · {} of {}", tags.len(), TAGS.len()),
            "s:review-filter",
            expanded,
        ));
        if expanded {
            parts.push(self.classification_choices(""));
        }
        let size = self.review_size(&tags);
        let issue = self.review_issue(size);
        if let Some(issue) = issue {
            parts.push(caption("small", issue));
        } else {
            let expanded = self.get("preview-evidence") == "true";
            parts.push(disclosure(
                self.review_label(size),
                "s:review-preview",
                expanded,
            ));
            if expanded {
                parts.push(self.review_sample(&tags));
            }
            let remaining = match self.get("location") {
                "managed" => history["remaining_bytes"].as_u64(),
                "sponsored" => history["sponsored_remaining_bytes"].as_u64(),
                _ => None,
            };
            if remaining.is_some_and(|limit| size.bytes as u64 > limit) {
                parts.push(caption("small","This selection exceeds the last reported allowance. Refresh or narrow the selection."));
            }
        }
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
            .disabled(issue.is_some() || history["version"] != self.transcript["version"]),
            refresh_button("Refresh", "s:review-refresh"),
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
            let members = arr(history, "members");
            if !members.is_empty() {
                let mut options = vec![("".into(), "Select member".into())];
                for m in members {
                    let cap = |k| {
                        m.get(k)
                            .and_then(Value::as_i64)
                            .map_or_else(|| "inherit".into(), |n| format!("{n} B"))
                    };
                    options.push((
                        s(m, "id").into(),
                        format!(
                            "{} · workspace {} · campaign {}",
                            s(m, "name"),
                            cap("workspace"),
                            cap("campaign")
                        ),
                    ));
                }
                parts.push(group("card",vec![
                    caption("strong","Monthly allowance per member"),
                    labelled("Member",select("budget-person",self.get("budget-person"),options)),
                    labelled("Scope",select("budget-scope",self.get("budget-scope"),vec![("".into(),"This campaign".into()),("workspace".into(),"Entire workspace".into())])),
                    labelled("Source bytes per UTC month",field("textinput","member-cap",self.get("member-cap"))),
                    caption("small","A campaign limit overrides the workspace default. Enter 0 to block sponsorship. Your monthly plan remains the overall limit."),
                    command("Set allowance","s:review-budget")
                ]));
            }
        }
        for (i, run) in arr(history, "runs").iter().enumerate() {
            let mut header = vec![text(
                "strong",
                format!(
                    "{} · {} · {}",
                    if s(run, "question").trim().is_empty() {
                        self.message("Review session")
                    } else {
                        s(run, "question")
                    },
                    s(run, "status"),
                    self.message_with("{}/{} requests", &[&run["completed"], &run["total"]])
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
            header.extend(run_usage(self, run));
            parts.push(row(header));
            for (index, draft) in arr(run, "drafts").iter().enumerate() {
                let key = format!("{i}.{index}");
                let mut card = vec![text(
                    "strong",
                    format!(
                        "{} · {} · {}",
                        s(draft, "category"),
                        s(draft, "status"),
                        if draft["decision"] == "reconcile" {
                            "pending"
                        } else {
                            s(draft, "decision")
                        }
                    ),
                )];
                if matches!(s(draft, "decision"), "pending" | "reconcile") {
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
                if draft["decision"] == "pending"
                    && run["version"] == self.transcript["version"]
                    && self.can_edit_session()
                    && matches!(s(draft, "category"), "Highlight" | "Correction")
                {
                    card.push(
                        command(
                            if draft["category"] == "Highlight" {
                                "Review highlight"
                            } else {
                                "Review transcript edit"
                            },
                            format!("s:review-stage:{key}"),
                        )
                        .glyph("edit"),
                    );
                }
                for (k, source) in arr(draft, "sources").iter().enumerate() {
                    if let Some(line) = arr(&self.transcript, "lines")
                        .iter()
                        .find(|l| &l["id"] == source)
                    {
                        card.push(text(
                            "small",
                            format!("{} · {} · {}", s(line, "time"), who(line), s(line, "text")),
                        ));
                    } else {
                        if let Some(excerpt) = source
                            .as_str()
                            .and_then(|id| run["prior_excerpts"][id].as_str())
                        {
                            card.push(text("small", excerpt));
                        }
                        if let Some(session) = self.citation_session(run, source) {
                            card.push(
                                button(
                                    format!("Open source · {}", s(session, "name")),
                                    format!("s:review-source:{key}.{k}"),
                                )
                                .glyph("next"),
                            );
                        } else {
                            card.push(caption("small", "Other session"));
                        }
                    }
                }
                parts.push(group("card", card));
            }
        }
        sheet("Campaign intelligence", parts)
    }

    fn citation_session(&self, run: &Value, source: &Value) -> Option<&Value> {
        let id = run["source_sessions"].get(source.as_str()?)?.as_str()?;
        let key = format!("{}/{}", s(&self.selected, "campaign_id"), id);
        self.search_scope().find(|v| {
            v["id"] == key && v["access"]["copy"] != false && run["anchors"][id].is_number()
        })
    }

    fn review_evidence(&mut self, cmd: &str, arg: &str) {
        if self.modal != "s:reviews"
            || !self.can_copy_session()
            || self.selected["access"]["transcript"] == false
        {
            return;
        }
        let mut parts = arg
            .split('.')
            .map(|v| v.parse::<usize>().unwrap_or(usize::MAX));
        let (Some(i), Some(j)) = (parts.next(), parts.next()) else {
            return;
        };
        let run = &self.sessions.reviews["runs"][i];
        if run["status"] != "completed" || run["version"] != self.transcript["version"] {
            return;
        }
        let draft = &run["drafts"][j];
        if cmd == "review-source" {
            let Some(k) = parts.next() else { return };
            let source = &draft["sources"][k];
            if let Some(session) = self.citation_session(run, source).cloned() {
                let target = source.as_str().unwrap_or_default().to_owned();
                self.close();
                self.select_session(session);
                self.go("Transcript");
                self.sessions.jump = target;
            }
            return;
        }
        if !self.can_edit_session()
            || draft["decision"] != "pending"
            || arr(draft, "sources").len() != 1
        {
            return;
        }
        let Some((index, line)) = arr(&self.transcript, "lines")
            .iter()
            .enumerate()
            .find(|(_, l)| l["id"] == draft["sources"][0] && !foundry(l))
        else {
            return;
        };
        let draft = draft.clone();
        match s(&draft, "category") {
            "Highlight"
                if !s(&draft, "text").is_empty()
                    && s(line, "text").contains(s(&draft, "text"))
                    && matches!(draft["colour"].as_u64(), Some(1..=10)) =>
            {
                self.sessions_action(&format!("s:highlight:{index}"), "");
                self.set("text", s(&draft, "text"));
                self.set("colour", draft["colour"].to_string());
            }
            "Correction" => {
                let missing = s(line, "actor").trim().is_empty();
                self.sessions_action(&format!("s:edit:{index}"), "");
                if TAGS.iter().any(|(tag, _)| draft["tag"] == *tag) {
                    self.set("tag", s(&draft, "tag"));
                }
                if missing && self.get("tag") == "ic" && !s(&draft, "actor").trim().is_empty() {
                    self.set("actor", s(&draft, "actor"));
                }
            }
            _ => {}
        }
    }

    pub(super) fn review_action(&mut self, cmd: &str, arg: &str) {
        if cmd == "reviews" {
            self.open_session("s:reviews");
            self.set(
                "location",
                if self.role() == "player" {
                    "sponsored"
                } else {
                    "workspace"
                },
            );
            for (key, _) in TAGS {
                self.set(key, "true");
            }
            self.session_get("s:reviews", "/intelligence");
            return;
        }
        if !self.session_current() {
            return;
        }
        if cmd == "review-preview" && self.modal == "s:reviews" && self.review_readable() {
            self.set("preview-evidence", self.get("preview-evidence") != "true");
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
        if matches!(cmd, "review-stage" | "review-source") {
            self.review_evidence(cmd, arg);
            return;
        }
        let mut path = format!("{}/intelligence", self.session_path());
        if cmd == "review-send" && self.modal == "s:review-confirm" {
            let Some(body) = self.sessions.changes.first() else {
                return;
            };
            if body["recipient"].is_string() && self.may_sponsor() {
                self.request(
                    "s:reviewed",
                    "PUT",
                    &format!("{}/review-budget", self.root()),
                    body.clone(),
                );
                return;
            }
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
            if body["change"]["operation_id"].is_string()
                && (!self.review_readable() || self.offline_waiting())
            {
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
        let (summary, change) = if cmd == "review-budget" && self.may_sponsor() {
            let Some(person) = arr(&self.sessions.reviews, "members")
                .iter()
                .find(|m| m["id"] == self.get("budget-person"))
            else {
                self.notice = "Choose a member.".into();
                return;
            };
            let Ok(limit) = self.get("member-cap").trim().parse::<u64>() else {
                self.notice = "Enter a non-negative number of bytes.".into();
                return;
            };
            let workspace = self.get("budget-scope") == "workspace";
            let label = if workspace {
                "this workspace"
            } else {
                s(&self.selected, "campaign")
            };
            (
                format!(
                    "Set {}’s limit to {limit} bytes per month for {label}? This cancels their pending sponsored reviews in that scope.",
                    s(person, "name")
                ),
                json!({"recipient":person["id"],"campaign":(!workspace).then_some(&self.selected["campaign_id"]),"monthly_bytes":limit}),
            )
        } else if cmd == "review-sponsor" && self.may_sponsor() {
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
            let size = self.review_size(&tags);
            if !self.review_readable() || self.review_issue(size).is_some() {
                return;
            }
            (
                format!(
                    "{}. Send dialogue classified {} {scope} for processing via {location}?",
                    self.review_label(size),
                    tags.iter()
                        .map(|tag| classification(tag))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                json!({"change":{"model":(location!="workspace" && !self.get("managed-model").is_empty()).then(||self.get("managed-model")),"operation_id":self.sessions.operation,"tags":tags,"question":question,"location":location,"include_previous":!question.is_empty()&&self.get("earlier")=="true","version":self.sessions.revision}}),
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
                    if !matches!(s(draft, "decision"), "pending" | "reconcile") {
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
                        if draft["decision"] == "reconcile" {
                            "Save private Knowledge with linked evidence for additional sessions?"
                        } else {
                            "Save as unverified Knowledge for only me?"
                        }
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
    fn preview_charges_only_selected_utf8_dialogue_and_stops_on_revocation() {
        let mut app = App {
            workspace: json!({"role":"editor"}),
            selected: json!({"id":"a/b","campaign_id":"a","revision":3,"access":{"copy":true,"edit":true}}),
            tab: "Transcript".into(),
            transcript: json!({"version":3,"lines":[
                {"id":"private-key","tag":"ic","speaker":"Sam","text":"Été","notes":["private"]},
                {"source":"Foundry","tag":"ic","text":"discard"},
                {"tag":"ooc","text":"discard"}
            ]}),
            ..App::default()
        };
        app.sessions.reviews = json!({"version":3,"managed":true,"remaining_bytes":1});
        app.open_session("s:reviews");
        app.set("ic", true);
        app.set("location", "managed");
        app.set("question", " why? ");
        app.set("earlier", true);
        assert_eq!(app.review_size(&["ic"]).bytes, 9);
        app.review_action("review-preview", "");
        let rendered = format!("{:?}", app.review_modal());
        assert!(rendered.contains("Été") && rendered.contains("at least 9 B input"));
        assert!(!rendered.contains("private") && !rendered.contains("discard"));
        assert!(rendered.contains("exceeds the last reported allowance"));
        assert!(app.effects.is_empty());
        app.review_action("review-start", "");
        assert_eq!(app.modal, "s:review-confirm");
        assert!(app.get("summary").contains("at least 9 B input"));
        app.selected["access"]["copy"] = json!(false);
        assert!(!format!("{:?}", app.review_modal()).contains("9 B input"));
        app.review_action("review-send", "");
        assert!(app.effects.is_empty());
    }

    #[test]
    fn earlier_session_evidence_is_reviewable_without_staging_transcript_edits() {
        let mut app = App {
            workspace: json!({"role":"editor"}),
            selected: json!({"id":"a/b","campaign_id":"a","revision":3,"access":{"copy":true,"edit":true}}),
            tab: "Transcript".into(),
            transcript: json!({"version":3,"lines":[]}),
            ..App::default()
        };
        app.sessions.reviews = json!({"version":3,"runs":[{"id":"r","version":3,"status":"completed",
            "prior_excerpts":{"prior-line":"The ship sailed"},"drafts":[
            {"title":"Account","category":"Session","decision":"reconcile","sources":["prior-line"],"text":"Departure"}]}]});
        app.open_session("s:reviews");
        assert!(format!("{:?}", app.review_modal()).contains("The ship sailed"));
        app.review_action("review-stage", "0.0");
        assert_eq!(app.modal, "s:reviews");
        app.review_action("review-approve", "0.0");
        assert!(app.get("summary").contains("linked evidence"));
        assert!(app.effects.is_empty());
    }

    #[test]
    fn sponsorship_needs_workspace_ownership_at_confirmation() {
        let mut app = App {
            workspace: json!({"role":"owner"}),
            transcript: json!({"version":3}),
            ..App::default()
        };
        app.open_session("s:reviews");
        app.sessions.reviews = json!({"version":3,"managed":true,"sponsor_roles":["owner"]});
        app.set("sponsor-editor", true);
        app.review_action("review-sponsor", "");
        assert!(app.effects.is_empty());
        app.workspace["role"] = json!("editor");
        app.review_action("review-send", "");
        assert!(app.effects.is_empty());
        app.workspace["role"] = json!("owner");
        app.review_action("review-send", "");
        assert_eq!(app.effects[0]["body"], json!({"roles":["owner","editor"]}));
    }

    #[test]
    fn review_stages_combined_edits_without_overwriting_text_or_publishing() {
        let mut app = App {
            workspace: json!({"role":"editor"}),
            selected: json!({"id":"a/b","campaign_id":"a","access":{"copy":true,"edit":true}}),
            tab: "Transcript".into(),
            transcript: json!({"version":3,"lines":[{"id":"line","tag":"ooc","speaker":"Sam","text":"The bell rang"}]}),
            ..App::default()
        };
        app.sessions.reviews = json!({"version":3,"runs":[{"version":3,"status":"completed","drafts":[
          {"category":"Correction","decision":"pending","sources":["line"],"tag":"ic","actor":"Raven","text":"Reason"},
          {"category":"Highlight","decision":"pending","sources":["line"],"colour":4,"text":"bell"}
        ]}]});
        app.open_session("s:reviews");
        app.review_action("review-stage", "0.0");
        assert_eq!(app.modal, "s:edit");
        assert_eq!(
            (app.get("actor"), app.get("tag"), app.get("text")),
            ("Raven", "ic", "The bell rang")
        );
        app.open_session("s:reviews");
        app.review_action("review-stage", "0.1");
        assert_eq!(app.modal, "s:highlight");
        assert_eq!((app.get("colour"), app.get("text")), ("4", "bell"));
        app.open_session("s:reviews");
        app.transcript["version"] = json!(4);
        app.review_action("review-stage", "0.0");
        assert_eq!(app.modal, "s:reviews");
        assert!(app.effects.is_empty());
    }
}
