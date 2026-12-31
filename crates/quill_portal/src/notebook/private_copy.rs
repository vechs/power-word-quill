//! One explicit browser note to one Only Me publication. Keep the binding
//! and field digests in IndexedDB with the private item, never on the wire.
use super::*;
use sha2::{Digest, Sha256};
use uuid::Uuid;

const FIELDS: [&str; 2] = ["title", "text"];
const STALE: &str = "The note or its permissions changed. Reopen the notebook to compare again.";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Review,
    CheckServer,
    CheckBrowser,
    Reserving,
    Publishing,
    Saving,
}

pub(super) struct Review {
    ticket: String,
    epoch: u64,
    server: Value,
    choices: [Option<bool>; 2], // true selects browser, false selects server
    phase: Phase,
}

fn digest(note: &Value, field: &str) -> Value {
    json!(Sha256::digest(s(note, field).as_bytes()).as_slice())
}

fn valid_id(id: &str) -> bool {
    Uuid::parse_str(id).is_ok_and(|v| !v.is_nil() && v.to_string() == id)
}

fn plain(note: &Value) -> bool {
    valid_id(s(note, "id"))
        && note["kind"] == "note"
        && note["visibility"] == "private"
        && (1..9_007_199_254_740_991).contains(&version(note))
        && !s(note, "title").trim().is_empty()
        && s(note, "title").len() <= 240
        && !s(note, "text").trim().is_empty()
        && s(note, "text").len() <= 1_048_576
        && !s(note, "text").contains("![[image:")
}

fn status(local: &Value, server: &Value, key: &str) -> &'static str {
    if version(server) == 0 {
        return "New server document";
    }
    if local[key] == server[key] {
        return "In sync";
    }
    if local["only_me"].is_null() || version(&local["only_me"]) == 0 {
        return "Different copies";
    }
    match (
        local["only_me"][key] == digest(local, key),
        local["only_me"][key] == digest(server, key),
    ) {
        (false, true) => "Changed in this browser",
        (true, false) => "Changed on the server",
        _ => "Both changed · choose a version",
    }
}

// Store the destination in the private note before creating a server row.
// Advancing the local revision makes simultaneous tabs contend on the same
// IndexedDB version. A new browser visit can only reuse this destination.
fn reserve(local: &Value, server: &Value, scope: &str) -> Value {
    let mut item = local.clone();
    item["version"] = json!(version(local) + 1);
    item["only_me"] = json!({
        "scope":scope, "local":local["id"], "author":local["author"],
        "server":server["id"], "version":0, "pending":true,
    });
    item
}

impl App {
    pub(super) fn linkable_private(&self, m: &Value) -> bool {
        self.tab == "Notebook"
            && self.administration_available()
            && !self.campaign_paused()
            && self.private_allowed()
            && self.notebook.scope == self.note_scope()
            && m["local"] == true
            && self.owned_note(m)
            && plain(m)
    }
    fn local_for_link(&self) -> Option<&Value> {
        (self.modal == "n:bind" && self.notebook.current == self.notebook.anchor.id)
            .then(|| self.anchored())
            .flatten()
            .filter(|v| self.linkable_private(v))
    }
    fn eligible_target(&self, m: &Value) -> bool {
        plain(m)
            && self.owned_note(m)
            && m["local"] != true
            && m["private_sync"] == true
            && m["has_source"] == false
            && m["has_image"] == false
            && m["pending_edits"] == 0
            && ["recipients", "secrets", "images", "tags", "related"]
                .iter()
                .all(|k| arr(m, k).is_empty())
            && m["private_relations"]
                .as_object()
                .is_none_or(|o| o.is_empty())
            && !self.notebook.private.iter().any(|p| {
                p["id"] == m["id"]
                    || (p["id"] != self.notebook.anchor.id && p["only_me"]["server"] == m["id"])
            })
    }

    fn begin_binding(&mut self, target: &str) {
        let Some(local) = self.local_for_link() else {
            return;
        };
        let binding = &local["only_me"];
        let pending = binding["pending"] == true && binding["version"] == 0;
        if !binding.is_null()
            && (binding["scope"] != self.note_scope()
                || binding["local"] != local["id"]
                || binding["author"] != local["author"]
                || binding["server"] != target
                || !valid_id(target)
                || (!pending && version(binding) == 0))
        {
            return;
        }
        let server = if target == "new" && binding.is_null() {
            json!({"id":self.uid(),"version":0})
        } else if pending && !self.items.iter().any(|m| m["id"] == target) {
            // A missing response is ambiguous. The create-only write checks
            // authorisation, collisions and tombstones under the same lock.
            json!({"id":target,"version":0})
        } else {
            let Some(server) = self
                .items
                .iter()
                .find(|m| m["id"] == target && self.eligible_target(m))
            else {
                return;
            };
            if !binding.is_null()
                && (version(server) < version(binding)
                    || (version(server) == version(binding)
                        && FIELDS.iter().any(|k| binding[*k] != digest(server, k))))
            {
                return;
            }
            server.clone()
        };
        let choices = FIELDS.map(|k| (local[k] == server[k]).then_some(true));
        self.notebook.binding = Some(Review {
            ticket: self.uid(),
            epoch: self.form_epoch,
            server,
            choices,
            phase: Phase::Review,
        });
    }

    fn checked_review(&self) -> Option<(&Value, &Review)> {
        let local = self.local_for_link()?;
        let review = self.notebook.binding.as_ref()?;
        if review.epoch != self.form_epoch {
            return None;
        }
        let server = &review.server;
        if version(server) > 0
            && !self
                .items
                .iter()
                .any(|m| m == server && self.eligible_target(m))
        {
            return None;
        }
        Some((local, review))
    }

    pub(super) fn binding_view(&self) -> Node {
        let title = "Link private copy";
        let Some(local) = self.local_for_link() else {
            return sheet(title, vec![caption("p", STALE)]);
        };
        let linked = !local["only_me"].is_null();
        let mut body = vec![
            text(
                "small",
                format!(
                    "Author · {} · Browser revision {}",
                    s(local, "author"),
                    version(local)
                ),
            ),
            text("strong", s(local, "title")),
            caption(
                "p",
                "Only the title and body can move. Attachments, sources, tags, links, secret blocks and discussion stay where they are.",
            ),
        ];
        if local["only_me"]["pending"] == true
            && self
                .notebook
                .binding
                .as_ref()
                .is_none_or(|r| r.phase == Phase::Review)
        {
            body.push(caption("p", "Previous save interrupted. Review this destination before confirming. Unlinking keeps any server copy."));
        }
        if linked
            && self
                .notebook
                .binding
                .as_ref()
                .is_none_or(|r| r.phase == Phase::Review)
        {
            body.push(command("Unlink private copy", "n:bind:unlink"));
        }
        if self.notebook.binding.is_none() && !linked {
            body.push(command("New Only Me note", "n:bind:target:new"));
            for m in self.items.iter().filter(|m| self.eligible_target(m)) {
                body.push(button(
                    format!(
                        "{} · Only Me · v{} · {}",
                        s(m, "title"),
                        version(m),
                        s(m, "id")
                    ),
                    format!("n:bind:target:{}", s(m, "id")),
                ));
            }
            return sheet(title, body);
        }
        let Some((_, review)) = self.checked_review() else {
            body.push(caption("p", STALE));
            return sheet(title, body);
        };
        let server = &review.server;
        body.push(text(
            "small",
            format!(
                "Only Me · {} · Server revision {}",
                s(server, "id"),
                version(server)
            ),
        ));
        if review.phase != Phase::Review {
            body.push(caption("p","Checking and saving this pair. If interrupted, refresh and check both copies before trying again."));
            return sheet(title, body);
        }
        if version(server) > 0 && server["private_pull"] != true {
            body.push(caption("p","Copying from this server document is disabled. You can replace it with browser text."));
        }
        for (i, key) in FIELDS.iter().copied().enumerate() {
            body.push(row(vec![
                caption("strong", if i == 0 { "Title" } else { "Body" }),
                caption("small", status(local, server, key)),
            ]));
            body.push(text("p", s(local, key)));
            if version(server) > 0 && local[key] == server[key] {
                continue;
            }
            body.push(
                command("Use browser", format!("n:bind:browser:{i}"))
                    .checked(review.choices[i] == Some(true)),
            );
            if version(server) > 0 {
                body.push(text("p", s(server, key)));
                body.push(
                    command("Use server", format!("n:bind:server:{i}"))
                        .checked(review.choices[i] == Some(false))
                        .disabled(server["private_pull"] != true),
                );
            }
        }
        body.push(
            command("Confirm both copies", "n:bind:apply")
                .class("primary")
                .disabled(review.choices.contains(&None)),
        );
        sheet(title, body)
    }

    pub(super) fn binding_action(&mut self, op: &str, arg: &str, value: &str) {
        if op == "open"
            && self.modal.is_empty()
            && self.note(arg).is_some_and(|m| self.linkable_private(m))
            && self.anchor_note(arg)
        {
            self.notebook.current = arg.into();
            self.open("n:bind");
            self.notebook.binding = None;
            let id = self
                .anchored()
                .map(|m| s(&m["only_me"], "server").to_owned())
                .unwrap_or_default();
            if !id.is_empty() {
                self.begin_binding(&id);
            }
            return;
        }
        let Some(local) = self.local_for_link() else {
            return;
        };
        if op == "target" && self.notebook.binding.is_none() && local["only_me"].is_null() {
            self.begin_binding(arg);
            return;
        }
        if !local["only_me"].is_null()
            && self
                .notebook
                .binding
                .as_ref()
                .is_none_or(|r| r.phase == Phase::Review)
        {
            if op == "unlink" {
                self.confirm_note(
                    "Remove this browser link and keep both notes?",
                    "n:bind:detach",
                );
                return;
            }
            if op == "detach" {
                let mut item = local.clone();
                item["version"] = json!(version(local) + 1);
                if let Some(o) = item.as_object_mut() {
                    o.remove("only_me");
                }
                self.local_note(&json!({"id":local["id"],"base":version(local),"item":item}));
                return;
            }
        }
        let Some((local, r)) = self.checked_review() else {
            return;
        };
        match r.phase {
            Phase::Review if op == "apply" && !r.choices.contains(&None) => {
                let tag = format!("n:binding:verify:{}", r.ticket);
                self.set_phase(Phase::CheckServer);
                self.note_request(&tag, "GET", &self.materials_path(), Value::Null);
            }
            Phase::Review
                if op == "browser" || (op == "server" && r.server["private_pull"] == true) =>
            {
                if let Some(r) = self.notebook.binding.as_mut()
                    && let Some(choice) =
                        arg.parse::<usize>().ok().and_then(|i| r.choices.get_mut(i))
                {
                    *choice = Some(op == "browser");
                }
            }
            Phase::CheckBrowser if op == "checked" && arg == r.ticket => {
                let rows = serde_json::from_str::<Vec<Value>>(value).unwrap_or_default();
                if !rows.iter().any(|m| m == local) {
                    self.notice = STALE.into();
                    return;
                }
                if version(&r.server) == 0 && local["only_me"].is_null() {
                    let scope = self.note_scope();
                    let item = reserve(local, &r.server, &scope);
                    let change = json!({"id":local["id"],"base":version(local),"item":item});
                    let tag = format!("n:bind:reserved:{}", r.ticket);
                    self.set_phase(Phase::Reserving);
                    self.effect(json!({"kind":"n:local","scope":scope,"change":change,"tag":tag}));
                    return;
                }
                self.publish_binding();
            }
            Phase::Reserving if op == "reserved" && arg == r.ticket && value == "[]" => {
                // Acknowledge the successful compare-and-swap before any HTTP
                // write. Ignore late replies after a switch, edit or dismissal.
                let item = reserve(local, &r.server, &self.note_scope());
                let Some(row) = self
                    .notebook
                    .private
                    .iter_mut()
                    .find(|v| v["id"] == item["id"])
                else {
                    return;
                };
                self.notebook.anchor.base = version(&item);
                *row = item;
                self.publish_binding();
            }
            _ => {}
        }
    }

    fn publish_binding(&mut self) {
        let Some((local, r)) = self.checked_review() else {
            return;
        };
        let mut body = json!({"base":version(&r.server),"kind":"note","visibility":"private","create_only":version(&r.server)==0,
                    "recipients":[],"tags":[],"related":[],"images":[],"png":"","expected_related":[],"private_relations":{}});
        for (key, choice) in FIELDS.into_iter().zip(r.choices) {
            body[key] = if choice == Some(true) {
                local[key].clone()
            } else {
                r.server[key].clone()
            };
        }
        if FIELDS.iter().all(|k| body[*k] == r.server[*k]) {
            self.save_binding(version(&r.server));
        } else {
            let path = format!(
                "{}/{}/private-sync",
                self.materials_path(),
                s(&r.server, "id")
            );
            let tag = format!("n:binding:saved:{}", r.ticket);
            self.set_phase(Phase::Publishing);
            self.note_request(&tag, "PUT", &path, body);
        }
    }

    fn set_phase(&mut self, phase: Phase) {
        if let Some(r) = self.notebook.binding.as_mut() {
            r.phase = phase;
        }
    }
    pub(super) fn binding_reply(&mut self, tag: &str, data: &Value) {
        let Some((_, r)) = self.checked_review() else {
            return;
        };
        let server = &r.server;
        if r.phase == Phase::CheckServer && tag == format!("n:binding:verify:{}", r.ticket) {
            let Some(rows) = data.as_array() else { return };
            let current = rows.iter().find(|m| m["id"] == server["id"]);
            if (version(server) == 0 && current.is_some())
                || (version(server) > 0 && current != Some(server))
            {
                self.notice = STALE.into();
                return;
            }
            let tag = format!("n:bind:checked:{}", r.ticket);
            self.set_phase(Phase::CheckBrowser);
            self.effect(
                json!({"kind":"n:local","scope":self.note_scope(),"change":null,"tag":tag}),
            );
        } else if r.phase == Phase::Publishing
            && tag == format!("n:binding:saved:{}", r.ticket)
            && version(data) == version(server) + 1
        {
            self.save_binding(version(data));
        }
    }

    fn save_binding(&mut self, revision: u64) {
        let Some((local, r)) = self.checked_review() else {
            return;
        };
        let mut item = local.clone();
        let mut binding = json!({"scope":self.note_scope(),"local":local["id"],"author":local["author"],"server":r.server["id"],"version":revision});
        for (key, choice) in FIELDS.into_iter().zip(r.choices) {
            if choice == Some(false) {
                item[key] = r.server[key].clone();
            }
            binding[key] = digest(&item, key);
        }
        item["only_me"] = binding;
        item["version"] = json!(version(local) + 1);
        let change = json!({"id":local["id"],"base":version(local),"item":item});
        self.set_phase(Phase::Saving);
        self.local_note(&change);
    }
}
