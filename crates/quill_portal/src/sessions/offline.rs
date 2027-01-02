//! Authorised, explicit offline transcript patches. The store never receives
//! credentials, a complete snapshot, or metadata unrelated to a correction.
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const FIELDS: [&str; 5] = ["text", "speaker", "actor", "tag", "notes"];
type Edits = BTreeMap<String, BTreeMap<String, (Value, Value)>>;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Draft {
    stamp: String,
    edits: Edits,
}

// The campaign inbox gets only identifiers. Do not decrypt or search
// corrections before opening a fresh authorised transcript.
#[derive(Default)]
pub(crate) struct OfflineIndex {
    ticket: String,
    sessions: std::collections::HashSet<String>,
}

#[derive(Default)]
pub(crate) struct Offline {
    scope: Vec<String>,
    ticket: String,
    current: Draft,
    saving: Option<Draft>,
    ready: bool,
    epoch: u64,
}

fn valid(row: &Value) -> bool {
    row["id"].is_string() && !foundry(row)
}

fn display(k: &str, v: &Value) -> String {
    if k == "notes" {
        rows(v)
            .iter()
            .map(|note| format!("{} · {}", s(note, "text"), note["colour"]))
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        v.as_str().unwrap_or("—").to_owned()
    }
}

impl App {
    // Fresh catalogues enumerate all permitted sessions, including grants
    // outside the current page. Never prune on a network or storage error.
    pub(crate) fn prune_offline(&mut self, denied: bool) {
        let (Some(user), Some(wid)) = (
            self.workspace["user_id"].as_str(),
            self.workspace["id"].as_str(),
        ) else {
            return;
        };
        if self.demo || !self.logged_in || (!denied && !self.catalog["sessions"].is_array()) {
            return;
        }
        let keep: Vec<_> = arr(&self.catalog, "sessions")
            .iter()
            .filter(|row| {
                !denied
                    && row["live"] != true
                    && ["transcript", "edit", "copy"]
                        .iter()
                        .all(|k| row["access"][*k] != false)
                    && matches!(
                        self.campaign_role_for(s(row, "campaign_id")).as_str(),
                        "owner" | "editor"
                    )
            })
            .map(|row| s(row, "id"))
            .collect();
        self.offline_index = OfflineIndex {
            ticket: self.uid(),
            ..Default::default()
        };
        let writing: Vec<_> = arr(&self.catalog, "sessions")
            .iter()
            .filter(|v| {
                !denied
                    && v["access"]["copy"] != false
                    && self.campaign_role_for(s(v, "campaign_id")) != "viewer"
            })
            .map(|v| s(v, "campaign_id"))
            .collect();
        self.effect(json!({"kind":"draft","scope":[user,wid],"op":"purge","keep":keep,"writing":writing,"ticket":self.offline_index.ticket}));
    }
    pub(super) fn pending_offline(&self, id: &str) -> bool {
        self.offline_index.sessions.contains(id)
    }
    fn offline_scope(&self) -> Option<Vec<String>> {
        if !self.logged_in
            || self.demo
            || self.tab != "Transcript"
            || !self.can_edit_session()
            || !self.can_copy_session()
            || self.selected["access"]["transcript"] == false
            || self.transcript["live"] != false
            || !self.transcript["version"].is_u64()
        {
            return None;
        }
        let (campaign, session) = self.selected["id"].as_str()?.split_once('/')?;
        if self.selected["campaign_id"] != campaign
            || self.transcript["campaign_id"] != campaign
            || self.transcript["id"] != session
        {
            return None;
        }
        Some(vec![
            self.workspace["user_id"].as_str()?.into(),
            self.workspace["id"].as_str()?.into(),
            campaign.into(),
            session.into(),
        ])
    }

    pub(crate) fn load_offline(&mut self) {
        self.offline = Offline::default();
        if let Some(scope) = self.offline_scope() {
            self.offline.scope = scope;
            self.offline.ticket = self.uid();
            self.effect(json!({"kind":"draft","scope":self.offline.scope,"ticket":self.offline.ticket,"op":"read"}));
        }
    }

    pub(crate) fn offline_waiting(&self) -> bool {
        !self.offline.current.edits.is_empty() || !self.offline.ticket.is_empty()
    }
    pub(crate) fn offline_editable(&self) -> bool {
        self.offline_current()
    }
    fn offline_current(&self) -> bool {
        self.offline.ready
            && self.offline.saving.is_none()
            && self.offline_scope().as_ref() == Some(&self.offline.scope)
    }

    pub(crate) fn offline_result(&mut self, value: &str) {
        let Ok(mut result) = serde_json::from_str::<Value>(value) else {
            return;
        };
        if self.writing_result(&mut result) {
            return;
        }
        if !self.offline_index.ticket.is_empty() && result["ticket"] == self.offline_index.ticket {
            self.offline_index.ticket.clear();
            if result["ok"] == true {
                self.offline_index.sessions = arr(&result, "data")
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
            }
            return;
        }
        if self.offline.ticket.is_empty()
            || result["ticket"] != self.offline.ticket
            || self.offline_scope().as_ref() != Some(&self.offline.scope)
        {
            return;
        }
        self.offline.ticket.clear();
        let pending = self.offline.saving.take();
        if result["ok"] != true {
            if pending.is_some() || self.campaign_paused() {
                self.notice="Could not store this draft. Check browser storage and reopen the session before retrying.".into();
            }
            return;
        }
        if let Some(new) = pending {
            self.offline.current = new;
            if self.campaign_paused() {
                if self.form_epoch == self.offline.epoch {
                    self.close();
                }
                // Apply only after the durable write commits.
                if let Some(lines) = self.transcript["lines"].as_array_mut() {
                    for line in lines.iter_mut().filter(|l| valid(l)) {
                        if let Some(fields) = self.offline.current.edits.get(s(line, "id")) {
                            for (key, (_, value)) in fields {
                                line[key] = value.clone();
                            }
                        }
                    }
                }
                self.notice = "Saved on this browser. Resume sync to review.".into();
            }
        } else if !result["data"].is_null() {
            let Ok(draft) = serde_json::from_value::<Draft>(result["data"].take()) else {
                return;
            };
            if draft.stamp.is_empty()
                || draft
                    .edits
                    .values()
                    .any(|fields| fields.keys().any(|k| !FIELDS.contains(&k.as_str())))
            {
                return;
            }
            self.offline.current = draft;
        }
        let id = s(&self.selected, "id");
        if self.offline.current.edits.is_empty() {
            self.offline_index.sessions.remove(id);
        } else {
            self.offline_index.sessions.insert(id.to_owned());
        }
        self.offline.ready = true;
    }

    fn persist(&mut self, mut draft: Draft) {
        self.offline.ticket = self.uid();
        draft.stamp = self.offline.ticket.clone();
        self.effect(json!({"kind":"draft","scope":self.offline.scope,"op":"write","ticket":self.offline.ticket,
            "previous":self.offline.current.stamp,"data":(!draft.edits.is_empty()).then_some(&draft)}));
        if draft.edits.is_empty() {
            draft.stamp.clear();
        }
        self.offline.saving = Some(draft);
    }

    pub(super) fn stage_offline(&mut self, edits: &[Value]) {
        if !self.offline_current() {
            self.notice = "Wait for draft storage or reconnect before editing.".into();
            return;
        }
        let mut draft = self.offline.current.clone();
        let lines: HashMap<_, _> = arr(&self.transcript, "lines")
            .iter()
            .filter(|l| valid(l))
            .map(|l| (s(l, "id"), l))
            .collect();
        for edit in edits {
            let id = s(edit, "id");
            let Some(line) = lines.get(id) else { return };
            let fields = draft.edits.entry(id.into()).or_default();
            for key in FIELDS {
                let Some(value) = edit.get(key) else { continue };
                if *value == line[key] {
                    continue;
                }
                let original = fields
                    .get(key)
                    .map_or_else(|| line[key].clone(), |pair| pair.0.clone());
                fields.insert(key.into(), (original, value.clone()));
            }
        }
        draft.edits.retain(|_, v| !v.is_empty());
        if draft.edits.is_empty() {
            self.close();
            self.notice = "No changes to save.".into();
            return;
        }
        if draft.edits.len() > 2000
            || serde_json::to_vec(&draft).map_or(true, |bytes| bytes.len() > 2 * 1024 * 1024)
        {
            self.notice = "Review and publish a smaller draft first.".into();
            return;
        }
        self.offline.epoch = self.form_epoch;
        self.persist(draft);
        self.notice = "Saving draft on this browser…".into();
    }

    pub(super) fn offline_action(&mut self, cmd: &str) {
        if !self.offline_current()
            || self.campaign_paused()
            || self.offline.current.edits.is_empty()
        {
            return;
        }
        match cmd {
            "draft" => self.open_session("s:draft"),
            "discard" if self.modal == "s:draft" => self.open("s:forget"),
            "forget" if self.modal == "s:forget" => {
                self.persist(Draft::default());
                self.close();
            }
            "publish" if self.modal == "s:draft" && self.session_current() => {
                let (_, changes, pending) = self.comparison();
                if !pending && !changes.is_empty() {
                    self.request("s:draft-saved","POST",&format!("{}/edit",self.sessions.path),
                         json!({"operation_id":self.sessions.operation,"base":self.sessions.revision,"changes":changes}));
                }
            }
            _ => {}
        }
    }

    pub(super) fn finish_offline(&mut self) {
        if self.modal == "s:draft" && self.offline_current() {
            self.close();
            self.persist(Draft::default());
            self.session_get("s:reload", "?view=true");
        }
    }

    pub(crate) fn offline_bar(&self) -> Option<Node> {
        if self.campaign_paused() && !self.offline.ready && self.can_edit_session() {
            return Some(caption(
                "small",
                "Offline editing unavailable. Check browser storage and reopen the session online.",
            ));
        }
        if !self.offline_current() || self.offline.current.edits.is_empty() {
            return None;
        }
        Some(row(vec![
            text(
                "strong",
                format!("Offline changes · {}", self.offline.current.edits.len()),
            ),
            if self.campaign_paused() {
                command("Campaign connection", "x:status")
            } else {
                command("Review changes", "s:draft")
            },
            caption(
                "small",
                "Review online before signing out. Signing out clears browser drafts.",
            ),
        ]))
    }

    fn comparison(&self) -> (Vec<Node>, Vec<Value>, bool) {
        let rows: HashMap<_, _> = arr(&self.transcript, "lines")
            .iter()
            .filter(|l| valid(l))
            .map(|l| (s(l, "id"), l))
            .collect();
        let mut view = Vec::new();
        let mut changes = Vec::new();
        let mut unresolved = false;
        let mut i = 0;
        for (id, fields) in &self.offline.current.edits {
            let Some(line) = rows.get(id.as_str()) else {
                view.push(caption(
                    "p",
                    "A row was removed or became read-only. It cannot be restored by this draft.",
                ));
                i += 1;
                let key = format!("skip-{i}");
                let confirmed = self.get(&key) == "true";
                view.push(indicator(
                    &key,
                    "Discard changes to this unavailable row when saving",
                    confirmed,
                ));
                unresolved |= !confirmed;
                continue;
            };
            let mut patch = json!({"id":id});
            for (key, (before, draft)) in fields {
                if *draft == line[key] || draft == before {
                    continue;
                }
                i += 1;
                let choice = format!("choice-{i}");
                let conflict = *before != line[key];
                let selected = self.get(&choice);
                view.push(text(
                    "strong",
                    format!("{} · {} · {key}", s(line, "time"), s(line, "speaker")),
                ));
                view.push(text("p", format!("Server · {}", display(key, &line[key]))));
                view.push(text("p", format!("Draft · {}", display(key, draft))));
                if conflict {
                    view.push(text(
                        "small",
                        format!("Original · {}", display(key, before)),
                    ));
                    view.push(label(
                        "Conflict",
                        select(
                            &choice,
                            selected,
                            opt(&["Choose…", "Keep draft", "Use server"]),
                        ),
                    ));
                    unresolved |= !matches!(selected, "Keep draft" | "Use server");
                }
                if !conflict || selected == "Keep draft" {
                    patch[key] = draft.clone();
                }
            }
            if patch.as_object().is_some_and(|o| o.len() > 1) {
                changes.push(patch);
            }
        }
        (view, changes, unresolved)
    }
    pub(super) fn draft_view(&self) -> Node {
        if self.modal == "s:forget" {
            return sheet(
                "Discard this browser draft?",
                vec![
                    caption("p", "No server data will change."),
                    command("Discard draft", "s:forget"),
                ],
            );
        }
        if !self.offline_current() || !self.session_current() {
            return sheet(
                "Offline changes",
                vec![caption("p", "Refresh the session and compare again.")],
            );
        }
        let (mut view, changes, pending) = self.comparison();
        if view.is_empty() {
            view.push(caption(
                "p",
                "All changes are already present on the server.",
            ));
        }
        view.push(row(vec![
            command("Discard draft", "s:discard"),
            command("Save to server", "s:publish")
                .class("primary")
                .disabled(pending || changes.is_empty()),
        ]));
        sheet("Review offline changes", view)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> App {
        App {
            logged_in: true,
            workspace: json!({"id":"w","user_id":"u","role":"owner"}),
            selected: json!({"id":"c/s","campaign_id":"c"}),
            tab: "Transcript".into(),
            transcript: json!({"id":"s","campaign_id":"c","live":false,"version":3,
                "lines":[{"id":"r","speaker":"A","text":"Line","actor":null,"tag":"ic","notes":[]},
                         {"id":"f","source":"Foundry"}]}),
            ..Default::default()
        }
    }
    fn respond(app: &mut App, ok: bool, data: &Value) {
        app.offline_result(&json!({"ticket":app.offline.ticket,"ok":ok,"data":data}).to_string());
    }
    fn enter(app: &mut App) {
        app.load_offline();
        assert_eq!(app.effects[0]["scope"], json!(["u", "w", "c", "s"]));
        respond(app, true, &Value::Null);
        app.action("x:status", "");
        app.action("x:pause", "");
        assert!(app.campaign_paused());
        app.action("s:edit:0", "");
        app.set("text", "Corrected");
        app.action("s:save", "");
    }
    #[test]
    fn corrections_commit_locally_then_compare_against_new_grants_and_version() {
        let mut app = fixture();
        enter(&mut app);
        assert_eq!(app.modal, "s:edit");
        assert_eq!(app.transcript["lines"][0]["text"], "Line");
        assert!(app.effects.iter().all(|e| e["kind"] != "request"));
        let stored = app.effects.last().expect("storage effect")["data"].clone();
        assert_eq!(stored["edits"], json!({"r":{"text":["Line","Corrected"]}}));
        respond(&mut app, true, &Value::Null);
        assert!(app.modal.is_empty());
        assert_eq!(app.transcript["lines"][0]["text"], "Corrected");
        assert!(app.effects.iter().all(|e| e["kind"] != "request"));

        let mut fresh = fixture();
        fresh.transcript["version"] = json!(7);
        fresh.transcript["lines"][0]["speaker"] = json!("Changed");
        fresh.transcript["lines"][0]["text"] = json!("Conflict");
        fresh.load_offline();
        respond(&mut fresh, true, &stored);
        fresh.action("x:status", "");
        fn has_review(node: &Node) -> bool {
            node.action == "s:draft" || node.children.iter().any(has_review)
        }
        assert!(has_review(&fresh.connection_details()));
        fresh.action("s:draft", "");
        assert_eq!(fresh.modal, "s:draft");
        fresh.action("s:publish", "");
        assert!(fresh.effects.iter().all(|e| e["kind"] != "request"));
        fresh.set("choice-1", "Keep draft");
        fresh.action("s:publish", "");
        let req = fresh.effects.last().expect("save");
        assert_eq!(req["tag"], "s:draft-saved");
        assert_eq!(req["body"]["base"], 7);
        assert_eq!(
            req["body"]["changes"],
            json!([{"id":"r","text":"Corrected"}])
        );
        fresh.reply("s:draft-saved", json!({"version":8}));
        assert!(
            fresh
                .effects
                .iter()
                .any(|e| e["op"] == "write" && e["data"].is_null())
        );
    }
    #[test]
    fn removed_rows_require_a_separate_skip_before_saving_remaining_changes() {
        let mut app = fixture();
        app.load_offline();
        respond(
            &mut app,
            true,
            &json!({"stamp":"saved","edits":{
            "deleted":{"text":["old","private draft"]},
            "r":{"actor":[null,"Mara"]}}}),
        );
        app.action("s:draft", "");
        let (view, _, pending) = app.comparison();
        assert!(pending);
        assert!(!format!("{view:?}").contains("private draft"));
        app.action("s:publish", "");
        assert!(app.effects.iter().all(|e| e["kind"] != "request"));
        app.set("skip-1", "true");
        app.action("s:publish", "");
        assert_eq!(
            app.effects.last().expect("edit")["body"]["changes"],
            json!([{"id":"r","actor":"Mara"}])
        );
    }
    #[test]
    fn storage_error_keeps_unsaved_text_and_rejects_late_writes() {
        let mut app = fixture();
        enter(&mut app);
        respond(&mut app, false, &Value::Null);
        assert_eq!(app.modal, "s:edit");
        assert_eq!(app.get("text"), "Corrected");
        assert_eq!(app.transcript["lines"][0]["text"], "Line");
        app.action("s:save", "");
        app.workspace["user_id"] = json!("other");
        respond(&mut app, true, &Value::Null);
        assert_eq!(app.transcript["lines"][0]["text"], "Line");
        assert!(app.offline_bar().is_none());
    }
    #[test]
    fn inbox_uses_current_grants_and_rejects_superseded_inventory() {
        let mut app = fixture();
        app.tab = "Home".into();
        app.catalog = json!({"sessions":[app.selected]});
        app.prune_offline(false);
        let older = app.offline_index.ticket.clone();
        app.prune_offline(false);
        app.offline_result(&json!({"ticket":older,"ok":true,"data":["c/s"]}).to_string());
        assert!(app.campaign_inbox(false).is_none());
        app.offline_result(
            &json!({"ticket":app.offline_index.ticket,"ok":true,"data":["c/s"]}).to_string(),
        );
        app.action("home:inbox:drafts", "");
        let inbox = format!("{:?}", app.campaign_inbox(false));
        assert!(inbox.contains("Browser drafts · 1"));
        assert!(inbox.contains("Signing out clears"));
        app.catalog["sessions"][0]["access"]["copy"] = json!(false);
        assert!(app.campaign_inbox(false).is_none());
        app.end_session(false);
        assert!(app.effects.last().expect("logout")["user"].is_null());
        let mut signed_out = fixture();
        signed_out.logout();
        assert_eq!(signed_out.effects.last().expect("logout")["user"], "u");
    }

    #[test]
    fn offline_edit_requires_complete_speech_and_all_grants() {
        let mut app = fixture();
        for field in ["transcript", "edit", "copy"] {
            app.selected["access"][field] = json!(false);
            app.load_offline();
            assert!(app.effects.is_empty());
            app.selected["access"][field] = json!(true);
        }
        app.transcript["live"] = json!(true);
        app.load_offline();
        assert!(app.effects.is_empty());
        app.transcript["live"] = json!(false);
        app.load_offline();
        respond(&mut app, true, &Value::Null);
        app.effects.clear();
        app.stage_offline(&[json!({"id":"f","text":"changed"})]);
        assert!(app.effects.is_empty());
        app.catalog = json!({"sessions":[app.selected,{"id":"c/private","access":{"copy":false}}]});
        app.prune_offline(false);
        assert_eq!(app.effects[0]["keep"], json!(["c/s"]));
        app.prune_offline(true);
        assert_eq!(app.effects[1]["keep"], json!([]));
    }
}
