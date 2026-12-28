//! Portable session controller. All writes use a reviewed resource and revision.
use super::*;
mod audio;
mod compare;
mod dialogue;
mod focused;
mod room;
mod search;
use dialogue::{TAGS, foundry, rows};

#[derive(Default)]
pub(crate) struct State {
    pub(crate) jump: String,
    limit: usize,
    query: String,
    kind: String,
    tracks: Value,
    jobs: Value,
    reviews: Value,
    markers: Value,
    details: Value,
    undo: Option<(String, Value, Vec<Value>)>,
    previous: Vec<Value>,
    path: String,
    revision: Value,
    operation: String,
    changes: Vec<Value>,
    audio: Value,
    listen: Value,
    play: Option<(String, u64)>,
    room: room::Room,
    search: search::Search,
    comparison: compare::Comparison,
    focus: focused::Focus,
}

fn tags() -> Vec<(String, String)> {
    TAGS.iter()
        .map(|(v, l)| (v.to_string(), l.to_string()))
        .collect()
}

fn indicator(key: &str, title: &str, checked: bool) -> Node {
    label(title, field("checkbox", key, "").checked(checked))
}

fn opt(values: &[&str]) -> Vec<(String, String)> {
    values
        .iter()
        .map(|v| (v.to_string(), v.to_string()))
        .collect()
}

fn who(line: &Value) -> String {
    [s(line, "speaker"), s(line, "actor")]
        .into_iter()
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn classification(key: &str) -> &str {
    TAGS.iter()
        .find_map(|(v, label)| (*v == key).then_some(*label))
        .unwrap_or("Unclassified")
}

fn event_kind(row: &Value) -> &str {
    match s(&row["event_details"], "kind") {
        "roll" => "Dice roll",
        "hero_point" => "Hero Point reroll",
        "chat" => "Chat",
        "attack" => "Attack",
        "damage" => "Damage",
        "spell" => "Spell",
        "check" => "Check",
        "save" => "Save",
        "initiative" => "Initiative",
        "healing" => "Healing",
        "action" => "Action",
        "encounter_start" => "Encounter start",
        "encounter_end" => "Encounter end",
        "round" => "Round",
        "turn" => "Turn",
        _ => "Foundry VTT",
    }
}

impl App {
    fn can_edit_session(&self) -> bool {
        self.editor() && self.selected["access"]["edit"] != false
    }

    fn can_copy_session(&self) -> bool {
        self.selected["access"]["copy"] != false
    }

    fn can_hear_session(&self) -> bool {
        !self.demo && self.selected["access"]["audio"] != false
    }

    fn session_get(&mut self, tag: &str, suffix: &str) {
        self.request(
            tag,
            "GET",
            &format!("{}{suffix}", self.session_path()),
            Value::Null,
        );
    }

    pub(crate) fn sessions_load(&mut self) {
        self.sessions = State::default();
        if self.demo {
            return;
        }
        match self.tab.as_str() {
            "Transcript" => self.session_get("s:markers", "/annotations?view=true"),
            "Foundry" if self.can_copy_session() => {
                self.request("s:items", "GET", &self.materials_path(), Value::Null)
            }
            "Jobs" | "Audio" => {
                if self.tab == "Jobs" {
                    self.session_get("s:jobs", "/jobs?summary=true");
                }
                if self.can_hear_session() {
                    self.session_get("s:tracks", "/audio");
                }
            }
            _ => {}
        }
    }

    pub(crate) fn sessions_view(&self) -> Node {
        match self.tab.as_str() {
            "Jobs" => self.job_view(),
            "Audio" => self.audio_view(),
            _ => self.lines_view(),
        }
    }

    fn lines_view(&self) -> Node {
        let events = self.tab == "Foundry";
        let mut panel = vec![];
        if !self.demo {
            let mut actions = vec![];
            if !events {
                actions.push(command("Search campaign", "s:query").glyph("search"));
            }
            if !events && self.can_copy_session() {
                actions.push(command("Export", "s:export"));
                if self.worker_access() && self.transcript["version"] == self.job_version() {
                    actions.push(command("Campaign intelligence", "s:reviews"));
                    actions.push(command("Review a range", "s:focus").glyph("search"));
                }
            }
            if !events
                && self
                    .sessions
                    .undo
                    .as_ref()
                    .is_some_and(|(path, version, _)| {
                        path == &self.session_path() && version == &self.transcript["version"]
                    })
            {
                actions.push(command("Undo cascade", "s:undo"));
            }
            if !events && self.can_edit_session() {
                actions.push(command("Chapters & review", "s:annotations"));
            }
            if !actions.is_empty() {
                panel.push(row(actions));
            }
        }
        let lines = arr(&self.transcript, "lines");
        if events {
            let mut options = vec![("".to_owned(), "All events".to_owned())];
            for line in lines.iter().filter(|v| foundry(v)) {
                let kind = event_kind(line);
                if !options.iter().any(|(v, _)| v == kind) {
                    options.push((kind.into(), kind.into()));
                }
            }
            panel.push(select("event-kind", &self.sessions.kind, options).action("s:kind"));
        }
        panel.push(
            field("search", "session-filter", &self.sessions.query)
                .hint(if events {
                    "Find recorded events"
                } else {
                    "Find dialogue, speakers or actors"
                })
                .action("s:search"),
        );
        if self.sessions.audio.is_object() {
            panel.push(self.player_view());
        }
        let jump = lines.iter().position(|v| v["id"] == self.sessions.jump);
        let limit = self.sessions.limit.max(100).max(jump.map_or(0, |i| i + 1));
        let query = self.sessions.query.to_lowercase();
        let mut count = 0;
        for (i, line) in lines.iter().enumerate() {
            let is_event = foundry(line);
            let details = if is_event {
                event_kind(line)
            } else {
                classification(s(line, "tag"))
            };
            if events
                && (!is_event || (!self.sessions.kind.is_empty() && details != self.sessions.kind))
            {
                continue;
            }
            let result = dialogue::result(&line["event_details"]);
            let links: Vec<_> = if events && self.can_copy_session() {
                self.items
                    .iter()
                    .filter(|item| {
                        item["kind"] == "knowledge"
                            && item["session"] == self.transcript["id"]
                            && item["source_version"] == self.transcript["version"]
                            && item["line"] == line["id"]
                    })
                    .collect()
            } else {
                vec![]
            };
            if !query.is_empty()
                && !["speaker", "actor", "text", "tag", "time"]
                    .iter()
                    .map(|key| s(line, key))
                    .chain([details, &result])
                    .chain(links.iter().map(|v| s(v, "title")))
                    .any(|v| v.to_lowercase().contains(&query))
            {
                continue;
            }
            count += 1;
            if count > limit {
                panel.push(command("Show more", "s:more"));
                break;
            }
            if let Some(marker) = line["marker"].as_str() {
                panel.push(text("h3", marker));
            }
            let mut head = vec![];
            let time = s(line, "time");
            if self.can_hear_session() && line["recording_offset_ms"].is_u64() {
                head.push(
                    button(time, format!("s:cue:{i}"))
                        .class("cue")
                        .hint("Play recording"),
                );
            }
            head.push(text("strong", who(line)));
            head.push(text(
                "small",
                if head.len() == 1 {
                    format!("{time} · {details}")
                } else {
                    details.to_string()
                },
            ));
            if !result.is_empty() {
                head.push(text("strong", result));
            }
            let editable = !is_event && self.can_edit_session();
            let notes = self.can_copy_session() && self.role() != "viewer";
            if editable {
                head.push(command("Edit", format!("s:edit:{i}")).glyph("edit"));
                if !self.demo {
                    head.push(command("Cascade…", format!("s:cascade:{i}")));
                }
                head.push(command("Highlight", format!("s:highlight:{i}")).glyph("highlight"));
            }
            if !self.demo && !events && self.can_edit_session() {
                head.push(command("Marker", format!("s:marker:{i}")));
            }
            if events {
                head.push(command("Open in transcript", format!("s:jump:{i}")));
            }
            if notes {
                head.push(command("Add note", format!("s:note:{i}")).glyph("note"));
            }
            for link in links {
                head.push(button(
                    s(link, "title"),
                    format!("s:link:{}", s(link, "id")),
                ));
            }
            let mut card = node("article")
                .key(format!("line-{}", s(line, "id")))
                .class(if is_event { "roll" } else { "" })
                .child(row(head))
                .child(text("p", s(line, "text")));
            card.focused = jump == Some(i);
            for (j, note) in arr(line, "notes").iter().enumerate() {
                let colour = note["colour"].as_u64().unwrap_or(0);
                let mut controls = vec![
                    text("mark", s(note, "text")),
                    text(
                        "small",
                        if colour == 0 {
                            "Theme".into()
                        } else {
                            format!("Swatch {colour}")
                        },
                    ),
                ];
                if let Some(comment) = note["note"].as_str() {
                    controls.push(text("small", comment));
                }
                if editable {
                    controls.push(
                        command("Edit highlight", format!("s:highlight:{i}:{j}")).glyph("edit"),
                    );
                }
                if notes {
                    controls.push(
                        command("Note from highlight", format!("s:note:{i}:{j}")).glyph("note"),
                    );
                }
                card = card.child(row(controls));
            }
            panel.push(card);
        }
        if count == 0 {
            panel.push(caption("p", "No matching lines."));
        }
        group("session", panel)
    }

    fn open_session(&mut self, modal: &str) {
        self.open(modal);
        self.sessions.path = self.session_path();
        self.sessions.revision = self.transcript["version"].clone();
        self.sessions.operation = self.uid();
    }

    fn session_current(&self) -> bool {
        self.sessions.path == self.session_path()
            && self.sessions.revision == self.transcript["version"]
    }

    fn session_line(&self) -> &Value {
        &self.transcript["lines"][self.get("line").parse::<usize>().unwrap_or(usize::MAX)]
    }

    fn session_save(&mut self, edits: Vec<Value>) {
        if !self.session_current()
            || !self.can_edit_session()
            || edits.is_empty()
            || !self.sessions.revision.is_u64()
        {
            self.notice = "The transcript changed. Reopen this entry.".into();
            return;
        }
        let mut body =
            json!({"operation_id":self.sessions.operation,"base":self.sessions.revision});
        body["changes"] = Value::Array(edits);
        self.request(
            "s:saved",
            "POST",
            &format!("{}/edit", self.sessions.path),
            body,
        );
    }

    fn edit_modal(&self) -> Node {
        let input = |key: &str| field("textinput", key, self.get(key));
        let submit = |title: &str| button(title, "s:save").class("primary");
        match self.modal.as_str() {
            "s:edit" => sheet(
                "Edit transcript",
                vec![
                    labelled("Speaker", input("speaker")),
                    labelled("Actor", input("actor")),
                    labelled("Tag", select("tag", self.get("tag"), tags())),
                    labelled("Dialogue", field("textarea", "text", self.get("text"))),
                    submit("Save changes"),
                ],
            ),
            "s:highlight" => {
                let options = (0..=10)
                    .map(|v| {
                        (
                            v.to_string(),
                            if v == 0 {
                                "Theme".into()
                            } else {
                                format!("Swatch {v}")
                            },
                        )
                    })
                    .collect();
                let mut controls = vec![
                    labelled(
                        "Highlight visible to session readers",
                        field("textarea", "text", self.get("text")),
                    ),
                    labelled(
                        "Sticky note colour",
                        select("colour", self.get("colour"), options),
                    ),
                    submit("Save highlight"),
                ];
                if !self.get("note").is_empty() {
                    controls.push(command("Remove highlight", "s:remove"));
                }
                sheet("Highlight this line", controls)
            }
            "s:remove" => sheet(
                "Remove this shared highlight?",
                vec![submit("Remove highlight")],
            ),
            "s:cascade" => sheet(
                "Cascade",
                vec![
                    labelled(
                        "Type",
                        select("key", self.get("key"), opt(&["speaker", "actor", "tag"])),
                    ),
                    match self.get("key") {
                        "tag" => labelled("Classification", select("tag", self.get("tag"), tags())),
                        "actor" => labelled("Actor", input("actor")),
                        _ => group(
                            "",
                            vec![
                                labelled("Speaker", input("speaker")),
                                indicator("whole", "Whole turn", self.get("whole") == "true"),
                            ],
                        ),
                    },
                    caption("small", "Includes matching entries hidden by search."),
                    submit("Review changes"),
                ],
            ),
            _ => sheet(
                "Review changes",
                vec![
                    text(
                        "p",
                        format!("Publish {} corrections?", self.sessions.changes.len()),
                    ),
                    submit("Confirm"),
                ],
            ),
        }
    }

    fn edit_save(&mut self) {
        if !self.can_edit_session() || !self.session_current() {
            self.notice = "Reopen the transcript to edit it.".into();
            return;
        }
        if self.modal == "s:confirm" {
            self.session_save(self.sessions.changes.clone());
            return;
        }
        let line = self.session_line();
        if !line.is_object() || foundry(line) {
            return;
        }
        self.sessions.previous.clear();
        let line = self.session_line();
        let edit = match self.modal.as_str() {
            "s:edit" => {
                let actor = self.get("actor").trim();
                if self.get("speaker").trim().is_empty() || self.get("text").trim().is_empty() {
                    self.notice = "Enter a speaker and dialogue.".into();
                    return;
                }
                json!({"id":line["id"],"speaker":self.get("speaker"),"actor":(!actor.is_empty()).then_some(actor),"tag":self.get("tag"),"text":self.get("text")})
            }
            "s:highlight" | "s:remove" => {
                let mut notes = arr(line, "notes").to_vec();
                let id = self.get("note").parse::<usize>().ok();
                if self.modal == "s:remove" {
                    let Some(j) = id.filter(|&j| j < notes.len()) else {
                        return;
                    };
                    notes.remove(j);
                } else {
                    let text = self.get("text").trim();
                    if text.is_empty() {
                        self.notice = "Enter highlight text.".into();
                        return;
                    }
                    let mut note = id
                        .and_then(|j| notes.get(j).cloned())
                        .unwrap_or_else(|| json!({"id":self.sessions.operation}));
                    note["text"] = json!(text);
                    note["colour"] =
                        json!(self.get("colour").parse::<u8>().unwrap_or_default().min(10));
                    if let Some(j) = id.filter(|&j| j < notes.len()) {
                        notes[j] = note;
                    } else {
                        notes.push(note);
                    }
                }
                json!({"id":line["id"],"notes":notes})
            }
            "s:cascade" => {
                let key = self.get("key");
                let scope = dialogue::turn(
                    arr(&self.transcript, "lines"),
                    self.get("line").parse().unwrap_or(usize::MAX),
                    key == "speaker" && self.get("whole") == "true",
                );
                let (changes, inverse) = dialogue::changes(scope, key, self.get(key));
                if changes.is_empty() {
                    self.notice = "No matching changes.".into();
                    return;
                }
                self.sessions.changes = changes;
                self.sessions.previous = inverse;
                self.modal = "s:confirm".into();
                return;
            }
            _ => return,
        };
        self.session_save(vec![edit]);
    }

    pub(crate) fn sessions_modal(&self) -> Node {
        match self.modal.as_str() {
            "s:query" | "s:query-delete" => self.search_modal(),
            "s:room-confirm" => sheet(
                "Microphone room",
                vec![
                    text("p", self.get("question")),
                    command("Confirm", "s:mic-confirm"),
                ],
            ),
            "s:replace" => sheet(
                "Replace this audio track?",
                vec![
                    text("strong", self.get("track-name")),
                    command("Replace", "s:replace"),
                ],
            ),
            "s:edit" | "s:highlight" | "s:remove" | "s:confirm" | "s:cascade" => self.edit_modal(),
            "s:annotations" | "s:marker" | "s:delete-marker" | "s:export" => {
                self.annotation_modal()
            }
            v if v.starts_with("s:focus") => self.focus_modal(),
            _ => self.job_modal(),
        }
    }

    pub(crate) fn sessions_action(&mut self, action: &str, value: &str) {
        let mut tokens = action.split(':').skip(1);
        let cmd = tokens.next().unwrap_or_default();
        let arg = tokens.next().unwrap_or_default();
        let index = arg.parse::<usize>().unwrap_or(usize::MAX);
        let line = &self.transcript["lines"][index];
        let j = tokens.next().and_then(|v| v.parse::<usize>().ok());
        match cmd {
            _ if cmd.starts_with("query") => self.search_action(cmd, index, value),
            _ if cmd.starts_with("mic-") => self.mic_action(cmd, value),
            "kind" => {
                value.clone_into(&mut self.sessions.kind);
                self.sessions.limit = 100;
            }
            "search" => {
                value.clone_into(&mut self.sessions.query);
                self.sessions.limit = 100;
                self.sessions.jump.clear();
            }
            "more" => self.sessions.limit = self.sessions.limit.max(100) + 100,
            "link" if self.can_copy_session() => self.open_note(arg),
            "note" if self.can_copy_session() && self.role() != "viewer" && line.is_object() => {
                let quote = j.map_or("", |idx| s(&line["notes"][idx], "text"));
                let (id, quote) = (s(line, "id").to_owned(), quote.to_owned());
                self.new_note(&id, &quote);
            }
            "jump" if line.is_object() => {
                let id = s(line, "id").to_owned();
                self.close();
                self.go("Transcript");
                self.sessions.jump = id;
            }
            "cue" if self.can_hear_session() && line["recording_offset_ms"].is_u64() => {
                self.sessions.play = Some((
                    s(line, "source").into(),
                    line["recording_offset_ms"].as_u64().unwrap_or(0),
                ));
                self.session_get("s:cue", "/audio");
            }
            "edit" | "highlight" | "cascade"
                if self.can_edit_session() && line.is_object() && !foundry(line) =>
            {
                let line = line.clone();
                self.open_session(&format!("s:{cmd}"));
                self.set("line", index);
                self.set("key", "speaker");
                for key in ["speaker", "actor", "tag", "text"] {
                    self.set(key, s(&line, key));
                }
                if cmd == "highlight" {
                    if let Some(n) = j {
                        self.set("note", n);
                        self.set("text", s(&line["notes"][n], "text"));
                        self.set("colour", line["notes"][n]["colour"].as_u64().unwrap_or(0));
                    } else {
                        self.set("colour", 0);
                    }
                }
            }
            "undo" if self.can_edit_session() => {
                if let Some((path, version, changes)) = &self.sessions.undo
                    && self.session_path() == *path
                    && self.transcript["version"] == *version
                {
                    self.sessions.changes = changes.clone();
                    self.sessions.previous.clear();
                    self.open_session("s:confirm");
                }
            }
            "remove" if self.modal == "s:highlight" => self.modal = "s:remove".into(),
            "save" => self.edit_save(),
            "annotations" | "marker" | "mark-save" | "delete-marker" | "mark-delete" | "export"
            | "download" => self.annotation_action(cmd, index, j),
            _ if cmd.starts_with("focus") => self.focus_action(cmd),
            _ => self.job_action(cmd, arg, value),
        }
    }

    pub(crate) fn sessions_reply(&mut self, tag: &str, data: Value) {
        match tag {
            "s:comparison" => self.comparison_reply(&data),
            _ if tag.starts_with("s:query-") => self.search_reply(tag, data),
            _ if tag.starts_with("s:mic-") => self.mic_reply(tag, data),
            "s:items" => self.items = rows(&data).to_vec(),
            "s:saved" => {
                self.close();
                self.sessions.undo = (!self.sessions.previous.is_empty()).then(|| {
                    (
                        self.session_path(),
                        data["version"].clone(),
                        std::mem::take(&mut self.sessions.previous),
                    )
                });
                self.session_get("s:reload", "?view=true");
            }
            "s:reload" => {
                if data["id"] == self.transcript["id"]
                    && data["version"].as_u64() >= self.transcript["version"].as_u64()
                {
                    self.selected["revision"] = data["version"].clone();
                    self.transcript = data;
                    if !self.demo {
                        self.session_get("s:markers", "/annotations?view=true");
                    }
                }
            }
            "s:markers" => self.sessions.markers = data,
            "s:marked" => {
                self.close();
                self.session_get("s:markers", "/annotations?view=true");
            }
            "s:file" => self.download_transcript(&data),
            v if v.starts_with("s:focus-") => self.focus_reply(tag, &data),
            _ => self.job_reply(tag, data),
        }
    }
}
mod jobs;
mod markers;
mod reviews;
