//! Campaign notebook. Browser storage and server publications are disjoint.
use super::*;
use quill_design::composer::{Audience, Destination};
use std::collections::HashMap;

mod discussion;
mod editor;
mod journal;
mod private_copy;
pub(crate) mod prose;
#[path = "../../quill_server/src/material_protocol.rs"]
#[expect(
    dead_code,
    reason = "The portal uses the shared discussion rules but edits secrets as partial wire payloads."
)]
mod protocol;
mod public_link;
mod review;
mod vault;

#[derive(Default)]
pub(crate) struct State {
    scope: String,
    private: Vec<Value>,
    current: String,
    detail: bool,
    journal: journal::Journal,
    unread: bool,
    members: Vec<Value>,
    images: HashMap<String, String>,
    draft: editor::Draft,
    vault: vault::Vault,
    parked: Option<editor::Parked>,
    discussion: discussion::Discussion,
    review: review::Review,
    anchor: Anchor,
    binding: Option<private_copy::Review>,
    public_link: Option<public_link::Panel>,
    confirmation: Option<(String, String)>,
}

#[derive(Default)]
struct Anchor {
    id: String,
    base: u64,
    role: String,
    scope: String,
    author: String,
    local: bool,
}
fn version(item: &Value) -> u64 {
    item["version"].as_u64().unwrap_or_default()
}
fn has(item: &Value, key: &str, id: &str) -> bool {
    arr(item, key).iter().any(|x| x == id)
}
fn join(values: &[&str]) -> String {
    values
        .iter()
        .copied()
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}
pub(crate) fn matches_query(m: &Value, q: &str) -> bool {
    q.is_empty()
        || [
            "title",
            "text",
            "category",
            "kind",
            "status",
            "visibility",
            "event_date",
            "event_end",
            "progress",
        ]
        .iter()
        .any(|k| s(m, k).to_lowercase().contains(q))
        || arr(m, "tags")
            .iter()
            .any(|v| v.as_str().unwrap_or_default().to_lowercase().contains(q))
        || arr(m, "images")
            .iter()
            .any(|v| s(v, "alt").to_lowercase().contains(q))
}
fn image_key(item: &Value, slot: &str) -> String {
    format!("{}:{}:{slot}", s(item, "id"), version(item))
}

impl App {
    fn kind_label<'a>(&'a self, material: &'a Value) -> &'a str {
        let wire = s(material, "kind");
        quill_design::composer::Kind::choices(true)
            .find(|kind| kind.key() == wire)
            .map_or(wire, |kind| self.message(kind.label_key()))
    }

    fn destination(&self, item: &Value) -> String {
        let local = item["local"] == true;
        let place = self.message(Destination::new(local, self.demo).label_key());
        if !local
            && let Some(audience) = Audience::ALL
                .into_iter()
                .find(|a| a.key() == s(item, "visibility"))
        {
            return join(&[place, self.message(audience.label_key())]);
        }
        place.to_owned()
    }

    fn note_scope(&self) -> String {
        json!([
            self.workspace["user_id"],
            self.workspace["id"],
            self.selected["campaign_id"]
        ])
        .to_string()
    }
    fn private_allowed(&self) -> bool {
        self.selected["access"]["copy"] != false
            && !self.journal_tab()
            && self.workspace["user_id"].is_string()
            && self.workspace["id"].is_string()
            && self.selected["campaign_id"].is_string()
    }
    fn local_note(&mut self, change: &Value) {
        if !self.private_allowed() {
            return;
        }
        if self.demo {
            self.demo_local_note(change);
            return;
        }
        let tag = if change.is_null() {
            format!("n:private:{}:{}", self.generation, self.note_scope())
        } else {
            format!("n:local-saved:{}:{}", self.form_epoch, self.note_scope())
        };
        self.effect(json!({"kind":"n:local","scope":self.note_scope(),"change":change,"tag":tag}))
    }
    // Demo notes live only in this tab's disposable snapshot. Acknowledge writes
    // through the same host transaction as every other tour change.
    fn demo_local_note(&mut self, change: &Value) {
        let mut notes = arr(&self.tour.data, "localNotes").to_vec();
        if change.is_null() {
            self.notebook.private = notes;
            return;
        }
        if self.tour.pending.is_some() {
            self.notice = "Wait for the current save to finish.".into();
            return;
        }
        let current = notes.iter().find(|m| m["id"] == change["id"]);
        if current.map_or(0, version) != change["base"].as_u64().unwrap_or_default() {
            self.notice = "This note changed. Reopen it before saving.".into();
            return;
        }
        notes.retain(|m| m["id"] != change["id"]);
        if change["item"].is_object() {
            notes.insert(0, change["item"].clone());
        }
        let mut data = self.tour.data.clone();
        data["localNotes"] = Value::Array(notes);
        self.effect(json!({"kind":"save","slot":self.tour.slot,"data":data,"confirm":true}));
        self.tour.pending = Some((
            data,
            format!("n:form:{}:n:saved", self.form_epoch),
            Value::Null,
        ));
    }
    pub(crate) fn notebook_load(&mut self) {
        self.notebook.public_link = None;
        self.notebook.binding = None;
        let scope = self.note_scope();
        if scope != self.notebook.scope {
            self.notebook = State {
                scope,
                ..State::default()
            };
        }
        self.notebook.images.clear();
        self.notebook.private.clear();
        if self.tab == "Knowledge" && self.selected["campaign_id"].is_string() {
            self.load_members();
        }
        if self.private_allowed() {
            self.local_note(&Value::Null);
        }
    }

    fn load_members(&mut self) {
        self.notebook.members.clear();
        self.note_request(
            "n:members",
            "GET",
            &format!(
                "{}/members?campaign_id={}",
                self.root(),
                s(&self.selected, "campaign_id")
            ),
            Value::Null,
        );
    }
    pub(crate) fn entries(&self) -> impl Iterator<Item = &Value> {
        let private = if self.private_allowed() && self.note_scope() == self.notebook.scope {
            self.notebook.private.as_slice()
        } else {
            &[]
        };
        private.iter().chain(&self.items)
    }
    fn note(&self, id: &str) -> Option<&Value> {
        self.entries().find(|m| m["id"] == id)
    }
    fn anchor_note(&mut self, id: &str) -> bool {
        let Some(m) = self.note(id) else { return false };
        let anchor = Anchor {
            id: id.to_owned(),
            base: version(m),
            role: self.role(),
            scope: self.note_scope(),
            author: s(m, "author").to_owned(),
            local: m["local"] == true,
        };
        self.notebook.anchor = anchor;
        self.notebook.confirmation = None;
        true
    }
    fn anchored(&self) -> Option<&Value> {
        let a = &self.notebook.anchor;
        if a.scope != self.note_scope() || a.role != self.role() {
            return None;
        }
        self.note(&a.id).filter(|m| {
            version(m) == a.base && m["author"] == a.author && (m["local"] == true) == a.local
        })
    }
    pub(crate) fn owned_note(&self, item: &Value) -> bool {
        self.role() != "viewer" && item["author"] == self.workspace["user_id"]
    }
    fn can_reveal(&self, item: &Value) -> bool {
        item["local"] != true && self.role() == "gm" && self.owned_note(item)
    }
    fn note_endpoint(&self) -> String {
        format!("{}/{}", self.materials_path(), self.notebook.anchor.id)
    }
    fn confirm_note(&mut self, message: impl Into<String>, action: &str) {
        self.notebook.confirmation = Some((message.into(), action.into()));
        if self.modal.is_empty() {
            self.open("n:confirm");
        }
    }

    pub(crate) fn open_note(&mut self, id: &str) {
        if self.journal_tab() {
            self.open_journal(id);
            return;
        }
        self.go("Notebook");
        self.notebook.current = id.to_owned();
        self.notebook.detail = true;
        self.notebook.unread = false;
        self.set("n:filter", "");
    }
    pub(crate) fn notebook_actions(&self) -> Vec<Node> {
        if self.role() == "viewer" {
            return vec![];
        }
        if self.journal_tab() {
            return self.journal_new_entry().into_iter().collect();
        }
        let mut actions = vec![command("New note", "n:new").glyph("add").class("primary")];
        actions.extend(self.resume_action());
        if !arr(&self.transcript, "references").is_empty()
            && self.selected["access"]["copy"] != false
        {
            actions.push(command("Note from reference", "n:reference"));
        }
        actions
    }
    pub(crate) fn notebook_view(&self) -> Node {
        if self.tab == "Knowledge" {
            return self.journal_view();
        }
        let q = self.get("n:filter").trim().to_lowercase();
        let unread: u64 = self.entries().filter_map(|m| m["unread"].as_u64()).sum();
        let filter = self.notebook.unread && unread > 0;
        let mut side = vec![
            field("search", "n:filter", self.get("n:filter"))
                .hint("Search notebook")
                .action("n:filter"),
            button(format!("{} · {unread}", self.message("Unread")), "n:unread").checked(filter),
        ];
        let matches = self
            .entries()
            .filter(|m| (!filter || m["unread"].as_u64().unwrap_or(0) > 0) && matches_query(m, &q))
            .collect::<Vec<_>>();
        let active = matches
            .iter()
            .find(|m| m["id"] == self.notebook.current)
            .or_else(|| matches.first());
        for m in &matches {
            let mut subtitle = join(&[self.kind_label(m), &self.destination(m)]);
            for (key, label) in [("unread", "Unread"), ("pending_edits", "Pending")] {
                if let Some(n) = m[key].as_u64().filter(|n| *n > 0) {
                    subtitle.push_str(&format!(" · {n} {}", self.message(label)));
                }
            }
            side.push(
                button(s(m, "title"), format!("n:read:{}", s(m, "id")))
                    .class("note-result")
                    .child(
                        text("small", subtitle)
                            .class("graph-badge note-audience")
                            .glyph(
                                Destination::new(m["local"] == true, self.demo)
                                    .glyph()
                                    .path(),
                            ),
                    )
                    .checked(active.is_some_and(|v| v["id"] == m["id"])),
            );
        }
        let card = active.map_or_else(
            || {
                text(
                    "p",
                    if q.is_empty() {
                        "Add a personal note or share a handout."
                    } else {
                        "No matching materials."
                    },
                )
            },
            |m| self.note_card(m),
        );
        group(
            if self.notebook.detail && active.is_some() {
                "notebook reading-note"
            } else {
                "notebook"
            },
            vec![
                group("note-index", side),
                group(
                    "note-page",
                    vec![
                        command("All notes", "n:index")
                            .class("index-return")
                            .glyph("previous"),
                        card,
                    ],
                ),
            ],
        )
    }

    fn note_card(&self, m: &Value) -> Node {
        let mut body = vec![
            text(
                "p",
                join(&[
                    self.kind_label(m),
                    s(m, "category"),
                    &self.destination(m),
                    s(m, "status"),
                ]),
            )
            .class("kicker"),
            text("h1", s(m, "title")),
        ];
        body.extend(self.public_link_view(m));
        let dates = join(&[s(m, "event_date"), s(m, "event_end"), s(m, "progress")]);
        if !dates.is_empty() {
            body.push(text("small", dates));
        }
        self.note_body(m, &mut body);
        self.note_links(m, &mut body);
        body.push(row(self.note_actions(m)));
        node("article").children(body)
    }
    fn note_body(&self, m: &Value, body: &mut Vec<Node>) {
        let id = s(m, "id");
        if m["has_image"] == true {
            body.push(self.note_image(m, None));
        }
        body.extend(self.note_prose(m));
        let tags = arr(m, "tags")
            .iter()
            .filter_map(Value::as_str)
            .map(|t| format!("#{t}"))
            .collect::<Vec<_>>();
        if !tags.is_empty() {
            body.push(text("p", tags.join("   ")).class("note-tags"));
        }
        for block in arr(m, "secrets") {
            let shown = block["revealed"] == true;
            let mut header = vec![
                caption("strong", "Secret block"),
                text(
                    "small",
                    if shown {
                        "Visible to readers"
                    } else {
                        "Hidden from players"
                    },
                ),
            ];
            if self.can_reveal(m) {
                header.push(
                    button(
                        if shown { "Hide" } else { "Reveal" },
                        format!("n:secret:{id}:{}", s(block, "id")),
                    )
                    .glyph(if shown { "eye" } else { "eye-closed" }),
                );
            }
            body.push(group(
                "note-secret",
                vec![row(header), text("p", s(block, "text"))],
            ));
        }
    }
    fn note_links(&self, m: &Value, body: &mut Vec<Node>) {
        let id = s(m, "id");
        for (label, back) in [("Related", false), ("Backlinks", true)] {
            let mut links = vec![text("small", label)];
            for other in self.entries().filter(|o| {
                if back {
                    has(o, "related", id)
                } else {
                    has(m, "related", s(o, "id"))
                }
            }) {
                links.push(button(
                    format!("↗ {}", s(other, "title")),
                    format!("n:link:{}", s(other, "id")),
                ));
            }
            if links.len() > 1 {
                body.push(row(links));
            }
        }
    }
    fn note_actions(&self, m: &Value) -> Vec<Node> {
        let id = s(m, "id");
        let mut actions = vec![];
        if m["local"] != true {
            actions.push(command("Discussion", format!("n:discussion:{id}")));
            for alert in arr(m, "alerts") {
                actions.push(button(
                    format!(
                        "{} #{}",
                        if alert["mention"] == true {
                            "@You"
                        } else {
                            "Comment"
                        },
                        alert["seq"]
                    ),
                    format!("n:discussion:{id}:{}", alert["seq"]),
                ));
            }
            if !self.demo && self.role() != "viewer" {
                actions.push(button(
                    if self.owned_note(m) {
                        "Review & history"
                    } else {
                        "Suggest changes"
                    },
                    format!("n:review:{id}"),
                ));
            }
            if m["kind"] == "knowledge" && self.role() != "viewer" {
                actions.push(command("Note from knowledge", format!("n:copy:{id}")));
            }
            if m["session"].is_string() {
                for line in if arr(m, "citations").is_empty() {
                    std::slice::from_ref(m)
                } else {
                    arr(m, "citations")
                } {
                    actions.push(button(
                        format!("Source · {}", s(line, "time")),
                        format!("n:source:{id}:{}", s(line, "line")),
                    ));
                }
            }
            if self.owned_note(m) && m["visibility"] != "private" {
                actions.push(command("Stop sharing", format!("n:unshare:{id}")));
            }
        }
        if self.linkable_private(m) {
            let label = if m["only_me"].is_null() {
                "Link private copy"
            } else {
                "Review private copy"
            };
            actions.push(command(label, format!("n:bind:open:{id}")).glyph("link"));
        }
        if self.owned_note(m) {
            actions.push(command("Edit", format!("n:edit:{id}")).glyph("edit"));
            actions.push(command("Remove", format!("n:delete:{id}")).glyph("delete"));
        }
        actions
    }
}

impl App {
    pub(crate) fn notebook_modal(&self) -> Node {
        if let Some((msg, _)) = &self.notebook.confirmation {
            return sheet(
                "Confirm",
                vec![
                    text("p", msg),
                    row(vec![
                        command("Cancel", "n:cancel"),
                        command("Confirm", "n:yes").class("primary"),
                    ]),
                ],
            );
        }
        match self.modal.as_str() {
            "n:confirm" => sheet(
                "Notebook",
                vec![text(
                    "p",
                    if self.notice.is_empty() {
                        "Saving changes…"
                    } else {
                        "Close this dialog and review the entry before retrying."
                    },
                )],
            ),
            "n:edit" | "n:reference" => self.note_editor(),
            "n:bind" => self.binding_view(),
            "n:discussion" => self.thread_view(),
            "n:review" => self.review_view(),
            _ => sheet("Notebook", vec![caption("p", "Please reopen this entry.")]),
        }
    }

    // An acknowledgement from a closed draft must never close its replacement.
    fn note_request(&mut self, tag: &str, method: &str, path: &str, body: Value) {
        self.request(
            &format!("n:form:{}:{tag}", self.form_epoch),
            method,
            path,
            body,
        );
    }
    pub(crate) fn notebook_reply(&mut self, tag: &str, data: Value) {
        let tag = if let Some(rest) = tag.strip_prefix("n:form:") {
            let Some((epoch, tag)) = rest.split_once(':') else {
                return;
            };
            if epoch.parse::<u64>().ok() != Some(self.form_epoch) {
                return;
            }
            tag
        } else {
            tag
        };
        match tag {
            _ if tag.starts_with("n:binding:") => self.binding_reply(tag, &data),
            _ if tag.starts_with("n:public:") => self.public_link_reply(tag, &data),
            _ if tag.starts_with("n:preview:") => self.journal_reply(tag, data),
            "n:members" => self.notebook.members = data.as_array().cloned().unwrap_or_default(),
            "n:saved" => {
                let id = self.notebook.anchor.id.clone();
                self.notebook.draft.saved = true;
                let journal = self.journal_tab() || self.tab == "Foundry";
                self.close();
                if journal {
                    self.open_journal(&id);
                } else {
                    self.open_note(&id);
                }
            }
            _ if tag.starts_with("n:image:") => {
                if let Some(png) = data.as_str() {
                    self.notebook.images.insert(tag[8..].into(), png.into());
                }
            }
            _ if tag.starts_with("n:thread:") => self.thread_reply(tag, data),
            _ if tag.starts_with("n:review:") => self.review_reply(tag, data),
            _ => self.editor_reply(tag, &data),
        }
    }

    pub(crate) fn notebook_action(&mut self, action: &str, value: &str) {
        if action == "n:yes" {
            if let Some((_, a)) = self.notebook.confirmation.take() {
                self.notebook_action(&a, "");
            }
            return;
        }
        if action == "n:cancel" {
            self.notebook.confirmation = None;
            if self.modal == "n:confirm" {
                self.close();
            }
            return;
        }
        if action == "n:error" {
            self.notice = value.into();
            return;
        }
        if action == format!("n:private:{}:{}", self.generation, self.note_scope())
            && self.private_allowed()
        {
            self.notebook.private = serde_json::from_str::<Vec<Value>>(value)
                .unwrap_or_default()
                .into_iter()
                .filter(|v| v["local"] == true && v["author"] == self.workspace["user_id"])
                .collect();
            return;
        }
        if action == format!("n:local-saved:{}:{}", self.form_epoch, self.note_scope()) {
            self.notebook_reply("n:saved", Value::Null);
            return;
        }
        let mut parts = action.splitn(4, ':').skip(1);
        let (op, id, arg) = (
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
            parts.next().unwrap_or_default(),
        );
        if matches!(op, "index" | "filter" | "read" | "link" | "unread") {
            self.notebook.public_link = None;
        }
        match op {
            "bind" => self.binding_action(id, arg, value),
            "public" => self.public_link_action(id, arg, value),
            "journal" if self.tab == "Knowledge" => self.journal_action(id, arg, value),
            "link" if self.tab == "Knowledge" => self.journal_action("link", id, value),
            "index" => self.notebook.detail = false,
            "unread" => self.notebook.unread = !self.notebook.unread,
            "link" | "read" => {
                if op == "link" {
                    self.set("n:filter", "");
                    self.notebook.unread = false;
                }
                self.notebook.detail = true;
                self.notebook.current = id.into();
                self.notebook.images.clear();
            }
            "image" => {
                let mut pair = arg.split(':');
                let (base, slot) = (
                    pair.next().unwrap_or_default(),
                    pair.next().unwrap_or_default(),
                );
                if let Some(m) = self.note(id)
                    && version(m).to_string() == base
                    && m["local"] != true
                    && (slot == "cover" || arr(m, "images").iter().any(|i| i["id"] == slot))
                {
                    let route = if slot == "cover" {
                        "image".into()
                    } else {
                        format!("images/{slot}")
                    };
                    self.request(
                        action,
                        "GET",
                        &format!("{}/{id}/{route}?base={base}", self.materials_path()),
                        Value::Null,
                    );
                }
            }
            "source" => {
                if let Some(m) = self.note(id).filter(|m| m["local"] != true) {
                    let sid = format!("{}/{}", s(&self.selected, "campaign_id"), s(m, "session"));
                    if let Some(session) = arr(&self.catalog, "sessions").iter().find(|v| {
                        v["id"] == sid
                            && v["access"]["transcript"] != false
                            && v["access"]["copy"] != false
                            && (!m["citations"].is_array() || m["source_version"] == v["revision"])
                    }) {
                        self.select_session(session.clone());
                        self.go("Transcript");
                        self.sessions.jump = arg.to_owned();
                    } else {
                        self.notice = "This source changed or is unavailable.".into();
                    }
                }
            }
            "delete" | "unshare" | "secret" if self.anchor_note(id) => {
                let message = match op {
                    "secret"
                        if self.anchored().is_some_and(|m| {
                            arr(m, "secrets")
                                .iter()
                                .any(|b| b["id"] == arg && b["revealed"] == true)
                        }) =>
                    {
                        "Hide this block? Readers may have saved a copy."
                    }
                    "secret" => {
                        if let Some(m) = self.anchored() {
                            let readers = match s(m, "visibility") {
                                "selected" => {
                                    format!("{} selected readers", arr(m, "recipients").len())
                                }
                                "gm" => "campaign GMs".to_owned(),
                                "private" => "yourself only".to_owned(),
                                _ => "all campaign members".to_owned(),
                            };
                            self.confirm_note(
                                format!("Reveal this block in “{}” to {readers}?", s(m, "title")),
                                &format!("n:perform:secret:{arg}"),
                            );
                        }
                        return;
                    }
                    "unshare" => "Make this entry private and clear comments and reactions?",
                    _ => "Remove this entry and its discussion?",
                };
                self.confirm_note(message, &format!("n:perform:{op}:{arg}"));
            }
            "perform" => {
                let Some(m) = self.anchored().filter(|m| self.owned_note(m)) else {
                    self.notice = "The entry changed. Reopen it.".into();
                    return;
                };
                let url = self.note_endpoint();
                let base = version(m);
                match id {
                    "delete" if m["local"] == true => {
                        self.local_note(&json!({"base":base,"id":m["id"]}))
                    }
                    "delete" => self.note_request(
                        "n:saved",
                        "DELETE",
                        &format!("{url}?base={base}"),
                        Value::Null,
                    ),
                    "unshare" if m["local"] != true => self.note_request(
                        "n:saved",
                        "PUT",
                        &format!("{url}/unshare"),
                        json!({"base":base}),
                    ),
                    "secret" if self.can_reveal(m) => {
                        if let Some(b) = arr(m, "secrets").iter().find(|b| b["id"] == arg) {
                            self.note_request(
                                "n:saved",
                                "PUT",
                                &format!("{url}/secrets/{arg}"),
                                json!({"base":base,"revealed":b["revealed"]!=true}),
                            );
                        }
                    }
                    _ => {}
                }
            }
            "discussion" | "thread" | "comment" => self.thread_action(op, id, arg),
            "review" => self.note_review_action(id, arg),
            _ => self.editor_action(op, id, arg, value),
        }
    }
}

#[cfg(test)]
mod tests;
