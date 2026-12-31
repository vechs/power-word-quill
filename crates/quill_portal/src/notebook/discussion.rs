//! Version pinned threads. Retries reuse a comment ID only for an identical draft.
use super::editor::input;
use super::*;
use protocol::{COMMENT_PAGE, REACTIONS, system_emoji, valid_comment};
#[derive(Default)]
pub(super) struct Discussion {
    data: Value,
    emojis: Vec<Value>,
    after: usize,
    ticket: String,
    alert: Option<Value>,
    retry: Option<(String, Value)>,
    parent: Option<Value>,
    target: Option<String>,
    journal_intent: Option<JournalIntent>,
}

enum JournalIntent {
    Reply(String),
    Pick(String),
}
fn page(seq: usize) -> usize {
    seq.saturating_sub(1) / COMMENT_PAGE * COMMENT_PAGE
}
fn total(data: &Value) -> usize {
    data["total"].as_u64().unwrap_or_default() as usize
}
pub(super) fn reactions(data: &Value) -> impl Iterator<Item = &Value> {
    arr(data, "reactions")
        .iter()
        .chain(arr(data, "extra_reactions"))
}
fn valid_slug(value: &str) -> bool {
    (1..=24).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}
impl App {
    fn emoji_path(&self) -> String {
        format!(
            "{}/campaigns/{}/emojis",
            self.root(),
            s(&self.selected, "campaign_id")
        )
    }
    fn thread_request(&mut self, route: &str, extra: &str, body: Value) {
        let a = &self.notebook.anchor;
        let ticket = self.uid();
        let tag = format!("n:thread:{ticket}:{route}");
        let path = if route.starts_with("emoji") {
            self.emoji_path()
        } else {
            format!("{}/discussion", self.note_endpoint())
        };
        let mut path = format!("{path}{extra}");
        if route == "load" {
            path.push_str(&format!(
                "?base={}&after={}",
                a.base, self.notebook.discussion.after
            ));
        }
        if route == "load" || route == "emojis" {
            self.notebook.discussion.ticket = ticket;
        }
        let method = if route == "emoji-delete" {
            "DELETE"
        } else if body.is_null() {
            "GET"
        } else {
            "PUT"
        };
        self.note_request(&tag, method, &path, body);
    }
    fn load_thread(&mut self) {
        self.thread_request("load", "", Value::Null);
    }
    fn load_emojis(&mut self) {
        self.note_request("n:thread:emojis", "GET", &self.emoji_path(), Value::Null);
    }
    pub(super) fn thread_reply(&mut self, tag: &str, data: Value) {
        if self.modal != "n:discussion" || self.anchored().is_none() {
            return;
        }
        let write = self.role() != "viewer";
        let current = &mut self.notebook.discussion;
        if tag == "n:thread:emojis" {
            current.emojis = data.as_array().cloned().unwrap_or_default();
            return;
        }
        let Some((ticket, kind)) = tag["n:thread:".len()..].split_once(':') else {
            return;
        };
        if kind == "load" {
            if ticket == current.ticket {
                if let Some(alert) = &current.alert
                    && !arr(&data, "comments")
                        .iter()
                        .any(|c| c["id"] == alert["id"] && c["seq"] == alert["seq"])
                {
                    current.data = Value::Null;
                    self.notice =
                        "The original comment is unavailable. Reopen the discussion.".into();
                    return;
                }
                // Revalidate the selected comment in a fresh authorised page
                // before applying a composer shortcut from the Journal rail.
                if let Some(intent) = current.journal_intent.take()
                    && write
                {
                    let comment = |id: &str| arr(&data, "comments").iter().find(|c| c["id"] == id);
                    match intent {
                        JournalIntent::Reply(id) if comment(&id).is_some() => {
                            current.parent = comment(&id).cloned()
                        }
                        JournalIntent::Pick(id) if id.is_empty() || comment(&id).is_some() => {
                            current.target = Some(id)
                        }
                        _ => {
                            self.notice =
                                "The original comment is unavailable. Reopen the discussion.".into()
                        }
                    }
                }
                current.data = data;
            }
            return;
        }
        if kind == "posted" {
            let content = self.get("n:comment").trim();
            if self
                .notebook
                .discussion
                .retry
                .as_ref()
                .is_some_and(|(_, body)| body["text"] == content)
            {
                self.set("n:comment", "");
                self.set("n:mention", "");
                let current = &mut self.notebook.discussion;
                current.parent = None;
                current.retry = None;
                current.alert = None;
                current.after = page(total(&current.data) + 1);
            }
        }
        if kind.starts_with("emoji") {
            self.load_emojis();
            self.set("n:emoji-name", "");
            self.set("n:emoji-png", "");
        }
        self.load_thread();
    }
    fn react(&mut self, id: &str, emoji: &str) {
        let data = &self.notebook.discussion.data;
        let target = if id.is_empty() {
            data
        } else if let Some(c) = arr(data, "comments").iter().find(|c| c["id"] == id) {
            c
        } else {
            return;
        };
        let active = !reactions(target).any(|r| r["emoji"] == emoji && r["mine"] == true);
        let mut body = json!({"base":self.notebook.anchor.base,"emoji":emoji,"active":active});
        if !id.is_empty() {
            body["comment_id"] = json!(id);
        }
        self.notebook.discussion.target = None;
        self.thread_request("change", "/reactions", body);
    }
    pub(super) fn thread_action(&mut self, op: &str, id: &str, arg: &str) {
        if op == "discussion" {
            if !self.anchor_note(id) || self.notebook.anchor.local {
                return;
            }
            let seq = arg.parse::<usize>().unwrap_or_default();
            let alert = if seq > 0 {
                let Some(alert) = self.anchored().and_then(|m| {
                    arr(m, "alerts")
                        .iter()
                        .chain(m.get("first_mention"))
                        .find(|v| v["seq"] == seq && v["id"].is_string())
                }) else {
                    self.notice = "This notification changed. Reopen the discussion.".into();
                    return;
                };
                Some(alert.clone())
            } else {
                None
            };
            self.open("n:discussion");
            self.set(
                "n:chord",
                if accounts::preferences::decode(&self.profile).shift_submits {
                    "shift"
                } else {
                    ""
                },
            );
            let journal_intent = match arg.split_once(':') {
                Some(("reply", id)) => Some(JournalIntent::Reply(id.to_owned())),
                Some(("pick", id)) => Some(JournalIntent::Pick(id.to_owned())),
                _ => None,
            };
            self.notebook.discussion = Discussion {
                journal_intent,
                after: page(seq),
                alert,
                ..Default::default()
            };
            self.load_members();
            self.load_emojis();
            self.load_thread();
            return;
        }
        if self.modal != "n:discussion" || self.anchored().is_none() {
            self.notice = "This entry changed. Reopen the discussion.".into();
            return;
        }
        let d = &self.notebook.discussion;
        let base = self.notebook.anchor.base;
        let cmd = if op == "comment" { "post" } else { id };
        match cmd {
            "chord" => {} // Override only this thread. Profile changes go through Preferences.
            "page" => {
                self.notebook.discussion.alert = None;
                self.notebook.discussion.after = arg.parse().unwrap_or_default();
                self.load_thread();
            }
            "follow" => self.thread_request(
                "change",
                "/preferences",
                json!({"base":base,"following":d.data["following"]!=true}),
            ),
            "read" => {
                if let Some(last) = arr(&d.data, "comments").last() {
                    self.thread_request(
                        "change",
                        "/preferences",
                        json!({"base":base,"through":last["id"]}),
                    );
                }
            }
            _ if self.role() == "viewer" => {}
            "reply" => {
                self.notebook.discussion.parent = arr(&d.data, "comments")
                    .iter()
                    .find(|v| v["id"] == arg)
                    .cloned()
            }
            "post" => {
                let content = self.get("n:comment").trim();
                if !valid_comment(content) {
                    self.notice = "Enter a comment up to 4,096 UTF-8 bytes.".into();
                    return;
                }
                let mention = self.get("n:mention");
                if !mention.is_empty() && !self.recipients().any(|m| m["user_id"] == mention) {
                    self.notice = "Choose a current member.".into();
                    return;
                }
                let mut body = json!({"base":base,"text":content});
                if !mention.is_empty() {
                    body["mention"] = json!(mention);
                }
                if let Some(parent) = &d.parent {
                    body["reply_to"] = parent["id"].clone();
                }
                let uuid = d
                    .retry
                    .as_ref()
                    .filter(|(_, b)| *b == body)
                    .map_or_else(|| self.uid(), |(u, _)| u.clone());
                self.notebook.discussion.retry = Some((uuid.clone(), body.clone()));
                self.thread_request("posted", &format!("/comments/{uuid}"), body);
            }
            "pick" => {
                self.notebook.discussion.target = Some(arg.into());
                self.set("n:emoji", "");
            }
            "cancel" => self.notebook.discussion.target = None,
            "emoji" => {
                let glyph = self.get("n:emoji").trim().to_owned();
                if system_emoji(&glyph) {
                    if let Some(target) = &d.target {
                        let target = target.clone();
                        self.react(&target, &glyph);
                    }
                } else {
                    self.notice = "Enter one supported emoji.".into();
                }
            }
            "react" => {
                if let Some((comment, symbol)) = arg.split_once(':') {
                    self.react(comment, symbol);
                }
            }
            "remove" if self.editor() && valid_slug(arg) => self.confirm_note(
                format!("Remove :{arg}: and its reactions from the campaign?"),
                &format!("n:thread:remove-confirmed:{arg}"),
            ),
            "remove-confirmed" if self.editor() && valid_slug(arg) => {
                self.thread_request("emoji-delete", &format!("/{arg}"), Value::Null)
            }
            "upload" if self.editor() => {
                let name = self.get("n:emoji-name");
                let png = self.get("n:emoji-png");
                if !valid_slug(name) || png.is_empty() {
                    self.notice =
                        "Choose a PNG and a name with 1–24 lowercase letters, digits, - or _."
                            .into();
                    return;
                }
                self.thread_request("emoji-add", &format!("/{name}"), json!({"png":png}));
            }
            _ => {}
        }
    }
    fn reactions_row(&self, data: &Value, id: &str) -> Node {
        let readonly = self.role() == "viewer";
        let mut choices = vec![];
        let mut seen = vec![];
        for emoji in REACTIONS
            .into_iter()
            .filter(|_| id.is_empty())
            .chain(reactions(data).map(|r| s(r, "emoji")))
        {
            if seen.contains(&emoji) {
                continue;
            }
            seen.push(emoji);
            let count = reactions(data).find(|v| v["emoji"] == emoji);
            if readonly && count.is_none() {
                continue;
            }
            let label = count.map_or_else(|| emoji.into(), |r| format!("{emoji} {}", r["count"]));
            choices.push(
                button(label, format!("n:thread:react:{id}:{emoji}"))
                    .checked(count.is_some_and(|r| r["mine"] == true))
                    .disabled(readonly),
            );
        }
        if !readonly {
            choices.push(
                command("Add reaction", format!("n:thread:pick:{id}"))
                    .glyph("emoji-add")
                    .class("line-action"),
            );
        }
        group("reaction-row", choices)
    }
    fn emoji_menu(&self, target: &str) -> Node {
        let mut body = vec![
            command("Back to discussion", "n:thread:cancel"),
            row(vec![
                input(self, "n:emoji", "System emoji"),
                command("React", "n:thread:emoji").class("primary"),
            ]),
        ];
        let mut palette = vec![];
        for emoji in REACTIONS.into_iter().chain([
            "✨", "🏹", "⚔️", "🐉", "🧙", "🛡️", "🎲", "🔮", "🌙", "🗺️", "🕯️", "💡",
        ]) {
            palette.push(button(emoji, format!("n:thread:react:{target}:{emoji}")));
        }
        body.push(group("emoji-grid", palette));
        for emoji in &self.notebook.discussion.emojis {
            let name = s(emoji, "name");
            let mut line = vec![
                node("img").value(format!("data:image/png;base64,{}", s(emoji, "png"))),
                button(
                    format!(":{name}:"),
                    format!("n:thread:react:{target}::{name}:"),
                ),
            ];
            if self.editor() {
                line.push(command("Remove", format!("n:thread:remove:{name}")).glyph("delete"));
            }
            body.push(row(line));
        }
        if self.editor() {
            body.push(caption("h3", "Campaign emoji"));
            body.push(input(self, "n:emoji-name", "Name"));
            body.push(labelled(
                "PNG · 96 × 96 or smaller",
                field("file", "n:emoji-png", ""),
            ));
            body.push(command("Upload emoji", "n:thread:upload"));
        }
        sheet("Add reaction", body)
    }
    pub(super) fn thread_view(&self) -> Node {
        let Some(m) = self.anchored() else {
            return sheet(
                "Discussion",
                vec![caption("p", "This entry changed. Reopen the discussion.")],
            );
        };
        let d = &self.notebook.discussion;
        if let Some(target) = &d.target {
            return self.emoji_menu(target);
        }
        let data = &d.data;
        let comments = arr(data, "comments");
        let write = self.role() != "viewer";
        let mut buttons = vec![
            button(
                if data["following"] == true {
                    "Unfollow"
                } else {
                    "Follow discussion"
                },
                "n:thread:follow",
            ),
            refresh_button("Refresh", format!("n:thread:page:{}", d.after)),
        ];
        if comments.iter().any(|v| v["unread"] == true)
            && let Some(c) = comments.last()
        {
            buttons.push(button(
                format!("Mark read through #{}", c["seq"]),
                "n:thread:read",
            ));
        }
        let mut body = vec![
            text(
                "small",
                format!("{} · {}", self.message("Discussion"), self.destination(m)),
            ),
            row(buttons),
            self.reactions_row(data, ""),
        ];
        for c in comments {
            let name = self
                .notebook
                .members
                .iter()
                .find(|v| v["user_id"] == c["author"])
                .map_or("Former member", |v| s(v, "name"));
            let mut header = vec![
                text("strong", format!("#{} · {name}", c["seq"])),
                text("timestamp", s(c, "created_at")).class("discussion-time"),
            ];
            if d.alert
                .as_ref()
                .is_some_and(|a| a["id"] == c["id"] && a["seq"] == c["seq"])
            {
                header.push(caption("strong", "Selected comment"));
            }
            if c["unread"] == true {
                header.push(text(
                    "strong",
                    if c["mentioned"] == true {
                        "@You"
                    } else {
                        "Unread"
                    },
                ));
            }
            if write {
                header.push(command("Reply", format!("n:thread:reply:{}", s(c, "id"))));
            }
            if let Some(n) = c["reply_to_seq"].as_u64() {
                header.push(button(
                    format!("In reply to #{n}"),
                    format!("n:thread:page:{}", page(n as usize)),
                ));
            }
            body.push(node("article").children(vec![
                row(header),
                text("p", s(c, "text")),
                self.reactions_row(c, s(c, "id")),
            ]));
        }
        let count = total(data);
        let mut pager = vec![text("small", format!("{count} comments"))];
        if d.after > 0 {
            pager.push(
                command(
                    "Previous",
                    format!("n:thread:page:{}", d.after.saturating_sub(COMMENT_PAGE)),
                )
                .glyph("previous"),
            );
        }
        if data["more"] == true {
            pager.push(
                command("Next", format!("n:thread:page:{}", d.after + COMMENT_PAGE)).glyph("next"),
            );
            pager.push(command("Latest", format!("n:thread:page:{}", page(count))));
        }
        body.push(row(pager));
        if write {
            let start = body.len();
            if let Some(p) = &d.parent {
                body.push(row(vec![
                    text("small", format!("Replying to #{}", p["seq"])),
                    command("Cancel reply", "n:thread:reply"),
                ]));
            }
            let mut input =
                field("textarea", "n:comment", self.get("n:comment")).action("n:comment");
            input.submit = true;
            input.shift = self.get("n:chord") == "shift";
            let hint = if input.shift {
                "Shift+Enter to send · Enter for a new line"
            } else {
                "Enter to send · Shift+Enter for a new line"
            };
            body.push(labelled("Add a comment", input));
            body.push(caption("small", hint));
            let mut choices = vec![("".into(), "Mention someone (optional)".into())];
            choices.extend(
                self.recipients()
                    .map(|v| (s(v, "user_id").into(), format!("@{}", s(v, "name")))),
            );
            body.push(row(vec![
                select("n:mention", self.get("n:mention"), choices),
                select(
                    "n:chord",
                    self.get("n:chord"),
                    vec![
                        ("".into(), "Enter submits".into()),
                        ("shift".into(), "Shift+Enter submits".into()),
                    ],
                )
                .action("n:thread:chord"),
                command("Post comment", "n:comment").class("primary"),
            ]));
            let composer = body.split_off(start);
            body.push(group("reply-bar", composer));
        }
        dialog(s(m, "title"), body)
    }
}
