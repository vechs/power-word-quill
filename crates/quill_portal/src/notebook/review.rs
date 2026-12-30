//! Private author history and field-scoped peer contributions.
use super::*;
use editor::{flag, input};
#[derive(Default)]
enum Mode {
    #[default]
    List,
    Revision(u64),
    Proposal(String),
    Pair([String; 2]),
}
#[derive(Default)]
pub(super) struct Review {
    list: Value,
    comparison: Value,
    mode: Mode,
    ticket: String,
    before: Option<u64>,
    lease: Option<String>,
    others: Option<u64>,
}
fn patch(item: &Value, title: &str, body: &str) -> Option<Value> {
    // Never send the original document, attachments or private secret blocks.
    if title.trim().is_empty()
        || title.len() > 240
        || body.trim().is_empty()
        || body.len() > 1_048_576
    {
        return None;
    }
    let mut change = json!({"base":version(item),"action":"propose"});
    if item["title"] != title {
        change["title"] = json!(title);
    }
    if item["text"] != body {
        change["text"] = json!(body);
    }
    (change["title"].is_string() || change["text"].is_string()).then_some(change)
}
impl App {
    // The host sets a one-shot timer only after a successful heartbeat.
    // Never send the new account a leave request for the previous one.
    fn join_review(&mut self, lease: &str) {
        self.effect(json!({"kind":"n:lease","lease":lease,"wait":false}));
        self.note_request(
            &format!("n:review:presence:{lease}"),
            "PUT",
            &format!("{}/review/presence", self.note_endpoint()),
            json!({"base":self.notebook.anchor.base,"lease":lease,"active":true}),
        );
    }
    fn leave_review(&mut self) {
        if let Some(lease) = self.notebook.review.lease.take() {
            self.effect(json!({"kind":"n:lease"}));
            self.notebook.review.others = None;
            if self.notebook.anchor.scope == self.note_scope() {
                self.note_request(
                    "n:review:leave",
                    "PUT",
                    &format!("{}/review/presence", self.note_endpoint()),
                    json!({"base":self.notebook.anchor.base,"lease":lease,"active":false}),
                );
            }
        }
    }
    pub(crate) fn notebook_close(&mut self) {
        self.leave_review();
        self.notebook.binding = None;
        self.notebook.review = Review::default();
        self.notebook.confirmation = None;
        self.park_draft();
        self.notebook.draft = editor::Draft::default();
        self.notebook.discussion = discussion::Discussion::default();
    }

    fn review_read(&mut self, mode: Mode, before: Option<u64>) {
        let mut path = format!(
            "{}/review?base={}",
            self.note_endpoint(),
            self.notebook.anchor.base
        );
        match &mode {
            Mode::List => {
                self.notebook.review.list = Value::Null;
                self.notebook.review.before = before;
                if let Some(b) = before {
                    path.push_str(&format!("&before={b}"));
                }
            }
            Mode::Revision(n) => path.push_str(&format!("&revision={n}")),
            Mode::Proposal(id) => path.push_str(&format!("&proposal={id}")),
            Mode::Pair([a, b]) => path.push_str(&format!("&proposal={a}&alongside={b}")),
        }
        let ticket = self.uid();
        self.notebook.review.mode = mode;
        self.notebook.review.comparison = Value::Null;
        self.notebook.review.ticket = ticket.clone();
        self.set("n:review-title", false);
        self.set("n:review-text", false);
        self.note_request(&format!("n:review:{ticket}"), "GET", &path, Value::Null);
    }
    pub(super) fn review_reply(&mut self, tag: &str, data: Value) {
        if self.modal != "n:review" || self.anchored().is_none() {
            return;
        }
        if let Some(lease) = tag.strip_prefix("n:review:presence:") {
            if self.notebook.review.lease.as_deref() == Some(lease) {
                self.notebook.review.others = data["others"].as_u64();
                self.effect(json!({"kind":"n:lease","lease":lease,"wait":true}));
            }
            return;
        }
        if tag != format!("n:review:{}", self.notebook.review.ticket) {
            return;
        }
        let r = &mut self.notebook.review;
        match &r.mode {
            Mode::List => r.list = data,
            Mode::Pair(ids) if data["pair"] != json!(ids) => {
                self.notice = "Unable to verify the two selected proposals.".into();
            }
            _ => r.comparison = data,
        }
    }
    fn review_pair(&self) -> Vec<String> {
        arr(&self.notebook.review.list, "proposals")
            .iter()
            .filter_map(|p| {
                let id = s(p, "id");
                (self.get(&format!("n:pair:{id}")) == "true").then(|| id.to_owned())
            })
            .collect()
    }
    pub(super) fn note_review_action(&mut self, op: &str, arg: &str) {
        if matches!(op, "renew" | "leave") {
            if self.notebook.review.lease.as_deref() == Some(arg) {
                if op == "leave" || self.modal != "n:review" || self.anchored().is_none() {
                    self.leave_review();
                } else {
                    self.join_review(arg);
                }
            }
            return;
        }
        if self.demo || self.role() == "viewer" {
            return;
        }
        if self.modal != "n:review" {
            if !self.anchor_note(op) || self.notebook.anchor.local {
                return;
            }
            self.open("n:review");
            self.notebook.review = Review::default();
            if let Some(m) = self.anchored().cloned() {
                self.set("n:title", s(&m, "title"));
                self.set("n:text", s(&m, "text"));
            }
            self.review_read(Mode::List, None);
            return;
        }
        let Some(m) = self.anchored() else {
            self.notice = "This version changed. Reopen review.".into();
            return;
        };
        let owner = self.owned_note(m);
        let r = &self.notebook.review;
        let base = version(m);
        match op {
            "presence" if m["visibility"] != "private" => {
                if r.lease.is_some() {
                    self.leave_review();
                } else {
                    let lease = self.uid();
                    self.notebook.review.lease = Some(lease.clone());
                    self.join_review(&lease);
                }
            }
            "list" => self.review_read(Mode::List, arg.parse().ok()),
            "revision" if owner => {
                if let Ok(n) = arg.parse() {
                    self.review_read(Mode::Revision(n), None);
                }
            }
            "proposal" if arr(&r.list, "proposals").iter().any(|p| p["id"] == arg) => {
                self.review_read(Mode::Proposal(arg.into()), None)
            }
            "pair" if owner => {
                if let Ok(pair) = self.review_pair().try_into() {
                    self.review_read(Mode::Pair(pair), None);
                }
            }
            "propose" if !owner => {
                if let Some(change) = patch(m, self.get("n:title"), self.get("n:text")) {
                    self.note_request(
                        "n:saved",
                        "PUT",
                        &format!("{}/review", self.note_endpoint()),
                        change,
                    );
                } else {
                    self.notice = "Make a change and include both title and text.".into();
                }
            }
            "decide" | "accept" if !r.comparison.is_null() => {
                let take = |k: &str| {
                    r.comparison[k].is_string()
                        && r.comparison[k] != m[k]
                        && self.get(&format!("n:review-{k}")) == "true"
                };
                let (title, text) = (take("title"), take("text"));
                let (action, warning) = match &r.mode {
                    Mode::Pair(ids) if owner && r.comparison["pair"] == json!(ids) => (
                        json!({"base":base,"action":"combine","pair":ids}),
                        "Publish both suggestions to this audience and expire all pending suggestions?",
                    ),
                    Mode::Revision(n) if owner && (text || title) => (
                        json!({"base":base,"action":"restore","revision":n,"title":title,"text":text}),
                        "Publish the selected fields from this version and expire pending suggestions?",
                    ),
                    Mode::Proposal(id) if owner => (
                        json!({"base":base,"action":"decide","proposal":id,"title":title,"text":text}),
                        if text || title {
                            "Publish selected changes? Unchecked fields are rejected and other pending suggestions expire."
                        } else {
                            "Reject this suggestion?"
                        },
                    ),
                    Mode::Proposal(id) => (
                        json!({"base":base,"action":"withdraw","proposal":id}),
                        "Withdraw this suggestion?",
                    ),
                    _ => {
                        self.notice = "Select a field to restore.".into();
                        return;
                    }
                };
                if op == "decide" {
                    self.confirm_note(warning, "n:review:accept");
                } else {
                    self.note_request(
                        "n:saved",
                        "PUT",
                        &format!("{}/review", self.note_endpoint()),
                        action,
                    );
                }
            }
            _ => {}
        }
    }
    pub(super) fn review_view(&self) -> Node {
        let Some(m) = self.anchored() else {
            return sheet(
                "Review",
                vec![caption("p", "This entry changed. Reopen the review.")],
            );
        };
        let r = &self.notebook.review;
        let owner = self.owned_note(m);
        let mut children = vec![text(
            "small",
            format!("Version {} · {}", version(m), destination(m, self.demo)),
        )];
        if m["visibility"] != "private" {
            let mut controls = vec![
                button(
                    if r.lease.is_some() {
                        "Leave review count"
                    } else {
                        "Review together"
                    },
                    "n:review:presence",
                )
                .checked(r.lease.is_some()),
            ];
            if let Some(n) = r.others {
                controls.push(text("small", format!("Other reviewers · {n}")));
            }
            children.push(row(controls));
        }
        let proposals = arr(&r.list, "proposals");
        if !matches!(r.mode, Mode::List) {
            children.push(command("Back", "n:review:list"));
            if !r.comparison.is_null() {
                for k in ["title", "text"] {
                    if !r.comparison[k].is_string() || r.comparison[k] == m[k] {
                        continue;
                    }
                    children.extend([
                        text("h3", format!("Current {k}")),
                        text("p", s(m, k)),
                        text("h3", format!("Replacement {k}")),
                        text("p", s(&r.comparison, k)),
                    ]);
                    if owner && !matches!(r.mode, Mode::Pair(_)) {
                        children.push(flag(
                            self,
                            &format!("n:review-{k}"),
                            &format!("Publish {k}"),
                        ));
                    }
                }
                let label = match r.mode {
                    Mode::Pair(_) => "Publish together",
                    Mode::Revision(_) => "Restore selected fields",
                    _ if owner => "Review decision",
                    _ => "Withdraw suggestion",
                };
                children.push(button(label, "n:review:decide").class("primary"));
            }
        } else if r.list.is_null() {
            children.push(command("Refresh", "n:review:list").glyph("refresh"));
        } else if !owner && proposals.is_empty() {
            children.extend([
                input(self, "n:title", "Title"),
                labelled("Text", field("textarea", "n:text", self.get("n:text"))),
                caption(
                    "small",
                    "Only the author can publish your suggested changes.",
                ),
                command("Send to author", "n:review:propose").class("primary"),
            ]);
        } else {
            children.push(row(vec![
                caption("h3", "Pending suggestions"),
                command("Refresh", "n:review:list").glyph("refresh"),
            ]));
            if proposals.is_empty() {
                children.push(caption("small", "Nothing pending."));
            }
            let joint = owner && proposals.len() > 1;
            for p in proposals {
                let id = s(p, "id");
                let mut entry = vec![];
                if joint {
                    entry.push(flag(self, &format!("n:pair:{id}"), "Compare"));
                }
                entry.push(
                    button(
                        format!("{} · v{}", s(p, "name"), version(m)),
                        format!("n:review:proposal:{id}"),
                    )
                    .child(text("timestamp", s(p, "at")).class("discussion-time")),
                );
                children.push(row(entry));
            }
            if joint {
                children.push(
                    command("Compare together", "n:review:pair")
                        .disabled(self.review_pair().len() != 2),
                );
            }
            if owner {
                children.push(caption("h3", "Private text history"));
                let history = arr(&r.list, "history");
                for entry in history {
                    let n = &entry["revision"];
                    children.push(
                        button(
                            join(&[&format!("v{n}"), s(entry, "name"), s(entry, "also")]),
                            format!("n:review:revision:{n}"),
                        )
                        .child(text("timestamp", s(entry, "at")).class("discussion-time")),
                    );
                }
                if history.len() == 25
                    && let Some(old) = history.last()
                {
                    children.push(command(
                        "Older versions",
                        format!("n:review:list:{}", old["revision"]),
                    ));
                }
                if r.before.is_some() {
                    children.push(command("Newest versions", "n:review:list"));
                }
            }
        }
        dialog(s(m, "title"), children)
    }
}

#[test]
fn patch_excludes_secrets_and_unchanged_body() {
    let m = json!({"version":7,"title":"Lantern","text":"A light","secrets":[{"text":"Hidden"}],"png":"blob"});
    assert_eq!(
        patch(&m, "Beacon", "A light"),
        Some(json!({"base":7,"action":"propose","title":"Beacon"}))
    );
    assert!(patch(&m, "Lantern", "A light").is_none());
}
