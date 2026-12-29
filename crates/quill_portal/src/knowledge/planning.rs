//! Planning only projects authorised entries. The editor owns writes and conflict handling.
use super::*;
mod alerts;
use quill_design::planning;
use quill_intelligence::review::{Evidence, review};

#[derive(Default)]
pub(crate) struct Desk {
    alerts: alerts::State,
    panel: &'static str,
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
    }
}

impl App {
    fn preparation_gm(&self) -> bool {
        let id = s(&self.selected, "campaign_id");
        // Most membership grants are inherited. The server only lists exceptions
        // in campaign_roles, including narrower roles for people who rejoined.
        !id.is_empty()
            && self.role() == "gm"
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

    fn draft_recap(&mut self) {
        let approved = &self.knowledge.desk.approved;
        let docs: Vec<_> = self
            .items
            .iter()
            .filter(|m| evidence(m) && approved.contains(&key(m)))
            .collect();
        if docs.len() != approved.len() || docs.is_empty() || docs.len() > 12 {
            return;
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
        let mut body = String::new();
        let mut refs = Vec::new();
        for i in review(&entries).recap {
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
        match op {
            "plan" => self.knowledge.desk.panel = "plan",
            "recap" => self.knowledge.desk.panel = "recap",
            "assets" => self.knowledge.desk.panel = "assets",
            "stats" => self.knowledge.desk.panel = "stats",
            "new" if write => self.new_plan(),
            "draft" if write => self.draft_recap(),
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
                    if !checked && list.len() < 12 {
                        list.push(k)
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
        let plans: Vec<_> = entries.iter().copied().filter(|m| plan(m)).collect();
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
                actions.push(text("span", format!("{} / 12", d.approved.len())));
                actions
                    .push(command("Create draft", "k:desk:draft").disabled(d.approved.is_empty()));
            }
            if self.compact {
                main.push(row(actions));
            } else {
                aside.extend(actions);
            }
            for m in entries.iter().filter(|m| evidence(m)) {
                let id = s(m, "id");
                let check = d.approved.contains(&key(m));
                let title = if write {
                    button(s(m, "title"), format!("k:desk:pick:{id}"))
                        .checked(check)
                        .disabled(!check && d.approved.len() >= 12)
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
        } else if d.panel == "stats" {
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
            main.push(caption("p", "Current session"));
            let mut speakers = vec![caption("h3", "Speaking time · lines")];
            for (name, info) in stats.speakers() {
                speakers.push(row(vec![text("span", name), text("strong", info)]));
            }
            main.push(group("card", speakers));
            let mut actors = vec![caption("h3", "Actors · sessions")];
            for (name, n) in stats.actors() {
                actors.push(row(vec![text("span", name), text("strong", n.to_string())]));
            }
            main.push(group("card", actors));
        } else if d.panel == "assets" {
            let visible = self.items.iter().map(|m| s(m, "id")).collect();
            for m in assets {
                main.push(self.knowledge_card(m, &visible, false));
            }
        } else {
            aside.push(caption("h3", "Session plan"));
            if write {
                aside.push(command("Next session", "k:desk:new").glyph("add"));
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
                    command("Edit", format!("n:edit:{id}"))
                } else {
                    command("Read entry", format!("read:{id}"))
                };
                let mut heading = vec![text("h2", s(m, "title"))];
                if edit {
                    heading.push(
                        command("Use as template", format!("k:desk:template:{id}"))
                            .glyph("template.svg"),
                    );
                }
                heading.push(open);
                main.push(group("actions plan-heading", heading));
                let body = s(m, "text");
                if let Some(when) = body.lines().find_map(|t| t.strip_prefix("When: ")) {
                    main.push(text("strong", when));
                }
                let rows = planning::tasks(body);
                for (label, roster) in [("Objectives", false), ("Attendance", true)] {
                    let mut group_rows = vec![caption("h3", label)];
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
            } else if write {
                main.push(group(
                    "card",
                    vec![
                        caption("h3", "Session plan"),
                        caption("p", "Start a private plan with objectives and attendance."),
                        command("Next session", "k:desk:new").glyph("add"),
                    ],
                ));
            } else {
                main.push(caption("p", "No results"));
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
    fn only_current_campaign_gms_prepare_server_drafts() {
        let mut app = App {
            tab: "Prepare".into(),
            logged_in: true,
            workspace: json!({"role":"gm"}),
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
        app.catalog = json!({"campaign_roles":{"coast":"gm"}});
        app.desk_action("pick:bell");
        assert_eq!(app.knowledge.desk.approved.len(), 1);
        app.selected["access"] = json!({"copy":false});
        app.desk_action("draft");
        assert!(app.modal.is_empty());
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
