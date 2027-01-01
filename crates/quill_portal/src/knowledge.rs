//! Derive the board, timeline and linked pages from one authorised collection.
use super::*;
mod bookmarks;
mod graph;
pub(super) use bookmarks::Bookmarks;
use quill_design::graph::{GraphHistory, GraphInspector, Visit};
use quill_design::journal::{collection_index, collection_name};
use quill_design::knowledge::{Direction, KnowledgeCard, collection_glyph};
use std::collections::HashSet;
mod board;
mod planning;
mod timeline;
/// Empty responses only describe material the server authorised. Never
/// infer an empty campaign from a missing grant or pending request.
#[derive(Default, PartialEq)]
pub(super) enum LibraryStatus {
    #[default]
    Unavailable,
    Loading,
    Ready,
}

#[derive(Default)]
pub(super) struct Knowledge {
    pub(super) last_page: Option<quill_design::navigation::Page>,
    pub(super) status: LibraryStatus,
    center: String,
    history: GraphHistory<String, GraphInspector>,
    filter: GraphInspector,
    saved: Vec<Visit<String, GraphInspector>>,
    paths: bool,
    list_mode: bool,
    explore_diagram: bool,
    inspect: bool,
    destination: String,
    home: String,
    board: board::Board,
    pub(super) desk: planning::Desk,
    timeline: timeline::Timeline,
    pub(super) offset: usize,
}
impl Knowledge {
    pub(super) fn reset_pages(&mut self) {
        self.offset = 0;
        self.board.pages.fill(0);
        self.timeline.page = 0;
    }
}

fn card_action(card: KnowledgeCard, action: String, class: &str) -> Node {
    let mut hint = format!("{}, {}", card.title, card.category);
    if let Some(count) = card.links {
        let noun = if count == 1 { "link" } else { "links" };
        hint.push_str(&format!(", {}, {count} {noun}", card.origin));
        for part in [&card.date, &card.excerpt] {
            if !part.is_empty() {
                hint.push_str(", ");
                hint.push_str(part);
            }
        }
    }
    Node {
        card: Some(Box::new(card)),
        ..button(hint, action).class(class)
    }
}

fn excerpt(item: &Value) -> String {
    quill_design::journal::preview_text(s(item, "text"), 150)
}

fn collection(item: &Value) -> usize {
    collection_index(
        !matches!(s(item, "kind"), "note" | "handout"),
        category(item),
    )
}
fn origin(item: &Value, demo: bool) -> &'static str {
    if !demo {
        return "Server copy";
    }
    arr(item, "sources")
        .iter()
        .find_map(|src| match s(src, "target") {
            "Markdown" => Some("Markdown"),
            "Foundry" => Some("Foundry VTT"),
            _ => None,
        })
        .unwrap_or("PWQ")
}

impl App {
    fn knowledge_card(&self, item: &Value, visible: &HashSet<&str>, compact: bool) -> Node {
        let id = s(item, "id");
        let index = collection(item);
        let name = collection_name(index);
        let mut card =
            KnowledgeCard::compact(self.message(name), collection_glyph(name), s(item, "title"));
        card.origin = self.message(origin(item, self.demo)).into();
        let mut class = format!("entry tint-{index}");
        if compact {
            class.push_str(" compact-card");
        } else {
            card.excerpt = excerpt(item);
            card.date = self
                .custom_label(s(item, "event_date"))
                .unwrap_or_else(|| timeline::day_label(s(item, "event_date")));
            card.links = Some(
                arr(item, "related")
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|other| *other != id && visible.contains(other))
                    .collect::<HashSet<_>>()
                    .len()
                    + if self.demo {
                        arr(item, "sources").len() + usize::from(item["line"].is_string())
                    } else {
                        0
                    },
            );
            if self.demo {
                match s(item, "cover") {
                    "beacon" => class.push_str(" beacon-cover"),
                    "chart" => class.push_str(" chart-cover"),
                    _ => {}
                }
            }
        }
        card_action(card, format!("read:{id}"), &class)
    }
}
fn category(item: &Value) -> &str {
    item["category"].as_str().unwrap_or_else(|| s(item, "kind"))
}
fn shared_source(a: &Value, b: &Value) -> bool {
    if !a["session"].is_string() || a["session"] != b["session"] {
        return false;
    }
    let contains = |id: &Value| {
        id.is_string() && (b["line"] == *id || arr(b, "citations").iter().any(|c| c["line"] == *id))
    };
    contains(&a["line"]) || arr(a, "citations").iter().any(|c| contains(&c["line"]))
}
impl App {
    pub(super) fn knowledge_action(&mut self, action: &str, value: &str) {
        if let Some(a) = action.strip_prefix("k:desk:") {
            return self.desk_action(a);
        }
        let k = &mut self.knowledge;
        match action {
            _ if action.starts_with("k:time:") => self.timeline_action(&action[7..], value),
            "k:group" | "k:lane" | "k:compact" | "k:detailed" | "k:empty" => {
                self.board_action(action, value)
            }
            _ if ["k:focus-column:", "k:forward:", "k:backward:", "k:add:"]
                .iter()
                .any(|prefix| action.starts_with(prefix)) =>
            {
                self.board_action(action, value)
            }
            _ => {
                let before = (k.center.clone(), k.list_mode, k.explore_diagram);
                k.graph_action(&self.items, action, value);
                if before.0 != k.center || before.1 != k.list_mode || before.2 != k.explore_diagram
                {
                    self.remember_graph_position();
                }
                if action.starts_with("k:save:") || action.starts_with("k:forget:") {
                    self.store_graph_bookmarks();
                }
            }
        }
    }
    pub(super) fn graph_start(&mut self) {
        self.resolve_graph_bookmarks();
        let valid = |id: &str| self.items.iter().any(|i| i["id"] == id);
        self.knowledge.history.retain(|id| valid(id));
        self.knowledge.saved.retain(|(id, _, _)| valid(id));
        if !self.items.iter().any(|i| i["id"] == self.knowledge.center) {
            self.knowledge.offset = 0;
            self.knowledge.center = self
                .items
                .iter()
                .find(|i| i["cover"] == "beacon")
                .or_else(|| self.items.first())
                .map(|i| s(i, "id").to_owned())
                .unwrap_or_default();
        }
        if !valid(&self.knowledge.home) {
            self.knowledge.home.clone_from(&self.knowledge.center);
        }
    }
    pub(crate) fn library_notice(state: quill_design::journal::LibraryNotice) -> Node {
        let (message, glyph) = state.presentation();
        caption("p", message)
            .class("library-notice")
            .glyph(glyph.path())
    }

    pub(crate) fn empty_knowledge(&self, filters: bool) -> Node {
        use quill_design::journal::LibraryNotice;
        if self.items.is_empty() {
            let state = match self.knowledge.status {
                LibraryStatus::Unavailable => LibraryNotice::Unavailable,
                LibraryStatus::Loading => LibraryNotice::Loading,
                LibraryStatus::Ready if self.journal_creation_allowed() => LibraryNotice::Empty,
                LibraryStatus::Ready => LibraryNotice::ReadOnly,
            };
            if state != LibraryNotice::Empty {
                return Self::library_notice(state);
            }
            return group(
                "library-feedback",
                vec![
                    Self::library_notice(state),
                    caption(
                        "p",
                        "Choose New entry to create a page. You can add sources later.",
                    ),
                ],
            );
        }
        let mut body = vec![Self::library_notice(LibraryNotice::Filtered)];
        if filters {
            body.push(
                command("Clear filters", "k:clear-filters")
                    .glyph(quill_design::Glyph::Close.path()),
            );
        }
        group("library-feedback", body)
    }

    pub(super) fn knowledge_view(&self) -> Node {
        let k = &self.knowledge;
        let page = group("", vec![]);
        let query = self.get("k:query").to_lowercase();
        let items = self
            .items
            .iter()
            .filter(|i| {
                query.is_empty()
                    || ["title", "category", "text"]
                        .iter()
                        .any(|key| s(i, key).to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        if items.is_empty() && self.tab == "Graph" {
            return page.child(self.empty_knowledge(!query.is_empty()));
        }
        let visible = self
            .items
            .iter()
            .map(|i| s(i, "id"))
            .collect::<HashSet<_>>();
        match self.tab.as_str() {
            "Prepare" => self.desk_view(),
            "Timeline" => self.timeline_view(&items, &visible),
            "Graph" => k.graph_view(
                &items,
                page,
                self.demo,
                |m| self.link_editor(m),
                |key| self.message(key),
            ),
            _ => self.board_view(&items, &visible),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quill_design::Glyph;

    fn sample(tab: &str) -> App {
        let mut app = App {
            tab: tab.into(),
            items: vec![
                json!({"id":"a", "title":"Mill", "category":"Location", "text":"\n## The stream", "related":["a","b","b","hidden"],"line":"first","session":"one","status":"confirmed"}),
                json!({"id":"b", "title":"Key", "category":"Item", "status":"theory"}),
                json!({"id":"c", "title":"Letter", "category":"Item", "related":["a"]}),
                json!({"id":"d", "title":"Witness", "session":"one","citations":[{"line":"first"}]}),
                json!({"id":"e", "title":"Other", "session":"other","line":"first"}),
            ],
            ..App::default()
        };
        app.graph_start();
        app
    }

    fn actions<'a>(node: &'a Node, prefix: &str, out: &mut Vec<&'a Node>) {
        if node.action.starts_with(prefix) {
            out.push(node);
        }
        for child in &node.children {
            actions(child, prefix, out);
        }
    }

    fn neighbours(app: &App) -> Vec<String> {
        let page = app.knowledge_view();
        let mut result = Vec::new();
        actions(&page, "k:node:", &mut result);
        result.iter().map(|node| node.action.clone()).collect()
    }

    #[test]
    fn directions_exclude_shared_sources_and_hidden_or_other_session_records() {
        let mut app = sample("Graph");
        assert_eq!(neighbours(&app), ["k:node:b", "k:node:c", "k:node:d"]);
        app.knowledge_action("k:in", "");
        assert_eq!(neighbours(&app), ["k:node:c"]);
        app.knowledge_action("k:out", "");
        assert_eq!(neighbours(&app), ["k:node:b"]);
        app.knowledge_action("k:node:b", "");
        app.knowledge_action("k:both", "");
        app.knowledge_action("k:back", "");
        assert_eq!(neighbours(&app), ["k:node:b"]);
        app.knowledge_action("k:node:b", "");
        app.items.remove(0);
        app.graph_start();
        assert!(!app.knowledge.history.available(false));
        assert!(neighbours(&app).is_empty());
    }

    #[test]
    fn lane_selection_and_structured_cards_use_only_visible_references() {
        let mut app = sample("Board");
        app.knowledge_action("k:lane", "Confirmed");
        let page = app.knowledge_view();
        let mut cards = Vec::new();
        actions(&page, "read:", &mut cards);
        assert_eq!(cards.len(), 1);
        let card = cards[0].card.as_ref().expect("structured card");
        assert_eq!(card.title, "Mill");
        assert_eq!(card.excerpt, "The stream");
        assert_eq!(card.links, Some(1));
        assert_eq!(card.glyph, Glyph::Pin);
        app.knowledge_action("k:group", "Category");
        assert!(app.knowledge.board.focus.is_none());
        app.knowledge_action("k:lane", "Item");
        let page = app.knowledge_view();
        let mut cards = Vec::new();
        actions(&page, "read:", &mut cards);
        assert_eq!(cards.len(), 2);
        assert!(
            cards
                .iter()
                .all(|c| c.card.as_ref().is_some_and(|v| v.glyph == Glyph::Sword))
        );
    }
}
