//! A live, read-only relay viewer. Never write events or player setup to PWQ.
use super::*;
mod library;

struct LiveEvent {
    offset_ms: u64,
    body: String,
}

#[derive(Default)]
pub(super) struct Relay {
    preset: Value,
    gm_key: String,
    events: std::collections::VecDeque<LiveEvent>,
    library: library::Library,
    busy: bool,
}

impl App {
    pub(crate) fn stop_relay(&mut self) {
        self.accounts.relay = Relay::default();
        self.effect(json!({"kind":"a:relay-stop"}));
    }
    fn relay_path(&self) -> String {
        format!(
            "{}/campaigns/{}/foundry-relay",
            self.root(),
            s(&self.selected, "campaign_id")
        )
    }
    pub(super) fn recheck_relay(&mut self) {
        if !self.accounts.relay.busy {
            self.request("a:relay-recheck", "GET", &self.relay_path(), Value::Null);
        }
    }
    pub(super) fn relay_reply(&mut self, tag: &str, mut data: Value) {
        if tag == "a:relay-recheck" {
            if !self.accounts.relay.busy && data != self.accounts.relay.preset {
                self.close();
                self.notice = "Relay permissions or settings changed. Reopen the relay.".into();
            }
            return;
        }
        self.open("a:relay");
        self.accounts.relay.gm_key = data
            .as_object_mut()
            .and_then(|v| v.remove("gm_secret"))
            .and_then(|v| v.as_str().map(str::to_owned))
            .unwrap_or_default();
        self.set(
            "relay-mode",
            if data["managed"] == true {
                "managed"
            } else {
                "external"
            },
        );
        self.set("relay-url", s(&data, "relay_url"));
        self.set("relay-origin", s(&data, "foundry_origin"));
        self.set("relay-world", s(&data, "world"));
        self.set(
            "relay-scope",
            if data["shared"] == true {
                "members"
            } else {
                "private"
            },
        );
        if data["configured"] != true && data["editable"] == true {
            self.set("relay-panel", "edit");
        }
        self.accounts.relay.preset = data;
        if tag == "a:relay-saved" {
            self.notice = "Relay settings saved.".into();
        }
    }
    pub(super) fn relay_action(&mut self, action: &str, value: &str) {
        if action == "a:relay" && self.selected["campaign_id"].is_string() {
            self.open("a:loading");
            self.request("a:relay", "GET", &self.relay_path(), Value::Null);
            return;
        }
        if self.modal != "a:relay" || self.accounts.relay.busy {
            return;
        }
        let relay = &self.accounts.relay;
        let d = &relay.preset;
        let edit = d["editable"] == true && self.get("relay-stream").is_empty();
        let stream =
            d["browser"] == true && self.accounts.secure && self.get("relay-panel").is_empty();
        match action {
            "a:relay-key" if edit && !relay.gm_key.is_empty() => {
                self.effect(json!({"kind":"a:copy","value":relay.gm_key}))
            }
            "a:relay-edit" if edit => self.set("relay-panel", "edit"),
            "a:relay-remove" if edit && d["configured"] == true => {
                self.set("relay-panel", "remove")
            }
            "a:relay-delete" if edit && self.get("relay-panel") == "remove" => {
                let body = json!({"base":d["revision"],"world":"","shared":false});
                self.save_relay(body);
            }
            "a:relay-save" if edit && self.get("relay-panel") == "edit" => {
                let managed = self.get("relay-mode") == "managed";
                if managed && d["managed_available"] != true {
                    return;
                }
                let world = self.get("relay-world").trim();
                let origin = self
                    .get(if managed { "relay-origin" } else { "relay-url" })
                    .trim()
                    .trim_end_matches('/');
                if !origin.starts_with("https://")
                    || origin[8..].contains(['/', '?', '#', '@'])
                    || origin.len() == 8
                {
                    self.notice =
                        "Enter an HTTPS origin without credentials, path or query.".into();
                    return;
                }
                if !(1..=64).contains(&world.len())
                    || !world
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
                {
                    self.notice =
                        "Enter a world ID with up to 64 letters, numbers, underscores or hyphens."
                            .into();
                    return;
                }
                let mut body = json!({"base":d["revision"],"world":world,"shared":self.get("relay-scope")=="members"});
                body[if managed {
                    "foundry_origin"
                } else {
                    "relay_url"
                }] = json!(origin);
                self.save_relay(body);
            }
            "a:relay-copy" | "a:relay-start" if stream => {
                let copy = action == "a:relay-copy";
                if !matches!(
                    (copy, self.get("relay-stream")),
                    (true, "") | (false, "paired")
                ) {
                    return;
                }
                self.effect(json!({"kind":action,"epoch":self.form_epoch,"relay":d["relay_url"],"world":d["world"]}));
                self.set("relay-stream", if copy { "copying" } else { "connecting" });
                self.notice.clear();
            }
            "a:relay-notify" if stream => self.relay_notification(value),
            a if stream && a.starts_with("a:relay-library") => self.library_action(a),
            _ => {}
        }
    }
    fn save_relay(&mut self, body: Value) {
        self.accounts.relay.busy = true;
        self.request("a:relay-saved", "PUT", &self.relay_path(), body);
    }
    fn relay_notification(&mut self, value: &str) {
        let Ok(msg) = serde_json::from_str::<Value>(value) else {
            return;
        };
        if msg["epoch"] != self.form_epoch {
            return;
        }
        match (s(&msg, "state"), self.get("relay-stream")) {
            ("library" | "library-ready" | "library-closed", _) => self.library_notification(msg),
            ("suspended", _) => self.close(),
            ("paired", "copying") => self.set("relay-stream", "paired"),
            ("error", "copying") => {
                self.set("relay-stream", "");
                self.notice = "Could not copy setup. Check clipboard access.".into();
            }
            ("connected", "connecting") => self.set("relay-stream", "connected"),
            ("closed", "connecting" | "connected") => {
                self.set("relay-stream", "paired");
                self.notice="Relay closed. Check Foundry approval and close other subscribers before reconnecting.".into();
            }
            ("event", "connected") => {
                let user = s(&msg, "user").chars().take(80).collect::<String>();
                let body = s(&msg, "text").chars().take(500).collect::<String>();
                let events = &mut self.accounts.relay.events;
                events.push_front(LiveEvent {
                    offset_ms: msg["offset_ms"].as_u64().unwrap_or_default(),
                    body: format!("{user} · {body}"),
                });
                events.truncate(30);
            }
            _ => {}
        }
    }
    pub(super) fn relay_modal(&self) -> Node {
        let relay = &self.accounts.relay;
        let d = &relay.preset;
        let mut rows = vec![text("strong", s(&self.selected, "campaign"))];
        if relay.busy {
            rows.push(caption("p", "Saving relay settings…"));
        } else if self.get("relay-panel") == "remove" {
            rows.push(caption("p","Remove this campaign’s relay and stop managed hosting? Copies of settings already shared cannot be recalled."));
            rows.push(command("Remove relay", "a:relay-delete").class("danger"));
        } else if self.get("relay-panel") == "edit" {
            if d["managed_available"] == true && d["managed"] != true {
                rows.push(labelled(
                    "Hosting",
                    select(
                        "relay-mode",
                        self.get("relay-mode"),
                        vec![
                            ("external".into(), "Self-hosted".into()),
                            ("managed".into(), "Managed · paid plan".into()),
                        ],
                    ),
                ));
            }
            if self.get("relay-mode") == "managed" {
                rows.push(labelled(
                    "Foundry HTTPS origin",
                    field("textinput", "relay-origin", self.get("relay-origin")),
                ));
                rows.push(caption(
                    "small",
                    "Provision using the campaign owner’s managed plan.",
                ));
            } else {
                rows.push(labelled(
                    "Relay HTTPS origin",
                    field("textinput", "relay-url", self.get("relay-url")),
                ));
            }
            rows.extend([
                labelled("Foundry world ID",field("textinput","relay-world",self.get("relay-world"))),
                labelled("Share setup with",select("relay-scope",self.get("relay-scope"),vec![
                    ("private".into(),if self.get("relay-mode")=="managed" {"Only me"} else {"Owner and GMs"}.into()),
                    ("members".into(),"Campaign members".into())])),
                caption("small","Only the relay address and world ID are shared. Each player must approve access in Foundry."),
                primary("Save relay","a:relay-save")
            ]);
        } else if d["configured"] != true {
            rows.push(caption("p", "No relay shared with this campaign."));
        } else {
            rows.push(text(
                "p",
                format!("{} · {}", s(d, "relay_url"), s(d, "world")),
            ));
            rows.push(caption(
                "small",
                if d["shared"] == true {
                    "Shared with campaign members"
                } else {
                    "Private relay settings"
                },
            ));
            if d["editable"] == true && self.get("relay-stream").is_empty() {
                if !relay.gm_key.is_empty() {
                    rows.push(caption("small","Paste the private registration key in the Foundry module as GM. Closing this panel clears the key."));
                    rows.push(command("Copy GM registration key", "a:relay-key"));
                }
                rows.push(row(vec![
                    command("Edit relay", "a:relay-edit"),
                    command("Remove relay", "a:relay-remove").class("danger"),
                ]));
            }
            if d["browser"] == true && self.accounts.secure {
                if matches!(self.get("relay-stream"), "" | "copying") {
                    rows.push(caption("small","Paste your private setup into the Foundry module and approve it. It replaces the previous player token. To browse authorised documents, also enable Allow desktop library."));
                    rows.push(
                        primary("Copy player setup", "a:relay-copy")
                            .disabled(self.get("relay-stream") == "copying"),
                    );
                } else {
                    rows.push(caption("small","Close any desktop listeners first. Closing this panel clears live events and documents."));
                    rows.push(row(vec![
                        command("Library", "a:relay-library").class(if relay.library.visible {
                            "primary"
                        } else {
                            ""
                        }),
                        command("Live events", "a:relay-library-hide")
                            .class(if relay.library.visible { "" } else { "primary" }),
                    ]));
                    if relay.library.visible {
                        self.library_rows(&mut rows);
                    } else {
                        rows.push(match self.get("relay-stream") {
                            "connected" => {
                                caption("strong", "Connected · time since first connection")
                            }
                            "connecting" => caption("small", "Connecting…"),
                            _ => primary("Connect after approval", "a:relay-start"),
                        });
                        rows.extend(relay.events.iter().map(|e| {
                            let secs = e.offset_ms / 1000;
                            text("p", format!("+{}:{:02} · {}", secs / 60, secs % 60, e.body))
                        }));
                    }
                }
            } else {
                rows.push(caption("small","Desktop setup available. Live browser access requires HTTPS and a relay origin allowed by the server."));
            }
        }
        sheet("Foundry relay", rows)
    }
}
