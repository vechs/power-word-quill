//! Planning only projects authorised entries. The editor owns writes and conflict handling.
use super::*;
mod alerts;
use crate::view::named_tool;
use quill_design::{planning, tools::Tool};
use quill_intelligence::review::{Evidence, review};

#[derive(Default)]
pub(crate) struct Desk {
    alerts: alerts::State,
    panel: &'static str,
    reviewing: bool,
    statistics: Value,
    scope: Vec<Value>,
    ticket: String,
    selected: String,
    approved: Vec<(String, u64)>,
}
fn plan(m: &Value) -> bool {
    m["kind"] == "note"
        && arr(m, "tags")
            .iter()
            .any(|v| v.as_str().is_some_and(|t| t.eq_ignore_ascii_case("prep")))
}
fn evidence(m: &Value) -> bool {
    m["kind"] == "knowledge" && m["local"] != true && m["id"].is_string()
}
fn asset(m: &Value) -> bool {
    m["has_image"] == true || !s(m, "cover").is_empty() || !arr(m, "images").is_empty()
}
fn key(m: &Value) -> (String, u64) {
    (s(m, "id").into(), m["version"].as_u64().unwrap_or_default())
}

impl Desk {
    pub(crate) fn refresh_evidence(&mut self, items: &[Value]) {
        self.approved.retain(|(id, revision)| {
            items.iter().any(|item| {
                evidence(item) && item["id"] == *id && item["version"].as_u64() == Some(*revision)
            })
        });
        self.reviewing &= !self.approved.is_empty();
    }
}

impl App {
    fn preparation_gm(&self) -> bool {
        let id = s(&self.selected, "campaign_id");
        // Most membership grants are inherited. The server only lists exceptions
        // in campaign_roles, including narrower roles for people who rejoined.
        !id.is_empty()
            && self.role() == "owner"
            && !arr(&self.workspace, "departed_campaigns")
                .iter()
                .any(|c| c == id)
            && (self.workspace["campaign_id"].is_null()
                || self.workspace["campaign_id"] == id
                || self.catalog["campaign_roles"][id].is_string()
                || self.workspace["campaign_roles"][id].is_string())
    }

    fn desk_note(&mut self, title: &'static str, tag: &str, body: &str) {
        self.new_note("", body);
        if self.modal != "n:edit" {
            return;
        }
        self.set("n:title", title);
        self.set("n:kind", "note");
        self.set("n:tags", tag);
        self.set("n:audience-chosen", true);
        self.set("n:inherit", false);
        self.set("n:visibility", "private");
    }
    pub(crate) fn new_plan(&mut self) {
        self.desk_note("Next session", "prep", planning::TEMPLATE);
    }

    fn reviewed_recap(&self) -> Option<(Vec<&Value>, quill_intelligence::review::Report)> {
        let approved = &self.knowledge.desk.approved;
        let docs: Vec<_> = self
            .items
            .iter()
            .filter(|m| evidence(m) && approved.contains(&key(m)))
            .collect();
        if docs.len() != approved.len() || docs.is_empty() || docs.len() > planning::RECAP_LIMIT {
            return None;
        }
        let entries: Vec<_> = docs
            .iter()
            .map(|m| Evidence {
                id: s(m, "id"),
                title: s(m, "title"),
                text: s(m, "text"),
                category: category(m),
                status: s(m, "status"),
                aliases: &[],
            })
            .collect();
        let report = review(&entries);
        Some((docs, report))
    }

    fn draft_recap(&mut self) {
        let Some((docs, report)) = self.reviewed_recap() else {
            return;
        };
        let mut body = String::new();
        let mut refs = Vec::new();
        for i in report.recap {
            let m = docs[i];
            body.push_str(&planning::account(
                s(m, "title"),
                super::board::status(m).label_key(),
                s(m, "text"),
            ));
            refs.push(s(m, "id").to_owned());
        }
        if !refs.is_empty() {
            self.desk_note("Campaign recap", "recap", &body);
            for id in refs {
                self.set(&format!("n:related:{id}"), true);
            }
        }
    }
    pub(crate) fn statistics_reply(&mut self, tag: &str, data: Value) {
        if self.knowledge.desk.ticket != tag || tag.is_empty() {
            return;
        }
        self.knowledge.desk.ticket.clear();
        if self.tab == "Prepare"
            && !self.campaign_paused()
            && self.knowledge.desk.panel == "stats"
            && self.knowledge.desk.scope == self.search_signature()
            && data["sessions"].is_u64()
            && data["speakers"].is_array()
            && data["actors"].is_array()
        {
            self.knowledge.desk.statistics = data;
        }
    }

    pub(super) fn desk_action(&mut self, op: &str) {
        if self.tab != "Prepare" || self.campaign_paused() || !self.modal.is_empty() {
            return;
        }
        let write =
            (self.demo || self.preparation_gm()) && self.selected["access"]["copy"] != false;
        if let Some(action) = op.strip_prefix("alerts:") {
            self.announcement_action(action);
            return;
        }
        self.knowledge.desk.alerts = Default::default();
        self.knowledge.desk.statistics = Value::Null;
        self.knowledge.desk.ticket.clear();
        match op {
            "campaign-stats" if !self.demo && self.knowledge.desk.panel == "stats" => {
                let scope = self.search_signature();
                if scope.is_empty() {
                    return;
                }
                let path = format!(
                    "{}/campaigns/{}/statistics",
                    self.root(),
                    s(&self.selected, "campaign_id")
                );
                let ticket = format!("k:statistics:{}", self.uid());
                self.knowledge.desk.scope = scope;
                self.knowledge.desk.ticket = ticket.clone();
                self.request(&ticket, "GET", &path, Value::Null);
            }
            "plan" => self.knowledge.desk.panel = "plan",
            "recap" => self.knowledge.desk.panel = "recap",
            "assets" => self.knowledge.desk.panel = "assets",
            "stats" => self.knowledge.desk.panel = "stats",
            "new" if write => self.new_plan(),
            "review" if write && self.knowledge.desk.panel == "recap" => {
                self.knowledge.desk.reviewing = !self.knowledge.desk.reviewing
            }
            "draft" if write => self.draft_recap(),
            _ if op.starts_with("calendar:") && self.selected["access"]["copy"] != false => {
                let Some(now) = self.now.parse().ok() else {
                    return;
                };
                let event = self
                    .entries()
                    .find(|m| plan(m) && m["id"] == op[9..])
                    .and_then(|m| planning::calendar_event(s(m, "text"), now, &self.uid()));
                if let Some(text) = event {
                    self.effect(json!({"kind":"download","name":"PWQ-session.ics","text":text}));
                }
            }
            _ if op.starts_with("template:") && write => {
                let body = self
                    .entries()
                    .find(|m| plan(m) && self.owned_note(m) && m["id"] == op[9..])
                    .map(|m| planning::from_plan(s(m, "text")));
                if let Some(body) = body {
                    self.desk_note("Next session", "prep", &body);
                }
            }
            _ if op.starts_with("pick:") && write => {
                if let Some(m) = self
                    .items
                    .iter()
                    .find(|m| evidence(m) && m["id"] == op[5..])
                {
                    let k = key(m);
                    let list = &mut self.knowledge.desk.approved;
                    let checked = list.contains(&k);
                    list.retain(|v| v.0 != k.0);
                    if !checked && list.len() < planning::RECAP_LIMIT {
                        list.push(k)
                    }
                    if list.is_empty() {
                        self.knowledge.desk.reviewing = false;
                    }
                }
            }
            _ if op.starts_with("select:") => self.knowledge.desk.selected = op[7..].into(),
            _ if op.starts_with("toggle:") && write => {
                let Some((index, id)) = op[7..].split_once(':') else {
                    return;
                };
                let Some(index) = index.parse().ok() else {
                    return;
                };
                let updated = self
                    .entries()
                    .find(|m| plan(m) && self.owned_note(m) && m["id"] == id)
                    .and_then(|m| planning::toggle(s(m, "text"), index));
                if let Some(body) = updated {
                    self.notebook_action(&format!("n:edit:{id}"), "");
                    if self.modal == "n:edit" {
                        self.set("n:text", body);
                    }
                }
            }
            _ => {}
        }
    }
    pub(super) fn desk_view(&self) -> Node {
        let d = &self.knowledge.desk;
        let q = self.get("k:query").to_lowercase();
        let write =
            (self.demo || self.preparation_gm()) && self.selected["access"]["copy"] != false;
        let entries: Vec<_> = self
            .entries()
            .filter(|m| {
                q.is_empty()
                    || s(m, "title").to_lowercase().contains(&q)
                    || arr(m, "tags")
                        .iter()
                        .any(|v| v.as_str().is_some_and(|t| t.to_lowercase().contains(&q)))
            })
            .collect();
        let mut plans: Vec<_> = entries.iter().copied().filter(|m| plan(m)).collect();
        if let Ok(now) = self.now.parse::<jiff::Timestamp>() {
            plans.sort_by_cached_key(|m| planning::schedule_order(s(m, "text"), now.as_second()));
        }
        let assets: Vec<_> = entries.iter().copied().filter(|m| asset(m)).collect();
        let mut panels = vec![
            caption("h2", "Prepare"),
            command("Session plan", "k:desk:plan")
                .checked(!matches!(d.panel, "recap" | "assets" | "stats" | "alerts")),
            command("Campaign recap", "k:desk:recap").checked(d.panel == "recap"),
            command("Assets", "k:desk:assets").checked(d.panel == "assets"),
            command("Statistics", "k:desk:stats").checked(d.panel == "stats"),
        ];
        if self.announcements_available() {
            panels
                .push(command("Announcements", "k:desk:alerts:load").checked(d.panel == "alerts"));
        }
        let mut main = vec![row(panels)];
        let mut aside = vec![caption("h2", "Knowledge")];
        let tasks: Vec<_> = plans
            .iter()
            .flat_map(|m| planning::tasks(s(m, "text")))
            .collect();
        for (label, roster) in [("Objectives", false), ("Attendance", true)] {
            let count = tasks.iter().filter(|t| t.attendance == roster);
            let total = count.clone().count();
            let n = count.filter(|t| t.checked).count();
            aside.push(row(vec![
                caption("span", label),
                text("strong", format!("{n} / {total}")),
            ]));
        }
        aside.push(row(vec![
            caption("span", "Assets"),
            text("strong", assets.len().to_string()),
        ]));
        aside.push(row(vec![
            caption("span", "Confirmed"),
            text(
                "strong",
                entries
                    .iter()
                    .filter(|m| evidence(m) && m["status"] == "confirmed")
                    .count()
                    .to_string(),
            ),
        ]));
        if d.panel == "alerts" && self.announcements_available() {
            self.announcement_view(&mut main);
        } else if d.panel == "recap" {
            main.push(caption(
                "p",
                "Choose evidence for a private draft. Review it before sharing.",
            ));
            let mut actions = vec![caption("h3", "Campaign recap")];
            if write {
                actions.push(text(
                    "span",
                    format!("{} / {}", d.approved.len(), planning::RECAP_LIMIT),
                ));
                if !d.approved.is_empty() {
                    actions.push(
                        command("Review evidence", "k:desk:review")
                            .glyph(quill_design::Glyph::Eye.path())
                            .checked(d.reviewing),
                    );
                }
                actions
                    .push(command("Create draft", "k:desk:draft").disabled(d.approved.is_empty()));
            }
            if self.compact {
                main.push(row(actions));
            } else {
                aside.extend(actions);
            }
            if write
                && d.reviewing
                && let Some((docs, report)) = self.reviewed_recap()
            {
                for (i, m) in docs.iter().enumerate() {
                    let status = planning::recap_status(i, &report.recap, &report.unresolved);
                    main.push(group(
                        "card",
                        vec![
                            row(vec![
                                button(s(m, "title"), format!("k:desk:pick:{}", s(m, "id")))
                                    .checked(true),
                                caption("span", super::board::status(m).label_key()),
                            ]),
                            caption("small", status),
                            text("p", planning::account_excerpt(s(m, "text"))),
                        ],
                    ));
                }
            } else {
                for m in entries.iter().filter(|m| evidence(m)) {
                    let id = s(m, "id");
                    let check = d.approved.contains(&key(m));
                    let title = if write {
                        button(s(m, "title"), format!("k:desk:pick:{id}"))
                            .checked(check)
                            .disabled(!check && d.approved.len() >= planning::RECAP_LIMIT)
                    } else {
                        text("strong", s(m, "title"))
                    };
                    main.push(group(
                        "card",
                        vec![
                            row(vec![
                                title,
                                caption("span", super::board::status(m).label_key()),
                            ]),
                            text("p", excerpt(m)),
                        ],
                    ));
                }
            }
        } else if d.panel == "stats" {
            let totals = &d.statistics;
            let scope = self.search_signature();
            let aggregate = totals.is_object() && d.scope == scope;
            let loading = !d.ticket.is_empty() && d.scope == scope;
            if !self.demo && !scope.is_empty() {
                main.push(row(vec![
                    command("Current session", "k:desk:stats").checked(!aggregate && !loading),
                    command("Campaign", "k:desk:campaign-stats")
                        .checked(aggregate || loading)
                        .disabled(loading),
                ]));
            }
            if loading {
                main.push(caption("p", "Loading…"));
            } else if aggregate {
                main.push(row(vec![
                    caption("strong", "Sessions with dialogue"),
                    text("strong", totals["sessions"].to_string()),
                    refresh_button("Refresh", "k:desk:campaign-stats"),
                ]));
                main.push(caption(
                    "small",
                    "Up to 100 speakers and actors from sessions you can read.",
                ));
                let mut people = vec![caption("h3", "Speaking time · lines")];
                for person in arr(totals, "speakers") {
                    let details = planning::speech_summary(
                        person["duration_ms"].as_u64().unwrap_or_default(),
                        person["lines"].as_u64().unwrap_or_default(),
                    );
                    people.push(row(vec![
                        text("span", s(person, "name")),
                        text("strong", details),
                    ]));
                }
                main.push(group("card plan-totals", people));
                let mut cast = vec![caption("h3", "Actors · sessions")];
                for item in arr(totals, "actors") {
                    cast.push(row(vec![
                        text("span", s(item, "name")),
                        text("strong", item["sessions"].to_string()),
                    ]));
                }
                main.push(group("card plan-totals", cast));
            } else {
                let mut stats = planning::Statistics::default();
                for line in arr(&self.transcript, "lines")
                    .iter()
                    .filter(|l| l["source"] != "Foundry" && l["foundry"].is_null())
                {
                    stats.record(
                        s(&self.selected, "id"),
                        s(line, "speaker"),
                        s(line, "actor"),
                        line["duration_ms"].as_u64(),
                    );
                }
                if self.demo {
                    main.push(caption("p", "Current session"));
                }
                let mut speakers = vec![caption("h3", "Speaking time · lines")];
                for (name, info) in stats.speakers() {
                    speakers.push(row(vec![text("span", name), text("strong", info)]));
                }
                main.push(group("card plan-totals", speakers));
                let mut actors = vec![caption("h3", "Actors · sessions")];
                for (name, n) in stats.actors() {
                    actors.push(row(vec![text("span", name), text("strong", n.to_string())]));
                }
                main.push(group("card plan-totals", actors));
            }
        } else if d.panel == "assets" {
            let visible = self.items.iter().map(|m| s(m, "id")).collect();
            for m in assets {
                main.push(self.knowledge_card(m, &visible, false));
            }
        } else {
            if !plans.is_empty() || !q.is_empty() {
                aside.push(caption("h3", "Session plan"));
                if write {
                    aside.push(tool_command(Tool::NextSession, "k:desk:new"));
                }
            }
            if let Some(m) = plans
                .iter()
                .find(|m| m["id"] == d.selected)
                .or_else(|| plans.first())
            {
                let id = s(m, "id");
                for p in &plans {
                    aside.push(
                        button(s(p, "title"), format!("k:desk:select:{}", s(p, "id")))
                            .checked(p["id"] == id),
                    );
                }
                let edit = write && self.owned_note(m);
                let open = if edit {
                    named_tool(Tool::Edit, format!("n:edit:{id}"))
                } else {
                    tool_command(quill_design::tools::Tool::ReadEntry, format!("read:{id}"))
                };
                let mut heading = vec![text("h2", s(m, "title"))];
                if edit {
                    heading.push(named_tool(
                        Tool::UseTemplate,
                        format!("k:desk:template:{id}"),
                    ));
                }
                if self.selected["access"]["copy"] != false
                    && planning::reminder(s(m, "text")).is_some()
                    && self.now.parse::<jiff::Timestamp>().is_ok()
                {
                    heading.push(named_tool(
                        Tool::AddToCalendar,
                        format!("k:desk:calendar:{id}"),
                    ));
                }
                heading.push(open);
                main.push(group("actions plan-heading", heading));
                let body = s(m, "text");
                if let Some((when, _)) = planning::schedule(body) {
                    main.push(text("strong", when));
                }
                let rows = planning::tasks(body);
                if edit {
                    main.push(
                        text(
                            "small",
                            planning::readiness(body, &rows, |key| self.message(key)),
                        )
                        .class("plan-readiness"),
                    );
                }
                for (label, roster) in [("Objectives", false), ("Attendance", true)] {
                    let mut group_rows = vec![
                        row(vec![
                            caption("h3", label),
                            text("strong", planning::progress(&rows, roster)),
                        ])
                        .class("row plan-progress"),
                    ];
                    for (i, t) in rows
                        .iter()
                        .enumerate()
                        .filter(|(_, t)| t.attendance == roster)
                    {
                        group_rows.push(
                            button(
                                format!("{}   {}", if t.checked { "✓" } else { "□" }, t.label),
                                format!("k:desk:toggle:{i}:{id}"),
                            )
                            .checked(t.checked)
                            .disabled(!edit),
                        );
                    }
                    main.push(group("card", group_rows));
                }
            } else if !q.is_empty() {
                main.push(self.empty_knowledge(true));
            } else if write {
                main.push(group(
                    "card",
                    vec![
                        caption("h3", "Session plan"),
                        caption("p", "Start a private plan with objectives and attendance."),
                        tool_command(Tool::NextSession, "k:desk:new"),
                    ],
                ));
            } else {
                main.push(group(
                    "card",
                    vec![
                        caption("h3", "Session plan"),
                        caption(
                            "p",
                            "No shared session plan yet. Ask your GM to share one with you.",
                        ),
                    ],
                ));
            }
        }
        group(
            "prep-desk",
            vec![group("prep-main", main), group("prep-summary", aside)],
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readiness_tracks_only_the_selected_editable_plan() {
        let mut app = App {
            tab: "Prepare".into(),
            logged_in: true,
            workspace: json!({"role":"owner","user_id":"gm"}),
            selected: json!({"campaign_id":"coast"}),
            items: vec![
                json!({"id":"a","author":"gm","kind":"note","tags":["prep"],"text":planning::TEMPLATE}),
                json!({"id":"b","author":"gm","kind":"note","tags":["prep"],"text":"## Opening scene\nSecret"}),
            ],
            ..Default::default()
        };
        let readiness = |app: &App| {
            app.desk_view()
                .children
                .into_iter()
                .flat_map(|node| node.children)
                .find(|node| node.has("plan-readiness"))
                .map(|node| node.text)
        };
        app.knowledge.desk.selected = "a".into();
        assert_eq!(
            readiness(&app).as_deref(),
            Some("Set a session time · Add participants · Add an opening scene")
        );
        app.knowledge.desk.selected = "b".into();
        assert_eq!(
            readiness(&app).as_deref(),
            Some("Set a session time · Add objectives · Add participants")
        );
        app.selected["access"]["copy"] = json!(false);
        assert!(readiness(&app).is_none());
        app.items.clear();
        assert!(readiness(&app).is_none());
    }

    #[test]
    fn campaign_totals_expire_when_a_session_is_revoked() {
        let mut app = App {
            tab: "Prepare".into(),
            logged_in: true,
            selected: json!({"campaign_id":"coast"}),
            catalog: json!({"sessions":[{"campaign_id":"coast","id":"a","revision":1}]}),
            ..Default::default()
        };
        app.desk_action("stats");
        app.desk_action("campaign-stats");
        let tag = app.knowledge.desk.ticket.clone();
        assert!(!tag.is_empty());
        let data = json!({"sessions":1,"speakers":[{"name":"River","duration_ms":1200,"lines":1}],"actors":[]});
        app.statistics_reply("unrelated", data.clone());
        assert_eq!(app.knowledge.desk.ticket, tag);
        app.statistics_reply(&tag, Value::Null);
        assert!(app.knowledge.desk.ticket.is_empty());
        app.desk_action("campaign-stats");
        let tag = app.knowledge.desk.ticket.clone();
        app.statistics_reply(&tag, data.clone());
        assert_eq!(app.knowledge.desk.statistics, data);
        app.desk_action("campaign-stats");
        let tag = app.knowledge.desk.ticket.clone();
        app.catalog["sessions"] = json!([]);
        app.statistics_reply(&tag, data);
        assert!(app.knowledge.desk.statistics.is_null());
    }

    #[test]
    fn calendar_rechecks_copy_and_never_exports_the_body() {
        let mut app = App {
            tab: "Prepare".into(),
            now: "2027-01-01T01:02:03Z".into(),
            selected: json!({"access":{"copy":false}}),
            items: vec![
                json!({"id":"private-item","kind":"note","tags":["prep"],"text":"When: 2027-02-01 12:00 +00:00\nGM clue"}),
            ],
            ..Default::default()
        };
        app.desk_action("calendar:private-item");
        assert!(app.effects.is_empty());
        app.selected["access"]["copy"] = json!(true);
        app.desk_action("calendar:private-item");
        let event = app.effects.pop().expect("one local download");
        assert_eq!(event["name"], "PWQ-session.ics");
        assert!(!event.to_string().contains("private-item"));
        assert!(!event.to_string().contains("GM clue"));
        app.items.clear();
        app.desk_action("calendar:private-item");
        assert!(app.effects.is_empty());
    }

    #[test]
    fn only_current_campaign_gms_prepare_server_drafts() {
        let mut app = App {
            tab: "Prepare".into(),
            logged_in: true,
            workspace: json!({"role":"owner"}),
            selected: json!({"campaign_id":"coast"}),
            items: vec![json!({"id":"bell","kind":"knowledge","version":1})],
            ..Default::default()
        };
        assert!(app.preparation_gm());
        app.catalog = json!({"campaign_roles":{"coast":"reader"}});
        app.desk_action("pick:bell");
        assert!(app.knowledge.desk.approved.is_empty());
        app.workspace["departed_campaigns"] = json!(["coast"]);
        app.catalog = Value::Null;
        assert!(!app.preparation_gm());
        app.workspace["departed_campaigns"] = json!([]);
        app.workspace["campaign_id"] = json!("other");
        assert!(!app.preparation_gm());
        app.catalog = json!({"campaign_roles":{"coast":"owner"}});
        app.desk_action("pick:bell");
        assert_eq!(app.knowledge.desk.approved.len(), 1);
        app.selected["access"] = json!({"copy":false});
        app.desk_action("draft");
        assert!(app.modal.is_empty());
    }

    #[test]
    fn approved_review_reuses_the_exact_extract_and_omits_secret_blocks() {
        let mut app = App {
            tab: "Prepare".into(),
            logged_in: true,
            workspace: json!({"role":"owner","id":"w","user_id":"author"}),
            selected: json!({"campaign_id":"coast"}),
            items: vec![
                json!({"id":"bay","kind":"knowledge","title":"Bay","category":"Location","text":"Who rang the bell?","status":"unverified","version":3,"secrets":[{"text":"Hidden"}]}),
            ],
            ..Default::default()
        };
        app.desk_action("recap");
        app.desk_action("pick:bay");
        app.desk_action("review");
        assert!(app.knowledge.desk.reviewing);
        let (docs, report) = app.reviewed_recap().expect("current");
        assert_eq!(report.recap, vec![0]);
        assert_eq!(docs[0]["id"], "bay");
        let excerpt = planning::account(
            "Bay",
            super::super::board::status(docs[0]).label_key(),
            "Who rang the bell?",
        );
        app.items[0]["version"] = json!(4);
        assert!(app.reviewed_recap().is_none());
        app.items[0]["version"] = json!(3);
        app.desk_action("draft");
        assert_eq!(app.get("n:text"), excerpt);
        assert_eq!(app.get("n:related:bay"), "true");
        assert_eq!(app.get("n:visibility"), "private");
    }

    #[test]
    fn revoke_approval_on_change_removal_or_loss_of_access() {
        let mut desk = Desk {
            approved: ["kept", "changed", "gone", "private"]
                .map(|name| (name.to_owned(), 1))
                .into(),
            ..Default::default()
        };
        desk.refresh_evidence(&[
            json!({"id":"kept","kind":"knowledge","version":1}),
            json!({"id":"changed","kind":"knowledge","version":2}),
            json!({"id":"private","kind":"knowledge","local":true,"version":1}),
        ]);
        assert_eq!(desk.approved, vec![("kept".to_owned(), 1)]);
    }
}
