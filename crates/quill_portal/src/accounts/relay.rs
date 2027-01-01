//! Live viewer with separate, explicit consent to record public room rolls.
use super::*;
use quill_design::vtt::{Capability, Provider, supports};
use sha2::{Digest, Sha256};
mod library;
mod onboarding;

struct LiveEvent {
    offset_ms: u64,
    body: String,
    roll: Option<Value>,
}

// Only public roll facts cross the explicit download boundary. Never
// forward raw frames, display names, chat, stable IDs or speaker labels.
fn public_roll(msg: &Value) -> Option<Value> {
    let kind = s(msg, "event_kind");
    if !matches!(
        kind,
        "roll"
            | "attack"
            | "damage"
            | "spell"
            | "check"
            | "save"
            | "initiative"
            | "healing"
            | "action"
            | "hero_point"
    ) {
        return None;
    }
    let total = msg["total"]
        .as_i64()
        .filter(|v| v.unsigned_abs() <= i32::MAX as u64)?;
    let mut roll = json!({"kind":kind,"total":total});
    if let Some(face) = msg["d20"].as_u64().filter(|v| (1..=20).contains(v)) {
        roll["d20"] = json!(face);
    }
    Some(roll)
}

#[derive(Default)]
pub(super) struct Relay {
    preset: Value,
    gm_key: String,
    setup: onboarding::Setup,
    events: std::collections::VecDeque<LiveEvent>,
    library: library::Library,
    busy: bool,
    clock_session: String,
    clock_sample: Option<u64>,
    room_offset_ms: Option<u64>,
    recording_room: Option<(String, u64)>,
    recording: bool,
    saved: usize,
    pending: usize,
}

impl App {
    pub(crate) fn stop_relay(&mut self) {
        self.accounts.relay = Relay::default();
        self.effect(json!({"kind":"a:relay-stop"}));
    }
    fn relay_path(&self) -> String {
        format!(
            "{}/campaigns/{}/vtt",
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
        if tag == "a:relay-recorded" {
            let relay = &mut self.accounts.relay;
            relay.pending = relay.pending.saturating_sub(1);
            relay.saved += usize::from(data["saved"] == true);
            return;
        }
        if tag == "a:relay-clock" {
            if self.modal == "a:relay"
                && data["room"].as_str().is_some_and(|v| !v.is_empty())
                && self.selected["id"] == self.accounts.relay.clock_session
                && let (Some(opened), Some(now)) = (data["opened"].as_u64(), data["now"].as_u64())
                && let Some(elapsed) = now.checked_sub(opened).filter(|e| *e < 86_400_000)
            {
                self.accounts.relay.clock_sample = Some(elapsed);
                if arr(&data, "participants")
                    .iter()
                    .any(|p| p["state"] == "recording")
                {
                    self.accounts.relay.recording_room =
                        Some((s(&data, "room").to_owned(), opened));
                }
                self.effect(json!({"kind":"a:relay-align","epoch":self.form_epoch}));
            }
            return;
        }
        if tag == "a:relay-recheck" {
            if !self.accounts.relay.busy && data != self.accounts.relay.preset {
                self.close();
                self.notice = "Relay permissions or settings changed. Reopen the relay.".into();
            }
            return;
        }
        let id = s(&data, "provider");
        if !matches!(id, "none" | "")
            && (Provider::from_id(id).is_none()
                || supports(id, Capability::Library) != (data["configured"] == true))
        {
            self.close();
            self.notice = "This virtual tabletop requires a newer client.".into();
            return;
        }
        self.open("a:relay");
        // Opening the Library from Foundry selects its pane. Pairing only
        // copies setup. The reader socket still needs a separate user action.
        if tag == "a:relay-browse" {
            self.set("relay-browse", "true");
        }
        self.set(
            "relay-provider",
            if data["provider"] == "owlbear" {
                "owlbear"
            } else if data["configured"] == true {
                "foundry"
            } else {
                "none"
            },
        );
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
        if data["configured"] != true && data["provider"] != "owlbear" && data["editable"] == true {
            self.set("relay-panel", "edit");
        }
        self.accounts.relay.setup = onboarding::Setup::default();
        self.accounts.relay.preset = data;
        if tag == "a:relay-saved" {
            self.notice = "Relay settings saved.".into();
        }
    }
    pub(super) fn relay_action(&mut self, action: &str, value: &str) {
        if (action == "a:relay" || (action == "a:relay-browse" && self.tab == "Foundry"))
            && self.selected["campaign_id"].is_string()
        {
            self.open("a:loading");
            self.request(action, "GET", &self.relay_path(), Value::Null);
            return;
        }
        if self.modal != "a:relay" || self.accounts.relay.busy {
            return;
        }
        let relay = &self.accounts.relay;
        let d = &relay.preset;
        let edit = d["editable"] == true && self.get("relay-stream").is_empty();
        let stream = d["browser"] == true
            && self.accounts.secure
            && self.get("relay-panel").is_empty()
            && (d["managed"] != true || d["shared"] == true);
        match action {
            a if a.starts_with("a:relay-guide")
                && matches!(self.get("relay-stream"), "" | "paired")
                && self.get("relay-panel").is_empty() =>
            {
                self.setup_action(a)
            }
            "a:relay-notify" if relay.setup.active() => self.relay_notification(value),
            "a:relay-key" if edit && !relay.gm_key.is_empty() => {
                self.effect(json!({"kind":"a:copy","value":relay.gm_key}))
            }
            "a:relay-edit" if edit => self.set("relay-panel", "edit"),
            "a:relay-remove" if edit && (d["configured"] == true || d["provider"] == "owlbear") => {
                self.set("relay-panel", "remove")
            }
            "a:relay-delete" if edit && self.get("relay-panel") == "remove" => {
                let body = json!({"provider":"none","base":d["revision"]});
                self.save_relay(body);
            }
            "a:relay-save" if edit && self.get("relay-panel") == "edit" => {
                if self.get("relay-provider") == "owlbear" && d["configured"] != true {
                    let body = json!({"provider":"owlbear","base":d["revision"]});
                    self.save_relay(body);
                    return;
                }
                if self.get("relay-provider") != "foundry" {
                    return;
                }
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
                let mut body = json!({"provider":"foundry","base":d["revision"],"world":world,"shared":self.get("relay-scope")=="members"});
                body[if managed {
                    "foundry_origin"
                } else {
                    "relay_url"
                }] = json!(origin);
                self.save_relay(body);
            }
            "a:relay-copy" | "a:relay-start" if stream => {
                if relay.setup.active() {
                    if action != "a:relay-copy" {
                        return;
                    }
                    self.setup_action("a:relay-guide-done");
                }
                let d = &self.accounts.relay.preset;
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
            "a:relay-record" if stream && self.can_record_rolls() => {
                self.record_rolls(!relay.recording);
            }
            "a:relay-export" if stream && self.selected["access"]["copy"] != false => {
                let rolls = relay
                    .events
                    .iter()
                    .rev()
                    .filter_map(|e| {
                        let mut row = e.roll.clone()?;
                        row["offset_ms"] = json!(
                            e.offset_ms
                                .saturating_add(relay.room_offset_ms.unwrap_or_default())
                        );
                        Some(row)
                    })
                    .collect::<Vec<_>>();
                if !rolls.is_empty() {
                    let clock = if relay.room_offset_ms.is_some() {
                        "room"
                    } else {
                        "listener"
                    };
                    self.effect(json!({"kind":"a:relay-download","data":{"version":1,"clock":clock,"rolls":rolls}}));
                }
            }
            "a:relay-notify" if stream => self.relay_notification(value),
            a if stream && a.starts_with("a:relay-library") => self.library_action(a),
            _ => {}
        }
    }
    fn can_record_rolls(&self) -> bool {
        let relay = &self.accounts.relay;
        self.tab == "Foundry"
            && self.get("relay-stream") == "connected"
            && self.editor()
            && self.selected["id"] == relay.clock_session
            && ["edit", "transcript", "audio", "copy"]
                .iter()
                .all(|k| self.selected["access"][k] != false)
            && relay.recording_room.is_some()
            && relay.room_offset_ms.is_some()
    }
    fn record_rolls(&mut self, enabled: bool) {
        self.accounts.relay.recording = enabled;
        self.effect(json!({"kind":"a:relay-record","enabled":enabled,"epoch":self.form_epoch}));
    }
    fn record_roll(&mut self, msg: &Value, offset: u64, mut roll: Value) {
        let relay = &self.accounts.relay;
        let Some((room, opened)) = &relay.recording_room else {
            return;
        };
        let Some(at) = relay
            .room_offset_ms
            .and_then(|n| n.checked_add(offset))
            .filter(|n| *n < 86_400_000)
        else {
            return;
        };
        let id = s(msg, "event_id");
        if !(1..=64).contains(&id.len())
            || !id
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'-' | b'_'))
        {
            return;
        }
        if relay.pending >= 32 {
            self.record_rolls(false);
            self.notice =
                "Roll recording stopped. Too many pending writes. Check saved rolls.".into();
            return;
        }
        // Deduplicate the same public message across independent listeners.
        // No raw ID or stable cross-room identifier leaves this browser.
        let digest = Sha256::digest(format!(
            "{}\0{}\0{}\0{}",
            room,
            s(&relay.preset, "relay_url"),
            s(&relay.preset, "world"),
            id
        ));
        roll["fingerprint"] = json!(digest.as_slice());
        roll["room"] = json!(room);
        roll["opened_ms"] = json!(opened);
        roll["offset_ms"] = json!(at);
        roll["revision"] = relay.preset["revision"].clone();
        self.accounts.relay.pending += 1;
        self.request(
            "a:relay-recorded",
            "POST",
            &format!("{}/foundry-rolls", self.session_path()),
            roll,
        );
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
            ("library" | "library-ready" | "library-closed" | "library-refresh", _) => {
                self.library_notification(msg)
            }
            ("setup-check", "" | "paired") => self.accounts.relay.setup.receive(&msg),
            ("suspended", _) => self.close(),
            ("paired", "copying") => {
                self.set("relay-stream", "paired");
                self.accounts.relay.library.visible = self.get("relay-browse") == "true";
            }
            ("error", "copying") => {
                self.set("relay-stream", "");
                self.notice = "Could not copy setup. Check clipboard access.".into();
            }
            ("connected", "connecting") => {
                self.set("relay-stream", "connected");
                // Pin the optional room clock to the selected session once.
                // Never start a microphone, join a room or adopt a later room.
                let id = s(&self.selected, "id");
                if self.tab == "Foundry"
                    && self.editor()
                    && self.selected["access"]["edit"] != false
                    && self.selected["access"]["audio"] != false
                    && !id.is_empty()
                    && self.selected["notebook"] != true
                    && self.accounts.relay.clock_session.is_empty()
                {
                    self.accounts.relay.clock_session = id.to_owned();
                    self.request(
                        "a:relay-clock",
                        "GET",
                        &format!("{}/microphone", self.session_path()),
                        Value::Null,
                    );
                }
            }
            ("align", "connected") => {
                // Align all events to the same midpoint estimate. Reject a
                // slow sample and keep elapsed time monotonic across retries.
                let relay = &mut self.accounts.relay;
                if self.selected["id"] == relay.clock_session
                    && relay.room_offset_ms.is_none()
                    && let Some(elapsed) = relay.clock_sample.take()
                    && let Some(rtt) = msg["roundtrip_ms"].as_u64().filter(|v| *v <= 2_000)
                {
                    relay.room_offset_ms = elapsed.checked_sub(rtt / 2);
                }
            }
            ("closed", "connecting" | "connected") => {
                self.accounts.relay.recording = false;
                self.set("relay-stream", "paired");
                self.notice="Relay closed. Check Foundry approval and close other subscribers before reconnecting.".into();
            }
            ("event", "connected") => {
                let user = s(&msg, "user").chars().take(80).collect::<String>();
                let body = s(&msg, "text").chars().take(500).collect::<String>();
                let events = &mut self.accounts.relay.events;
                let Some(offset_ms) = msg["offset_ms"].as_u64() else {
                    return;
                };
                let offset_ms = events
                    .front()
                    .map_or(offset_ms, |last| last.offset_ms.max(offset_ms));
                let roll = public_roll(&msg);
                events.push_front(LiveEvent {
                    offset_ms,
                    roll: roll.clone(),
                    body: format!("{user} · {body}"),
                });
                events.truncate(30);
                if self.accounts.relay.recording
                    && self.can_record_rolls()
                    && let Some(roll) = roll
                {
                    self.record_roll(&msg, offset_ms, roll);
                }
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
        } else if relay.setup.active() {
            return self.setup_view(rows);
        } else if self.get("relay-panel") == "remove" {
            if d["provider"] == "owlbear" {
                rows.push(caption("p", "Remove Owlbear Rodeo from this campaign?"));
                rows.push(command("Remove tabletop", "a:relay-delete").class("danger"));
            } else {
                rows.push(caption("p","Remove this campaign’s relay and stop managed hosting? Copies of settings already shared cannot be recalled."));
                rows.push(command("Remove relay", "a:relay-delete").class("danger"));
            }
        } else if self.get("relay-panel") == "edit" {
            rows.push(labelled(
                "Virtual tabletop",
                select(
                    "relay-provider",
                    self.get("relay-provider"),
                    std::iter::once(("none".into(), "None".into()))
                        .chain(Provider::ALL.map(|p| (p.id().into(), p.label().into())))
                        .collect(),
                ),
            ));
            if self.get("relay-provider") != "foundry" {
                if self.get("relay-provider") == "owlbear" && d["configured"] != true {
                    rows.push(caption(
                        "small",
                        "Preview selected character labels locally. No live relay or publishing.",
                    ));
                    rows.push(primary("Use Owlbear Rodeo", "a:relay-save"));
                } else if d["configured"] == true || d["provider"] == "owlbear" {
                    rows.push(command("Remove relay", "a:relay-remove").class("danger"));
                } else {
                    rows.push(caption("small", "No relay shared with this campaign."));
                }
                return sheet("Virtual tabletop", rows);
            }
            if d["configured"] != true {
                rows.push(caption("small","Use the world ID from Foundry, which can differ from its title. Save the relay to open the connector setup guide."));
            }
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
                    "Enter the Foundry server address without a path. Hosting uses the campaign owner’s plan.",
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
                    ("private".into(),"Only me".into()),
                    ("members".into(),"Campaign members".into())])),
                caption("small","Only the relay address and world ID are shared. Each player must approve access in Foundry."),
                primary("Save relay","a:relay-save")
            ]);
        } else if supports(s(d, "provider"), Capability::CharacterSelection) {
            rows.push(caption("h3", Provider::Owlbear.label()));
            if self.role() != "owner" {
                rows.push(caption(
                    "p",
                    "Only a campaign GM can preview an Owlbear selection.",
                ));
                if d["editable"] == true {
                    rows.push(command("Change tabletop", "a:relay-edit"));
                }
                return sheet("Virtual tabletop", rows);
            }
            rows.push(caption("small","Paste a reviewed character selection from the PWQ extension. This preview is private and clears when closed."));
            let raw = self.get("relay-selection");
            rows.push(labelled(
                "Character selection",
                field("textarea", "relay-selection", raw),
            ));
            if !raw.is_empty() {
                if let Some(labels) = quill_design::vtt::owlbear_selection(raw) {
                    for name in labels {
                        rows.push(text("p", name).class("foundry-entry"));
                    }
                } else {
                    rows.push(caption(
                        "small",
                        "Use a selection with 1 to 100 character labels.",
                    ));
                }
            }
            if d["editable"] == true {
                rows.push(command("Change tabletop", "a:relay-edit"));
            }
            return sheet("Virtual tabletop", rows);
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
            if d["provider"] == "foundry" && self.get("relay-stream").is_empty() {
                rows.push(
                    command("Connect Foundry", "a:relay-guide")
                        .glyph(quill_design::Glyph::Checklist.path()),
                );
            }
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
            if d["managed"] == true && d["shared"] != true {
                rows.push(caption("small","Private hosting accepts the active GM only. Choose Campaign members to enable player registration."));
            } else if d["browser"] == true && self.accounts.secure {
                if matches!(self.get("relay-stream"), "" | "copying") {
                    rows.push(caption("small","Paste your private setup into the Foundry module and approve it. It replaces the previous player token. To browse authorised documents, also enable Allow desktop library."));
                    rows.push(
                        primary("Copy player setup", "a:relay-copy")
                            .disabled(self.get("relay-stream") == "copying"),
                    );
                } else {
                    let header = group(
                        "row foundry-top",
                        vec![
                            node("img").class("app-logo"),
                            caption("h2", "Foundry"),
                            text("strong", s(&self.selected, "campaign")).class("foundry-campaign"),
                            node("div").class("spacer"),
                            named_tool(quill_design::tools::Tool::Close, "close").key("close"),
                        ],
                    );
                    let tabs = group(
                        "row foundry-tabs",
                        vec![
                            command("Library", "a:relay-library")
                                .glyph(quill_design::Glyph::Book.path())
                                .checked(relay.library.visible),
                            command("Live events", "a:relay-library-hide")
                                .glyph(quill_design::Glyph::History.path())
                                .checked(!relay.library.visible),
                            text("small", s(d, "world")),
                        ],
                    );
                    let mut rows = vec![header, tabs];
                    if self.get("relay-stream") == "paired"
                        && !relay.library.visible
                        && d["provider"] == "foundry"
                    {
                        rows.push(
                            command("Verify connection", "a:relay-guide-check")
                                .glyph(quill_design::Glyph::Checklist.path()),
                        );
                    }
                    if self.can_record_rolls() && (!relay.library.visible || relay.recording) {
                        rows.push(caption("small","Save future public roll totals and available d20 faces to this recording on PWQ Server. Anyone with access to the room audio and transcript can see them."));
                        rows.push(row(vec![
                            command(
                                if relay.recording {
                                    "Stop recording rolls"
                                } else {
                                    "Record public rolls"
                                },
                                "a:relay-record",
                            ),
                            text(
                                "small",
                                format!("{} saved · {} pending", relay.saved, relay.pending),
                            ),
                        ]));
                    }
                    if relay.library.visible {
                        self.library_rows(&mut rows);
                    } else {
                        rows.push(match self.get("relay-stream") {
                            "connected" => caption("strong", "Connected · latest 30 events"),
                            "connecting" => caption("small", "Connecting…"),
                            _ => primary("Connect after approval", "a:relay-start"),
                        });
                        if !relay.events.is_empty() || self.get("relay-stream") == "connected" {
                            rows.push(caption(
                                "small",
                                if relay.room_offset_ms.is_some() {
                                    "Room clock · estimated from microphone room opening"
                                } else {
                                    "Listener clock · time since first connection"
                                },
                            ));
                        }
                        if self.selected["access"]["copy"] != false
                            && relay.events.iter().any(|e| e.roll.is_some())
                        {
                            rows.push(command("Download public rolls (JSON)", "a:relay-export"));
                        }
                        rows.extend(relay.events.iter().map(|e| {
                            let secs = e
                                .offset_ms
                                .saturating_add(relay.room_offset_ms.unwrap_or_default())
                                / 1000;
                            text("p", format!("+{}:{:02} · {}", secs / 60, secs % 60, e.body))
                        }));
                    }
                    rows.push(caption("small","Close any desktop listeners first. Closing this panel clears live events and documents.").class("foundry-hint"));
                    // Retain the form epoch so leaving the workspace revokes both sockets.
                    return node("section")
                        .key("page")
                        .class("foundry-workspace")
                        .children(rows);
                }
            } else {
                rows.push(caption("small","Desktop setup available. Live browser access requires HTTPS and a relay origin allowed by the server."));
            }
        }
        sheet("Foundry relay", rows)
    }
}
