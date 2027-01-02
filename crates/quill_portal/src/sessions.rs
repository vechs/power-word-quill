//! Portable session controller. All writes use a reviewed resource and revision.
use super::*;
mod advanced;
mod audio;
mod compare;
mod completions;
mod dialogue;
mod feed;
mod focused;
mod offline;
pub(crate) use offline::{Offline, OfflineIndex};
mod rolls;
mod room;
mod search;
mod swatches;
mod tools;
use dialogue::{TAGS, foundry, rows};

#[derive(Default)]
pub(crate) struct State {
    pub(crate) jump: String,
    feed_start: usize,
    pub(super) focus_offset: Option<usize>,
    query: String,
    find: completions::Draft,
    expanded_notes: std::collections::HashSet<String>,
    kind: String,
    tracks: Value,
    transport: audio::Transport,
    jobs: Value,
    campaign_queue: Value,
    recent_workers: Value,
    worker_offers: Value,
    waiting_offers: Value,
    reviews: Value,
    export: quill_design::transcript::ExportInventory,
    markers: Value,
    details: Value,
    undo: Option<(String, Value, Vec<Value>)>,
    previous: Vec<Value>,
    path: String,
    revision: Value,
    operation: String,
    pub(super) changes: Vec<Value>,
    audio: Value,
    listen: Value,
    play: Option<(String, u64)>,
    room: room::Room,
    rolls: rolls::Rolls,
    search: search::Search,
    tools: tools::Tools,
    review_page: usize,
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

use quill_design::transcript::tag_label as classification;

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

    pub(crate) fn room_open(&self) -> bool {
        self.sessions.room.watching
    }
    fn can_hear_session(&self) -> bool {
        !self.demo && !self.campaign_paused() && self.selected["access"]["audio"] != false
    }

    fn session_get(&mut self, tag: &str, suffix: &str) {
        let suffix = if suffix == "/audio" && matches!(tag, "s:tracks" | "s:cue") {
            "/audio?overview=true"
        } else {
            suffix
        };
        self.request(
            tag,
            "GET",
            &format!("{}{suffix}", self.session_path()),
            Value::Null,
        );
    }

    // The tour carries chapter anchors inline. Present them through the same
    // revision-bound annotation view as a signed-in session, including after edits.
    fn demo_annotations(&mut self) {
        let annotations = arr(&self.transcript, "lines")
            .iter()
            .filter_map(|line| {
                let title = line["marker"].as_str()?.trim();
                (!title.is_empty())
                    .then(|| json!({"line":line["id"],"kind":"chapter","title":title}))
            })
            .collect::<Vec<_>>();
        self.sessions.markers =
            json!({"version":self.transcript["version"],"annotations":annotations});
    }

    pub(crate) fn sessions_load(&mut self) {
        self.sessions = State::default();
        if self.demo {
            self.demo_annotations();
            return;
        }
        match self.tab.as_str() {
            "Transcript" => {
                self.session_get("s:markers", "/annotations?view=true");
                if self.can_hear_session() {
                    self.session_get("s:tracks", "/audio");
                }
            }
            "Foundry" if self.can_copy_session() => {
                self.request("s:items", "GET", &self.materials_path(), Value::Null)
            }
            "Jobs" | "Audio" => {
                if self.tab == "Jobs" {
                    self.refresh_jobs();
                }
                if self.can_hear_session() {
                    self.session_get("s:tracks", "/audio");
                }
            }
            _ => {}
        }
    }

    pub(crate) fn sessions_view(&self) -> Node {
        let (title, content) = match self.tab.as_str() {
            "Jobs" => ("Jobs", self.job_view()),
            "Audio" => ("Audio", self.audio_view()),
            "Foundry" => ("Foundry", self.lines_view()),
            _ => return self.lines_view(),
        };
        group(
            "session",
            vec![
                row(vec![caption("h1", title), self.session_picker()]),
                content,
            ],
        )
    }

    fn lines_view(&self) -> Node {
        let events = self.tab == "Foundry";
        let mut panel = vec![];
        if events {
            if self.administration_available() && self.selected["campaign_id"].is_string() {
                let mut actions = vec![
                    command("Library", "a:relay-browse")
                        .glyph(quill_design::Glyph::Book.path())
                        .class("primary"),
                    command("Live events", "a:relay").glyph(quill_design::Glyph::History.path()),
                ];
                if self.compact && self.wizard_available() {
                    actions.push(
                        command("Campaign wizard", "a:wizard")
                            .glyph(quill_design::Glyph::WandMagic.path()),
                    );
                }
                panel.push(group("row foundry-actions", actions));
            }
            self.room_roll_rows(&mut panel);
            let mut options = vec![("".to_owned(), "All events".to_owned())];
            for line in arr(&self.transcript, "lines").iter().filter(|v| foundry(v)) {
                let kind = event_kind(line);
                if !options.iter().any(|(v, _)| v == kind) {
                    options.push((kind.into(), kind.into()));
                }
            }
            let age = self
                .now
                .parse::<jiff::Timestamp>()
                .ok()
                .zip(
                    s(&self.selected, "updated_at")
                        .parse::<jiff::Timestamp>()
                        .ok(),
                )
                .map_or_else(
                    || "Sync time unavailable".to_owned(),
                    |(now, then)| {
                        let minutes = (now.as_second() - then.as_second()).max(0) / 60;
                        match minutes {
                            0 => "Updated just now".to_owned(),
                            1..60 => format!("Updated {minutes} min ago"),
                            60..1440 => format!("Updated {} h ago", minutes / 60),
                            _ => format!("Updated {} days ago", minutes / 1440),
                        }
                    },
                );
            panel.push(text(
                "small",
                format!("Recorded with the transcript · {age}"),
            ));
            panel.push(group(
                "row foundry-filter",
                vec![
                    field("search", "session-filter", &self.sessions.query)
                        .hint("Find recorded events")
                        .action("s:search"),
                    select("event-kind", &self.sessions.kind, options)
                        .action("s:kind")
                        .hint("All events"),
                ],
            ));
        } else {
            panel.push(self.transcript_toolbar());
            panel.extend(self.offline_bar());
        }
        if self.can_hear_session() {
            if self.sessions.audio.is_object() || !events && !rows(&self.sessions.tracks).is_empty()
            {
                panel.push(self.player_view());
            }
            if !events && self.sessions.transport.manage {
                panel.push(self.audio_view());
            }
        }
        if events {
            self.feed(&mut panel, true);
        } else {
            let mut feed = vec![];
            self.feed(&mut feed, false);
            panel.push(self.with_session_tools(group("session-feed", feed)));
        }
        group("session", panel)
    }

    fn transcript_toolbar(&self) -> Node {
        use quill_design::Glyph;
        let icon = |title, action, glyph: Glyph| {
            command(title, action)
                .glyph(glyph.path())
                .hint(title)
                .class("tool-icon")
        };
        let mut actions = vec![
            caption("h1", "Transcript"),
            self.session_tools_button(),
            command("Review", "s:queue")
                .glyph(Glyph::Checklist.path())
                .class("review-trigger"),
        ];
        if self.can_hear_session() {
            actions.push(
                icon("Audio", "s:audio", Glyph::AudioBars)
                    .checked(self.sessions.transport.manage)
                    .disabled(self.sessions.room.watching),
            );
        }
        let mut search = vec![self.session_find()];
        if !self.demo && !self.campaign_paused() {
            if self.can_edit_session() {
                if self
                    .sessions
                    .undo
                    .as_ref()
                    .is_some_and(|(path, version, _)| {
                        path == &self.session_path() && version == &self.transcript["version"]
                    })
                {
                    actions.push(icon("Undo cascade", "s:undo", Glyph::History));
                }
                actions.push(
                    icon("Chapters & review", "s:annotations", Glyph::Bookmark)
                        .disabled(self.sessions.markers["version"] != self.transcript["version"]),
                );
            }
            if self.can_copy_session() {
                if self.review_readable() {
                    actions.push(icon("Campaign intelligence", "s:reviews", Glyph::Spark));
                    if self.worker_access() {
                        actions.push(icon("Review a range", "s:focus", Glyph::Search));
                    }
                }
                actions.push(icon("Export", "s:export", Glyph::Export));
            }
            if self.current_search() {
                actions.push(
                    command("Back to results", "s:query-return").glyph(Glyph::Previous.path()),
                );
            }
            search.push(icon("Search campaign", "s:query", Glyph::Bookmark));
        }
        search.push(self.session_picker().disabled(self.campaign_paused()));
        group(
            "session-toolbar",
            vec![
                group("row transcript-actions", actions),
                group("row transcript-search", search),
            ],
        )
    }

    // Keep the review list on demand. Resolved flags and stale annotations
    // must never retarget the new revision, even when line positions match.
    fn review_queue(&self) -> Node {
        use std::collections::HashSet;
        if !self.session_current() || self.selected["access"]["transcript"] == false {
            return sheet(
                "Review",
                vec![caption(
                    "p",
                    "The transcript has changed. Reopen the review queue.",
                )],
            );
        }
        let flags: HashSet<_> = arr(&self.sessions.markers, "annotations")
            .iter()
            .filter(|m| {
                self.sessions.markers["version"] == self.transcript["version"]
                    && m["kind"] == "flag"
                    && m["resolved"] != true
            })
            .filter_map(|m| m["line"].as_str())
            .collect();
        let mut choices = vec![];
        let mut count = 0usize;
        for (i, line) in arr(&self.transcript, "lines").iter().enumerate() {
            let issue = if flags.contains(s(line, "id")) {
                "Flagged"
            } else if foundry(line) {
                continue;
            } else if s(line, "speaker").trim().is_empty() {
                "Missing speaker"
            } else if s(line, "tag") == "ic" && s(line, "actor").trim().is_empty() {
                "Missing actor"
            } else if classification(s(line, "tag")) == "Unclassified" {
                "Unclassified"
            } else {
                continue;
            };
            if count / feed::PAGE == self.sessions.review_page {
                let label = format!("{} · {issue} · {}", s(line, "time"), who(line));
                choices.push(group(
                    "card",
                    vec![
                        button(label, format!("s:locate:{i}")),
                        text("p", s(line, "text").chars().take(200).collect::<String>()),
                    ],
                ));
            }
            count += 1;
        }
        if count == 0 {
            choices.push(caption("p", "No entries need review."));
        } else if count > feed::PAGE {
            let page = self.sessions.review_page;
            choices.insert(
                0,
                row(vec![
                    command("Previous", format!("s:queue:{}", page.saturating_sub(1)))
                        .disabled(page == 0),
                    text(
                        "small",
                        format!("{} / {}", page + 1, count.div_ceil(feed::PAGE)),
                    ),
                    command("Next", format!("s:queue:{}", page + 1))
                        .disabled(page + 1 >= count.div_ceil(feed::PAGE)),
                ]),
            );
        }
        sheet("Review", choices)
    }

    fn open_session(&mut self, modal: &str) {
        self.open(modal);
        self.sessions.path = self.session_path();
        self.sessions.revision = self.transcript["version"].clone();
        self.sessions.operation = self.uid();
    }

    pub(crate) fn session_current(&self) -> bool {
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
        if self.campaign_paused() {
            self.stage_offline(&edits);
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

    fn scope_choices(&self) -> Node {
        let entry = self.modal == "s:edit";
        let whole = self.get("whole") == "true";
        row(vec![
            command("This entry", "s:scope:entry").checked(entry),
            command("From here", "s:scope:forward").checked(!entry && !whole),
            command("Whole turn", "s:scope:whole").checked(!entry && whole),
        ])
    }
    fn change_preview(&self) -> Vec<Node> {
        let edits = self
            .sessions
            .changes
            .iter()
            .map(|edit| (s(edit, "id"), edit))
            .collect::<std::collections::HashMap<_, _>>();
        let mut filter =
            (!self.sessions.query.is_empty()).then(|| advanced::Find::compile(self).ok());
        let mut hidden = 0;
        let mut examples = vec![];
        let mut from = "";
        let mut to = "";
        for line in arr(&self.transcript, "lines") {
            let visible = match &mut filter {
                Some(Some(q)) => q.matches(line, |term| self.matching(line, false, term, false)),
                Some(None) => false,
                None => true,
            };
            let Some(change) = edits.get(s(line, "id")) else {
                continue;
            };
            hidden += usize::from(!visible);
            to = s(line, "time");
            if from.is_empty() {
                from = to;
            }
            if examples.len() < 4
                && let Some(key) = ["speaker", "actor", "tag"]
                    .into_iter()
                    .find(|key| change.get(key).is_some())
            {
                let display = |value| {
                    if key == "tag" {
                        classification(value).to_owned()
                    } else if value.is_empty() {
                        "—".to_owned()
                    } else {
                        String::from(value)
                    }
                };
                examples.push(text(
                    "p",
                    format!(
                        "{to} · {} → {}",
                        display(s(line, key)),
                        display(s(change, key))
                    ),
                ));
            }
        }
        let count = edits.len();
        let mut parts = vec![text("strong", format!("{count} changes · {from} – {to}"))];
        if filter.is_some() {
            parts.push(text(
                "small",
                format!(
                    "{} match your current search · {hidden} hidden by filters",
                    count - hidden
                ),
            ));
        }
        parts.extend(examples);
        if count > 4 {
            parts.push(text("small", format!("{} more changes", count - 4)));
        }
        parts.push(caption("small","Changes apply to this session revision. Review the affected entries before confirming."));
        parts.push(
            command("Confirm", "s:save")
                .class("primary")
                .disabled(!self.session_current()),
        );
        parts
    }

    fn edit_modal(&self) -> Node {
        let input = |key: &str| field("textinput", key, self.get(key));
        let submit = |title: &str| button(title, "s:save").class("primary");
        match self.modal.as_str() {
            "s:edit" => sheet(
                "Edit transcript",
                vec![
                    if self.demo {
                        caption("small", "This entry")
                    } else {
                        self.scope_choices()
                    },
                    labelled("Speaker", input("speaker")),
                    labelled("Actor", input("actor")),
                    labelled("Tag", select("tag", self.get("tag"), tags())),
                    labelled(
                        "Dialogue",
                        Node {
                            submit: true,
                            shift: accounts::preferences::decode(&self.profile).shift_submits,
                            ..field("textarea", "text", self.get("text"))
                        },
                    ),
                    submit("Save changes"),
                ],
            ),
            "s:highlight" => {
                let mut controls = vec![
                    labelled(
                        "Highlight visible to session readers",
                        field("textarea", "text", self.get("text")),
                    ),
                    swatches::grid(self.get("colour")),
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
                    self.scope_choices(),
                    caption(
                        "small",
                        "Only the selected label changes. Dialogue stays as written.",
                    ),
                    labelled(
                        "Type",
                        select("key", self.get("key"), opt(&["speaker", "actor", "tag"])),
                    ),
                    match self.get("key") {
                        "tag" => labelled("Classification", select("tag", self.get("tag"), tags())),
                        "actor" => labelled("Actor", input("actor")),
                        _ => labelled("Speaker", input("speaker")),
                    },
                    caption("small", "Includes matching entries hidden by search."),
                    submit("Review changes"),
                ],
            ),
            _ => sheet("Review changes", self.change_preview()),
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
                    self.get("whole") == "true",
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
            "s:draft" | "s:forget" => self.draft_view(),
            "s:queue" => self.review_queue(),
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
            "draft" | "discard" | "forget" | "publish" => self.offline_action(cmd),
            _ if cmd.starts_with("query") => self.search_action(cmd, index, value),
            _ if cmd.starts_with("room-") => self.room_roll_action(cmd, index),
            _ if cmd.starts_with("mic-") => self.mic_action(cmd, value),
            "tools" => self.tools_action(arg, j),
            "session" => self.switch_session(value),
            "queue"
                if self.tab == "Transcript" && self.selected["access"]["transcript"] != false =>
            {
                if arg.is_empty() {
                    self.open_session("s:queue");
                    self.sessions.review_page = 0;
                } else if self.modal == "s:queue"
                    && index < arr(&self.transcript, "lines").len().div_ceil(feed::PAGE)
                {
                    self.sessions.review_page = index;
                }
            }
            "locate"
                if self.modal == "s:queue"
                    && self.session_current()
                    && self.selected["access"]["transcript"] != false
                    && line["id"].is_string() =>
            {
                self.sessions.jump = s(line, "id").into();
                self.close();
            }
            "kind" => {
                value.clone_into(&mut self.sessions.kind);
                self.sessions.feed_start = 0;
                self.sessions.focus_offset = None;
            }
            "search" => {
                self.sessions.find = Default::default();
                value.clone_into(&mut self.sessions.query);
                self.sessions.feed_start = 0;
                self.sessions.focus_offset = None;
                self.sessions.jump.clear();
            }
            "later" | "earlier"
                if self.compact
                    && self.tab == "Transcript"
                    && self.modal.is_empty()
                    && index < arr(&self.transcript, "lines").len()
                    && index.is_multiple_of(feed::STRIDE) =>
            {
                // The browser restores the overlapping reading position. Keyboard
                // navigation instead requests the first newly exposed row.
                self.sessions.feed_start = index;
                self.sessions.focus_offset = (value == "keyboard").then(|| {
                    if cmd == "later" {
                        index + feed::STRIDE
                    } else {
                        index + feed::STRIDE - 1
                    }
                });
                self.sessions.jump.clear();
            }
            "page" if index < arr(&self.transcript, "lines").len().div_ceil(feed::PAGE) => {
                self.sessions.feed_start = index * feed::PAGE;
                self.sessions.focus_offset = Some(index * feed::PAGE);
                self.sessions.jump.clear();
            }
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
            "classify" => self.classify_turn(index, j),
            "notes" if line["id"].is_string() && !arr(line, "notes").is_empty() => {
                let id = s(line, "id");
                if !self.sessions.expanded_notes.remove(id) {
                    self.sessions.expanded_notes.insert(id.to_owned());
                }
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
            "scope"
                if matches!(self.modal.as_str(), "s:edit" | "s:cascade")
                    && !self.demo
                    && self.can_edit_session()
                    && self.session_current() =>
            {
                self.modal = if arg == "entry" {
                    "s:edit"
                } else {
                    "s:cascade"
                }
                .into();
                self.set("whole", arg == "whole");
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
            "swatch"
                if self.modal == "s:highlight"
                    && index < quill_design::transcript::SWATCH_LABELS.len()
                    && self.can_edit_session()
                    && self.session_current() =>
            {
                self.set("colour", index)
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
            "s:draft-saved" => self.finish_offline(),
            "s:comparison" => self.comparison_reply(&data),
            _ if tag.starts_with("s:query-") => self.search_reply(tag, data),
            _ if tag.starts_with("s:mic-") => self.mic_reply(tag, data),
            "s:room-rolls" => self.room_roll_reply(&data),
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
                    if self.demo {
                        self.demo_annotations();
                    } else {
                        self.session_get("s:markers", "/annotations?view=true");
                    }
                }
            }
            "s:markers" => self.sessions.markers = data,
            "s:marked" => {
                self.close();
                self.session_get("s:markers", "/annotations?view=true");
            }
            _ if tag.starts_with("s:file:") && tag == self.export_tag() => {
                self.download_transcript(&data)
            }
            v if v.starts_with("s:focus-") => self.focus_reply(tag, &data),
            _ => self.job_reply(tag, data),
        }
    }
}
mod jobs;
mod markers;
mod reviews;

#[cfg(test)]
mod toolbar_tests {
    use super::*;

    fn has_intent(node: &Node, action: &str) -> bool {
        node.action == action || node.children.iter().any(|n| has_intent(n, action))
    }

    #[test]
    fn foundry_navigation_scopes_design_to_fully_signed_in_campaign_owners() {
        let mut app = App {
            tab: "Foundry".into(),
            logged_in: true,
            selected: json!({"id":"coast/north","campaign_id":"coast"}),
            workspace: json!({"role":"owner"}),
            ..App::default()
        };
        assert!(has_intent(&app.sessions_view(), "a:relay"));
        assert!(!has_intent(&app.sessions_view(), "a:wizard"));
        app.compact = true;
        assert!(has_intent(&app.sessions_view(), "a:wizard"));
        app.catalog = json!({"campaign_roles":{"coast":"viewer"}});
        assert!(!has_intent(&app.sessions_view(), "a:wizard"));
        app.catalog = json!({"campaign_roles":{"coast":"owner"}});
        assert!(has_intent(&app.sessions_view(), "a:wizard"));
        app.logged_in = false;
        assert!(!has_intent(&app.sessions_view(), "a:wizard"));
        assert!(!has_intent(&app.sessions_view(), "a:relay"));
    }

    #[test]
    fn whole_turn_previews_filtered_labels_and_stops_at_markers() {
        let mut app = App {
            workspace: json!({"role":"owner"}),
            tab: "Transcript".into(),
            transcript: json!({"version":2,"lines":[
                {"id":"a","speaker":"Robin","text":"Away","tag":"ic"},
                {"id":"b","speaker":"Robin","text":"Here","tag":"table"},
                {"id":"c","speaker":"Robin","text":"Here","marker":"New","tag":"table"},
            ]}),
            ..Default::default()
        };
        app.sessions_action("s:search", "Here");
        app.sessions_action("s:edit:1", "");
        app.sessions_action("s:scope:whole", "");
        app.set("key", "tag");
        app.set("tag", "rules");
        app.sessions_action("s:save", "");
        assert_eq!(app.sessions.changes.len(), 2);
        assert_eq!(app.sessions.previous[1]["tag"], "table");
        assert!(
            app.change_preview()
                .iter()
                .any(|n| n.text.contains("1 hidden"))
        );
    }
    #[test]
    fn permission_changes_and_stale_revisions_invalidate_review_actions() {
        let mut app = App {
            selected: json!({"id":"c/s","access":{"edit":false,"copy":false}}),
            tab: "Transcript".into(),
            transcript: json!({"version":1,"lines":[
                {"id":"a","speaker":"GM","tag":"narration"},
                {"id":"b","speaker":"Robin","tag":"ic"},
                {"id":"c","source":"Foundry"},
                {"id":"d","speaker":"GM","tag":"rules"},
                {"id":"e","speaker":"Taylor","tag":"unclassified"}
            ]}),
            ..Default::default()
        };
        let toolbar = app.transcript_toolbar();
        for action in ["s:export", "s:reviews", "s:annotations", "s:focus"] {
            assert!(!has_intent(&toolbar, action));
        }
        app.sessions.markers = json!({"version":1,"annotations":[
            {"kind":"flag","line":"a"},{"kind":"flag","line":"d","resolved":true}
        ]});
        app.sessions_action("s:queue", "");
        let review = app.review_queue();
        for i in 0..5 {
            assert_eq!(
                has_intent(&review, &format!("s:locate:{i}")),
                matches!(i, 0 | 1 | 4)
            );
        }
        app.selected["access"]["transcript"] = json!(false);
        assert!(!has_intent(&app.review_queue(), "s:locate:1"));
        app.sessions_action("s:locate:1", "");
        assert!(app.sessions.jump.is_empty());
        app.selected["access"]["transcript"] = json!(true);
        app.transcript["version"] = json!(2);
        app.sessions_action("s:locate:1", "");
        assert!(app.sessions.jump.is_empty());
        app.sessions_action("s:queue", "");
        assert!(!has_intent(&app.review_queue(), "s:locate:0"));
        app.sessions_action("s:locate:1", "");
        assert_eq!(app.sessions.jump, "b");
        assert!(app.modal.is_empty());
    }
}
