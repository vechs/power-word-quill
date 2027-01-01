//! Campaign-local graph filters and a bounded second hop.
use super::*;
use quill_design::graph::{GraphAction, GraphHistory, GraphInspector};
use quill_design::knowledge::Direction;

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
// Only IDs and view settings survive a hop. Rebuild labels and links from the
// current private book every time, dropping removed or ambiguous destinations.
type Visit = (Uuid, GraphView, usize);

pub(super) type History = GraphHistory<Uuid, GraphView>;

impl State {
    pub(super) fn graph_history_controls(
        &self,
        root: Uuid,
        cx: &Context<Desktop>,
    ) -> Vec<Stateful<Div>> {
        [(false, "←", tr("Back")), (true, "→", tr("Forward"))]
            .into_iter()
            .filter(|(forward, _, _)| self.history.available(*forward))
            .map(|(forward, arrow, description)| {
                button(("graph-history", usize::from(forward)), arrow)
                    .aria_label(description)
                    .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(description.into())).into())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let m = &mut app.materials;
                        let links = Links::new(&m.book.items);
                        let state = &mut m.explore;
                        if let Some(target) =
                            state
                                .history
                                .step((root, state.graph, state.pages[0]), forward, |id| {
                                    links.nodes.contains_key(id)
                                })
                        {
                            state.restore_graph(target);
                        }
                        cx.notify();
                    }))
            })
            .collect()
    }

    fn restore_graph(&mut self, (id, view, page): Visit) {
        self.center(id);
        self.graph = view;
        self.pages[0] = page;
        self.viewport.last.set(None);
    }

    fn visit(&mut self, from: Uuid, target: Visit) {
        let current = (from, self.graph, self.pages[0]);
        self.history.visit(current, &target);
        self.restore_graph(target);
    }

    pub(super) fn follow(&mut self, from: Uuid, to: Uuid) {
        self.visit(from, (to, self.graph, 0));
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

pub(super) trait MaterialGraph {
    fn allows(self, source: &Material, target: Uuid) -> bool;
    fn draw(self, center: &Material, source: &Material, target: &Material) -> bool;
    fn link_label(self, center: &Material, item: &Material) -> &'static str;
    fn path_filter(self) -> String;
    fn neighbors<'a>(
        self,
        links: &Links<'a>,
        center: &Material,
    ) -> (Vec<&'a Material>, Vec<&'a Material>);
    fn layout<'a>(
        self,
        links: &Links<'a>,
        center: &'a Material,
        ring: &[&'a Material],
    ) -> (Vec<&'a Material>, Vec<Position>);
}

impl MaterialGraph for GraphView {
    fn allows(self, source: &Material, target: Uuid) -> bool {
        self.relation
            .is_none_or(|kind| source.relation(target) == kind)
    }

    fn draw(self, center: &Material, source: &Material, target: &Material) -> bool {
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
        quill_design::graph::show_edge(self.direction, false, depth(source), depth(target))
    }

    fn link_label(self, center: &Material, item: &Material) -> &'static str {
        let incoming = self.direction.inbound()
            && item.links.contains(&center.id)
            && self.allows(item, center.id);
        let outgoing = self.direction.outbound()
            && center.links.contains(&item.id)
            && self.allows(center, item.id);
        match (incoming, outgoing) {
            (true, true) => "Both directions",
            (true, false) => "Incoming",
            (false, true) => "Outgoing",
            _ if self.depth() > 0 => "Layers",
            _ => "Two hops",
        }
    }

    fn path_filter(self) -> String {
        let direction = tr(GraphAction::Direction(self.direction).label_key());
        format!(
            "{direction} · {}",
            self.relation.map_or_else(|| tr("All"), Relation::label)
        )
    }

    fn neighbors<'a>(
        self,
        links: &Links<'a>,
        center: &Material,
    ) -> (Vec<&'a Material>, Vec<&'a Material>) {
        let (mut incoming, mut outgoing) = links.neighbors(center.id);
        incoming.retain(|m| self.direction.inbound() && self.allows(m, center.id));
        outgoing.retain(|m| self.direction.outbound() && self.allows(center, m.id));
        (incoming, outgoing)
    }

    fn layout<'a>(
        self,
        links: &Links<'a>,
        center: &'a Material,
        ring: &[&'a Material],
    ) -> (Vec<&'a Material>, Vec<Position>) {
        if self.expanded {
            quill_design::graph::two_hops(
                center,
                ring,
                |m| m.id,
                |item| {
                    let (incoming, outgoing) = self.neighbors(links, item);
                    distinct_neighbors(&incoming, &outgoing)
                },
            )
        } else {
            (
                std::iter::once(center)
                    .chain(ring.iter().copied())
                    .collect(),
                graph_layout(ring.len()),
            )
        }
    }
}

impl State {
    fn inspector(&self, compact: bool) -> GraphInspector {
        GraphInspector {
            view: self.graph,
            compact,
            relationships: self.filters,
        }
    }

    fn apply_graph(&mut self, action: GraphAction, compact: bool) {
        let mut panel = self.inspector(compact);
        panel.apply(action, &mut self.pages[0]);
        self.graph = panel.view;
        self.filters = panel.relationships;
        if panel.compact != compact {
            self.fit = Some(panel.compact);
            self.viewport.last.set(None);
        }
    }
}

impl Desktop {
    pub(super) fn graph_filters(&self, center: Uuid, compact: bool, cx: &Context<Self>) -> Div {
        let m = &self.materials;
        let view = m.explore.graph;
        let panel = m.explore.inspector(compact);
        let set = |action: GraphAction| {
            cx.listener(move |app, _: &gpui::ClickEvent, _, cx| {
                app.materials.explore.apply_graph(action, compact);
                cx.notify();
            })
        };
        let option = |id: gpui::ElementId, action: GraphAction| {
            choice(id, tr(action.label_key()), panel.checked(action)).on_click(set(action))
        };
        let directions = view::row().children(
            GraphAction::DIRECTIONS
                .into_iter()
                .enumerate()
                .map(|(i, action)| option(("graph-dir", i).into(), action)),
        );
        let relations = view::row()
            .child(option("graph-any".into(), GraphAction::Relation(None)))
            .children(Relation::ALL.into_iter().enumerate().map(|(i, kind)| {
                option(("graph-kind", i).into(), GraphAction::Relation(Some(kind)))
            }));
        let page = m.explore.pages[0];
        let mut options = view::row()
            .child(option("graph-two".into(), GraphAction::TwoHops))
            .child(option("layers".into(), GraphAction::Layers))
            .when(
                !self.settings.graph_list && panel.enabled(GraphAction::Fit),
                |controls| controls.child(option("graph-fit".into(), GraphAction::Fit)),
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
        if panel.checked(GraphAction::Layers) {
            let step = |id: &'static str, action: GraphAction| {
                let button = button(id, action.text()).aria_label(tr(action.label_key()));
                if panel.enabled(action) {
                    button.on_click(set(action))
                } else {
                    button.aria_disabled(true).opacity(0.4)
                }
            };
            options = options
                .child(
                    view::row()
                        .child(step("layer-minus", GraphAction::Fewer))
                        .child(label(
                            panel.depth_label(tr(GraphAction::Layers.label_key())),
                        ))
                        .child(step("layer-plus", GraphAction::Deeper)),
                )
                .when(!self.settings.graph_list, |options| {
                    options.child(
                        view::row()
                            .child(step("graph-smaller", GraphAction::ZoomOut))
                            .child(label(view.zoom_label()))
                            .child(step("graph-larger", GraphAction::ZoomIn)),
                    )
                });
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
                    let badge = graph.direction.symbol();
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
                                state.visit(center, (id, graph, page));
                                cx.notify();
                            }))
                            .into_any_element()
                    } else {
                        label(tr("Source unavailable")).into_any_element()
                    };
                    saved_views = saved_views
                        .child(
                            view::row().child(entry).child(
                                named_tool(("forget-view", i), quill_design::tools::Tool::Remove)
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        let m = &mut app.materials;
                                        if let Some(path) = &m.path
                                            && m.book
                                                .change(path, |b| {
                                                    b.graph_views
                                                        .retain(|v| *v != (id, graph, page));
                                                    if b.graph_view == Some((id, graph)) {
                                                        b.graph_view = None
                                                    }
                                                })
                                                .is_err()
                                        {
                                            app.error =
                                                Some(tr("Could not save graph view.").into());
                                        }
                                        cx.notify();
                                    })),
                            ),
                        )
                        .child(label(format!(
                            "{badge} {relation} · {depth} · {} · {}",
                            page.saturating_add(1),
                            graph.zoom_label()
                        )));
                }
            }
        }
        let mut pane = view::stack()
            .gap_2()
            .child(options)
            .when(m.explore.saved_open, |p| p.child(saved_views))
            .child(option("graph-filters".into(), GraphAction::Relationships).self_start());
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

    include!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../quill_design/tests/fixtures/graph_controls.rs"
    ));

    #[test]
    fn graph_controls_parity_directional_links() {
        let mut items =
            TITLES.map(|title| Material::new(Kind::Knowledge, title.into(), String::new()));
        for (i, targets) in TARGETS.iter().enumerate() {
            items[i].links = targets.iter().map(|&j| items[j].id).collect();
        }
        let links = Links::new(&items);
        let root = &items[0];
        let mut state = State::default();
        state.apply_graph(GraphAction::Direction(Direction::Outgoing), false);
        for action in [GraphAction::TwoHops, GraphAction::Layers] {
            state.apply_graph(action, false);
            let view = state.graph;
            let (_, ring) = view.neighbors(&links, root);
            let layered = view.depth() > 0;
            let nodes = if layered {
                network::build(view, &links, root, &ring).nodes
            } else {
                view.layout(&links, root, &ring).0
            };
            let titles = nodes
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>();
            check_graph_edges(&titles, &graph_edges(&nodes, view), layered);
        }
    }

    #[test]
    fn graph_controls_parity() {
        let mut state = State::default();
        check_graph_controls(|action, page| {
            state.pages[0] = page;
            state.apply_graph(action, state.fit.unwrap_or(false));
            (state.inspector(state.fit.unwrap_or(false)), state.pages[0])
        });
    }

    #[test]
    fn graph_history_restores_saved_filters_and_discards_divergent_forward_steps() {
        let a = Material::new(Kind::Knowledge, "Lighthouse".into(), "a".into());
        let b = Material::new(Kind::Note, "Letter".into(), "b".into());
        let ids = (a.id, b.id);
        let book = [a, b];
        let links = Links::new(&book);
        let valid = |id: &Uuid| links.nodes.contains_key(id);
        let mut state = State::default();
        let first = (ids.0, GraphView::default(), 4);
        let second = (
            ids.0,
            GraphView {
                layers: 4,
                ..GraphView::default()
            },
            2,
        );
        let third = (ids.1, second.1, 0);
        state.restore_graph(first);
        state.visit(ids.0, second);
        state.follow(ids.0, ids.1);
        assert!(state.history.step(third, false, valid) == Some(second));
        assert!(state.history.step(second, false, valid) == Some(first));
        assert!(state.history.step(first, true, valid) == Some(second));
        state.restore_graph(second);
        state.visit(ids.0, first);
        assert!(state.history.step(first, true, valid).is_none());
        assert!(state.history.step(first, false, valid) == Some(second));
    }

    #[test]
    fn history_skips_untrusted_or_missing_records() {
        let a = Material::new(Kind::Knowledge, "Signal".into(), "a".into());
        let b = Material::new(Kind::Knowledge, "Duplicate".into(), "b".into());
        let (start, duplicate) = (a.id, b.id);
        let book = [a, b.clone(), b];
        let links = Links::new(&book);
        let mut history = History::default();
        let step = |id, page| (id, GraphView::default(), page);
        for page in 0..40 {
            history.visit(step(start, page), &step(start, page + 1));
        }
        history.visit(step(duplicate, 0), &step(start, 0));
        history.visit(step(Uuid::new_v4(), 0), &step(start, 0));
        assert!(
            history.step(step(start, 39), false, |id| links.nodes.contains_key(id))
                == Some(step(start, 38))
        );
    }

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
        assert_eq!(view.link_label(center, &items[1]), "Outgoing");
        assert_eq!(view.link_label(center, &items[2]), "Two hops");
        assert_eq!(
            GraphView::default().link_label(center, &items[1]),
            "Both directions"
        );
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
