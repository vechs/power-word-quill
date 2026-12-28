//! A signed-in tab can review one invitation per short-lived channel. The
//! rendezvous worker never sees the invitation or the user's credentials.
use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Bridge {
    channels: HashMap<u64, (String, bool)>,
    pub(super) pending: Option<String>,
}

impl App {
    pub(super) fn bridge_action(&mut self, action: &str, value: &str) -> bool {
        match action {
            "a:fragment" => {
                // Invalidate any in-flight preview for the previous URL. Preserve
                // unrelated forms, including sign-in attempts and private drafts.
                if self.modal == "a:review"
                    || (self.logged_in && self.modal.is_empty() && self.tab != "Preferences")
                {
                    self.close();
                }
                let code = invitation(value, "").unwrap_or_default();
                self.remember_invite(code.into());
                if code.is_empty() {
                    self.notice = "This invitation has expired or is unavailable.".into();
                } else if !self.logged_in {
                    self.effect(json!({"kind":"a:find"}));
                } else if self.modal.is_empty() && self.tab != "Preferences" {
                    self.review_invite();
                } else {
                    self.notice =
                        "Invitation received. Review it after finishing this task.".into();
                }
            }
            "a:channel" if self.logged_in => {
                if let Ok(msg) = serde_json::from_str(value) {
                    self.peer_request(&msg);
                }
            }
            "a:drop" => {
                if let Ok(id) = value.parse::<u64>() {
                    self.accounts.bridge.channels.remove(&id);
                }
            }
            _ if self.logged_in => return false,
            "a:found"
                if self.modal.is_empty()
                    && self.get("username").is_empty()
                    && self.get("password").is_empty() =>
            {
                self.send_peer("preview")
            }
            "a:accept" | "a:decline" if self.modal == "a:review" => self.send_peer(&action[2..]),
            "a:result" => {
                if let Some(task) = self.accounts.bridge.pending.take() {
                    let msg: Value = serde_json::from_str(value).unwrap_or_default();
                    if msg["status"].is_number() || msg.get("result").is_none() {
                        if self.modal == "a:review" {
                            self.close();
                        }
                        if msg["status"] == 404 {
                            self.remember_invite(String::new());
                        }
                        self.notice = "Invitation unavailable. Sign in to try again.".into();
                    } else if task == "preview" {
                        if self.modal.is_empty()
                            && self.get("username").is_empty()
                            && self.get("password").is_empty()
                        {
                            self.accounts_reply("a:preview", msg["result"].clone());
                        }
                    } else {
                        if self.modal == "a:review" {
                            self.close();
                        }
                        self.remember_invite(String::new());
                        self.notice = if task == "accept" {
                            "Invitation accepted. Return to your signed-in tab."
                        } else {
                            "Invitation declined."
                        }
                        .into();
                    }
                }
            }
            _ => return false,
        }
        true
    }
    fn send_peer(&mut self, action: &str) {
        if self.accounts.invite.is_empty() || self.accounts.bridge.pending.is_some() {
            return;
        }
        self.accounts.bridge.pending = Some(action.into());
        self.effect(
            json!({"kind":"a:send","message":{"action":action,"invitation":self.accounts.invite}}),
        );
    }
    fn peer_request(&mut self, msg: &Value) {
        let Some(id) = msg["id"].as_u64() else {
            return;
        };
        let Some(code) = invitation(s(msg, "invitation"), "") else {
            return;
        };
        let op = s(msg, "action");
        let channels = &mut self.accounts.bridge.channels;
        let path = match op {
            "preview" if channels.len() < 64 && !channels.contains_key(&id) => {
                channels.insert(id, (code.into(), false));
                "/join/preview"
            }
            "accept" | "decline" => {
                let Some((bound, ready)) = channels.get_mut(&id) else {
                    return;
                };
                if !*ready || bound != code {
                    return;
                }
                *ready = false;
                if op == "accept" {
                    "/join"
                } else {
                    "/join/decline"
                }
            }
            _ => return,
        };
        self.request(
            &format!("a:peer:{id}:{op}"),
            "POST",
            path,
            json!({"invitation":code}),
        );
    }
    pub(super) fn peer_reply(&mut self, tag: &str, data: &Value, status: Option<u16>) {
        let Some((id, op)) = tag[7..].split_once(':') else {
            return;
        };
        let Ok(id) = id.parse::<u64>() else {
            return;
        };
        let Some((_, ready)) = self.accounts.bridge.channels.get_mut(&id) else {
            return;
        };
        *ready = op == "preview" && status.is_none();
        let done = !*ready;
        if done {
            self.accounts.bridge.channels.remove(&id);
        }
        self.effect(json!({"kind":"a:respond","id":id,"done":done,"message":{"result":data,"status":status}}));
        if status.is_none() && op == "accept" {
            if self.modal.is_empty() {
                self.accounts.preferred = s(data, "id").into();
                self.fetch_spaces();
            } else {
                self.notice = "Invitation accepted. Reload to see your workspace.".into();
            }
        }
    }
}
