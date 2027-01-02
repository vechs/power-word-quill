//! Session tools read only the current authorised transcript and its revision.
use super::*;
use quill_design::{Glyph, navigation::SessionTool};
use std::collections::BTreeMap;

const PAGE: usize = 40;

// A label can itself contain query operators, parentheses or quotation marks.
pub(super) fn literal(value: &str) -> String {
    format!(r#""{}""#, value.replace('\\', "\\\\").replace('"', "\\\""))
}

#[derive(Default)]
pub(super) struct Tools {
    open: bool,
    tab: SessionTool,
    page: usize,
    sort: usize,
    descending: bool,
}

fn icon(label: &'static str, action: impl Into<String>, glyph: Glyph) -> Node {
    command(label, action)
        .glyph(glyph.path())
        .class("line-action")
}

impl App {
    pub(super) fn session_tools_button(&self) -> Node {
        icon("Session tools", "s:tools:toggle", Glyph::Tools).checked(self.sessions.tools.open)
    }

    pub(super) fn with_session_tools(&self, feed: Node) -> Node {
        let tools = &self.sessions.tools;
        if !tools.open || self.selected["access"]["transcript"] == false {
            return feed;
        }
        let tabs = SessionTool::ALL
            .into_iter()
            .enumerate()
            .map(|(i, tab)| {
                command(tab.title(), format!("s:tools:tab:{i}")).checked(tools.tab == tab)
            })
            .collect();
        let mut panel = vec![
            row(tabs).class("row tools-tabs"),
            caption("h2", tools.tab.title()),
            command("Close tools", "s:tools:toggle")
                .glyph(Glyph::Close.path())
                .class("tool-icon tools-close"),
        ];
        if !self.demo {
            if self.campaign_paused() {
                panel.push(caption(
                    "small",
                    "Sync paused. Resume to check session access.",
                ));
            } else {
                let mut access = vec![self.message("Session access").to_owned()];
                access.push(
                    self.message(if self.can_edit_session() {
                        "Edit transcript"
                    } else {
                        "Read only"
                    })
                    .to_owned(),
                );
                if !self.can_copy_session() {
                    access.push(format!(
                        "{} ({})",
                        self.message("Export"),
                        self.message("Unavailable")
                    ));
                }
                if !self.can_hear_session() {
                    access.push(format!(
                        "{} ({})",
                        self.message("Audio"),
                        self.message("Unavailable")
                    ));
                }
                panel.push(text("small", access.join(" · ")));
            }
        }
        let lines = arr(&self.transcript, "lines");
        match tools.tab {
            SessionTool::References => self.reference_tools(&mut panel),
            SessionTool::Highlights => self.highlight_tools(lines, &mut panel),
            SessionTool::Actors => self.actor_tools(lines, &mut panel),
            SessionTool::Curate => self.curate_tools(lines, &mut panel),
        }
        group(
            "session-tools-layout",
            vec![feed, group("session-tools", panel)],
        )
    }

    pub(super) fn tools_action(&mut self, op: &str, arg: Option<usize>) {
        if self.tab != "Transcript" || self.selected["access"]["transcript"] == false {
            return;
        }
        let tools = &mut self.sessions.tools;
        let i = arg.unwrap_or(usize::MAX);
        match op {
            "toggle" => tools.open = !tools.open,
            _ if !tools.open => {}
            "tab" if let Some(tab) = SessionTool::ALL.get(i) => {
                tools.tab = *tab;
                tools.page = 0;
            }
            "page" => tools.page = i,
            "sort" => {
                tools.sort = (tools.sort + 1) % 3;
                tools.page = 0;
            }
            "direction" => {
                tools.descending = !tools.descending;
                tools.page = 0;
            }
            "jump" => {
                let id = s(&self.transcript["lines"][i], "id");
                if !id.is_empty() {
                    id.clone_into(&mut self.sessions.jump);
                }
            }
            "entry" if self.can_copy_session() && self.demo => {
                if let Some(item) = self.items.get(i)
                    && item["kind"] == "knowledge"
                    && item["session"] == self.transcript["id"]
                {
                    let id = s(item, "id").to_owned();
                    self.open_journal(&id);
                }
            }
            "actor" => {
                let actor = s(&self.transcript["lines"][i], "actor").to_owned();
                if !actor.is_empty() {
                    self.sessions_action("s:search", &format!("actor:{}", literal(&actor)));
                }
            }
            "article" if self.can_copy_session() => {
                if let Some(title) = arr(&self.transcript, "references")
                    .iter()
                    .flat_map(|r| arr(r, "articles"))
                    .nth(i)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                {
                    self.sessions_action("s:search", &literal(&title));
                }
            }
            "cite"
                if self.can_copy_session()
                    && self.role() != "viewer"
                    && arr(&self.transcript, "references").get(i).is_some() =>
            {
                self.notebook_action("n:reference", "");
                self.set("n:ref", i);
            }
            _ => {}
        }
    }

    fn tool_range(&self, count: usize, panel: &mut Vec<Node>) -> std::ops::Range<usize> {
        let last = count.saturating_sub(1) / PAGE;
        let page = self.sessions.tools.page.min(last);
        let start = page * PAGE;
        let end = (start + PAGE).min(count);
        if last > 0 {
            panel.push(row(vec![
                icon(
                    "Previous page",
                    format!("s:tools:page:{}", page.saturating_sub(1)),
                    Glyph::Previous,
                )
                .disabled(page == 0),
                text("small", format!("{}–{end} / {count}", start + 1)),
                icon(
                    "Next page",
                    format!("s:tools:page:{}", page + 1),
                    Glyph::Next,
                )
                .disabled(page == last),
            ]));
        }
        start..end
    }

    fn reference_tools(&self, panel: &mut Vec<Node>) {
        let references = arr(&self.transcript, "references");
        if !self.can_copy_session() || references.is_empty() {
            panel.push(caption("small", "No references available."));
            return;
        }
        let size = |r: &Value| arr(r, "articles").len().max(1);
        let range = self.tool_range(references.iter().map(size).sum(), panel);
        let (mut row_start, mut index) = (0, 0);
        for (i, reference) in references.iter().enumerate() {
            let articles = arr(reference, "articles");
            let end = row_start + size(reference);
            if row_start < range.end && end > range.start {
                let mut header = vec![
                    text("strong", s(reference, "name")),
                    text("small", articles.len().to_string()),
                ];
                if self.role() != "viewer" {
                    header.push(icon(
                        "Note from reference",
                        format!("s:tools:cite:{i}"),
                        Glyph::Note,
                    ));
                }
                panel.push(row(header).class("row tool-header"));
                for (j, article) in articles.iter().enumerate() {
                    if range.contains(&(row_start + j))
                        && let Some(title) = article.as_str()
                    {
                        panel.push(
                            button(title, format!("s:tools:article:{}", index + j))
                                .glyph(Glyph::Search.path())
                                .class("tool-search"),
                        );
                    }
                }
            }
            index += articles.len();
            row_start = end;
        }
    }

    fn highlight_tools(&self, lines: &[Value], panel: &mut Vec<Node>) {
        let mut notes = lines
            .iter()
            .enumerate()
            .flat_map(|(i, line)| {
                arr(line, "notes")
                    .iter()
                    .enumerate()
                    .map(move |(j, n)| (i, j, line, n))
            })
            .collect::<Vec<_>>();
        if notes.is_empty() {
            panel.push(caption("small", "No highlights yet."));
            return;
        }
        let tools = &self.sessions.tools;
        match tools.sort {
            1 => notes.sort_by_cached_key(|(_, _, line, _)| s(line, "speaker").to_lowercase()),
            2 => notes.sort_by_key(|(_, _, _, note)| note["colour"].as_u64().unwrap_or(0)),
            _ => {}
        }
        if tools.descending {
            notes.reverse();
        }
        panel.push(row(vec![
            caption("small", "Sort by"),
            command(["Session", "Speaker", "Colour"][tools.sort], "s:tools:sort"),
            if tools.descending {
                icon("Ascending", "s:tools:direction", Glyph::ArrowDownWideShort)
            } else {
                icon("Descending", "s:tools:direction", Glyph::ArrowDownShortWide)
            },
        ]));
        for &(i, j, line, note) in &notes[self.tool_range(notes.len(), panel)] {
            let mut actions = vec![
                text("small", format!("{} · {}", s(line, "time"), who(line))),
                icon(
                    "Jump to transcript",
                    format!("s:tools:jump:{i}"),
                    Glyph::Jump,
                ),
            ];
            if self.can_hear_session() && line["recording_offset_ms"].is_u64() {
                actions.push(icon("Play", format!("s:cue:{i}"), Glyph::Play));
            }
            if self.can_edit_session() && !foundry(line) {
                actions.push(icon(
                    "Edit highlight",
                    format!("s:highlight:{i}:{j}"),
                    Glyph::Edit,
                ));
            }
            if self.can_copy_session() && self.role() != "viewer" {
                actions.push(icon(
                    "Note from highlight",
                    format!("s:note:{i}:{j}"),
                    Glyph::Note,
                ));
            }
            let mut body = vec![
                row(actions),
                text("mark", s(note, "text"))
                    .class("sticky")
                    .value(note["colour"].as_u64().unwrap_or(0).to_string()),
            ];
            if !s(note, "note").is_empty() {
                body.push(text("p", s(note, "note")));
            }
            panel.push(group("tool-highlight", body));
        }
    }

    fn actor_tools(&self, lines: &[Value], panel: &mut Vec<Node>) {
        let mut actors = BTreeMap::new();
        for (i, line) in lines.iter().enumerate() {
            let name = s(line, "actor").trim();
            if !name.is_empty() {
                actors.entry(name).or_insert((i, 0usize)).1 += 1;
            }
        }
        if actors.is_empty() {
            panel.push(caption("small", "No assigned actors."));
        }
        let range = self.tool_range(actors.len(), panel);
        for (name, (i, count)) in actors.into_iter().skip(range.start).take(range.len()) {
            panel.push(row(vec![
                button(name, format!("s:tools:actor:{i}"))
                    .glyph(Glyph::Search.path())
                    .class("tool-search"),
                text("small", count.to_string()),
                icon(
                    "Jump to transcript",
                    format!("s:tools:jump:{i}"),
                    Glyph::Jump,
                ),
            ]));
        }
    }

    fn curate_tools(&self, lines: &[Value], panel: &mut Vec<Node>) {
        if self.worker_access() && self.transcript["version"] == self.job_version() {
            panel.push(command("Campaign intelligence", "s:reviews").glyph(Glyph::Spark.path()));
            panel.push(command("Review a range", "s:focus").glyph(Glyph::Search.path()));
        }
        let markers = &self.sessions.markers;
        if markers["version"].is_u64() && markers["version"] == self.transcript["version"] {
            if !self.demo && self.can_edit_session() {
                panel.push(command("Chapters & review", "s:annotations").glyph(Glyph::Edit.path()));
            }
            let marks = arr(markers, "annotations");
            for mark in &marks[self.tool_range(marks.len(), panel)] {
                if let Some(i) = lines.iter().position(|l| l["id"] == mark["line"]) {
                    panel.push(
                        button(
                            format!(
                                "{} · {} · {}",
                                s(&lines[i], "time"),
                                s(mark, "kind"),
                                s(mark, "title")
                            ),
                            format!("s:tools:jump:{i}"),
                        )
                        .glyph(Glyph::Jump.path()),
                    );
                }
            }
        }
        if self.can_copy_session() {
            panel.push(caption("h3", "Campaign knowledge"));
            panel.push(command("Journal", "tab:Journal").glyph(Glyph::Book.path()));
            if self.demo {
                for (index, item) in self
                    .items
                    .iter()
                    .enumerate()
                    .filter(|(_, m)| {
                        m["session"] == self.transcript["id"] && m["kind"] == "knowledge"
                    })
                    .take(PAGE)
                {
                    panel.push(button(s(item, "title"), format!("s:tools:entry:{index}")));
                }
            }
        }
        if panel.len() == 2 {
            panel.push(caption("small", "No markers yet."));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(a: &App) -> Node {
        a.with_session_tools(node("div").class("session-feed"))
    }
    fn has(n: &Node, action: &str) -> bool {
        n.action == action || n.children.iter().any(|c| has(c, action))
    }
    fn app() -> App {
        App {
            tab: "Transcript".into(),
            workspace: json!({"role":"viewer"}),
            transcript: json!({
                "version":4,
                "references":[{"name":"Guide","articles":["Clock"]}],
                "lines":[{"id":"line","text":"The clock struck.","actor":"Noor",
                    "notes":[{"text":"clock","colour":2}]}]
            }),
            ..Default::default()
        }
    }

    #[test]
    fn inspect_and_filter_without_losing_the_transcript_or_granting_copy() {
        let mut a = app();
        assert!(pane(&a).has("session-feed"));
        a.sessions_action("s:tools:toggle", "");
        assert!(has(&pane(&a), "s:tools:article:0"));
        assert!(!has(&pane(&a), "s:tools:cite:0"));
        a.sessions_action("s:tools:article:0", "");
        assert_eq!(a.sessions.query, r#""Clock""#);
        a.sessions_action("s:tools:tab:1", "");
        assert!(has(&pane(&a), "s:tools:jump:0"));
        assert!(!has(&pane(&a), "s:highlight:0:0"));
        a.sessions_action("s:tools:jump:0", "");
        a.resolve_feed_jump();
        assert!(a.sessions.tools.open && a.sessions.query.is_empty());
        assert_eq!(a.sessions.focus_offset, Some(0));
        a.sessions_action("s:tools:tab:2", "");
        a.sessions_action("s:tools:actor:0", "");
        assert_eq!(a.sessions.query, r#"actor:"Noor""#);
        a.selected["access"] = json!({"copy":false});
        a.sessions_action("s:tools:tab:0", "");
        a.sessions_action("s:tools:article:0", "");
        assert_eq!(a.sessions.query, r#"actor:"Noor""#);
        assert!(!has(&pane(&a), "s:tools:article:0"));
        a.selected["access"]["transcript"] = json!(false);
        assert!(pane(&a).has("session-feed"));
        a.sessions_load();
        assert!(!a.sessions.tools.open);
    }

    #[test]
    fn session_access_explains_effective_limits_until_revocation() {
        for compact in [true, false] {
            let mut a = app();
            a.compact = compact;
            a.selected = json!({"access":{"copy":false,"audio":false,"edit":true}});
            a.sessions_action("s:tools:toggle", "");
            let panel = format!("{:?}", pane(&a));
            assert!(panel.contains("Read only"));
            assert!(panel.contains("Export (Unavailable)"));
            assert!(panel.contains("Audio (Unavailable)"));
            a.workspace["role"] = json!("editor");
            a.selected["access"]["copy"] = json!(true);
            let panel = format!("{:?}", pane(&a));
            assert!(panel.contains("Edit transcript"));
            assert!(!panel.contains("Export (Unavailable)"));
            a.selected["access"]["transcript"] = json!(false);
            assert!(!format!("{:?}", pane(&a)).contains("Session access"));
        }
    }

    #[test]
    fn pagination_preserves_source_indices_and_markers_require_current_version() {
        let mut a = app();
        a.transcript["lines"][0]["notes"] = json!(vec![json!({"text":"clock"}); PAGE + 1]);
        a.workspace["role"] = json!("owner");
        a.sessions_action("s:tools:toggle", "");
        a.sessions_action("s:tools:tab:1", "");
        let last = format!("s:highlight:0:{PAGE}");
        assert!(!has(&pane(&a), &last));
        a.sessions_action("s:tools:page:1", "");
        assert!(has(&pane(&a), &last));
        a.sessions_action("s:tools:tab:3", "");
        a.sessions.markers =
            json!({"version":3,"annotations":[{"line":"line","kind":"chapter","title":"River"}]});
        assert!(!has(&pane(&a), "s:tools:jump:0"));
        a.sessions.markers["version"] = json!(4);
        assert!(has(&pane(&a), "s:tools:jump:0"));
    }
}
