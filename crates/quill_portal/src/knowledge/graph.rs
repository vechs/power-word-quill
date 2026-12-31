//! Project the authorised material set into the same layouts as the desktop.
//! Only explicit links participate in pathfinding and multi-hop exploration.
use super::*;
use quill_design::graph::{
    ActivateCard, EntryHeading, GraphCard, Scene, graph_layout, layered_plan, radial_size,
    show_edge, trace, two_hops,
};
use std::collections::{BTreeSet, HashMap};

use quill_design::graph::{GraphAction, Relation};
use serde::Deserialize;

// A typed link must still be in the visible related list. Only a server-authorised
// private source may supply a type. Unknown and ordinary links remain generic.
fn relation(item: &Value, target: &str) -> Relation {
    if item["private_sync"] != true {
        return Relation::Link;
    }
    item["private_relations"]
        .get(target)
        .and_then(|v| Relation::deserialize(v).ok())
        .unwrap_or_default()
}

pub(super) fn has_typed_links(items: &[Value]) -> bool {
    if !items.iter().any(|i| {
        i["private_sync"] == true
            && i["private_relations"]
                .as_object()
                .is_some_and(|m| !m.is_empty())
    }) {
        return false;
    }
    let allowed: HashSet<_> = items
        .iter()
        .map(|i| s(i, "id"))
        .filter(|id| !id.is_empty())
        .collect();
    items.iter().any(|i| {
        arr(i, "related")
            .iter()
            .filter_map(Value::as_str)
            .any(|id| id != s(i, "id") && allowed.contains(id) && relation(i, id) != Relation::Link)
    })
}

const COMMANDS: [(&str, GraphAction); 19] = [
    ("k:all-links", GraphAction::Relation(None)),
    ("k:generic", GraphAction::Relation(Some(Relation::Link))),
    (
        "k:member-of",
        GraphAction::Relation(Some(Relation::MemberOf)),
    ),
    ("k:leads", GraphAction::Relation(Some(Relation::Leads))),
    ("k:owns", GraphAction::Relation(Some(Relation::Owns))),
    (
        "k:appears-in",
        GraphAction::Relation(Some(Relation::AppearsIn)),
    ),
    (
        "k:investigates",
        GraphAction::Relation(Some(Relation::Investigates)),
    ),
    (
        "k:depends-on",
        GraphAction::Relation(Some(Relation::DependsOn)),
    ),
    ("k:hops", GraphAction::TwoHops),
    ("k:layers", GraphAction::Layers),
    ("k:fit", GraphAction::Fit),
    ("k:relationships", GraphAction::Relationships),
    ("k:both", GraphAction::Direction(Direction::Both)),
    ("k:in", GraphAction::Direction(Direction::Incoming)),
    ("k:out", GraphAction::Direction(Direction::Outgoing)),
    ("k:fewer", GraphAction::Fewer),
    ("k:deeper", GraphAction::Deeper),
    ("k:zoom-in", GraphAction::ZoomIn),
    ("k:zoom-out", GraphAction::ZoomOut),
];

fn command_id(action: GraphAction) -> &'static str {
    COMMANDS
        .into_iter()
        .find(|(_, a)| *a == action)
        .expect("registered graph action")
        .0
}

impl Knowledge {
    fn restore(&mut self, target: Visit<String, GraphInspector>) {
        (self.center, self.filter, self.offset) = target;
        self.destination.clear();
        self.paths = false;
    }
    fn visit(&mut self, target: Visit<String, GraphInspector>) {
        self.history
            .visit((self.center.clone(), self.filter, self.offset), &target);
        self.restore(target);
    }
    pub(super) fn graph_action(&mut self, items: &[Value], action: &str, value: &str) {
        let valid = |id: &str| items.iter().any(|i| i["id"] == id);
        if let Some((_, change)) = COMMANDS.into_iter().find(|(id, _)| *id == action) {
            if matches!(change, GraphAction::Relation(Some(_))) && !has_typed_links(items) {
                return;
            }
            self.filter.apply(change, &mut self.offset);
            return;
        }
        let limit = self.filter.view.limit();
        match action {
            "k:back" | "k:forward" => {
                if let Some(mut target) = self.history.step(
                    (self.center.clone(), self.filter, self.offset),
                    action == "k:forward",
                    |id| valid(id),
                ) {
                    if target.1.view.relation.is_some() && !has_typed_links(items) {
                        target.1.view.relation = None;
                    }
                    self.restore(target);
                }
            }
            "k:more" => self.offset = self.offset.saturating_add(limit),
            "k:prev" => self.offset = self.offset.saturating_sub(limit),
            "k:list" => {
                self.list_mode = !self.list_mode;
                self.explore_diagram = !self.list_mode;
                self.inspect = false;
            }
            "k:diagram" => {
                self.list_mode = false;
                self.explore_diagram = true;
                self.inspect = false;
            }
            "k:inspect" => self.inspect = !self.inspect,
            "k:paths" => self.paths = !self.paths,
            "k:destination" if valid(value) => value.clone_into(&mut self.destination),
            "k:home" if valid(&self.home) => self.visit((self.home.clone(), self.filter, 0)),
            _ if action.starts_with("k:save:") && valid(&action[7..]) => {
                // A search can show a different centre from the unfiltered diagram.
                let here = (action[7..].into(), self.filter, self.offset);
                self.saved.retain(|v| *v != here);
                self.saved.insert(0, here);
                self.saved.truncate(bookmarks::PER_CAMPAIGN);
            }
            _ if action.starts_with("k:forget:") => {
                if let Ok(i) = action[9..].parse::<usize>()
                    && i < self.saved.len()
                {
                    self.saved.remove(i);
                }
            }
            _ if action.starts_with("k:saved:") => {
                if let Ok(index) = action[8..].parse::<usize>()
                    && let Some(target) = self.saved.get(index).cloned()
                    && valid(&target.0)
                {
                    self.visit(target);
                }
            }
            _ => {
                let next = action
                    .strip_prefix("k:node:")
                    .or_else(|| action.strip_prefix("k:follow:"))
                    .unwrap_or(value);
                if valid(next) {
                    self.visit((next.into(), self.filter, 0));
                }
            }
        }
    }

    pub(super) fn graph_view<'a>(
        &self,
        items: &[&Value],
        page: Node,
        demo: bool,
        edit_links: impl FnOnce(&Value) -> Option<Node>,
        message: impl Fn(&'static str) -> &'a str,
    ) -> Node {
        let f = self.filter.view;
        let index: HashMap<_, _> = items
            .iter()
            .enumerate()
            .map(|(i, v)| (s(v, "id"), i))
            .collect();
        let root = *index.get(self.center.as_str()).unwrap_or(&0);
        let center = items[root];
        let id = s(center, "id");
        let mut adj = vec![BTreeSet::new(); items.len()];
        let mut edges = BTreeSet::new();
        let mut typed = false;
        for (a, v) in items.iter().enumerate() {
            for key in arr(v, "related").iter().filter_map(Value::as_str) {
                let Some(&b) = index.get(key) else { continue };
                if a == b {
                    continue;
                }
                let kind = relation(v, key);
                typed |= kind != Relation::Link;
                if f.relation.is_some_and(|required| required != kind) {
                    continue;
                }
                edges.insert((a, b));
                if f.direction.outbound() {
                    adj[a].insert(b);
                }
                if f.direction.inbound() {
                    adj[b].insert(a);
                }
            }
        }
        let explicit = adj[root].len();
        if f.relation.is_none() && f.direction == Direction::Both && f.layers == 0 && !f.expanded {
            for (n, v) in items.iter().enumerate() {
                if n != root && shared_source(center, v) {
                    adj[root].insert(n);
                }
            }
        }
        let total = adj[root].len();
        let limit = f.limit();
        let offset = self.offset.min(total.saturating_sub(1) / limit * limit);
        let mut neighbours = adj[root].iter().copied().collect::<Vec<_>>();
        // Match the desktop's outgoing links first, then its backlinks.
        // Shared citations are a weaker connection than either.
        neighbours.sort_by_cached_key(|&n| {
            (
                if edges.contains(&(root, n)) {
                    0
                } else if edges.contains(&(n, root)) {
                    1
                } else {
                    2
                },
                s(items[n], "title").to_lowercase(),
                s(items[n], "id"),
            )
        });
        let ring = neighbours
            .into_iter()
            .skip(offset)
            .take(limit)
            .collect::<Vec<_>>();
        let compact = self.filter.checked(GraphAction::Fit);
        let (w, h) = radial_size(f.expanded, compact);
        let mut truncated = false;
        let (visible, mut positions, width, height) = if f.layers > 0 {
            let plan = layered_plan(
                root,
                &ring,
                f,
                |i| s(items[i], "id"),
                |i| s(items[i], "title").to_lowercase(),
                |i| adj[i].iter().copied().collect(),
            );
            truncated = plan.truncated;
            (plan.nodes, plan.positions, plan.width, plan.height)
        } else if f.expanded {
            let (nodes, layout) = two_hops(
                root,
                &ring,
                |n| n,
                |n| {
                    let mut next = adj[n].iter().copied().collect::<Vec<_>>();
                    next.sort_by_cached_key(|&target| {
                        (
                            !edges.contains(&(n, target)),
                            s(items[target], "title").to_lowercase(),
                            s(items[target], "id"),
                        )
                    });
                    next
                },
            );
            (nodes, layout, w, h)
        } else {
            (
                std::iter::once(root).chain(ring.iter().copied()).collect(),
                graph_layout(ring.len()),
                w,
                h,
            )
        };
        if compact {
            quill_design::graph::project(&mut positions, f.expanded);
        }
        let depth = |i| {
            if i == root {
                0
            } else if adj[root].contains(&i) {
                1
            } else {
                2
            }
        };
        let mut arrows = vec![];
        for (a, &source) in visible.iter().enumerate() {
            for (b, &target) in visible.iter().enumerate() {
                if edges.contains(&(source, target))
                    && show_edge(f.direction, f.layers > 0, depth(source), depth(target))
                {
                    arrows.push((a, b));
                }
            }
        }
        // Describe the actual links in the authorised subset, even when a
        // direction filter hides one of the arrows in the drawing.
        let link_label = |i| {
            let incoming = edges.contains(&(i, root));
            let outgoing = edges.contains(&(root, i));
            let Some(direction) = Direction::from_edges(incoming, outgoing) else {
                return message("Shared source").to_owned();
            };
            let to = relation(center, s(items[i], "id"));
            let from = relation(items[i], id);
            if incoming && outgoing && to != from {
                return format!(
                    "→ {} · ← {}",
                    message(to.label_key()),
                    message(from.label_key())
                );
            }
            let kind = if outgoing { to } else { from };
            let key = if kind == Relation::Link {
                GraphAction::Direction(direction).label_key()
            } else {
                kind.label_key()
            };
            format!("{} {}", direction.symbol(), message(key))
        };
        let nodes = visible
            .iter()
            .enumerate()
            .map(|(n, &i)| {
                let item = items[i];
                let key = s(item, "id");
                let title = s(item, "title");
                let source = if n > 0
                    && !edges.contains(&(root, i))
                    && !edges.contains(&(i, root))
                    && !f.expanded
                    && f.layers == 0
                {
                    message("Shared source")
                } else {
                    message(origin(item, demo))
                };
                let index = collection(item);
                let GraphCard { mut card, action } = GraphCard::new(n, index, title, source);
                message(GraphCard::label_key(index)).clone_into(&mut card.category);
                let (action, class) = match action {
                    ActivateCard::Read => (format!("read:{key}"), "hub"),
                    ActivateCard::Follow => (format!("k:node:{key}"), "neighbour"),
                };
                card.excerpt = if n == 0 {
                    let count = message("{} linked · {} shared sources");
                    quill_design::messages::interpolate(
                        count,
                        &[],
                        &[&explicit, &(total - explicit)],
                    )
                    .unwrap_or_else(|| count.to_owned())
                } else if depth(i) > 1 {
                    message("Indirect link").into()
                } else {
                    link_label(i)
                };
                let mut node = card_action(card, action, class);
                if let Some(card) = &node.card {
                    node.text.push_str(&format!(", {}", card.excerpt));
                }
                node
            })
            .collect();
        let mut field = group(
            if self.list_mode {
                "graph-list"
            } else if self.explore_diagram {
                "constellation exploring"
            } else {
                "constellation"
            },
            nodes,
        );
        field.graph = (!self.list_mode).then(|| {
            Box::new(Scene {
                positions,
                edges: arrows,
                compact,
                layered: f.layers > 0,
                width,
                height,
            })
        });
        let collection = collection(center);
        let heading = EntryHeading::new(collection, s(center, "text"));
        let option = |action: GraphAction| {
            command(action.label_key(), command_id(action)).checked(self.filter.checked(action))
        };
        let mut inspector = group(
            "graph-inspector card",
            vec![
                caption("small", heading.label)
                    .class(format!("graph-badge graph-category-{collection}"))
                    .glyph(heading.glyph.path()),
                text("h2", s(center, "title")),
                text("p", heading.summary),
                row(vec![
                    option(GraphAction::TwoHops),
                    option(GraphAction::Layers),
                    command("Save view", format!("k:save:{id}"))
                        .glyph(quill_design::Glyph::Bookmark.path()),
                ]),
            ],
        );
        if self.filter.checked(GraphAction::Layers) {
            let step = |action: GraphAction| {
                button(action.text(), command_id(action))
                    .class(
                        if matches!(action, GraphAction::ZoomIn | GraphAction::ZoomOut) {
                            "diagram-only"
                        } else {
                            ""
                        },
                    )
                    .hint(message(action.label_key()))
                    .disabled(!self.filter.enabled(action))
            };
            inspector.children.push(row(vec![
                step(GraphAction::Fewer),
                text(
                    "small",
                    self.filter
                        .depth_label(message(GraphAction::Layers.label_key())),
                ),
                step(GraphAction::Deeper),
                step(GraphAction::ZoomOut),
                text("small", f.zoom_label()).class("diagram-only"),
                step(GraphAction::ZoomIn),
            ]));
        } else {
            inspector
                .children
                .push(option(GraphAction::Fit).class("diagram-only"));
        }
        if !self.saved.is_empty() {
            inspector.children.push(caption("h3", "Saved views"));
            for (i, (key, filter, offset)) in self.saved.iter().enumerate() {
                if let Some(&n) = index.get(key.as_str()) {
                    let view = filter.view;
                    let title = s(items[n], "title");
                    let mut label = format!("{title} · {}", view.direction.symbol());
                    if let Some(kind) = view.relation {
                        label.push_str(&format!(" {}", message(kind.label_key())));
                    }
                    if view.layers > 0 {
                        label.push_str(&format!(
                            " {} · {}",
                            filter.depth_label(message("Layers")),
                            view.zoom_label()
                        ));
                    } else if view.expanded {
                        label.push_str(message("Two hops"));
                    }
                    if *offset > 0 {
                        label.push_str(&format!(" · #{}", offset / view.limit() + 1));
                    }
                    inspector.children.push(row(vec![
                        button(&label, format!("k:saved:{i}")),
                        button(
                            format!("{} · {label}", message("Remove")),
                            format!("k:forget:{i}"),
                        )
                        .glyph(quill_design::Glyph::Remove.path())
                        .class("tool-icon"),
                    ]));
                }
            }
        }
        inspector.children.push(option(GraphAction::Relationships));
        if self.filter.relationships {
            inspector.children.push(row(GraphAction::DIRECTIONS
                .into_iter()
                .map(option)
                .collect()));
            if typed || f.relation.is_some() {
                inspector.children.push(row(std::iter::once(None)
                    .chain(Relation::ALL.into_iter().map(Some))
                    .map(|r| option(GraphAction::Relation(r)))
                    .collect()));
            }
        }
        let mut actions = vec![
            tool_command(quill_design::tools::Tool::ReadEntry, format!("read:{id}"))
                .class("primary"),
        ];
        if center["local"] != true {
            actions.push(command("Discuss", format!("n:discussion:{id}")).glyph("note"));
        }
        actions.extend(edit_links(center));
        inspector.children.push(row(actions));
        if center["session"].is_string() && center["local"] != true {
            let sources = if arr(center, "citations").is_empty() {
                std::slice::from_ref(center)
            } else {
                arr(center, "citations")
            };
            if sources.iter().any(|source| source["line"].is_string()) {
                inspector.children.push(caption("h3", "Sources"));
                for source in sources
                    .iter()
                    .filter(|source| source["line"].is_string())
                    .take(6)
                {
                    inspector.children.push(row(vec![
                        text("small", s(source, "time")),
                        command(
                            "View in transcript",
                            format!("n:source:{id}:{}", s(source, "line")),
                        ),
                    ]));
                }
            }
        }
        if truncated {
            inspector.children.push(caption(
                "small",
                "Showing 64 entries. Select a node to explore further.",
            ));
        }
        inspector.children.push(row(vec![
            caption("h3", "Connections"),
            text("small", explicit.to_string()),
        ]));
        for &i in &ring {
            inspector.children.push(row(vec![
                text("small", link_label(i)),
                button(
                    s(items[i], "title"),
                    format!("k:follow:{}", s(items[i], "id")),
                ),
            ]));
        }
        inspector.children.push(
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
        );
        let mut controls = vec![];
        if self.history.available(false) {
            controls.push(command("Back", "k:back"));
        }
        if self.history.available(true) {
            controls.push(command("Forward", "k:forward"));
        }
        controls.extend([
            tool_command(quill_design::tools::Tool::Recenter, "k:home").class("diagram-only"),
            tool_command(quill_design::tools::Tool::FindPath, "k:paths").checked(self.paths),
        ]);
        if total > limit {
            controls.extend([
                command("Previous", "k:prev").disabled(offset == 0),
                command("Next", "k:more").disabled(offset + limit >= total),
            ]);
        }
        let mut stage = group(
            "graph-stage",
            vec![
                row(vec![
                    caption("h2", "Connections"),
                    command(if self.list_mode { "Diagram" } else { "List" }, "k:list").class(
                        if self.list_mode {
                            "list-return"
                        } else {
                            "diagram-only"
                        },
                    ),
                    command(
                        if self.inspect {
                            "Hide details"
                        } else {
                            "Details"
                        },
                        "k:inspect",
                    )
                    .class("graph-details-toggle")
                    .checked(self.inspect),
                ]),
                field,
                row(controls),
            ],
        );
        // The narrow browser defaults to the reading list without loading the SVG module.
        if !self.list_mode && !self.explore_diagram {
            stage.children[0].children.insert(
                1,
                command("Diagram", "k:diagram")
                    .class("explore-graph")
                    .glyph(quill_design::Glyph::Graph.path()),
            );
        }
        if self.paths {
            let edges = &edges;
            let paths = trace(root, |i| {
                adj[i]
                    .iter()
                    .copied()
                    .filter(move |n| edges.contains(&(i, *n)) || edges.contains(&(*n, i)))
            });
            let mut choices = vec![(String::new(), "Choose a destination".to_owned())];
            choices.extend(
                items
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| *i != root)
                    .map(|(_, i)| (s(i, "id").to_owned(), s(i, "title").to_owned())),
            );
            stage.children.push(
                select("k:destination", &self.destination, choices)
                    .action("k:destination")
                    .hint("Path destination"),
            );
            if let Some(&target) = index.get(self.destination.as_str())
                && target != root
            {
                if paths.contains_key(&target) {
                    let mut route = vec![target];
                    while let Some((_, prev)) = paths.get(route.last().expect("destination")) {
                        route.push(*prev);
                    }
                    stage.children.push(row(route
                        .into_iter()
                        .rev()
                        .map(|i| {
                            button(
                                s(items[i], "title"),
                                format!("k:follow:{}", s(items[i], "id")),
                            )
                        })
                        .collect()));
                } else {
                    stage
                        .children
                        .push(caption("small", "No path within eight steps."));
                }
            }
        }
        page.child(group(
            if self.inspect {
                "graph-explorer inspecting"
            } else {
                "graph-explorer"
            },
            vec![inspector, stage],
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../quill_design/tests/fixtures/graph_controls.rs"
    ));

    #[test]
    fn graph_controls_parity_directional_links() {
        let mut app = App {
            tab: "Graph".into(),
            items: TITLES
                .iter()
                .enumerate()
                .map(|(i, title)| {
                    let related = TARGETS[i].iter().map(|&j| TITLES[j]).collect::<Vec<_>>();
                    json!({"id": title, "title": title, "related": related})
                })
                .collect(),
            ..App::default()
        };
        app.graph_start();
        app.knowledge_action("k:out", "");
        for action in ["k:hops", "k:layers"] {
            app.knowledge_action(action, "");
            let page = app.knowledge_view();
            let graph = find_graph(&page).expect("graph");
            let scene = graph.graph.as_ref().expect("scene");
            let titles = graph
                .children
                .iter()
                .map(|n| n.card.as_ref().expect("card").title.as_str())
                .collect::<Vec<_>>();
            check_graph_edges(&titles, &scene.edges, scene.layered);
        }
    }

    #[test]
    fn graph_controls_parity() {
        fn control<'a>(node: &'a Node, id: &str) -> Option<&'a Node> {
            if node.action == id {
                Some(node)
            } else {
                node.children.iter().find_map(|child| control(child, id))
            }
        }

        let mut app = App {
            tab: "Graph".into(),
            items: vec![
                json!({"id":"root","title":"Lighthouse","private_sync":true,"related":["b"],"private_relations":{"b":"owns"}}),
                json!({"id":"b","title":"Key"}),
            ],
            ..App::default()
        };
        app.graph_start();
        check_graph_controls(|action, page| {
            app.knowledge.offset = page;
            let view = app.knowledge_view();
            let button = control(&view, command_id(action)).expect("visible Graph control");
            assert_eq!(button.disabled, !app.knowledge.filter.enabled(action));
            assert_eq!(button.checked, app.knowledge.filter.checked(action));
            assert_eq!(button.text, action.text());
            if button.text != action.label_key() {
                assert_eq!(button.hint, action.label_key());
            }
            app.knowledge_action(&button.action, "");
            (app.knowledge.filter, app.knowledge.offset)
        });
    }

    fn find_graph(node: &Node) -> Option<&Node> {
        if node.graph.is_some() {
            Some(node)
        } else {
            node.children.iter().find_map(find_graph)
        }
    }

    #[test]
    fn notebook_badges_override_lore_without_reordering_links() {
        let mut app = App {
            tab: "Graph".into(),
            demo: true,
            items: vec![
                json!({"id":"note","title":"Letter","kind":"note","category":"Lore","related":["handout"]}),
                json!({"id":"lore","title":"A legend","kind":"knowledge","category":"Lore","related":["note"]}),
                json!({"id":"handout","title":"Map","kind":"handout","category":"Lore","sources":[{"target":"Foundry"}]}),
            ],
            ..App::default()
        };
        app.graph_start();
        let page = app.knowledge_view();
        let graph = find_graph(&page).expect("graph");
        let cards = graph
            .children
            .iter()
            .filter_map(|n| n.card.as_ref())
            .collect::<Vec<_>>();
        assert_eq!(cards.len(), 3);
        for card in &cards[..2] {
            assert_eq!(card.category, "Notebook");
            assert_eq!(card.glyph, quill_design::Glyph::Note);
        }
        assert_eq!(cards[1].origin, "Foundry VTT");
        assert_eq!(cards[1].excerpt, "→ Outgoing");
        assert_eq!(cards[2].excerpt, "← Incoming");
        assert_eq!(cards[2].glyph, quill_design::Glyph::Book);
        assert_eq!(graph.graph.as_ref().expect("scene").edges, [(0, 1), (2, 0)]);
    }

    #[test]
    fn typed_links_filter_cards_paths_and_restored_views_only_when_authorised() {
        let mut app = App {
            tab: "Graph".into(),
            logged_in: true,
            workspace: json!({"id":"workspace","user_id":"account"}),
            selected: json!({"campaign_id":"campaign"}),
            items: vec![
                json!({"id":"a","title":"Keeper","related":["b","c","hidden"],"private_sync":true,
                    "private_relations":{"b":"owns","hidden":"leads","d":"memberOf"}}),
                json!({"id":"b","title":"Key","related":["a"],"private_sync":true,"private_relations":{"a":"appearsIn"}}),
                json!({"id":"c","title":"Gate","related":["d"],"private_relations":{"d":"owns"}}),
                json!({"id":"d","title":"Lamp"}),
            ],
            ..App::default()
        };
        app.graph_start();
        app.knowledge_action("k:relationships", "");
        let labels = format!("{:?}", app.knowledge_view());
        assert!(labels.contains("→ Owns · ← Appears in"));
        app.knowledge_action("k:owns", "");
        app.knowledge_action("k:save:a", "");
        app.knowledge_action("k:all-links", "");
        app.graph_start();
        app.knowledge_action("k:saved:0", "");
        assert_eq!(app.knowledge.filter.view.relation, Some(Relation::Owns));
        app.knowledge_action("k:layers", "");
        let page = app.knowledge_view();
        let graph = find_graph(&page)
            .expect("scene")
            .graph
            .as_ref()
            .expect("layout");
        assert_eq!(graph.edges, [(0, 1)]);
        assert_eq!(graph.positions.len(), 2);
        app.knowledge_action("k:paths", "");
        app.knowledge_action("k:destination", "d");
        assert!(format!("{:?}", app.knowledge_view()).contains("No path within eight steps."));
        app.knowledge_action("k:all-links", "");
        assert!(!format!("{:?}", app.knowledge_view()).contains("No path within eight steps."));
        app.knowledge_action("k:owns", "");
        app.items.remove(1);
        app.graph_start();
        assert_eq!(app.knowledge.filter.view.relation, None);
        assert_eq!(app.knowledge.saved[0].1.view.relation, None);
        assert!(!format!("{:?}", app.knowledge_view()).contains("k:owns"));
        app.knowledge_action("k:owns", "");
        assert_eq!(app.knowledge.filter.view.relation, None);
    }

    #[test]
    fn only_explicit_visible_links_reach_layers_and_routes() {
        let mut app = App {
            tab: "Graph".into(),
            items: vec![
                json!({"id":"a","title":"Root","related":["hidden","a","b"],"line":"common","session":"one"}),
                json!({"id":"b","title":"Gate","related":["c"]}),
                json!({"id":"c","title":"Third","related":["b"]}),
                json!({"id":"d","title":"Same source","line":"common","session":"one"}),
            ],
            ..App::default()
        };
        app.graph_start();
        let scene = |app: &App| {
            find_graph(&app.knowledge_view())
                .and_then(|n| n.graph.clone())
                .expect("graph")
        };
        let radial = scene(&app);
        assert_eq!(radial.positions, graph_layout(2));
        assert_eq!(radial.edges, [(0, 1)]);
        app.knowledge_action("k:hops", "");
        assert_eq!(scene(&app).edges, [(0, 1), (1, 2), (2, 1)]);
        app.knowledge_action("k:layers", "");
        let layers = scene(&app);
        assert!(layers.layered);
        assert_eq!(layers.positions.len(), 3);
        assert!(layers.positions.windows(2).all(|p| p[0].x < p[1].x));
        app.knowledge_action("k:paths", "");
        app.knowledge_action("k:destination", "d");
        assert!(format!("{:?}", app.knowledge_view()).contains("No path within eight steps."));
        app.knowledge_action("k:destination", "c");
        assert!(format!("{:?}", app.knowledge_view()).contains("k:follow:c"));
        app.knowledge_action("k:save:a", "");
        app.knowledge_action("k:node:c", "");
        app.knowledge_action("k:back", "");
        assert_eq!(app.knowledge.center, "a");
        app.knowledge_action("k:forward", "");
        assert_eq!(app.knowledge.center, "c");
        app.items.remove(0);
        app.graph_start();
        assert!(app.knowledge.saved.is_empty());
        assert!(!app.knowledge.history.available(false));
    }
}
