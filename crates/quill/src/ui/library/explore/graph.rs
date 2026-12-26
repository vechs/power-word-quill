//! Campaign-local graph filters and a bounded second hop.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Eq, PartialEq, Default, Serialize, Deserialize)]
enum Direction {
    #[default]
    Both,
    Incoming,
    Outgoing,
}

#[derive(Clone, Copy, Eq, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::ui::library) struct GraphView {
    direction: Direction,
    relation: Option<Relation>,
    pub(super) expanded: bool,
    layers: u8,
    zoom: i8,
}

impl State {
    pub(in crate::ui::library) fn dependents(&mut self) {
        self.prerequisites();
        self.graph.direction = Direction::Incoming;
    }

    pub(in crate::ui::library) fn prerequisites(&mut self) {
        self.graph = GraphView {
            direction: Direction::Outgoing,
            relation: Some(Relation::DependsOn),
            expanded: true,
            layers: 6,
            zoom: 0,
        };
        self.filters = true;
    }
}
impl State {
    pub(super) fn follow(&mut self, from: Uuid, to: Uuid) {
        if from != to {
            if self.trail.len() == 32 {
                self.trail.remove(0);
            }
            self.trail.push((from, self.graph, self.pages[0]));
        }
        self.center(to);
    }
}

impl Book {
    fn saved(&self) -> impl Iterator<Item = (Uuid, GraphView, usize)> + '_ {
        self.graph_views
            .iter()
            .copied()
            .chain(self.graph_view.map(|(id, v)| (id, v, 0)))
    }
    fn bookmark(&mut self, center: Uuid, view: GraphView, page: usize) {
        if let Some((id, old)) = self.graph_view.take() {
            self.graph_views.push((id, old, 0));
        }
        let selected = (center, view, page);
        self.graph_views.retain(|v| *v != selected);
        self.graph_views.insert(0, selected);
    }
    pub(in crate::ui::library) fn forget_graph_center(&mut self, id: Uuid) {
        self.arrangements.retain(|a| !a.includes(id));
        self.graph_views.retain(|(k, _, _)| *k != id);
        if self.graph_view.is_some_and(|(k, _)| k == id) {
            self.graph_view = None;
        }
    }
}

impl GraphView {
    pub(super) fn depth(self) -> usize {
        usize::from(self.layers.min(8))
    }
    pub(super) fn scale(self) -> f32 {
        1. + f32::from(self.zoom.clamp(-1, 3)) * 0.15
    }
    pub(super) fn inbound(self) -> bool {
        self.direction != Direction::Outgoing
    }
    pub(super) fn outbound(self) -> bool {
        self.direction != Direction::Incoming
    }
    pub(super) fn dependencies(self) -> bool {
        self.relation == Some(Relation::DependsOn) && self.direction != Direction::Both
    }

    pub(super) fn allows(self, source: &Material, target: Uuid) -> bool {
        self.relation
            .is_none_or(|kind| source.relation(target) == kind)
    }

    pub(super) fn draw(self, center: &Material, source: &Material, target: &Material) -> bool {
        if !self.allows(source, target.id) {
            return false;
        }
        if self.depth() > 0 {
            return true;
        }
        // In a directional diagram, show only hops to the next layer.
        let depth = |entry: &Material| {
            if entry.id == center.id {
                0
            } else if (self.direction == Direction::Outgoing
                && center.links.contains(&entry.id)
                && self.allows(center, entry.id))
                || (self.direction == Direction::Incoming
                    && entry.links.contains(&center.id)
                    && self.allows(entry, center.id))
            {
                1
            } else {
                2
            }
        };
        match self.direction {
            Direction::Both => true,
            Direction::Outgoing => depth(source) < depth(target),
            Direction::Incoming => depth(source) > depth(target),
        }
    }

    pub(super) fn path_filter(self) -> String {
        let direction = match self.direction {
            Direction::Both => tr("Both directions"),
            Direction::Incoming => tr("Incoming"),
            Direction::Outgoing => tr("Outgoing"),
        };
        format!(
            "{direction} · {}",
            self.relation.map_or_else(|| tr("All"), Relation::label)
        )
    }

    pub(super) fn neighbors<'a>(
        self,
        links: &Links<'a>,
        center: &Material,
    ) -> (Vec<&'a Material>, Vec<&'a Material>) {
        let (mut incoming, mut outgoing) = links.neighbors(center.id);
        incoming.retain(|m| self.direction != Direction::Outgoing && self.allows(m, center.id));
        outgoing.retain(|m| self.direction != Direction::Incoming && self.allows(center, m.id));
        (incoming, outgoing)
    }

    pub(super) fn layout<'a>(
        self,
        links: &Links<'a>,
        center: &'a Material,
        ring: &[&'a Material],
    ) -> (Vec<&'a Material>, Vec<Position>) {
        let mut visible: Vec<_> = std::iter::once(center)
            .chain(ring.iter().copied())
            .collect();
        if !self.expanded {
            return (visible, graph_layout(ring.len()));
        }
        let small = |x, y| Position {
            x,
            y,
            width: 0.18,
            height: 72.,
        };
        let mut layout = vec![Position {
            x: 0.5,
            y: 0.5,
            width: 0.21,
            height: 102.,
        }];
        for i in 0..ring.len() {
            layout.push(small(
                if i % 2 == 0 { 0.325 } else { 0.675 },
                if i < 2 { 0.32 } else { 0.68 },
            ));
        }
        let mut seen: BTreeSet<_> = visible.iter().map(|m| m.id).collect();
        for (i, item) in ring.iter().enumerate() {
            let (incoming, outgoing) = self.neighbors(links, item);
            let candidates = distinct_neighbors(&incoming, &outgoing);
            for (n, next) in candidates
                .into_iter()
                .filter(|m| seen.insert(m.id))
                .take(3)
                .enumerate()
            {
                visible.push(next);
                let start = if i < 2 { 0.17 } else { 0.58 };
                layout.push(small(
                    if i % 2 == 0 { 0.11 } else { 0.89 },
                    start + n as f32 * 0.125,
                ));
            }
        }
        (visible, layout)
    }
}

impl Desktop {
    pub(super) fn graph_filters(&self, center: Uuid, cx: &Context<Self>) -> Div {
        let m = &self.materials;
        let view = m.explore.graph;
        let set = |new_view: GraphView| {
            cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {
                app.materials.explore.graph = new_view;
                app.materials.explore.pages[0] = 0;
                cx.notify();
            })
        };
        let directions = view::row().children(
            [
                (Direction::Both, tr("Both directions")),
                (Direction::Incoming, tr("Incoming")),
                (Direction::Outgoing, tr("Outgoing")),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (direction, title))| {
                choice(("graph-dir", i), title, view.direction == direction)
                    .on_click(set(GraphView { direction, ..view }))
            }),
        );
        let relations = view::row()
            .child(
                choice("graph-any", tr("All"), view.relation.is_none()).on_click(set(GraphView {
                    relation: None,
                    ..view
                })),
            )
            .children(Relation::ALL.into_iter().enumerate().map(|(i, kind)| {
                choice(("graph-kind", i), kind.label(), view.relation == Some(kind)).on_click(set(
                    GraphView {
                        relation: Some(kind),
                        ..view
                    },
                ))
            }));
        let page = m.explore.pages[0];
        let mut options = view::row()
            .child(
                choice(
                    "graph-two",
                    tr("Two hops"),
                    view.expanded && view.layers == 0,
                )
                .on_click(set(GraphView {
                    expanded: !view.expanded || view.layers != 0,
                    layers: 0,
                    ..view
                })),
            )
            .child(
                choice("layers", tr("Layers"), view.depth() > 0).on_click(set(GraphView {
                    layers: if view.depth() > 0 { 0 } else { 4 },
                    expanded: false,
                    ..view
                })),
            )
            .child(button("graph-save", tr("Save view")).on_click(cx.listener(
                move |app, _, _, cx| {
                    let m = &mut app.materials;
                    if let Some(path) = m.path.as_deref()
                        && m.find((false, center)).is_some()
                    {
                        if m.book
                            .change(path, |book| book.bookmark(center, view, page))
                            .is_ok()
                        {
                            app.inform(tr("Graph view saved."), cx);
                        } else {
                            app.error = Some(tr("Could not save graph view.").into());
                            cx.notify();
                        }
                    }
                },
            )));
        if view.depth() > 0 {
            options = options
                .child(
                    view::row()
                        .child(
                            button("layer-minus", "−")
                                .aria_label(tr("Fewer layers"))
                                .on_click(set(GraphView {
                                    layers: view.layers.saturating_sub(1).clamp(1, 8),
                                    ..view
                                })),
                        )
                        .child(label(format!("{} · {}", tr("Layers"), view.depth())))
                        .child(
                            button("layer-plus", "+")
                                .aria_label(tr("More layers"))
                                .on_click(set(GraphView {
                                    layers: view.layers.saturating_add(1).min(8),
                                    ..view
                                })),
                        ),
                )
                .child(
                    view::row()
                        .child(
                            button("graph-smaller", "−")
                                .aria_label(tr("Zoom out"))
                                .on_click(set(GraphView {
                                    zoom: view.zoom.saturating_sub(1).clamp(-1, 3),
                                    ..view
                                })),
                        )
                        .child(label(format!("{:.0}%", view.scale() * 100.)))
                        .child(
                            button("graph-larger", "+")
                                .aria_label(tr("Zoom in"))
                                .on_click(set(GraphView {
                                    zoom: view.zoom.saturating_add(1).clamp(-1, 3),
                                    ..view
                                })),
                        ),
                );
        }
        if !m.explore.trail.is_empty() {
            options = options.child(button("back-graph", tr("Back")).on_click(cx.listener(
                |app, _, _, cx| {
                    let m = &mut app.materials;
                    while let Some((id, graph, page)) = m.explore.trail.pop() {
                        if m.find((false, id)).is_some() {
                            m.explore.center(id);
                            m.explore.graph = graph;
                            m.explore.pages[0] = page;
                            break;
                        }
                    }
                    cx.notify();
                },
            )));
        }
        let mut saved_views = view::stack().gap_1();
        if m.book.saved().next().is_some() {
            options = options.child(
                choice("graph-restore", tr("Saved views"), m.explore.saved_open).on_click(
                    cx.listener(|app, _, _, cx| {
                        let state = &mut app.materials.explore;
                        state.saved_open = !state.saved_open;
                        cx.notify();
                    }),
                ),
            );
            if m.explore.saved_open {
                for (i, (id, graph, page)) in m.book.saved().enumerate() {
                    let badge = match graph.direction {
                        Direction::Both => "↔",
                        Direction::Incoming => "←",
                        Direction::Outgoing => "→",
                    };
                    let depth = if graph.depth() > 0 {
                        graph.depth()
                    } else if graph.expanded {
                        2
                    } else {
                        1
                    };
                    let relation = graph.relation.map_or_else(|| tr("All"), Relation::label);
                    let title = m.find((false, id)).map(|v| v.title.clone());
                    let entry = if let Some(title) = title {
                        button(("restore-view", i), title)
                            .truncate()
                            .min_w_0()
                            .flex_1()
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let state = &mut app.materials.explore;
                                state.follow(center, id);
                                state.graph = graph;
                                state.pages[0] = page;
                                cx.notify();
                            }))
                            .into_any_element()
                    } else {
                        label(tr("Source unavailable")).into_any_element()
                    };
                    saved_views = saved_views
                        .child(view::row().child(entry).child(
                            tool_button(("forget-view", i), "remove.svg", tr("Remove")).on_click(
                                cx.listener(move |app, _, _, cx| {
                                    let m = &mut app.materials;
                                    if let Some(path) = &m.path
                                        && m.book
                                            .change(path, |b| {
                                                b.graph_views.retain(|v| *v != (id, graph, page));
                                                if b.graph_view == Some((id, graph)) {
                                                    b.graph_view = None
                                                }
                                            })
                                            .is_err()
                                    {
                                        app.error = Some(tr("Could not save graph view.").into());
                                    }
                                    cx.notify();
                                }),
                            ),
                        ))
                        .child(label(format!(
                            "{badge} {relation} · {depth} · {} · {:.0}%",
                            page.saturating_add(1),
                            graph.scale() * 100.
                        )));
                }
            }
        }
        let mut pane = view::stack()
            .gap_2()
            .child(options)
            .when(m.explore.saved_open, |p| p.child(saved_views))
            .child(
                choice(
                    "graph-filters",
                    tr("Relationships"),
                    m.explore.filters
                        || view.direction != Direction::Both
                        || view.relation.is_some(),
                )
                .self_start()
                .on_click(cx.listener(|app, _, _, cx| {
                    app.materials.explore.filters = !app.materials.explore.filters;
                    cx.notify();
                })),
            );
        if m.explore.filters {
            pane = pane.child(directions).child(relations);
        } else if let Some(relation) = view.relation {
            pane = pane.child(label(relation.label()));
        }
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_hop_view_respects_relationship_filter_and_cycles() -> Result<(), serde_json::Error> {
        let mut a = Material::new(Kind::Knowledge, "Thief".into(), "a".into());
        let mut b = Material::new(Kind::Knowledge, "Guild".into(), "b".into());
        let mut c = Material::new(Kind::Knowledge, "Council".into(), "c".into());
        let d = Material::new(Kind::Note, "Letter".into(), "d".into());
        a.links = vec![b.id, d.id];
        a.relations.insert(b.id, Relation::MemberOf);
        b.links = vec![c.id, a.id];
        b.relations.insert(c.id, Relation::MemberOf);
        b.relations.insert(a.id, Relation::MemberOf);
        c.links.push(a.id);
        let items = [a, b, c, d];
        let center = &items[0];
        let links = Links::new(&items);
        let view = GraphView {
            direction: Direction::Outgoing,
            relation: Some(Relation::MemberOf),
            expanded: true,
            ..Default::default()
        };
        let (incoming, outgoing) = view.neighbors(&links, center);
        assert!(incoming.is_empty());
        assert_eq!(outgoing.len(), 1);
        let (visible, layout) = view.layout(&links, center, &outgoing);
        assert_eq!(
            visible.iter().map(|v| v.title.as_str()).collect::<Vec<_>>(),
            ["Thief", "Guild", "Council"]
        );
        assert_eq!(layout.len(), visible.len());
        assert!(view.draw(center, center, &items[1]));
        assert!(!view.draw(center, &items[1], center));
        let mut book = Book::default();
        book.graph_view = Some((center.id, view));
        let read: Book = serde_json::from_value(serde_json::to_value(book)?)?;
        assert!(read.graph_view == Some((center.id, view)));
        let mut read = read;
        read.bookmark(center.id, view, 0);
        read.bookmark(items[1].id, view, 2);
        read.bookmark(items[1].id, view, 2);
        assert_eq!(read.saved().count(), 2);
        read.forget_graph_center(center.id);
        let stored: Book = serde_json::from_value(serde_json::to_value(read)?)?;
        assert!(stored.saved().next() == Some((items[1].id, view, 2)));
        Ok(())
    }
}
