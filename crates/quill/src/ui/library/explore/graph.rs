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
}

impl State {
    pub(in crate::ui::library) fn prerequisites(&mut self) {
        self.graph = GraphView {
            direction: Direction::Outgoing,
            relation: Some(Relation::DependsOn),
            expanded: true,
        };
        self.filters = true;
    }
}
impl GraphView {
    pub(super) fn allows(self, source: &Material, target: Uuid) -> bool {
        self.relation
            .is_none_or(|kind| source.relation(target) == kind)
    }

    pub(super) fn draw(self, center: &Material, source: &Material, target: &Material) -> bool {
        if !self.allows(source, target.id) {
            return false;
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
        let mut options = view::row()
            .child(
                choice("graph-two", tr("Two hops"), view.expanded).on_click(set(GraphView {
                    expanded: !view.expanded,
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
                            .change(path, |book| book.graph_view = Some((center, view)))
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
        if let Some((id, saved)) = m.book.graph_view
            && m.find((false, id)).is_some()
        {
            options = options.child(button("graph-restore", tr("Restore view")).on_click(
                cx.listener(move |app, _, _, cx| {
                    let state = &mut app.materials.explore;
                    state.center(id);
                    state.graph = saved;
                    cx.notify();
                }),
            ));
        }
        let mut pane = view::stack().gap_2().child(options).child(
            choice(
                "graph-filters",
                tr("Relationships"),
                m.explore.filters || view.direction != Direction::Both || view.relation.is_some(),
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
        Ok(())
    }
}
