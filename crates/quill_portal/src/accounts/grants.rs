//! Explicit session and track allow-lists. An empty selection differs from
//! granting all current and future sessions or tracks.
use super::*;
const FLAGS: [(&str, &str); 5] = [
    ("transcript", "Read transcripts, highlights and references"),
    ("audio", "Play recordings"),
    ("copy", "Allow device copies and exports"),
    ("edit", "Edit transcripts and upload recordings"),
    ("publish", "Publish and replace sessions"),
];
// Keep the reviewed destination separate from mutable field values.
// A pending select event must never apply the prior member's draft.
pub(super) struct Draft {
    workspace: String,
    account: String,
    campaign: String,
    member: String,
}

impl Draft {
    fn current(&self, app: &App) -> bool {
        app.logged_in
            && app.modal == "a:access"
            && self.workspace == s(&app.workspace, "id")
            && self.account == s(&app.workspace, "user_id")
            && self.campaign == app.accounts.scope
            && app.owned(&self.campaign)
    }
}

fn editor(member: &Value) -> bool {
    matches!(s(member, "role"), "editor" | "gm")
}

fn choices(data: &Value, member: &Value, key: &str) -> Vec<(String, String)> {
    let rows = arr(data, "sessions");
    if key == "sessions" {
        rows.iter()
            .map(|r| {
                (
                    s(r, "id").into(),
                    format!("{} · {}", s(r, "name"), short(s(r, "id"))),
                )
            })
            .collect()
    } else {
        let names = rows
            .iter()
            .flat_map(|v| arr(v, "tracks"))
            .chain(arr(&member["policy"], "tracks"))
            .filter_map(Value::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        names
            .into_iter()
            .map(|name| (name.into(), name.into()))
            .collect()
    }
}

impl App {
    fn account_checked(&self, key: &str) -> bool {
        matches!(self.get(key), "true" | "1" | "on")
    }
    fn policy_member(&self) -> Option<&Value> {
        let draft = self.accounts.grant.as_ref()?;
        if !draft.current(self) || self.get("grant") != draft.member {
            return None;
        }
        arr(&self.accounts.detail, "members")
            .iter()
            .find(|v| v["user_id"] == self.get("grant"))
    }
    fn change_grant(&mut self, id: &str) {
        self.open("a:access");
        self.accounts.grant = Some(Draft {
            workspace: s(&self.workspace, "id").into(),
            account: s(&self.workspace, "user_id").into(),
            campaign: self.accounts.scope.clone(),
            member: id.into(),
        });
        self.set("grant", id);
        let Some(member) = self.policy_member().cloned() else {
            return;
        };
        let p = &member["policy"];
        for (key, _) in FLAGS {
            self.set(
                key,
                p[key].as_bool().unwrap_or(key != "publish") && (key != "edit" || editor(&member)),
            );
        }
        for key in ["sessions", "tracks"] {
            self.set(key, p[key].is_null());
            for (i, (v, _)) in choices(&self.accounts.detail, &member, key)
                .iter()
                .enumerate()
            {
                self.set(
                    &format!("{key}-{i}"),
                    arr(p, key).iter().any(|item| item == v),
                );
            }
        }
    }
    fn grant_enabled(&self, member: &Value, key: &str) -> bool {
        if member["guest_until"].is_string() && key != "transcript" {
            return false;
        }
        match key {
            "edit" => editor(member),
            "publish" => self.grant_publish(member),
            _ => true,
        }
    }
    fn grant_active(&self, member: &Value, key: &str) -> bool {
        self.account_checked(key) && self.grant_enabled(member, key)
    }
    fn grant_publish(&self, member: &Value) -> bool {
        !member["guest_until"].is_string()
            && editor(member)
            && ["transcript", "copy", "edit"]
                .iter()
                .all(|k| self.account_checked(k))
    }
    fn access_preview(&self, member: &Value) -> Node {
        let sessions = arr(&self.accounts.detail, "sessions");
        let grants = choices(&self.accounts.detail, member, "tracks")
            .into_iter()
            .enumerate()
            .filter(|(i, _)| self.account_checked(&format!("tracks-{i}")))
            .map(|(_, (track, _))| track)
            .collect::<std::collections::BTreeSet<_>>();
        let read = self.account_checked("transcript");
        let listen = self.grant_active(member, "audio");
        let mut pages = 0;
        let mut audio = 0;
        let mut examples = vec![];
        for (i, session) in sessions.iter().enumerate() {
            if !self.account_checked("sessions") && !self.account_checked(&format!("sessions-{i}"))
            {
                continue;
            }
            let tracks = arr(session, "tracks")
                .iter()
                .filter_map(Value::as_str)
                .filter(|name| listen && (self.account_checked("tracks") || grants.contains(*name)))
                .count();
            pages += usize::from(read);
            audio += tracks;
            if (read || tracks > 0) && examples.len() < 5 {
                let content = match (read, tracks > 0) {
                    (true, true) => "Transcript and audio",
                    (true, false) => "Transcript",
                    _ => "Audio",
                };
                examples.push(text("small", format!("{} · {content}", s(session, "name"))));
            }
        }
        let mut rows = vec![
            text(
                "strong",
                format!("Preview as {} · {}", s(member, "name"), s(member, "role")),
            ),
            text(
                "p",
                format!(
                    "Transcripts · {pages} of {}    Recording tracks · {audio}",
                    sessions.len()
                ),
            ),
        ];
        if pages + audio > 0 {
            rows.push(caption(
                "small",
                if self.grant_active(member, "copy") {
                    "Browser access and device copies"
                } else {
                    "Browser only · device copies disabled"
                },
            ));
        }
        if self.grant_active(member, "publish") {
            rows.push(caption(
                "small",
                if self.account_checked("sessions") {
                    "Can replace transcripts and publish new sessions"
                } else {
                    "Can replace selected transcripts only"
                },
            ));
        }
        if !examples.is_empty() {
            rows.push(caption("small", "Up to five examples after saving"));
            rows.extend(examples);
        }
        let writing = &self.accounts.detail["writing"];
        if let Some(total) = writing["total"].as_u64() {
            let everyone = writing["campaign"].as_u64().unwrap_or_default();
            let selected = writing["selected"][s(member, "user_id")]
                .as_u64()
                .unwrap_or_default();
            let gm = if member["role"] == "gm" {
                writing["gm"].as_u64().unwrap_or_default()
            } else {
                0
            };
            let visible = everyone + selected + gm;
            rows.push(text(
                "p",
                format!("Your shared writing · {visible} of {total} visible"),
            ));
            let mut reasons = format!("Campaign · {everyone}    Selected directly · {selected}");
            if member["role"] == "gm" {
                reasons.push_str(&format!("    GM only · {gm}"));
            }
            rows.push(text("small", reasons));
            rows.push(caption("small", "Saved writing includes inherited audiences. Session access does not change those audiences."));
        }
        group("card", rows)
    }

    fn grant_fields(&self, member: &Value) -> Vec<Node> {
        let mut fields = vec![labelled(
            "Member",
            select(
                "grant",
                self.get("grant"),
                arr(&self.accounts.detail, "members")
                    .iter()
                    .map(|v| {
                        (
                            s(v, "user_id").into(),
                            format!("{} · {}", s(v, "name"), s(v, "role")),
                        )
                    })
                    .collect(),
            )
            .action("a:grant-user"),
        )];
        fields.push(caption("small", if member["policy"].is_null() {
            "Inheriting role defaults. Saving creates a campaign-specific policy for this member."
        } else {
            "A campaign-specific policy overrides role defaults for this member."
        }));
        let guest = member["guest_until"].is_string();
        if guest {
            fields.push(row(vec![
                caption("small", "Guest access ends"),
                local_time(s(member, "guest_until")),
            ]));
            fields.push(caption("small","Guests can read shared writing and permitted transcripts. Playback, transcript downloads and editing stay disabled."));
        }
        let check = |key: &str, on: bool| {
            field("checkbox", key, "")
                .checked(on && self.account_checked(key))
                .disabled(!on)
        };
        for (key, title) in [("sessions", "sessions"), ("tracks", "track names")] {
            if guest && key == "tracks" {
                continue;
            }
            fields.push(label(
                &format!("All current and future {title}"),
                check(key, true),
            ));
            if !self.account_checked(key) {
                for (i, (_, name)) in choices(&self.accounts.detail, member, key)
                    .iter()
                    .enumerate()
                {
                    fields.push(label(name, check(&format!("{key}-{i}"), true)));
                }
            }
        }
        for (key, title) in FLAGS {
            let enabled = self.grant_enabled(member, key);
            fields.push(label(title, check(key, enabled)));
        }
        fields.push(self.access_preview(member));
        fields.push(caption("small", "Copy restrictions keep sessions in the browser. Readers can still retain text or audio they receive. Notebook audiences remain separate."));
        if self.guard_publish(member) {
            fields.push(label(
                &format!(
                    "Confirm {} may replace complete transcripts for these sessions.",
                    s(member, "name")
                ),
                check("confirm-publish", true),
            ));
        }
        fields.push(
            primary("Save access", "a:save-grant")
                .disabled(self.guard_publish(member) && !self.account_checked("confirm-publish")),
        );
        fields
    }
    fn guard_publish(&self, member: &Value) -> bool {
        self.grant_publish(member)
            && self.account_checked("publish")
            && member["policy"]["publish"] != true
    }
    fn save_grant(&mut self) {
        let Some(member) = self.policy_member() else {
            return;
        };
        if !self.owned(&self.accounts.scope)
            || self.guard_publish(member) && !self.account_checked("confirm-publish")
        {
            return;
        }
        let mut body = json!({"revision":member["policy"]["revision"],"role":member["role"]});
        for key in ["sessions", "tracks"] {
            body[key] = if self.account_checked(key) {
                Value::Null
            } else {
                let allowed = choices(&self.accounts.detail, member, key)
                    .into_iter()
                    .enumerate()
                    .filter(|(i, _)| self.account_checked(&format!("{key}-{i}")))
                    .map(|(_, v)| Value::String(v.0))
                    .collect();
                Value::Array(allowed)
            };
        }
        for (key, _) in FLAGS {
            body[key] = Value::Bool(self.grant_active(member, key));
        }
        self.request(
            "a:saved",
            "PUT",
            &format!(
                "{}/campaigns/{}/access/{}",
                self.root(),
                self.accounts.scope,
                s(member, "user_id")
            ),
            body,
        );
    }
    pub(super) fn grants_modal(&self) -> Node {
        let a = &self.accounts;
        let scope = self.scope_name(&a.scope);
        if self.modal == "a:access" {
            let fields = self.policy_member().map_or_else(
                || {
                    vec![caption(
                        "p",
                        "Invite a member before configuring their session access.",
                    )]
                },
                |m| self.grant_fields(m),
            );
            return dialog(&format!("Session access · {scope}"), fields);
        }
        if self.modal == "a:character" {
            let message = match self.get("operation") {
                "a:assign" => format!("Share this character with {scope}?"),
                "a:unassign" => format!("Remove this character from {scope}?"),
                _ => "Delete this private character?".into(),
            };
            return dialog(
                &message,
                vec![
                    text("strong", self.get("character")),
                    row(vec![
                        command("Cancel", "close"),
                        primary(
                            match self.get("operation") {
                                "a:assign" => "Share character",
                                "a:unassign" => "Remove character",
                                _ => "Delete character",
                            },
                            "a:character-confirm",
                        ),
                    ]),
                ],
            );
        }
        let mut rows = vec![];
        if !a.scope.is_empty() {
            rows.push(caption("h3", "Campaign members"));
            for player in list(&a.detail) {
                let mut card = vec![
                    text("strong", s(player, "name")),
                    text("small", format!("@{}", s(player, "username"))),
                ];
                if !player["mine"].is_null() || self.owned(&a.scope) {
                    card.push(command(
                        "Remove from campaign",
                        format!("a:unassign:{}", s(player, "id")),
                    ));
                }
                rows.push(group("row card", card));
            }
            if self.catalog["campaign_roles"][&a.scope]
                .as_str()
                .unwrap_or_else(|| s(&self.workspace, "role"))
                == "viewer"
                && !self.owned(&a.scope)
            {
                return dialog(&scope, rows);
            }
        }
        rows.push(caption("h3", "My characters"));
        for player in list(&a.characters) {
            if list(&a.detail).iter().any(|v| v["mine"] == player["id"]) {
                continue;
            }
            let mut card = vec![
                text("strong", s(player, "name")),
                text("small", short(s(player, "id"))),
            ];
            if !a.scope.is_empty() {
                card.push(command("Add", format!("a:assign:{}", s(player, "id"))));
            } else if player["assigned"] != true {
                card.push(
                    command("Delete", format!("a:delete-character:{}", s(player, "id")))
                        .glyph("delete"),
                );
            }
            rows.push(group("row card", card));
        }
        rows.push(labelled(
            "New private character",
            field("textinput", "name", self.get("name")),
        ));
        rows.push(primary("Add", "a:create-character"));
        dialog(
            if a.scope.is_empty() {
                "Characters"
            } else {
                &scope
            },
            rows,
        )
    }

    fn load_characters(&mut self) {
        self.request("a:characters", "GET", "/account/players", Value::Null);
    }
    pub(super) fn grants_action(&mut self, action: &str) {
        let root = self.root();
        let path = format!("{root}/campaigns/{}/players", self.accounts.scope);
        match action {
            "a:grant-user"
                if self
                    .accounts
                    .grant
                    .as_ref()
                    .is_some_and(|draft| draft.current(self)) =>
            {
                let id = self.fields.remove("grant").unwrap_or_default();
                self.change_grant(&id);
            }
            "a:save-grant" => self.save_grant(),
            "a:create-character" if !self.get("name").trim().is_empty() => self.request(
                "a:player-changed",
                "POST",
                "/account/players",
                json!({"name":self.get("name").trim()}),
            ),
            "a:character-confirm" => {
                let id = self.get("player");
                match self.get("operation") {
                    "a:assign" => {
                        self.request("a:player-changed", "POST", &path, json!({"player_id":id}))
                    }
                    "a:unassign" => self.request(
                        "a:player-changed",
                        "DELETE",
                        &format!("{path}/{id}"),
                        Value::Null,
                    ),
                    "a:delete-character" => self.request(
                        "a:player-changed",
                        "DELETE",
                        &format!("/account/players/{id}"),
                        Value::Null,
                    ),
                    _ => {}
                }
            }
            _ => {
                let Some((op, id)) = action.rsplit_once(':') else {
                    return;
                };
                match op {
                    "a:access" if self.owned(id) => {
                        self.open("a:loading");
                        self.accounts.scope = id.into();
                        self.request(
                            "a:access",
                            "GET",
                            &format!("{root}/campaigns/{id}/access"),
                            Value::Null,
                        );
                    }
                    "a:players" => {
                        self.open("a:loading");
                        self.accounts.scope = id.into();
                        self.load_characters();
                    }
                    "a:assign" | "a:unassign" | "a:delete-character" => {
                        let values = if op == "a:unassign" {
                            &self.accounts.detail
                        } else {
                            &self.accounts.characters
                        };
                        if let Some(player) = list(values).iter().find(|v| v["id"] == id) {
                            let name = s(player, "name").to_owned();
                            self.open("a:character");
                            self.set("operation", op);
                            self.set("player", id);
                            self.set("character", name);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    pub(super) fn grants_reply(&mut self, tag: &str, data: Value) {
        match tag {
            "a:access" => {
                let id = arr(&data, "members")
                    .first()
                    .map_or_else(String::new, |m| s(m, "user_id").to_owned());
                self.accounts.detail = data;
                self.change_grant(&id);
            }
            "a:player-changed" => self.load_characters(),
            "a:characters" => {
                self.accounts.characters = data;
                self.accounts.detail = Value::Null;
                if self.accounts.scope.is_empty() {
                    self.open("a:players");
                } else {
                    self.request(
                        "a:roster",
                        "GET",
                        &format!("{}/campaigns/{}/players", self.root(), self.accounts.scope),
                        Value::Null,
                    );
                }
            }
            "a:roster" => {
                self.accounts.detail = data;
                self.open("a:players");
            }
            _ => {}
        }
    }
}
