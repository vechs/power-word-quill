//! Project the authorised material set into the same layouts as the desktop.
//! Only explicit links participate in pathfinding and multi-hop exploration.
use super::*;
use quill_design::graph::{Scene, graph_layout, layers, trace, two_hops};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Filters {
    direction: Direction,
    expanded: bool,
    layers: u8,
    zoom: i8,
    compact: bool,
    relationships: bool,
}
impl Filters {
    fn limit(self) -> usize {
        if self.layers > 0 {
            12
        } else if self.expanded {
            4
        } else {
            8
        }
    }
    fn scale(self) -> f32 {
        1. + f32::from(self.zoom) * 0.15
    }
}

type Visit = (String, Filters, usize);
impl Knowledge {
    fn restore(&mut self, target: Visit) {
        (self.center, self.filter, self.offset) = target;
        self.destination.clear();
        self.paths = false;
    }
    fn visit(&mut self, target: Visit) {
        if self.center != target.0 || self.filter != target.1 || self.offset != target.2 {
            if self.history.len() == 32 {
                self.history.remove(0);
            }
            self.history
                .push((self.center.clone(), self.filter, self.offset));
            self.forward.clear();
        }
        self.restore(target);
    }
    pub(super) fn graph_action(&mut self, items: &[Value], action: &str, value: &str) {
        let valid = |id: &str| items.iter().any(|i| i["id"] == id);
        let f = &mut self.filter;
        let limit = f.limit();
        match action {
            "k:both" | "k:in" | "k:out" => {
                f.direction = match action {
                    "k:in" => Direction::Incoming,
                    "k:out" => Direction::Outgoing,
                    _ => Direction::Both,
                };
                self.offset = 0;
            }
            "k:back" | "k:forward" => {
                let (past, future) = if action == "k:back" {
                    (&mut self.history, &mut self.forward)
                } else {
                    (&mut self.forward, &mut self.history)
                };
                while let Some(target) = past.pop() {
                    if valid(&target.0) {
                        future.push((self.center.clone(), *f, self.offset));
                        self.restore(target);
                        break;
                    }
                }
            }
            "k:more" => self.offset = self.offset.saturating_add(limit),
            "k:prev" => self.offset = self.offset.saturating_sub(limit),
            "k:hops" => {
                f.layers = 0;
                f.expanded = !f.expanded;
                self.offset = 0;
            }
            "k:layers" => {
                f.layers = if f.layers == 0 { 4 } else { 0 };
                f.expanded = false;
                self.offset = 0;
            }
            "k:fewer" => f.layers = f.layers.saturating_sub(1).max(1),
            "k:deeper" => f.layers = (f.layers + 1).min(8),
            "k:zoom-in" => f.zoom = (f.zoom + 1).min(3),
            "k:zoom-out" => f.zoom = (f.zoom - 1).max(-1),
            "k:relationships" => f.relationships = !f.relationships,
            "k:fit" => f.compact = !f.compact,
            "k:paths" => self.paths = !self.paths,
            "k:destination" if valid(value) => value.clone_into(&mut self.destination),
            "k:home" if valid(&self.home) => self.visit((self.home.clone(), self.filter, 0)),
            "k:save" if valid(&self.center) => {
                let here = (self.center.clone(), *f, self.offset);
                self.saved.retain(|v| *v != here);
                self.saved.insert(0, here);
                self.saved.truncate(16);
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

    pub(super) fn graph_view(&self, items: &[&Value], page: Node, demo: bool) -> Node {
        let f = self.filter;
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
        for (a, v) in items.iter().enumerate() {
            for key in arr(v, "related").iter().filter_map(Value::as_str) {
                let Some(&b) = index.get(key) else { continue };
                if a == b {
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
        if f.direction == Direction::Both && f.layers == 0 && !f.expanded {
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
        let mut truncated = false;
        let (visible, mut positions, width, height) = if f.layers > 0 {
            let mut nodes = vec![root];
            let mut levels = vec![0];
            let mut seen = HashSet::from([root]);
            let mut cursor = 0;
            'walk: while cursor < nodes.len() && levels[cursor] < usize::from(f.layers) {
                let mut next = if cursor == 0 {
                    ring.clone()
                } else {
                    adj[nodes[cursor]].iter().copied().collect()
                };
                next.sort_by_cached_key(|&n| s(items[n], "title").to_lowercase());
                for n in next {
                    if seen.insert(n) {
                        if nodes.len() >= 64 {
                            truncated = true;
                            break 'walk;
                        }
                        nodes.push(n);
                        levels.push(levels[cursor] + 1);
                    }
                }
                cursor += 1;
            }
            let (layout, w, h) = layers(levels, f.scale());
            (nodes, layout, w, h)
        } else if f.expanded {
            let (nodes, layout) =
                two_hops(root, &ring, |n| n, |n| adj[n].iter().copied().collect());
            (nodes, layout, 935., 770.)
        } else {
            (
                std::iter::once(root).chain(ring.iter().copied()).collect(),
                graph_layout(ring.len()),
                740.,
                460.,
            )
        };
        let compact = f.layers == 0 && f.compact;
        if compact {
            quill_design::graph::project(&mut positions, f.expanded);
        }
        let mut arrows = vec![];
        for (a, &source) in visible.iter().enumerate() {
            for (b, &target) in visible.iter().enumerate() {
                if edges.contains(&(source, target))
                    && (f.layers > 0
                        || match f.direction {
                            Direction::Both => true,
                            Direction::Incoming => a > b,
                            Direction::Outgoing => a < b,
                        })
                {
                    arrows.push((a, b));
                }
            }
        }
        let nodes = visible
            .iter()
            .enumerate()
            .map(|(n, &i)| {
                let item = items[i];
                let key = s(item, "id");
                let title = s(item, "title");
                // Notes and handouts remain Notebook entries even if tagged as Lore.
                let name = quill_design::journal::COLLECTIONS[collection(item)];
                let mut card = KnowledgeCard::compact(name, collection_glyph(name), title);
                card.origin = origin(item, demo).into();
                let (action, class) = if n == 0 {
                    (format!("read:{key}"), "hub")
                } else {
                    (format!("k:node:{key}"), "neighbour")
                };
                if n > 0
                    && !edges.contains(&(root, i))
                    && !edges.contains(&(i, root))
                    && !f.expanded
                    && f.layers == 0
                {
                    card.origin = "Shared source".into();
                }
                card_action(card, action, class)
            })
            .collect();
        let mut field = group("constellation", nodes);
        field.graph = Some(Box::new(Scene {
            positions,
            edges: arrows,
            compact,
            layered: f.layers > 0,
            width: if compact { 450. } else { width },
            height: if compact { 214. } else { height },
        }));
        let collection = collection(center);
        let label = collection_name(collection);
        let mut inspector = group(
            "graph-inspector card",
            vec![
                caption("small", label)
                    .class(format!("graph-badge graph-category-{collection}"))
                    .glyph(collection_glyph(label).path()),
                text("h2", s(center, "title")),
                text(
                    "p",
                    s(center, "text")
                        .split("\n\n")
                        .next()
                        .unwrap_or_default()
                        .chars()
                        .take(300)
                        .collect::<String>(),
                ),
                row(vec![
                    command("Two hops", "k:hops").checked(f.expanded),
                    command("Layers", "k:layers").checked(f.layers > 0),
                    command("Save view", "k:save").hint("Save view for this visit"),
                ]),
            ],
        );
        if f.layers > 0 {
            inspector.children.push(row(vec![
                button("−", "k:fewer")
                    .hint("Fewer layers")
                    .disabled(f.layers == 1),
                text("small", format!("Layers · {}", f.layers)),
                button("+", "k:deeper")
                    .hint("More layers")
                    .disabled(f.layers == 8),
                button("−", "k:zoom-out")
                    .hint("Zoom out")
                    .disabled(f.zoom == -1),
                text("small", format!("{:.0}%", f.scale() * 100.)),
                button("+", "k:zoom-in")
                    .hint("Zoom in")
                    .disabled(f.zoom == 3),
            ]));
        } else {
            inspector
                .children
                .push(command("Fit diagram", "k:fit").checked(f.compact));
        }
        if !self.saved.is_empty() {
            inspector.children.push(caption("h3", "Saved views"));
            for (i, (key, _, _)) in self.saved.iter().enumerate() {
                if let Some(&n) = index.get(key.as_str()) {
                    inspector
                        .children
                        .push(button(s(items[n], "title"), format!("k:saved:{i}")));
                }
            }
        }
        inspector
            .children
            .push(command("Relationships", "k:relationships").checked(f.relationships));
        if f.relationships {
            inspector.children.push(row([
                ("Both directions", "k:both", Direction::Both),
                ("Incoming", "k:in", Direction::Incoming),
                ("Outgoing", "k:out", Direction::Outgoing),
            ]
            .into_iter()
            .map(|(label, action, direction)| {
                command(label, action).checked(f.direction == direction)
            })
            .collect()));
        }
        let mut actions = vec![
            command("Read entry", format!("read:{id}"))
                .class("primary")
                .glyph("book.svg"),
        ];
        if center["local"] != true {
            actions.push(command("Discuss", format!("n:discussion:{id}")).glyph("note"));
        }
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
            let label = match (edges.contains(&(root, i)), edges.contains(&(i, root))) {
                (true, true) => "↔ Related",
                (true, false) => "→ Link",
                (false, true) => "← Linked from",
                _ => "Shared source",
            };
            inspector.children.push(row(vec![
                text("small", label),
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
        if !self.history.is_empty() {
            controls.push(command("Back", "k:back"));
        }
        if !self.forward.is_empty() {
            controls.push(command("Forward", "k:forward"));
        }
        controls.extend([
            command("Recenter", "k:home").glyph("pin.svg"),
            command("Find path", "k:paths")
                .glyph("link.svg")
                .checked(self.paths),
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
                    caption("small", "Choose a node to follow its links."),
                ]),
                field,
                row(controls),
            ],
        );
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
        page.child(group("graph-explorer", vec![inspector, stage]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert_eq!(cards[2].glyph, quill_design::Glyph::Book);
        assert_eq!(graph.graph.as_ref().expect("scene").edges, [(0, 1), (2, 0)]);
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
        app.knowledge_action("k:save", "");
        app.knowledge_action("k:node:c", "");
        app.knowledge_action("k:back", "");
        assert_eq!(app.knowledge.center, "a");
        app.knowledge_action("k:forward", "");
        assert_eq!(app.knowledge.center, "c");
        app.items.remove(0);
        app.graph_start();
        assert!(app.knowledge.saved.is_empty());
        assert!(app.knowledge.history.is_empty());
    }
}
