//! Derive the board, timeline and linked pages from one authorised collection.
use super::*;
#[derive(Default)]
pub(super) struct Knowledge {
    center: String,
    history: Vec<String>,
    group: String,
    reverse: bool,
    pub(super) offset: usize,
}
fn card(item: &Value) -> Node {
    let preview = s(item, "text")
        .replace(['*', '#', '>'], "")
        .lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(180)
        .collect::<String>();
    button(
        format!("{}\n{}\n{preview}", category(item), s(item, "title")),
        format!("read:{}", s(item, "id")),
    )
    .class("entry")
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
            "k:group" => value.clone_into(&mut k.group),
            "k:back" => {
                k.center = k.history.pop().unwrap_or_default();
                k.offset = 0;
            }
            "k:more" => k.offset += 8,
            "k:prev" => k.offset = k.offset.saturating_sub(8),
            _ => {
                let next = action.strip_prefix("k:node:").unwrap_or(value);
                if k.center != next && self.items.iter().any(|i| i["id"] == next) {
                    k.history
                        .push(std::mem::replace(&mut k.center, next.into()));
                    k.offset = 0;
                }
            }
        }
    }
    pub(super) fn graph_start(&mut self) {
        self.knowledge
            .history
            .retain(|id| self.items.iter().any(|i| i["id"] == *id));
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
                            group("event", vec![text("timestamp", date), card(i)])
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
                    .filter(|other| {
                        other["id"] != id
                            && (related(center, other)
                                || related(other, center)
                                || shared_source(center, other))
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
                let mut nodes = vec![
                    button(
                        format!("{}\n{}", category(center), s(center, "title")),
                        format!("read:{id}"),
                    )
                    .class("hub"),
                ];
                for other in edges.iter().skip(offset).take(8) {
                    let label = if related(center, other) {
                        "↔ Related"
                    } else if related(other, center) {
                        "← Backlink"
                    } else {
                        "Shared source"
                    };
                    nodes.push(
                        button(
                            format!("{label}\n{}", s(other, "title")),
                            format!("k:node:{}", s(other, "id")),
                        )
                        .class("neighbour"),
                    );
                }
                page.child(row(controls))
                    .child(group("constellation", nodes))
            }
            _ => {
                if !self.demo {
                    page.children.push(
                        select(
                            "k:group",
                            &k.group,
                            ["Status", "Category", "Quests"]
                                .into_iter()
                                .map(|x| (x.to_string(), x.to_string()))
                                .collect(),
                        )
                        .action("k:group"),
                    );
                }
                let mut lanes: Vec<(&str, Vec<Node>)> = match k.group.as_str() {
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
                        cards.push(card(i));
                    } else {
                        lanes.push((title, vec![card(i)]));
                    }
                }
                page.child(group(
                    "lanes",
                    lanes
                        .into_iter()
                        .filter(|(_, entries)| !entries.is_empty() || !self.demo)
                        .map(|(title, entries)| {
                            group(
                                "lane",
                                vec![text("h3", format!("{title} · {}", entries.len()))],
                            )
                            .children(entries)
                        })
                        .collect(),
                ))
            }
        }
    }
}
