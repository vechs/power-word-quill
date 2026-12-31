//! Journal is an independent reading position on the authorised campaign.
//! Edits, discussion and source jumps reuse the revision-bound Notebook commands.
use super::*;
use quill_design::{
    Glyph,
    journal::{self, ATLAS, CATEGORIES, COLLECTIONS, ClaimStatus, CollectionRow, MAP_ZOOM},
};

#[derive(Default)]
pub(super) struct Journal {
    current: String,
    collection: Option<usize>,
    zoom: u8,
    trail: Vec<(String, u64)>,
    expanded: bool,
    browse: bool,
    inspect: bool,
    status: Option<ClaimStatus>,
    choose_status: bool,
    unread: bool,
    sources: bool,
    tool: String,
    preview: Option<Preview>,
}

struct Entries<'a> {
    entries: Vec<&'a Value>,
    counts: [usize; COLLECTIONS.len()],
    maps: usize,
    unread: u64,
    selected: Option<&'a Value>,
}

fn is_map(m: &Value) -> bool {
    m["has_image"] == true
        && (m["kind"] == "handout"
            || (m["kind"] == "knowledge" && journal::location(s(m, "category"))))
}

struct Preview {
    generation: u64,
    id: String,
    version: u64,
    ticket: String,
    data: Value,
}

fn collection(m: &Value) -> usize {
    journal::collection_index(m["kind"] == "knowledge", s(m, "category"))
}

fn status(m: &Value) -> Option<ClaimStatus> {
    (m["kind"] == "knowledge").then(|| {
        ClaimStatus::WIRE
            .iter()
            .position(|v| *v == s(m, "status"))
            .map(|i| ClaimStatus::ALL[i])
            .unwrap_or_default()
    })
}

impl App {
    pub(super) fn journal_tab(&self) -> bool {
        matches!(
            self.tab.as_str(),
            "Knowledge" | "Board" | "Graph" | "Timeline"
        )
    }
    pub(crate) fn journal_creation_allowed(&self) -> bool {
        self.knowledge.status != knowledge::LibraryStatus::Unavailable
            && !matches!(self.role().as_str(), "" | "viewer")
            && !self.campaign_paused()
    }
    pub(crate) fn journal_new_entry(&self) -> Option<Node> {
        self.journal_creation_allowed()
            .then(|| tool_command(quill_design::tools::Tool::NewEntry, "n:new").class("primary"))
    }
    pub(super) fn journal_category(&self) -> &'static str {
        if self.tab == "Knowledge" {
            match self.notebook.journal.collection {
                Some(ATLAS) => "Location",
                Some(i) => CATEGORIES.get(i).copied().unwrap_or("Lore"),
                None => "Lore",
            }
        } else {
            "Lore"
        }
    }
    pub(crate) fn current_journal_id(&self) -> String {
        self.journal_entries()
            .selected
            .map_or_else(String::new, |m| s(m, "id").to_owned())
    }
    pub(crate) fn open_journal(&mut self, id: &str) {
        self.go("Knowledge");
        self.notebook.journal = Journal {
            current: id.to_owned(),
            ..Default::default()
        };
    }
    pub(super) fn journal_action(&mut self, op: &str, arg: &str, value: &str) {
        if op == "map" {
            if self.notebook.journal.collection != Some(ATLAS) {
                return;
            }
            // The button's opaque handle can outlive a search, revision or role change.
            let entries = self.journal_entries();
            let Some(current) = entries.selected.filter(|v| is_map(v)) else {
                return;
            };
            let Some(next) = entries
                .entries
                .iter()
                .copied()
                .find(|v| is_map(v) && s(v, "id") == arg)
            else {
                return;
            };
            let mut trail = self.map_trail(current);
            if !trail.contains(&(arg.to_owned(), version(next)))
                && !has(current, "related", arg)
                && !has(next, "related", s(current, "id"))
            {
                return;
            }
            journal::visit_map(&mut trail, (arg.to_owned(), version(next)));
            let j = &mut self.notebook.journal;
            j.trail = trail;
            arg.clone_into(&mut j.current);
            j.zoom = 1;
            j.browse = false;
            j.inspect = false;
            self.notebook.images.clear();
            return;
        }
        let j = &mut self.notebook.journal;
        match op {
            "clear-filters" => {
                j.collection = None;
                j.status = None;
                j.choose_status = false;
                j.unread = false;
                j.browse = false;
                j.zoom = 1;
            }
            "browse" => {
                j.browse = !j.browse;
                j.inspect = false;
            }
            "show-comments" | "show-sources" => {
                j.browse = false;
                let sources = op == "show-sources";
                j.inspect = !j.inspect || j.sources != sources;
                j.sources = sources;
            }
            "zoom" => {
                if let Ok(zoom) = arg.parse::<u8>()
                    && MAP_ZOOM.contains(&zoom)
                {
                    j.zoom = zoom;
                }
            }
            "collection" => {
                j.trail.clear();
                let filter = arg.parse::<usize>().ok().filter(|i| *i <= ATLAS);
                if j.collection != filter {
                    j.zoom = 1;
                }
                j.expanded = j.collection != filter || !j.expanded;
                j.collection = filter;
                if filter == Some(CATEGORIES.len()) {
                    j.status = None;
                }
            }
            "read" | "link" if self.items.iter().any(|m| m["id"] == arg) => {
                j.trail.clear();
                if op == "link" {
                    *j = Journal::default();
                    self.fields.remove("k:query");
                }
                j.browse = false;
                j.inspect = false;
                j.zoom = 1;
                arg.clone_into(&mut j.current);
                self.notebook.images.clear();
            }
            "status" => j.choose_status = !j.choose_status,
            "select" => {
                j.status = ClaimStatus::WIRE
                    .iter()
                    .position(|v| *v == value)
                    .map(|i| ClaimStatus::ALL[i]);
                j.choose_status = false;
                if j.collection == Some(CATEGORIES.len()) {
                    j.collection = None;
                }
            }
            "unread" => j.unread = !j.unread,
            "sources" => j.sources = true,
            "comments" => j.sources = false,
            "tool" => {
                if j.tool == arg {
                    j.tool.clear()
                } else {
                    arg.clone_into(&mut j.tool)
                }
            }
            _ => {}
        }
    }

    fn journal_entries(&self) -> Entries<'_> {
        let j = &self.notebook.journal;
        let query = self.get("k:query").trim().to_lowercase();
        let unread: u64 = self.items.iter().filter_map(|m| m["unread"].as_u64()).sum();
        let mut counts = [0; COLLECTIONS.len()];
        let mut maps = 0;
        let mut entries = self
            .items
            .iter()
            .filter(|m| {
                (!j.unread || unread == 0 || m["unread"].as_u64().unwrap_or_default() > 0)
                    && (j.status.is_none() || j.status == status(m))
                    && matches_query(m, &query)
            })
            .filter(|m| {
                let i = collection(m);
                counts[i] += 1;
                let map = is_map(m);
                maps += usize::from(map);
                j.collection
                    .is_none_or(|c| if c == ATLAS { map } else { i == c })
            })
            .collect::<Vec<_>>();
        // The desktop opens the illustrated beacon in the synthetic campaign too.
        if self.demo {
            entries.sort_by_key(|m| m["cover"] != "beacon");
        }
        let selected = journal::selection(
            &entries,
            entries.iter().copied().find(|m| m["id"] == j.current),
        );
        Entries {
            entries,
            counts,
            unread,
            selected,
            maps,
        }
    }

    pub(super) fn journal_view(&self) -> Node {
        let j = &self.notebook.journal;
        let query = self.get("k:query");
        let Entries {
            entries,
            counts,
            unread,
            selected,
            maps,
        } = self.journal_entries();
        let mut index = vec![row(vec![
            caption("small", "Collections"),
            node("div").class("spacer"),
            command("Status", "n:journal:status")
                .glyph(Glyph::Checklist.path())
                .class("line-action")
                .checked(j.choose_status),
        ])];
        if j.choose_status {
            let mut choices = vec![(String::new(), "All".to_owned())];
            choices.extend(
                ClaimStatus::WIRE
                    .into_iter()
                    .zip(ClaimStatus::LABELS)
                    .map(|(wire, label)| (wire.to_owned(), label.to_owned())),
            );
            index.push(
                select(
                    "journal-status",
                    j.status.map_or("", |v| ClaimStatus::WIRE[v as usize]),
                    choices,
                )
                .hint("Status")
                .action("n:journal:select"),
            );
        } else if let Some(status) = j.status {
            index.push(
                button(
                    format!("{} ×", self.message(status.label_key())),
                    "n:journal:select",
                )
                .value(""),
            );
        }
        if unread > 0 {
            index.push(
                button(
                    format!("{} · {unread}", self.message("Unread")),
                    "n:journal:unread",
                )
                .checked(j.unread),
            );
        }
        for filter in std::iter::once(None).chain((0..=ATLAS).map(Some)) {
            let summary = if filter == Some(ATLAS) {
                if maps == 0 && j.collection != filter {
                    continue;
                }
                CollectionRow {
                    label: "Atlas",
                    glyph: Glyph::Pin,
                    count: maps,
                }
            } else {
                CollectionRow::new(filter, &counts)
            };
            let active = filter == j.collection;
            let key = filter.map_or_else(|| "all".into(), |i| i.to_string());
            index.push(
                row(vec![
                    command(summary.label, format!("n:journal:collection:{key}"))
                        .hint(format!(
                            "{} · {}",
                            self.message(summary.label),
                            summary.count
                        ))
                        .glyph(summary.glyph.path())
                        .checked(active),
                    text("small", summary.count.to_string()),
                ])
                .class("row journal-collection"),
            );
            if active && journal::show_entries(j.expanded, query, true) {
                for m in &entries {
                    index.push(
                        button(
                            format!("{}\n{}", s(m, "title"), self.destination(m)),
                            format!("n:journal:read:{}", s(m, "id")),
                        )
                        .class("journal-entry")
                        .checked(selected.is_some_and(|item| item["id"] == m["id"])),
                    );
                }
            }
        }
        self.journal_tools(&mut index);
        let mut columns = vec![group("journal-collections", index)];
        if let Some(m) = selected {
            let actions = self.note_actions(m);
            columns.push(group(
                "note-page journal-page",
                vec![self.journal_article(m, &actions)],
            ));
            columns.push(self.journal_aside(m, &actions));
        } else {
            columns.push(group(
                "note-page journal-page",
                vec![
                    caption("h2", "Campaign knowledge"),
                    self.empty_knowledge(
                        !query.is_empty()
                            || j.status.is_some()
                            || j.collection.is_some()
                            || j.unread,
                    ),
                ],
            ));
        }
        let mut strip = vec![
            command("Collections", "n:journal:browse")
                .glyph(Glyph::Book.path())
                .checked(j.browse),
        ];
        if selected.is_some() {
            strip
                .push(command("Sources", "n:journal:show-sources").checked(j.inspect && j.sources));
            strip.push(
                command("Discussion", "n:journal:show-comments").checked(j.inspect && !j.sources),
            );
        }
        let class = if j.browse {
            "journal browse"
        } else if j.inspect {
            "journal inspect"
        } else {
            "journal"
        };
        group(
            class,
            vec![
                group("row journal-strip", strip),
                group("journal-layout", columns),
            ],
        )
    }

    fn map_trail(&self, current: &Value) -> Vec<(String, u64)> {
        let mut path = vec![(s(current, "id").to_owned(), version(current))];
        let saved = &self.notebook.journal.trail;
        if saved.last() != path.last() {
            return path;
        }
        let mut child = current;
        for (id, rev) in saved.iter().rev().skip(1) {
            let Some(parent) = self
                .items
                .iter()
                .find(|m| m["id"] == *id && version(m) == *rev && is_map(m))
            else {
                break;
            };
            if !has(parent, "related", s(child, "id")) && !has(child, "related", id) {
                break;
            }
            path.push((id.clone(), *rev));
            child = parent;
        }
        path.reverse();
        path
    }

    fn journal_article(&self, m: &Value, actions: &[Node]) -> Node {
        let mut bar = vec![
            caption("small", if self.demo { "PWQ" } else { "Server copy" }),
            text("small", "→"),
            caption("small", journal::collection_name(collection(m))),
            node("div").class("spacer"),
        ];
        for action in actions {
            if action.action.starts_with("n:edit:") {
                bar.push(action.clone().class("line-action"));
            } else if action.action.starts_with("n:copy:")
                && self.selected["access"]["copy"] != false
            {
                bar.push(
                    action
                        .clone()
                        .glyph(Glyph::Copy.path())
                        .class("line-action"),
                );
            }
        }
        let mut meta = vec![];
        if let Some(status) = status(m) {
            let class = match status {
                ClaimStatus::Confirmed => "journal-status confirmed",
                ClaimStatus::Contradiction => "journal-status disputed",
                _ => "journal-status",
            };
            meta.push(caption("small", status.label_key()).class(class));
        }
        let date = join(&[s(m, "event_date"), s(m, "event_end"), s(m, "progress")]);
        if !date.is_empty() {
            meta.push(text("small", date));
        }
        if m["session"].is_string() && m["session"] == self.transcript["id"] {
            meta.push(text("small", s(&self.selected, "name")));
        }
        let heading = group(
            "journal-heading",
            vec![
                row(bar),
                row(meta),
                text("h1", s(m, "title")).class("journal-title"),
            ],
        );
        let mut body = vec![heading];
        self.note_body(m, &mut body, is_map(m));
        // Preserve the normal revision-bound View image action until the
        // authorised cover is available. No private pins travel with it.
        // A location or handout uses the same controls in every collection.
        let journal = &self.notebook.journal;
        if is_map(m) && body.get(1).is_some_and(|cover| cover.kind == "img") {
            let zoom = journal.zoom.max(1);
            let controls = MAP_ZOOM
                .into_iter()
                .map(|level| {
                    button(format!("{level}×"), format!("n:journal:zoom:{level}"))
                        .checked(level == zoom)
                })
                .collect();
            let mut layers = vec![body.remove(1)];
            let mut labels = vec![];
            for (i, point) in journal::map_annotations(s(m, "text")).enumerate() {
                let name = format!("M{}", i + 1);
                let description = format!("{name} · {}", point.label);
                let mut marker = text("span", name).hint(&description).class("atlas-note");
                marker.atlas_position = Some((point.x, point.y));
                layers.push(marker);
                labels.push(text("small", description));
            }
            let cover = group("atlas-cover", layers);
            body.insert(1, row(controls).class("row atlas-zoom"));
            body.insert(2, group(&format!("atlas-window zoom-{zoom}"), vec![cover]));
            if !labels.is_empty() {
                body.insert(3, row(labels).class("row atlas-labels"));
            }
        }
        if journal.collection == Some(ATLAS) && is_map(m) {
            let entries = self.journal_entries();
            let path = self.map_trail(m);
            let mut adjacent = vec![];
            for other in entries.entries {
                let id = s(other, "id");
                if id == s(m, "id") {
                    continue;
                }
                let previous = path.iter().any(|(key, _)| key == id);
                if previous || has(m, "related", id) || has(other, "related", s(m, "id")) {
                    let glyph = if previous { Glyph::Back } else { Glyph::Link };
                    adjacent.push(
                        button(s(other, "title"), format!("n:journal:map:{id}"))
                            .glyph(glyph.path()),
                    );
                }
            }
            if !adjacent.is_empty() {
                body.insert(1, row(adjacent).class("row atlas-routes"));
            }
        }
        let mut titles = self
            .entries()
            .filter(|v| has(m, "related", s(v, "id")))
            .map(|v| (s(v, "title"), s(v, "id")))
            .collect::<Vec<_>>();
        titles.sort_unstable_by_key(|(title, _)| std::cmp::Reverse(title.len()));
        for block in &mut body {
            if matches!(block.kind.as_str(), "p" | "li" | "blockquote" | "h2" | "h3")
                && !block.has("note-tags")
            {
                link_mentions(block, &titles);
            }
        }
        let sources = self.note_sources(m, actions);
        body.extend(sources);
        body.push(node("hr"));
        body.push(caption("h2", "Connections"));
        self.note_links(m, &mut body);
        let other = actions
            .iter()
            .filter(|n| {
                ["n:review:", "n:unshare:", "n:delete:"]
                    .iter()
                    .any(|op| n.action.starts_with(op))
            })
            .cloned()
            .collect::<Vec<_>>();
        if !other.is_empty() {
            body.push(row(other));
        }
        node("article").class("journal-article").children(body)
    }

    pub(super) fn note_sources(&self, m: &Value, actions: &[Node]) -> Vec<Node> {
        actions
            .iter()
            .filter(|n| n.action.starts_with("n:source:"))
            .map(|action| {
                let id = action.action.rsplit(':').next().unwrap_or_default();
                let line = arr(&self.transcript, "lines")
                    .iter()
                    .enumerate()
                    .find(|(_, l)| l["id"] == id);
                if self.selected["access"]["transcript"] != false
                    && self.selected["access"]["copy"] != false
                    && m["session"].is_string()
                    && self.transcript["id"] == m["session"]
                    && (self.demo
                        || (m["source_version"].is_u64()
                            && m["source_version"] == self.transcript["version"]))
                    && let Some((i, line)) = line
                {
                    group(
                        "journal-source",
                        vec![
                            text("small", s(line, "speaker")),
                            text("p", s(line, "text")),
                            button(action.text.clone(), format!("s:jump:{i}")),
                        ],
                    )
                } else {
                    action.clone()
                }
            })
            .collect()
    }

    fn journal_aside(&self, m: &Value, actions: &[Node]) -> Node {
        let sources = self.notebook.journal.sources;
        let mut aside = vec![
            row(vec![
                command("Discussion", "n:journal:comments").checked(!sources),
                command("Sources", "n:journal:sources").checked(sources),
            ])
            .class("row journal-tabs"),
        ];
        if sources {
            aside.push(caption("h2", "Evidence"));
            aside.push(text("small", self.destination(m)));
            aside.extend(self.note_sources(m, actions));
            self.note_links(m, &mut aside);
        } else {
            self.journal_discussion(m, actions, &mut aside);
        }
        group("journal-inspector", aside)
    }
}

impl App {
    // Fetch only the selected article's public discussion. Use an independent
    // read ticket, never the editor's write anchor. Invalidate on any route,
    // permission refresh, revision change or return from a modal.
    pub(crate) fn prepare_journal_discussion(&mut self) {
        if self.demo
            || !self.logged_in
            || self.tab != "Knowledge"
            || !self.modal.is_empty()
            || self.notebook.journal.sources
            || self.notebook.scope != self.note_scope()
        {
            self.notebook.journal.preview = None;
            return;
        }
        let Some(m) = self.journal_entries().selected else {
            self.notebook.journal.preview = None;
            return;
        };
        let id = s(m, "id");
        let base = version(m);
        if self
            .notebook
            .journal
            .preview
            .as_ref()
            .is_some_and(|p| p.generation == self.generation && p.id == id && p.version == base)
        {
            return;
        }
        let ticket = format!("n:preview:{}", self.uid());
        let path = format!(
            "{}/{id}/discussion?base={base}&after=0",
            self.materials_path()
        );
        self.notebook.journal.preview = Some(Preview {
            generation: self.generation,
            id: id.into(),
            version: base,
            ticket: ticket.clone(),
            data: Value::Null,
        });
        self.request(&ticket, "GET", &path, Value::Null);
    }

    pub(super) fn journal_reply(&mut self, tag: &str, data: Value) {
        if let Some(p) = self.notebook.journal.preview.as_mut()
            && p.ticket == tag
            && p.generation == self.generation
        {
            p.data = data;
        }
    }

    fn journal_discussion(&self, m: &Value, actions: &[Node], aside: &mut Vec<Node>) {
        let id = s(m, "id");
        let preview = if self.demo {
            &self.tour.data["discussions"][id]
        } else {
            self.notebook
                .journal
                .preview
                .as_ref()
                .filter(|p| {
                    p.generation == self.generation && p.id == id && p.version == version(m)
                })
                .map_or(&Value::Null, |p| &p.data)
        };
        let thread = format!("n:discussion:{id}");
        let write = self.role() != "viewer";
        let mut reactions = discussion::reactions(preview)
            .filter(|r| r["count"].as_u64().is_some_and(|n| n > 0))
            .map(|r| {
                button(format!("{} {}", s(r, "emoji"), r["count"]), &thread)
                    .hint(format!("Open discussion · {}", s(r, "emoji")))
                    .checked(r["mine"] == true)
            })
            .collect::<Vec<_>>();
        if write {
            reactions.push(
                command("Add reaction", format!("{thread}:pick:"))
                    .class("line-action")
                    .glyph(Glyph::EmojiAdd.path()),
            );
        }
        if !reactions.is_empty() {
            aside.push(row(reactions).class("row journal-reactions"));
        }
        let total = preview["total"].as_u64().unwrap_or(0);
        aside.push(row(vec![
            caption("h2", "Discussion"),
            text("small", total.to_string()),
        ]));
        for c in arr(preview, "comments").iter().take(5) {
            let mine = c["author"] == self.workspace["user_id"];
            let name = if mine {
                "You"
            } else {
                self.notebook
                    .members
                    .iter()
                    .find(|v| v["user_id"] == c["author"])
                    .map_or("Member", |v| s(v, "name"))
            };
            let stamp = s(c, "created_at");
            let mut detail = vec![
                text("small", format!("#{} · {name}", c["seq"])),
                text("timestamp", stamp).class("discussion-time"),
            ];
            if let Some(parent) = c["reply_to_seq"].as_u64() {
                detail.push(text("small", format!("Replying to #{parent}")));
            }
            detail.push(text("p", s(c, "text")));
            if write && let Some(comment) = c["id"].as_str() {
                detail.push(row(vec![
                    command("Add reaction", format!("{thread}:pick:{comment}"))
                        .class("line-action")
                        .glyph(Glyph::EmojiAdd.path()),
                    command("Reply", format!("{thread}:reply:{comment}")).class("journal-reply"),
                ]));
            }
            aside.push(group(
                "journal-comment",
                vec![
                    text("small", name.chars().take(1).collect::<String>()).class("journal-avatar"),
                    group("journal-comment-body", detail),
                ],
            ));
        }
        if let Some((first, alerts)) = actions
            .iter()
            .filter(|a| a.action.starts_with("n:discussion:"))
            .cloned()
            .collect::<Vec<_>>()
            .split_first()
        {
            aside.push(command("Open discussion", &first.action));
            aside.extend_from_slice(alerts);
        }
    }

    fn journal_tools(&self, index: &mut Vec<Node>) {
        if self.selected["access"]["transcript"] == false
            || self.selected["access"]["copy"] == false
            || !self.transcript["lines"].is_array()
        {
            return;
        }
        index.push(node("hr"));
        index.push(caption("small", "Session tools"));
        for (tool, label, glyph) in [
            ("references", "References", Glyph::Book),
            ("highlights", "Highlights", Glyph::Bookmark),
            ("actors", "Actors", Glyph::Group),
        ] {
            let active = self.notebook.journal.tool == tool;
            index.push(
                command(label, format!("n:journal:tool:{tool}"))
                    .glyph(glyph.path())
                    .checked(active)
                    .class("journal-tool"),
            );
            if !active {
                continue;
            }
            let mut children = vec![];
            if tool == "references" {
                for reference in arr(&self.transcript, "references") {
                    children.push(text("strong", s(reference, "name")));
                    for article in arr(reference, "articles").iter().filter_map(Value::as_str) {
                        children.push(text("small", article));
                    }
                }
                if !children.is_empty() && self.role() != "viewer" {
                    children.push(command("Note from reference", "n:reference"));
                }
            } else {
                let mut names = std::collections::HashSet::new();
                for (i, line) in arr(&self.transcript, "lines").iter().enumerate() {
                    if tool == "actors" {
                        let name = s(line, "actor");
                        if !name.is_empty() && names.insert(name) {
                            children.push(button(name, format!("s:jump:{i}")));
                        }
                    } else {
                        for note in arr(line, "notes") {
                            children.push(button(s(note, "text"), format!("s:jump:{i}")));
                        }
                    }
                }
            }
            if children.is_empty() {
                children.push(caption("small", "No matching materials."));
            }
            index.push(group("journal-session", children));
        }
    }
}

// Resolve against the authorised, explicitly linked records only. Keep
// ambiguous names literal and never interpret an imported URL as an action.
fn link_mentions(block: &mut Node, titles: &[(&str, &str)]) {
    if titles.is_empty() {
        return;
    }
    let parts = if block.children.is_empty() {
        vec![text("text", std::mem::take(&mut block.text))]
    } else {
        std::mem::take(&mut block.children)
    };
    for part in parts {
        let (raw, spans) = journal::inline_links(&part.text, titles);
        if spans.is_empty() {
            block.children.push(part);
            continue;
        }
        let mut start = 0;
        for (range, id) in spans {
            if start < range.start {
                block
                    .children
                    .push(text(&part.kind, &raw[start..range.start]));
            }
            let role = match part.kind.as_str() {
                "em" => "journal-link italic",
                "strong" => "journal-link bold",
                _ => "journal-link",
            };
            block
                .children
                .push(button(&raw[range.clone()], format!("n:link:{id}")).class(role));
            start = range.end;
        }
        if start < raw.len() {
            block.children.push(text(&part.kind, &raw[start..]));
        }
    }
}

#[test]
fn inline_mentions_require_visible_unambiguous_targets_and_preserve_emphasis() {
    let titles = [("Beacon", "one"), ("Bay", "two"), ("Bay", "three")];
    let mut paragraph = node("p").children(vec![
        text("em", "Look at [[Beacon|灯台]]"),
        text("text", " and Bay. Not [[Hidden]]."),
    ]);
    link_mentions(&mut paragraph, &titles);
    assert_eq!(paragraph.children[0].kind, "em");
    let link = &paragraph.children[1];
    assert!(link.has("journal-link") && link.has("italic"));
    assert_eq!(link.text, "灯台");
    assert_eq!(link.action, "n:link:one");
    assert_eq!(paragraph.children[2].text, " and Bay. Not [[Hidden]].");
}
