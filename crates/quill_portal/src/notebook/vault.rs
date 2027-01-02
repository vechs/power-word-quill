//! Explicit recovery copies for the author's private writing. Never serialize
//! the editor, audience, linked sources, attachments, or secret blocks.
use super::*;
use quill_design::sync::FieldChange;
use std::collections::HashSet;

/// The browser returns identifiers only. Never read a draft payload before
/// reopening the current authorised version of its document.
#[derive(Default)]
pub(super) struct Index {
    scope: String,
    ticket: String,
    ids: HashSet<String>,
    page: usize,
}

const PAGE: usize = 6;

#[derive(Default)]
pub(super) struct Vault {
    ticket: String,
    epoch: u64,
    ready: bool,
    saved: Value,
    pending: Option<Value>,
    // Local-only snapshots of fields the user explicitly chose to replace.
    staged: [Option<String>; 2],
}

const FIELDS: [(&str, &str, &str, &str); 2] = [
    ("title", "n:title", "Title", "n:writing:title"),
    ("text", "n:text", "Text", "n:writing:text"),
];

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

    // Match local keys against the current campaign's authorised catalogue.
    // Never fetch a stored body just to list a recovery target.
    pub(crate) fn writing_drafts(&self) -> Vec<&Value> {
        let index = &self.notebook.writing_index;
        if index.ids.is_empty() || index.scope != self.note_scope() || self.role() == "viewer" {
            return Vec::new();
        }
        let shadowed: HashSet<_> = self.notebook.private.iter().map(|m| s(m, "id")).collect();
        self.items
            .iter()
            .filter(|m| {
                self.eligible_writing(m)
                    && index.ids.contains(s(m, "id"))
                    && !shadowed.contains(s(m, "id"))
            })
            .collect()
    }

    pub(crate) fn writing_overview(&self) -> Vec<Node> {
        if !matches!(self.tab.as_str(), "Notebook" | "Knowledge") {
            return Vec::new();
        }
        let index = &self.notebook.writing_index;
        let available: Vec<_> = self
            .writing_drafts()
            .into_iter()
            .filter(|m| (self.tab == "Knowledge") == (m["kind"] == "knowledge"))
            .collect();
        if available.is_empty() {
            return Vec::new();
        }
        let pages = available.len().div_ceil(PAGE);
        let page = index.page.min(pages - 1);
        let mut rows = vec![row(vec![
            caption("strong", "Browser drafts"),
            text("span", available.len().to_string()),
        ])];
        rows.extend(available.into_iter().skip(page * PAGE).take(PAGE).map(|m| {
            button(s(m, "title"), format!("n:edit:{}", s(m, "id")))
                .glyph(quill_design::Glyph::CloudOffline.path())
        }));
        if pages > 1 {
            rows.push(row(vec![
                command("Previous", "n:writing:previous").disabled(page == 0),
                text("span", format!("{} / {pages}", page + 1)),
                command("Next", "n:writing:next").disabled(page + 1 >= pages),
            ]));
        }
        vec![group("card", rows)]
    }

    pub(crate) fn prune_writing(&mut self) {
        self.notebook.writing_index = Index::default();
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
        let ticket = self.uid();
        self.effect(json!({"kind":"draft","op":"purge","scope":[self.workspace["user_id"],self.workspace["id"],self.selected["campaign_id"],"writing"],"keep":keep,"ticket":ticket}));
        self.notebook.writing_index = Index {
            ticket,
            scope: self.note_scope(),
            ..Index::default()
        };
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
        let index = &mut self.notebook.writing_index;
        if !index.ticket.is_empty() && result["ticket"] == index.ticket {
            index.ticket.clear();
            if result["ok"] == true {
                index.ids = arr(result, "data")
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect();
            }
            return true;
        }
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
        v.staged = [None, None];
        v.saved = pending.unwrap_or_else(|| result["data"].take());
        let present = v.saved.is_object();
        let scope = self.note_scope();
        if self.notebook.writing_index.scope != scope {
            self.notebook.writing_index = Index {
                scope,
                ..Index::default()
            };
        }
        let id = &self.notebook.anchor.id;
        if present {
            self.notebook.writing_index.ids.insert(id.clone());
        } else {
            self.notebook.writing_index.ids.remove(id);
        }
        self.notebook.writing_index.page = 0;
        true
    }

    // An unchanged server revision doesn't mean the editor is untouched:
    // typing can race the encrypted read, or continue after saving offline.
    fn compare_writing(&self) -> bool {
        let saved = &self.notebook.vault.saved;
        saved.is_object()
            && (saved["base"] != self.notebook.anchor.base
                || self.anchored().is_some_and(|original| {
                    FIELDS.iter().any(|&(key, field, _, _)| {
                        let editor = self.get(field);
                        editor != s(original, key) && editor != s(saved, key)
                    })
                }))
    }

    fn writing_choices(&self) -> [bool; 2] {
        let v = &self.notebook.vault;
        std::array::from_fn(|i| {
            let (key, field, _, _) = FIELDS[i];
            v.staged[i].as_deref() == Some(self.get(field))
                && FieldChange::compare(
                    v.saved["original"][key].as_str(),
                    s(&v.saved, key),
                    self.get(field),
                ) != FieldChange::KeepEditor
        })
    }

    fn writing_comparison(&self, nodes: &mut Vec<Node>) {
        let saved = &self.notebook.vault.saved;
        let choices = self.writing_choices();
        for (i, (key, field, title, action)) in FIELDS.into_iter().enumerate() {
            let original = saved["original"][key].as_str();
            let draft = s(saved, key);
            let editor = self.get(field);
            let delta = FieldChange::compare(original, draft, editor);
            if delta == FieldChange::KeepEditor {
                continue;
            }
            let mut lines = vec![caption("strong", title)];
            if delta == FieldChange::Conflict
                && let Some(before) = original
            {
                lines.extend([caption("small", "Original"), text("p", before)]);
            }
            lines.extend([
                caption("small", "Editor"),
                text("p", editor),
                caption("small", "Browser draft"),
                text("p", draft),
                button(
                    format!("{} · {}", self.message("Use draft"), self.message(title)),
                    action,
                )
                .checked(choices[i])
                .glyph(if choices[i] {
                    quill_design::Glyph::Check.path()
                } else {
                    ""
                }),
            ]);
            nodes.push(group("card", lines));
        }
        nodes.push(command("Stage choices", "n:writing:stage").disabled(!choices.contains(&true)));
    }

    pub(super) fn writing_controls(&self) -> Vec<Node> {
        if !self.writing_current() {
            return vec![];
        }
        let v = &self.notebook.vault;
        let mut nodes = vec![caption(
            "small",
            "Save the original and edited title and text on this browser. Signing out clears these drafts.",
        )];
        if !v.ready || !v.ticket.is_empty() {
            return nodes;
        }
        if v.saved.is_object() {
            let changed = v.saved["base"] != self.notebook.anchor.base;
            if self.compare_writing() {
                self.writing_comparison(&mut nodes);
            } else {
                nodes.push(caption("strong", "Browser draft"));
                nodes.push(text("strong", s(&v.saved, "title")));
                nodes.push(text("p", s(&v.saved, "text")));
                nodes.push(command("Restore text", "n:writing:restore"));
            }
            nodes.push(command("Discard browser draft", "n:writing:discard"));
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
        if self.modal == "x:status" {
            let index = &mut self.notebook.writing_index;
            match action {
                "previous" => index.page = index.page.saturating_sub(1),
                "next" if index.page + 1 < index.ids.len().div_ceil(PAGE) => index.page += 1,
                _ => {}
            }
            return;
        }
        let v = &self.notebook.vault;
        if !v.ready || !v.ticket.is_empty() || !self.writing_current() {
            return;
        }
        let saved = &v.saved;
        let current = saved.is_object() && saved["base"] == self.notebook.anchor.base;
        let changed = self.compare_writing();
        match action {
            "title" | "text" if changed => {
                let i = usize::from(action == "text");
                let (key, field, _, _) = FIELDS[i];
                let editor = self.get(field);
                if FieldChange::compare(saved["original"][key].as_str(), s(saved, key), editor)
                    != FieldChange::KeepEditor
                {
                    self.notebook.vault.staged[i] =
                        (!self.writing_choices()[i]).then(|| editor.to_owned());
                }
            }
            "stage" if changed && self.writing_choices().contains(&true) => self.confirm_note(
                "Replace the selected fields in this editor?",
                "n:writing:apply",
            ),
            "apply" if changed => {
                let choices = self.writing_choices();
                for (i, (key, field, _, _)) in FIELDS.into_iter().enumerate() {
                    if choices[i] {
                        self.set(field, s(&self.notebook.vault.saved, key).to_owned());
                    }
                }
                self.notebook.vault.staged = [None, None];
            }
            "discard" if saved.is_object() => {
                self.confirm_note("Delete this browser draft?", "n:writing:delete")
            }
            "delete" if saved.is_object() => self.writing_io(Some(Value::Null)),
            "restore" if current && !changed => self.confirm_note(
                "Replace this editor’s title and text with the browser draft?",
                "n:writing:load",
            ),
            "load" if current && !changed => {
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
                let Some(original) = self.anchored() else {
                    return;
                };
                self.writing_io(Some(
                    json!({"base":self.notebook.anchor.base,"title":title,"text":text,
                        "original":{"title":original["title"],"text":original["text"]}}),
                ));
            }
            _ => {}
        }
    }
}
