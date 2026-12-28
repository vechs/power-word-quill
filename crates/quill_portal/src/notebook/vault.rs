//! Explicit recovery copies for the author's private writing. Never serialize
//! the editor, audience, linked sources, attachments, or secret blocks.
use super::*;

#[derive(Default)]
pub(super) struct Vault {
    ticket: String,
    epoch: u64,
    ready: bool,
    saved: Value,
    pending: Option<Value>,
}

impl App {
    fn eligible_writing(&self, m: &Value) -> bool {
        self.logged_in
            && !self.demo
            && self.workspace["user_id"].is_string()
            && self.workspace["id"].is_string()
            && self.selected["campaign_id"].is_string()
            && self.selected["access"]["copy"] != false
            && self.owned_note(m)
            && m["local"] != true
            && m["visibility"] == "private"
            && version(m) > 0
            && m["id"].is_string()
            && (m["kind"] == "note" || m["kind"] == "knowledge")
    }

    pub(crate) fn retain_writing(&mut self) {
        self.items = self
            .items
            .iter()
            .filter(|m| self.eligible_writing(m))
            .map(|m| {
                let mut copy = json!({});
                for key in [
                    "id",
                    "version",
                    "kind",
                    "author",
                    "visibility",
                    "title",
                    "text",
                ] {
                    copy[key] = m[key].clone();
                }
                copy
            })
            .collect();
    }
    pub(crate) fn paused_writing(&self) -> Vec<Node> {
        self.items
            .iter()
            .filter(|m| {
                self.eligible_writing(m) && (self.tab == "Knowledge") == (m["kind"] == "knowledge")
            })
            .map(|m| button(s(m, "title"), format!("n:edit:{}", s(m, "id"))).glyph("edit"))
            .collect()
    }

    pub(crate) fn prune_writing(&mut self) {
        if self.demo
            || !self.logged_in
            || !self.workspace["user_id"].is_string()
            || !self.workspace["id"].is_string()
            || !self.selected["campaign_id"].is_string()
            || self.selected["access"]["copy"] == false
        {
            return;
        }
        let keep: Vec<_> = self
            .items
            .iter()
            .filter(|m| self.eligible_writing(m))
            .map(|m| s(m, "id"))
            .collect();
        self.effect(json!({"kind":"draft","op":"purge","scope":[self.workspace["user_id"],self.workspace["id"],self.selected["campaign_id"],"writing"],"keep":keep}));
    }

    fn writing_current(&self) -> bool {
        self.modal == "n:edit"
            && self.anchored().is_some_and(|m| self.eligible_writing(m))
            && self.get("n:visibility") == "private"
            && self.get("n:home") != "true"
    }

    pub(super) fn open_writing(&mut self) {
        self.notebook.vault = Vault::default();
        if self.writing_current() {
            self.writing_io(None);
        }
    }
    fn writing_io(&mut self, mut change: Option<Value>) {
        let ticket = self.uid();
        if let Some(d) = change.as_mut().filter(|v| !v.is_null()) {
            d["stamp"] = json!(ticket);
        }
        let a = &self.notebook.anchor;
        self.effect(json!({"kind":"draft","op":if change.is_none(){"read"}else{"write"},
            "scope":[self.workspace["user_id"],self.workspace["id"],self.selected["campaign_id"],"writing",a.id],
            "ticket":ticket,"previous":s(&self.notebook.vault.saved,"stamp"),"data":change}));
        let v = &mut self.notebook.vault;
        v.ticket = ticket;
        v.pending = change;
        v.epoch = self.form_epoch;
    }
    pub(crate) fn writing_result(&mut self, result: &mut Value) -> bool {
        let v = &self.notebook.vault;
        if v.ticket.is_empty() || result["ticket"] != v.ticket {
            return false;
        }
        if v.epoch != self.form_epoch || !self.writing_current() {
            return true;
        }
        let v = &mut self.notebook.vault;
        v.ticket.clear();
        let pending = v.pending.take();
        if result["ok"] != true {
            self.notice="Browser draft unavailable. Check storage or reopen to check for another tab’s changes.".into();
            return true;
        }
        if pending.is_some() {
            self.notice = if pending.as_ref().is_some_and(Value::is_null) {
                "Browser draft discarded."
            } else {
                "Draft saved on this browser. Your server copy is unchanged."
            }
            .into();
        }
        v.ready = true;
        v.saved = pending.unwrap_or_else(|| result["data"].take());
        true
    }

    pub(super) fn writing_controls(&self) -> Vec<Node> {
        if !self.writing_current() {
            return vec![];
        }
        let v = &self.notebook.vault;
        let mut nodes = vec![caption(
            "small",
            "Save just title and text on this browser. Changes stay separate until you save to the server. Signing out clears these drafts.",
        )];
        if !v.ready || !v.ticket.is_empty() {
            return nodes;
        }
        if v.saved.is_object() {
            let changed = v.saved["base"] != self.notebook.anchor.base;
            nodes.push(caption(
                "strong",
                if changed {
                    "Server revision changed. Compare and copy your edits manually."
                } else {
                    "Browser draft"
                },
            ));
            nodes.push(text("strong", s(&v.saved, "title")));
            nodes.push(text("p", s(&v.saved, "text")));
            nodes.push(row(vec![
                command("Restore text", "n:writing:restore").disabled(changed),
                command("Discard browser draft", "n:writing:discard"),
            ]));
            if changed {
                return nodes;
            }
        }
        nodes.push(
            command("Save text offline", "n:writing:save")
                .glyph(quill_design::Glyph::CloudOffline.path()),
        );
        nodes
    }
    pub(super) fn writing_action(&mut self, action: &str) {
        let v = &self.notebook.vault;
        if !v.ready || !v.ticket.is_empty() || !self.writing_current() {
            return;
        }
        let saved = &v.saved;
        let current = saved["base"] == self.notebook.anchor.base;
        match action {
            "discard" if saved.is_object() => {
                self.confirm_note("Delete this browser draft?", "n:writing:delete")
            }
            "delete" if saved.is_object() => self.writing_io(Some(Value::Null)),
            "restore" if current => self.confirm_note(
                "Replace this editor’s title and text with the browser draft?",
                "n:writing:load",
            ),
            "load" if current => {
                let saved = saved.clone();
                self.set("n:text", s(&saved, "text"));
                self.set("n:title", s(&saved, "title"));
            }
            "save" if current => {
                self.confirm_note("Replace the previous browser draft?", "n:writing:write")
            }
            "save" | "write" if current || saved.is_null() => {
                let (title, text) = (self.get("n:title"), self.get("n:text"));
                if title.len() > 240 || text.len() > 1_048_576 {
                    self.notice = "Shorten the title or body first.".into();
                    return;
                }
                self.writing_io(Some(
                    json!({"base":self.notebook.anchor.base,"title":title,"text":text}),
                ));
            }
            _ => {}
        }
    }
}
