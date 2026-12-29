//! Inline public handout review. The browser retains the one-time code only
//! until a matching request has passed the current reader and account checks.
use super::*;
use quill_design::handout::{self, Action};
use uuid::Uuid;

const UNKNOWN: &str =
    "Link status unknown. Check your full sign-in and refresh before trying again.";

pub(super) struct Panel {
    id: String,
    base: u64,
    scope: String,
    epoch: u64,
    ticket: String,
    state: State,
}

enum State {
    Waiting(Action),
    Notice(&'static str),
    Ready,
    Live(Uuid, jiff::Timestamp, CopyStatus),
    Confirm(Uuid),
}

#[derive(PartialEq, Eq)]
enum CopyStatus {
    Existing,
    Pending,
    Copied,
    Failed,
}

fn grant(data: &Value) -> Option<(Uuid, jiff::Timestamp)> {
    Some((
        s(data, "id").parse().ok()?,
        s(data, "expires").parse().ok()?,
    ))
}

impl App {
    fn link_author(&self, item: &Value) -> bool {
        self.tab == "Notebook"
            && self.administration_available()
            && !self.campaign_paused()
            && self.modal.is_empty()
            && self.can_reveal(item)
            && self.workspace["user_id"].is_string()
            && item["kind"] == "handout"
            && item["visibility"] == "campaign"
            && version(item) > 0
    }

    fn panel_for(&self, item: &Value) -> Option<&Panel> {
        self.notebook.public_link.as_ref().filter(|panel| {
            self.link_author(item)
                && panel.id == s(item, "id")
                && panel.base == version(item)
                && panel.scope == self.note_scope()
                && panel.epoch == self.form_epoch
        })
    }

    fn reviewed_link(&self, ticket: &str) -> Option<&Panel> {
        let panel = self.panel_for(self.note(&self.notebook.current)?)?;
        (panel.ticket == ticket).then_some(panel)
    }

    pub(super) fn public_link_view(&self, item: &Value) -> Option<Node> {
        if !self.link_author(item) {
            return None;
        }
        let Some(panel) = self.panel_for(item) else {
            return Some(row(vec![command(
                Action::Check.label(),
                format!("n:public:check:{}", s(item, "id")),
            )]));
        };
        let ticket = &panel.ticket;
        let (message, action) = match &panel.state {
            State::Waiting(_) => (caption("p", "Contacting server…"), None),
            State::Notice(msg) => (caption("p", msg), None),
            State::Ready => (
                caption("p", handout::WARNING),
                Some((Action::Issue, "issue")),
            ),
            State::Live(_, expires, status) => {
                let status = match status {
                    CopyStatus::Existing => "Public link",
                    CopyStatus::Pending => "Copying link…",
                    CopyStatus::Copied => "Link copied",
                    CopyStatus::Failed => {
                        "Link created but copying failed. Revoke it before creating another."
                    }
                };
                (
                    text(
                        "p",
                        format!(
                            "{status} · Expires {}",
                            expires.strftime("%Y-%m-%d %H:%M UTC")
                        ),
                    ),
                    Some((Action::ReviewRevoke, "review")),
                )
            }
            State::Confirm(_) => (
                caption("p", handout::REVOKE),
                Some((Action::Revoke, "revoke")),
            ),
        };
        let mut controls = vec![];
        if let Some((action, op)) = action {
            controls.push(command(action.label(), format!("n:public:{op}:{ticket}")));
        }
        controls.push(command("Close", format!("n:public:close:{ticket}")));
        Some(group(
            "public-handout",
            vec![
                text("strong", format!("Public link · Version {}", panel.base)),
                message,
                row(controls),
            ],
        ))
    }

    pub(super) fn public_link_action(&mut self, op: &str, key: &str, value: &str) {
        let (id, base, action, revoke) = if op == "check" {
            let Some(item) = self.note(key).filter(|item| self.link_author(item)) else {
                return;
            };
            (key.to_owned(), version(item), Action::Check, None)
        } else {
            let Some(panel) = self.reviewed_link(key) else {
                return;
            };
            match (&panel.state, op) {
                (_, "close") => {
                    self.notebook.public_link = None;
                    return;
                }
                (State::Ready, "issue") => (panel.id.clone(), panel.base, Action::Issue, None),
                (State::Confirm(id), "revoke") => {
                    (panel.id.clone(), panel.base, Action::Revoke, Some(*id))
                }
                (State::Live(id, _, _), "review") => {
                    let id = *id;
                    if let Some(p) = self.notebook.public_link.as_mut() {
                        p.state = State::Confirm(id);
                    }
                    return;
                }
                (State::Live(_, _, CopyStatus::Pending), "copy") => {
                    if let Some(Panel {
                        state: State::Live(_, _, status),
                        ..
                    }) = self.notebook.public_link.as_mut()
                    {
                        *status = if value == "ok" {
                            CopyStatus::Copied
                        } else {
                            CopyStatus::Failed
                        };
                    }
                    return;
                }
                _ => return,
            }
        };
        let root = format!("{}/{id}/public-link", self.materials_path());
        let ticket = self.uid();
        self.notebook.current.clone_from(&id);
        self.notebook.public_link = Some(Panel {
            id,
            base,
            scope: self.note_scope(),
            epoch: self.form_epoch,
            ticket: ticket.clone(),
            state: State::Waiting(action),
        });
        let tag = format!("n:public:{op}:{ticket}");
        if let Some(link) = revoke {
            self.request(&tag, "DELETE", &format!("{root}/{link}"), Value::Null);
        } else if action == Action::Issue {
            self.request(
                &tag,
                "POST",
                &root,
                json!({"base":base,"minutes":handout::MINUTES,"confirm_public":true}),
            );
        } else {
            self.request(&tag, "GET", &root, Value::Null);
        }
    }

    pub(super) fn public_link_reply(&mut self, tag: &str, data: &Value) {
        let Some((prefix, ticket)) = tag.rsplit_once(':') else {
            return;
        };
        let Some(panel) = self.reviewed_link(ticket) else {
            return;
        };
        let state = match (&panel.state, prefix) {
            (State::Waiting(Action::Check), "n:public:check") if version(data) == panel.base => {
                if let Some((id, expires)) = grant(data) {
                    State::Live(id, expires, CopyStatus::Existing)
                } else if !data["id"].is_null() {
                    State::Notice(UNKNOWN)
                } else if data["enabled"] != true {
                    State::Notice("Public links are disabled on this server.")
                } else if data["eligible"] != true {
                    State::Notice("This handout and your campaign access must both allow copying.")
                } else {
                    State::Ready
                }
            }
            (State::Waiting(Action::Issue), "n:public:issue") if version(data) == panel.base => {
                if let Some((id, expires)) = grant(data) {
                    self.effect(json!({"kind":"n:copy-handout","link":id,"tag":format!("n:public:copy:{ticket}")}));
                    State::Live(id, expires, CopyStatus::Pending)
                } else {
                    State::Notice(UNKNOWN)
                }
            }
            (State::Waiting(Action::Revoke), "n:public:revoke") if data.is_null() => {
                State::Notice("Public link revoked.")
            }
            (State::Waiting(_), _) => State::Notice(UNKNOWN),
            _ => return,
        };
        if let Some(p) = self.notebook.public_link.as_mut() {
            p.state = state;
        }
    }
}
