//! Explicit session and track allow-lists. An empty selection differs from
//! granting all current and future sessions or tracks.
use super::*;
const REVIEW_PAGE: usize = 5;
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

#[derive(Default)]
struct Changes {
    added: usize,
    removed: usize,
}

impl Changes {
    fn observe(&mut self, before: bool, after: bool) {
        self.added += usize::from(!before && after);
        self.removed += usize::from(before && !after);
    }
    fn append(&self, rows: &mut Vec<Node>, label: &'static str) {
        if self.added + self.removed > 0 {
            rows.push(group(
                "row access-impact",
                vec![
                    caption("small", label),
                    text("strong", format!("+{} / −{}", self.added, self.removed)),
                ],
            ));
        }
    }
}

// Compare per resource, since an exchanged grant leaves the totals unchanged.
// A null list includes future resources. An empty list grants none.
fn saved_scope<'a>(policy: &'a Value, key: &str) -> Option<std::collections::HashSet<&'a str>> {
    policy[key]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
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
        let saved = &member["policy"];
        let prior_sessions = saved_scope(saved, "sessions");
        let prior_tracks = saved_scope(saved, "tracks");
        let prior_audio = !member["guest_until"].is_string() && saved["audio"] != false;
        let mut transcript_changes = Changes::default();
        let mut track_changes = Changes::default();
        let mut pages = 0;
        let mut audio = 0;
        let mode = self.get("grant-review");
        let page = self.get("grant-page").parse::<usize>().unwrap_or_default();
        let mut details = Vec::new();
        for (i, session) in sessions.iter().enumerate() {
            let before = prior_sessions
                .as_ref()
                .is_none_or(|set| set.contains(s(session, "id")));
            let after =
                self.account_checked("sessions") || self.account_checked(&format!("sessions-{i}"));
            let had_text = before && saved["transcript"] != false;
            let has_text = after && read;
            transcript_changes.observe(had_text, has_text);
            let mut changed = had_text != has_text;
            let mut tracks = 0;
            let mut lost = 0;
            let mut gained = 0;
            for name in arr(session, "tracks").iter().filter_map(Value::as_str) {
                let was_allowed = before
                    && prior_audio
                    && prior_tracks.as_ref().is_none_or(|set| set.contains(name));
                let allowed =
                    after && listen && (self.account_checked("tracks") || grants.contains(name));
                track_changes.observe(was_allowed, allowed);
                changed |= was_allowed != allowed;
                lost += usize::from(was_allowed && !allowed);
                gained += usize::from(!was_allowed && allowed);
                tracks += usize::from(allowed);
            }
            pages += usize::from(after && read);
            audio += tracks;
            if match mode {
                "changed" => changed,
                "hidden" => !has_text && tracks == 0,
                _ => has_text || tracks > 0,
            } {
                details.push((session, had_text, has_text, tracks, gained, lost));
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
        transcript_changes.append(&mut rows, "Transcripts added / removed");
        track_changes.append(&mut rows, "Recording tracks added / removed");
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
        if read || listen {
            rows.push(caption(
                "small",
                if self.account_checked("sessions") {
                    "Future sessions follow these access rules."
                } else {
                    "New sessions require an explicit grant."
                },
            ));
        }
        if !sessions.is_empty() {
            rows.push(labelled(
                "Review sessions",
                select(
                    "grant-review",
                    mode,
                    vec![
                        ("".into(), "Visible after saving".into()),
                        ("changed".into(), "Access changes".into()),
                        ("hidden".into(), "No transcript or audio".into()),
                    ],
                )
                .action("a:grant-review"),
            ));
            let page_count = details.len().div_ceil(REVIEW_PAGE);
            let current = page.min(page_count.saturating_sub(1));
            if details.is_empty() {
                rows.push(caption("small", "No sessions match this view."));
            }
            for &(session, had_text, has_text, tracks, gained, lost) in
                details.iter().skip(current * REVIEW_PAGE).take(REVIEW_PAGE)
            {
                let content = match (has_text, tracks > 0) {
                    (true, true) => "Transcript and audio",
                    (true, false) => "Transcript",
                    (false, true) => "Audio",
                    (false, false) => "No transcript or audio",
                };
                rows.push(text(
                    "strong",
                    format!("{} · {content}", s(session, "name")),
                ));
                let mut reason = match (had_text, has_text) {
                    (true, false) => "Transcript removed",
                    (false, true) => "Transcript added",
                    _ => "",
                }
                .to_owned();
                if gained + lost > 0 || tracks > 0 {
                    if !reason.is_empty() {
                        reason.push_str(" · ");
                    }
                    reason.push_str(&format!(
                        "Tracks · {tracks} of {}",
                        arr(session, "tracks").len()
                    ));
                    if gained + lost > 0 {
                        reason.push_str(&format!(" (+{gained} / −{lost})"));
                    }
                }
                if !reason.is_empty() {
                    rows.push(text("small", reason));
                }
            }
            if page_count > 1 {
                rows.push(row(vec![
                    command(
                        "Previous",
                        format!("a:grant-page:{}", current.saturating_sub(1)),
                    )
                    .disabled(current == 0),
                    text("small", format!("{} / {page_count}", current + 1)),
                    command("Next", format!("a:grant-page:{}", current + 1))
                        .disabled(current + 1 == page_count),
                ]));
            }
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
        let role_source = match s(member, "role_source") {
            "workspace" => Some("Workspace role"),
            "campaign" => Some("Campaign role"),
            _ => None, // Older servers report the effective role only.
        };
        if let Some(origin) = role_source {
            fields.push(row(vec![
                caption("small", origin),
                text("strong", s(member, "role")),
            ]));
        }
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
                let items = choices(&self.accounts.detail, member, key);
                let search = format!("grant-search-{key}");
                let query = self.get(&search).trim().to_lowercase();
                if items.len() > REVIEW_PAGE {
                    let hint = if key == "sessions" {
                        "Find a session"
                    } else {
                        "Find a recording track"
                    };
                    fields.push(field("search", &search, self.get(&search)).hint(hint));
                }
                // Keep original choice indices so filtering does not remap or
                // clear a grant hidden by the current search.
                let mut shown = 0;
                for (i, (_, name)) in items.iter().enumerate() {
                    if items.len() > REVIEW_PAGE
                        && !query.is_empty()
                        && !name.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    shown += 1;
                    fields.push(label(name, check(&format!("{key}-{i}"), true)));
                }
                if shown < items.len() {
                    fields.push(text(
                        "small",
                        format!(
                            "Showing {shown} of {} · Hidden selections are preserved",
                            items.len()
                        ),
                    ));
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
        if self.modal == "a:level" {
            let mut options = vec![("".into(), "Not set".into())];
            options.extend((1..=20).map(|n| (n.to_string(), n.to_string())));
            return dialog(
                &format!("Character level · {scope}"),
                vec![
                    text("strong", self.get("character")),
                    labelled("Level", select("level", self.get("level"), options)),
                    row(vec![
                        command("Cancel", "a:level-cancel"),
                        primary("Save", "a:level-save"),
                    ]),
                ],
            );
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
                let level = player["level"].as_u64();
                if player["can_set_level"] == true {
                    let action = format!("a:level:{}", s(player, "id"));
                    card.push(match level {
                        Some(n) => button(format!("Level {n}"), action),
                        None => command("Set level", action),
                    });
                } else if let Some(level) = level {
                    card.push(text("small", format!("Level {level}")));
                }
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
            "a:grant-review" if self.policy_member().is_some() => self.set("grant-page", 0),
            "a:save-grant" => self.save_grant(),
            "a:create-character" if !self.get("name").trim().is_empty() => self.request(
                "a:player-changed",
                "POST",
                "/account/players",
                json!({"name":self.get("name").trim()}),
            ),
            "a:level-cancel" if self.modal == "a:level" => self.open("a:players"),
            "a:level-save" if self.modal == "a:level" => {
                let id = self.get("player");
                let Some(player) = list(&self.accounts.detail)
                    .iter()
                    .find(|row| row["id"] == id && row["can_set_level"] == true)
                else {
                    return;
                };
                let level = match self.get("level") {
                    "" => None,
                    raw => match raw.parse::<u8>() {
                        Ok(n @ 1..=20) => Some(n),
                        _ => return,
                    },
                };
                let body = json!({"expected":player["level"],"level":level});
                if body["expected"] == body["level"] {
                    self.open("a:players");
                } else {
                    self.request("a:player-changed", "PUT", &format!("{path}/{id}"), body);
                }
            }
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
                    "a:grant-page" if self.policy_member().is_some() => {
                        if let Ok(page) = id.parse::<usize>()
                            && page
                                < arr(&self.accounts.detail, "sessions")
                                    .len()
                                    .div_ceil(REVIEW_PAGE)
                        {
                            self.set("grant-page", page);
                        }
                    }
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
                    "a:level" if self.modal == "a:players" => {
                        if let Some(player) = list(&self.accounts.detail)
                            .iter()
                            .find(|row| row["id"] == id && row["can_set_level"] == true)
                        {
                            let name = s(player, "name").to_owned();
                            let level = player["level"].as_u64();
                            self.open("a:level");
                            self.set("character", name);
                            self.set("player", id);
                            if let Some(n) = level {
                                self.set("level", n);
                            }
                        }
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
