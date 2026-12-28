//! Room identity, consent, explicit sharing, and revocation live in the model.
//! Browser effects own the stream and encrypted local storage.
use super::*;

#[derive(Default)]
pub(super) struct Room {
    watching: bool,
    lease: String,
    expected: String,
    snapshot: Value,
    recording: String,
    pending: String,
    key: Value,
    elapsed: String,
}

impl Room {
    fn mine(&self) -> &Value {
        arr(&self.snapshot, "participants")
            .iter()
            .find(|v| v["mine"] == true)
            .unwrap_or(&Value::Null)
    }
    fn matches(&self, id: &str) -> bool {
        !id.is_empty() && self.mine()["id"] == id && self.mine()["state"] != "uploaded"
    }
}

impl App {
    fn mic_access(&self) -> bool {
        self.tab == "Audio"
            && self.can_hear_session()
            && self.can_edit_session()
            && self.selected["id"].is_string()
    }

    pub(crate) fn open_room_link(&mut self, id: &str) {
        if !self.mic_access() {
            return;
        }
        self.sessions.room = Room {
            watching: true,
            lease: self.uid(),
            expected: id.into(),
            ..Room::default()
        };
        self.mic_io("monitor", json!({}));
    }
    fn mic_io(&mut self, name: &str, mut effect: Value) {
        effect["kind"] = json!(format!("s:mic-{name}"));
        effect["path"] = json!(self.session_path());
        self.effect(effect);
    }

    fn mic_exit(&mut self) {
        self.sessions.room = Room::default();
        self.mic_io("close", json!({}));
    }

    fn room_change(&mut self, cmd: &str, body: Value) {
        let id = &self.sessions.room.expected;
        if !self.mic_access() || id.is_empty() || self.sessions.room.snapshot["room"] != *id {
            return;
        }
        let route = format!("{}/microphone/{id}", self.session_path());
        self.request(
            &format!("s:mic-{cmd}:{}", self.sessions.room.lease),
            if cmd == "revoke" { "DELETE" } else { "POST" },
            &route,
            body,
        );
    }

    pub(super) fn mic_view(&self) -> Node {
        let room = &self.sessions.room;
        if !room.watching {
            return command("Microphone room", "s:mic-open");
        }
        let data = &room.snapshot;
        let mut panel = vec![caption("h2", "Microphone room")];
        if data.is_null() {
            panel.push(caption("small", "Checking room status…"));
        } else if data["room"].is_null() {
            if data["host"] == true {
                panel.push(command("Open room for 24 hours", "s:mic-create").class("primary"));
            } else {
                panel.push(caption("p", "Ask the owner or GM to open a room."));
            }
        } else {
            let mine = room.mine();
            if !room.recording.is_empty() {
                panel.push(text(
                    "strong",
                    format!("Recording locally · {} s", room.elapsed),
                ));
                panel.push(command("Stop microphone", "s:mic-stop").class("primary"));
            } else {
                if data["host"] == true {
                    panel.push(row(vec![
                        command("Copy invitation link", "s:mic-invite"),
                        command("Revoke room", "s:mic-revoke"),
                    ]));
                }
                if !room.pending.is_empty() {
                    panel.push(caption("small", "Waiting for this operation to complete."));
                } else if mine.is_null() {
                    panel.push(caption("p","Others see your track label and recording status. Audio stays encrypted on this browser until you upload it. Keep this view open."));
                    panel.push(labelled(
                        "Public track label",
                        field("textinput", "mic-label", self.get("mic-label")),
                    ));
                    panel.push(indicator(
                        "consent",
                        "I agree to record my microphone and have permission from everyone nearby.",
                        self.get("consent") == "true",
                    ));
                    panel.push(
                        command("Start microphone", "s:mic-start")
                            .class("primary")
                            .disabled(self.get("consent") != "true"),
                    );
                } else if mine["state"] == "uploaded" {
                    panel.push(caption("p", "Shared with the session."));
                } else {
                    let meta = &data["meta"];
                    if meta["count"].is_u64() {
                        panel.push(text(
                            "p",
                            format!(
                                "Saved here · {} blocks · {} gaps",
                                meta["count"], meta["gaps"]
                            ),
                        ));
                        panel.push(command("Upload saved audio", "s:mic-upload").class("primary"));
                    } else {
                        panel.push(caption("p","No local audio found. Return to the original browser to recover a draft."));
                    }
                    panel.push(command("Discard take", "s:mic-discard"));
                }
            }
            for p in arr(data, "participants") {
                let track = s(p, "track");
                let name = track
                    .get(8..track.len().saturating_sub(33))
                    .unwrap_or("Participant");
                panel.push(text("small", format!("{} · {}", name, s(p, "state"))));
            }
        }
        if room.recording.is_empty() && room.pending.is_empty() {
            let label = if room.mine().is_null() {
                "Close microphone panel"
            } else {
                "Leave room"
            };
            panel.push(command(label, "s:mic-close"));
        }
        group("card", panel)
    }

    pub(super) fn mic_action(&mut self, cmd: &str, value: &str) {
        if !self.mic_access() {
            return;
        }
        if cmd == "mic-open" {
            self.open_room_link("");
            return;
        }
        let room = &self.sessions.room;
        if !room.watching {
            return;
        }
        match cmd {
            "mic-status" => {
                let Ok(data) = serde_json::from_str::<Value>(value) else {
                    return;
                };
                let id = s(&data, "room");
                if !room.expected.is_empty() && room.expected != id {
                    self.mic_exit();
                    self.notice = "This microphone room is closed.".into();
                    return;
                }
                if !room.recording.is_empty() {
                    let take = room.recording.clone();
                    if !arr(&data, "participants")
                        .iter()
                        .any(|p| p["mine"] == true && p["id"] == take && p["state"] == "recording")
                    {
                        self.mic_exit();
                        self.notice = "Recording ended. Reopen the room to check drafts.".into();
                        return;
                    }
                    self.room_change("tick", json!({"action":"tick","id":take}));
                }
                self.sessions.room.expected = id.into();
                self.sessions.room.snapshot = data;
            }
            "mic-invite" if room.snapshot["host"] == true => {
                let link = format!(
                    "{}/{}/{}",
                    s(&self.workspace, "id"),
                    s(&self.selected, "id"),
                    room.expected
                );
                self.mic_io("invite", json!({"link":link}));
            }
            "mic-create" if room.snapshot["host"] == true && room.snapshot["room"].is_null() => {
                self.request(
                    &format!("s:mic-opened:{}", self.sessions.room.lease),
                    "POST",
                    &format!("{}/microphone", self.session_path()),
                    json!({}),
                );
            }
            "mic-start"
                if self.get("consent") == "true"
                    && room.mine().is_null()
                    && room.pending.is_empty()
                    && !room.expected.is_empty() =>
            {
                let label = self.get("mic-label").trim().to_string();
                if label.len() > 24 || !super::audio::track_key(&label) {
                    self.notice = "Use 1–24 letters, digits, underscores or hyphens.".into();
                    return;
                }
                self.sessions.room.pending = "consent".into();
                self.set("consent", "false");
                self.room_change(
                    "consent",
                    json!({"action":"consent","label":label,"consent":true}),
                );
            }
            "mic-time" => value.clone_into(&mut self.sessions.room.elapsed),
            "mic-stop" if !room.recording.is_empty() => self.mic_io("stop", json!({})),
            "mic-stopped" if !room.recording.is_empty() => {
                let id = std::mem::take(&mut self.sessions.room.recording);
                self.room_change("stopped", json!({"action":"stop","id":id}));
            }
            "mic-revoke" | "mic-discard" | "mic-upload" => {
                let id = s(room.mine(), "id").to_owned();
                let room_id = room.expected.clone();
                self.open_session("s:room-confirm");
                self.set("room", room_id);
                self.set("take", id);
                self.set("task", cmd);
                self.set("question",match cmd{
                    "mic-revoke"=>"End this room for everyone? Unfinished drafts become unrecoverable. Shared recordings remain.",
                    "mic-discard"=>"Discard this take, including any draft on another device?",
                    _=>"Share the recording, including nearby voices, with everyone who has track access?",
                });
            }
            "mic-confirm"
                if self.modal == "s:room-confirm"
                    && self.get("room") == room.expected
                    && self.session_current() =>
            {
                let task = self.get("task").to_owned();
                let id = self.get("take").to_owned();
                let valid = room.matches(&id);
                self.close();
                match task.as_str() {
                    "mic-revoke" => self.room_change("revoke", Value::Null),
                    "mic-discard" if valid => {
                        self.sessions.room.pending = id.clone();
                        self.room_change("discard", json!({"action":"discard","id":id}));
                    }
                    "mic-upload" if valid => {
                        self.sessions.room.pending = id.clone();
                        self.room_change("recover", json!({"action":"stop","id":id}));
                    }
                    _ => {}
                }
            }
            "mic-complete" => {
                self.sessions.room.pending.clear();
                self.session_get("s:tracks", "/audio");
                self.mic_io("refresh", json!({}));
            }
            "mic-offline" => self.notice = "Room offline. Reconnecting…".into(),
            "mic-error" | "mic-closed" | "mic-close" => {
                self.mic_exit();
                if cmd != "mic-close" {
                    self.notice = "Room disconnected. Reopen it to check saved audio.".into();
                }
            }
            _ => {}
        }
    }

    pub(super) fn mic_reply(&mut self, tag: &str, data: Value) {
        if !self.mic_access() || !self.sessions.room.watching {
            return;
        }
        let Some((tag, lease)) = tag.rsplit_once(':') else {
            return;
        };
        if lease != self.sessions.room.lease {
            return;
        }
        let id = self.sessions.room.pending.clone();
        match tag {
            "s:mic-consent"
                if id == "consent" && data["id"].is_string() && data["key"].is_string() =>
            {
                self.sessions.room.pending.clear();
                self.sessions.room.recording = s(&data, "id").to_owned();
                self.sessions.room.elapsed = "0".into();
                self.mic_io("start", data);
            }
            "s:mic-recover" if self.sessions.room.matches(&id) => {
                self.sessions.room.key = data["key"].clone();
                self.room_change("approve", json!({"action":"approve","id":id}));
            }
            "s:mic-approve" if self.sessions.room.matches(&id) => {
                let key = self.sessions.room.key.take();
                self.mic_io(
                    "publish",
                    json!({"key":key,"id":id,"track":self.sessions.room.mine()["track"]}),
                );
            }
            "s:mic-discard" if !id.is_empty() => {
                self.sessions.room.pending.clear();
                self.mic_io("erase", json!({"id":id}));
                self.mic_io("refresh", json!({}));
            }
            "s:mic-revoke" => self.mic_exit(),
            "s:mic-opened" | "s:mic-stopped" => self.mic_io("refresh", json!({})),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn audio() -> App {
        App {
            tab: "Audio".into(),
            workspace: json!({"id":"w","role":"editor"}),
            selected: json!({"id":"c/s","campaign_id":"c"}),
            ..App::default()
        }
    }
    #[test]
    fn leave_requires_participation() {
        let mut app = audio();
        app.open_room_link("");
        let has_leave = |app: &App| {
            app.mic_view()
                .children
                .iter()
                .any(|n| n.text == "Leave room")
        };
        assert!(!has_leave(&app));
        app.mic_action(
            "mic-status",
            r#"{"room":"r","participants":[{"mine":true,"state":"uploaded"}]}"#,
        );
        assert!(has_leave(&app));
    }
    #[test]
    fn demo_and_denied_audio_never_poll() {
        let mut app = audio();
        app.demo = true;
        app.open_room_link("r");
        app.demo = false;
        app.selected["access"] = json!({"audio":false});
        app.open_room_link("r");
        assert!(app.effects.is_empty());
    }
    #[test]
    fn late_consent_never_starts_another_capture() {
        let mut app = audio();
        app.open_room_link("r");
        app.mic_action("mic-status", r#"{"room":"r"}"#);
        app.set("mic-label", "Robin");
        app.effects.clear();
        app.mic_action("mic-start", "");
        assert!(app.effects.is_empty());
        app.set("consent", "true");
        app.mic_action("mic-start", "");
        let tag = s(&app.effects[0], "tag").to_owned();
        app.mic_action("mic-close", "");
        app.open_room_link("r");
        app.mic_action("mic-status", r#"{"room":"r"}"#);
        app.set("consent", "true");
        app.mic_action("mic-start", "");
        app.effects.clear();
        app.mic_reply(&tag, json!({"id":"first","key":"test"}));
        assert!(app.effects.is_empty());
    }
}
