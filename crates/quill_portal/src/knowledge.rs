//! Derive the board, timeline and linked pages from one authorised collection.
use super::*;
use quill_design::{
    Glyph,
    knowledge::{Direction, KnowledgeCard, collection_glyph},
};
use std::collections::HashSet;
#[derive(Default)]
pub(super) struct Knowledge {
    center: String,
    history: Vec<(String, Direction, usize)>,
    direction: Direction,
    lane: String,
    group: String,
    reverse: bool,
    pub(super) offset: usize,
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
    let mut chars = s(item, "text")
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .trim_start_matches(['#', '>', ' '])
        .chars()
        .filter(|c| *c != '*');
    let mut preview = chars.by_ref().take(150).collect::<String>();
    if chars.next().is_some() {
        preview.push('…');
    }
    preview
}

fn card(item: &Value, visible: &HashSet<&str>, demo: bool, show_date: bool) -> Node {
    let id = s(item, "id");
    let mut card = KnowledgeCard::compact(
        category(item),
        collection_glyph(category(item)),
        s(item, "title"),
    );
    card.excerpt = excerpt(item);
    card.origin = if demo { "Demo" } else { "PWQ Server" }.into();
    if show_date {
        card.date = s(item, "event_date").into();
    }
    card.links = Some(
        arr(item, "related")
            .iter()
            .filter_map(Value::as_str)
            .filter(|other| *other != id && visible.contains(other))
            .collect::<HashSet<_>>()
            .len(),
    );
    card_action(card, format!("read:{id}"), "entry")
}
fn category(item: &Value) -> &str {
    item["category"].as_str().unwrap_or_else(|| s(item, "kind"))
}
fn related(x: &Value, y: &Value) -> bool {
    arr(x, "related").contains(&y["id"])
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
        let k = &mut self.knowledge;
        match action {
            "k:reverse" => k.reverse = !k.reverse,
            "k:group" => {
                value.clone_into(&mut k.group);
                k.lane.clear();
            }
            "k:lane" => value.clone_into(&mut k.lane),
            "k:both" | "k:in" | "k:out" => {
                k.direction = match action {
                    "k:in" => Direction::Incoming,
                    "k:out" => Direction::Outgoing,
                    _ => Direction::Both,
                };
                k.offset = 0;
            }
            "k:back" => {
                if let Some((id, direction, offset)) = k.history.pop() {
                    k.center = id;
                    k.direction = direction;
                    k.offset = offset;
                }
            }
            "k:more" => k.offset = k.offset.saturating_add(8),
            "k:prev" => k.offset = k.offset.saturating_sub(8),
            _ => {
                let next = action.strip_prefix("k:node:").unwrap_or(value);
                if k.center != next && self.items.iter().any(|i| i["id"] == next) {
                    if k.history.len() >= 64 {
                        k.history.remove(0);
                    }
                    k.history.push((
                        std::mem::replace(&mut k.center, next.into()),
                        k.direction,
                        k.offset,
                    ));
                    k.offset = 0;
                }
            }
        }
    }
    pub(super) fn graph_start(&mut self) {
        self.knowledge
            .history
            .retain(|(id, _, _)| self.items.iter().any(|i| i["id"] == *id));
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
    }
    pub(super) fn knowledge_view(&self) -> Node {
        let k = &self.knowledge;
        let mut page = group("", vec![]);
        if !self.demo {
            page.children.push(
                field("search", "k:query", self.get("k:query"))
                    .hint("Search knowledge")
                    .action("k:search"),
            );
        }
        let query = self.get("k:query").to_lowercase();
        let mut items = self
            .items
            .iter()
            .filter(|i| {
                query.is_empty()
                    || ["title", "category", "text"]
                        .iter()
                        .any(|key| s(i, key).to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        if items.is_empty() {
            return page.child(caption("p", "No matching materials."));
        }
        let visible = self
            .items
            .iter()
            .map(|i| s(i, "id"))
            .collect::<HashSet<_>>();
        match self.tab.as_str() {
            "Timeline" => {
                if self.demo {
                    items.retain(|i| i["event_date"].is_string() || i["kind"] == "knowledge");
                }
                items.sort_by(|a, b| {
                    let (a, b) = (s(a, "event_date"), s(b, "event_date"));
                    a.is_empty()
                        .cmp(&b.is_empty())
                        .then_with(|| if k.reverse { b.cmp(a) } else { a.cmp(b) })
                });
                page.child(button(
                    if k.reverse {
                        "Oldest first"
                    } else {
                        "Newest first"
                    },
                    "k:reverse",
                ))
                .children(
                    items
                        .into_iter()
                        .map(|i| {
                            let mut date = i["event_date"].as_str().unwrap_or("Undated").to_owned();
                            if let Some(end) = i["event_end"].as_str() {
                                date.push_str(" – ");
                                date.push_str(end);
                            }
                            group(
                                "event",
                                vec![text("timestamp", date), card(i, &visible, self.demo, false)],
                            )
                        })
                        .collect(),
                )
            }
            "Graph" => {
                let center = items
                    .iter()
                    .copied()
                    .find(|i| i["id"] == k.center)
                    .unwrap_or(items[0]);
                let id = s(center, "id");
                let edges: Vec<_> = items
                    .iter()
                    .copied()
                    .filter(|other| other["id"] != id)
                    .filter_map(|other| {
                        let inbound = k.direction.inbound() && related(other, center);
                        let outbound = k.direction.outbound() && related(center, other);
                        let label = match (inbound, outbound) {
                            (true, true) => "↔ Related",
                            (true, false) => "← Backlink",
                            (false, true) => "→ Related",
                            (false, false)
                                if k.direction == Direction::Both
                                    && shared_source(center, other) =>
                            {
                                "Shared source"
                            }
                            _ => return None,
                        };
                        Some((label, other))
                    })
                    .collect();
                let offset = k.offset.min(edges.len().saturating_sub(1) / 8 * 8);
                let mut controls = vec![
                    command("Back", "k:back").disabled(k.history.is_empty()),
                    select(
                        "k:center",
                        id,
                        items
                            .iter()
                            .map(|i| (s(i, "id").to_string(), s(i, "title").to_string()))
                            .collect(),
                    )
                    .action("k:focus")
                    .hint("Centre graph on entry"),
                    command("Open entry", format!("read:{id}")).class("primary"),
                ];
                if edges.len() > 8 {
                    controls.extend([
                        command("Previous", "k:prev").disabled(offset == 0),
                        command("Next", "k:more").disabled(offset + 8 >= edges.len()),
                    ]);
                }
                let mut nodes = vec![card_action(
                    KnowledgeCard::compact(
                        category(center),
                        collection_glyph(category(center)),
                        s(center, "title"),
                    ),
                    format!("read:{id}"),
                    "hub",
                )];
                for (label, other) in edges.iter().skip(offset).take(8) {
                    nodes.push(card_action(
                        KnowledgeCard::compact(label, Glyph::Link, s(other, "title")),
                        format!("k:node:{}", s(other, "id")),
                        "neighbour",
                    ));
                }
                let summary = if edges.is_empty() {
                    caption("small", "No matching connections")
                } else {
                    text(
                        "small",
                        format!(
                            "{}–{} / {}",
                            offset + 1,
                            (offset + 8).min(edges.len()),
                            edges.len()
                        ),
                    )
                };
                let mut inspector = group(
                    "graph-inspector card",
                    vec![
                        text("small", category(center)),
                        text("h2", s(center, "title")),
                        text("p", excerpt(center)),
                    ],
                );
                if let Some(date) = center["event_date"].as_str() {
                    inspector.children.push(text("timestamp", date));
                }
                inspector.children.extend([
                    row(vec![caption("h3", "Connections"), summary]),
                    row([
                        ("Both directions", "k:both", Direction::Both),
                        ("Incoming", "k:in", Direction::Incoming),
                        ("Outgoing", "k:out", Direction::Outgoing),
                    ]
                    .into_iter()
                    .map(|(label, action, direction)| {
                        command(label, action).checked(k.direction == direction)
                    })
                    .collect()),
                ]);
                page.child(row(controls)).child(group(
                    "graph-explorer",
                    vec![inspector, group("constellation", nodes)],
                ))
            }
            _ => {
                let mut controls = vec![
                    select(
                        "k:group",
                        if k.group.is_empty() {
                            "Status"
                        } else {
                            &k.group
                        },
                        ["Status", "Category", "Quests"]
                            .into_iter()
                            .map(|x| (x.to_string(), x.to_string()))
                            .collect(),
                    )
                    .hint("Group by")
                    .action("k:group"),
                ];
                let mut lanes: Vec<(&str, Vec<&Value>)> = match k.group.as_str() {
                    "Category" => vec![],
                    "Quests" => vec![
                        ("To do", vec![]),
                        ("In progress", vec![]),
                        ("Blocked", vec![]),
                        ("Completed", vec![]),
                    ],
                    _ => vec![
                        ("Open questions", vec![]),
                        ("Player theories", vec![]),
                        ("Confirmed", vec![]),
                        ("Contradictions", vec![]),
                    ],
                };
                for i in items {
                    let title = match k.group.as_str() {
                        "Category" => category(i),
                        "Quests" if category(i) != "Quest" => continue,
                        "Quests" => match s(i, "progress") {
                            "active" => "In progress",
                            "blocked" => "Blocked",
                            "done" => "Completed",
                            _ => "To do",
                        },
                        _ => match s(i, "status") {
                            "theory" => "Player theories",
                            "confirmed" => "Confirmed",
                            "contradiction" => "Contradictions",
                            "" if self.demo => continue,
                            "" => "Notebook",
                            _ => "Open questions",
                        },
                    };
                    if let Some((_, cards)) = lanes.iter_mut().find(|(name, _)| *name == title) {
                        cards.push(i);
                    } else {
                        lanes.push((title, vec![i]));
                    }
                }
                lanes.retain(|(_, entries)| !entries.is_empty() || !self.demo);
                if lanes.is_empty() {
                    return page
                        .child(row(controls))
                        .child(caption("p", "No matching materials."));
                }
                let selected = lanes
                    .iter()
                    .find(|(title, _)| *title == k.lane)
                    .map_or("", |(title, _)| *title);
                let choices = std::iter::once((String::new(), "All lanes".to_owned()))
                    .chain(lanes.iter().map(|(title, entries)| {
                        ((*title).to_owned(), format!("{title} · {}", entries.len()))
                    }))
                    .collect();
                controls.push(
                    select("k:lane", selected, choices)
                        .hint("Board lane")
                        .action("k:lane"),
                );
                page.child(row(controls)).child(group(
                    "lanes",
                    lanes
                        .into_iter()
                        .filter(|(title, _)| selected.is_empty() || *title == selected)
                        .map(|(title, entries)| {
                            group(
                                "lane",
                                vec![text("h3", format!("{title} · {}", entries.len()))],
                            )
                            .children(
                                entries
                                    .into_iter()
                                    .map(|i| card(i, &visible, self.demo, true))
                                    .collect(),
                            )
                        })
                        .collect(),
                ))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(app.knowledge.history.is_empty());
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
        assert!(app.knowledge.lane.is_empty());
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
