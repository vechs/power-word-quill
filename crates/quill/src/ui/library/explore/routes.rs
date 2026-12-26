//! Trace explicit connections through the private journal. The destination
//! filter does not hide intermediate entries or turn common sources into edges.
use super::*;
use std::collections::VecDeque;
use view::{row, stack};

const MAX_STEPS: usize = 8;

pub(super) struct Routes {
    pub(super) root: Uuid,
    generation: u64,
    filter: GraphView,
    // Shortest distance and predecessor from the selected entry.
    paths: BTreeMap<Uuid, (usize, Uuid)>,
    target: Option<Uuid>,
}

impl Routes {
    fn trace(links: &Links<'_>, filter: GraphView, root: Uuid, generation: u64) -> Self {
        let adjacency = links.adjacency(filter);
        let mut paths = BTreeMap::new();
        let mut queue = VecDeque::from([(root, 0)]);
        while let Some((from, depth)) = queue.pop_front() {
            if depth >= MAX_STEPS {
                continue;
            }
            for next in adjacency.get(&from).into_iter().flatten() {
                if next.id != root
                    && let std::collections::btree_map::Entry::Vacant(slot) = paths.entry(next.id)
                {
                    slot.insert((depth + 1, from));
                    queue.push_back((next.id, depth + 1));
                }
            }
        }
        Self {
            root,
            generation,
            filter,
            paths,
            target: None,
        }
    }

    fn path(&self, mut target: Uuid) -> Option<Vec<Uuid>> {
        let mut ids = vec![target];
        while target != self.root {
            target = self.paths.get(&target)?.1;
            ids.push(target);
        }
        ids.reverse();
        Some(ids)
    }

    fn relation(&self, from: &Material, to: &Material) -> Option<(&'static str, Relation)> {
        if self.filter.outbound() && from.links.contains(&to.id) && self.filter.allows(from, to.id)
        {
            Some(("↓", from.relation(to.id)))
        } else if self.filter.inbound()
            && to.links.contains(&from.id)
            && self.filter.allows(to, from.id)
        {
            Some(("↑", to.relation(from.id)))
        } else {
            None
        }
    }

    fn current(&self, m: &Materials) -> bool {
        self.generation == m.book.generation() && self.filter == m.explore.graph
    }
}

impl Desktop {
    pub(super) fn find_path_button(
        &self,
        root: Uuid,
        narrow: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let campaign = self.materials.campaign;
        graph_action(narrow, "graph-find-path", "link.svg", tr("Find path")).on_click(cx.listener(
            move |app, _, _, cx| {
                let m = &mut app.materials;
                if m.campaign != campaign || app.active != campaign {
                    return;
                }
                let links = Links::new(&m.book.items);
                if !links.nodes.contains_key(&root) {
                    return;
                }
                let state = &mut m.explore;
                state.focus = Some(root);
                state.pages[2] = 0;
                state.routes = Some(Routes::trace(
                    &links,
                    state.graph,
                    root,
                    m.book.generation(),
                ));
                cx.notify();
            },
        ))
    }

    pub(super) fn route_panel(
        &self,
        routes: &Routes,
        links: &Links<'_>,
        choices: &[&Material],
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let m = &self.materials;
        if !routes.current(m) {
            return None;
        }
        let root = routes.root;
        let origin = *links.nodes.get(&root)?;
        let mut destinations = choices
            .iter()
            .filter_map(|&v| Some((v, routes.paths.get(&v.id)?.0)))
            .collect::<Vec<_>>();
        // The campaign chooser is already alphabetical. Preserve that order within a step.
        destinations.sort_by_key(|(_, depth)| *depth);
        let slice = Slice::new(&destinations, m.explore.pages[2], 10);
        let mut inspector = sidebar("graph-destinations".into())
            .child(heading(tr("Destination")))
            .child(label(tr("Use Search campaign to filter destinations.")).whitespace_normal())
            .child(slice.pager(2, cx));
        if destinations.is_empty() {
            inspector = inspector
                .child(label(tr("No matching path within eight links.")).whitespace_normal());
        }
        for (i, &(item, depth)) in slice.items.iter().enumerate() {
            let id = item.id;
            let count = crate::i18n::tr_format!("Links · {depth}", [depth]);
            let accessible = format!("{} · {} · {count}", item.title, collection_name(item));
            inspector = inspector.child(
                control(("route-target", i))
                    .flex()
                    .flex_col()
                    .flex_none()
                    .items_start()
                    .py_2()
                    .gap_1()
                    .aria_label(accessible.clone())
                    .when(routes.target == Some(id), |v| {
                        v.bg(color(SELECTED)).text_color(color(ACCENT))
                    })
                    .child(label(item.title.clone()).w_full().truncate())
                    .child(
                        row()
                            .child(collection_badge(item, collection_name(item)))
                            .child(label(count)),
                    )
                    .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(accessible.clone())).into())
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let m = &mut app.materials;
                        if let Some(r) = &mut m.explore.routes
                            && r.root == root
                            && r.paths.contains_key(&id)
                        {
                            r.target = Some(id);
                            cx.notify();
                        }
                    })),
            );
        }
        let header = row()
            .flex_none()
            .child(
                tool_button("close-path", "back.svg", tr("Back")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        app.materials.explore.routes = None;
                        app.materials.explore.viewport.last.set(None);
                        cx.notify();
                    },
                )),
            )
            .child(display_heading(tr("Find path")))
            .child(div().flex_1())
            .child(label(routes.filter.path_filter()));
        let mut path = stack()
            .flex_1()
            .min_h_0()
            .id(SharedString::from(format!(
                "route-{}",
                routes.target.unwrap_or(root)
            )))
            .overflow_y_scroll();
        let ids = routes
            .target
            .and_then(|id| routes.path(id))
            .unwrap_or_else(|| vec![root]);
        let mut from = origin;
        for (i, id) in ids.into_iter().enumerate() {
            let item = *links.nodes.get(&id)?;
            if i > 0 {
                let (arrow, relation) = routes.relation(from, item)?;
                path = path.child(
                    row()
                        .flex_none()
                        .ml_6()
                        .child(heading(arrow).text_color(color(ACCENT)))
                        .child(label(relation.label())),
                );
            }
            let key = item.key();
            path = path.child(
                stack()
                    .flex_none()
                    .gap_2()
                    .p_4()
                    .bg(color(PANEL))
                    .rounded_lg()
                    .child(
                        row()
                            .child(collection_badge(item, collection_name(item)))
                            .child(div().flex_1())
                            .when(item.kind == Kind::Knowledge, |v| {
                                v.child(label(item.status.label()))
                            })
                            .when(i > 0, |v| {
                                v.child(
                                    tool_button(("path-graph", i), "knowledge.svg", tr("Graph"))
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            app.materials.explore.follow(root, id);
                                            cx.notify();
                                        })),
                                )
                            })
                            .child(
                                tool_button(("path-read", i), "book.svg", tr("Read entry"))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.knowledge_read(key, cx)
                                    })),
                            ),
                    )
                    .child(heading(item.title.clone()).whitespace_normal())
                    .child(label(item.preview_text(150)).whitespace_normal()),
            );
            from = item;
        }
        if routes.target.is_none() {
            path = path.child(
                label(tr("Choose a destination to trace the shortest path.")).whitespace_normal(),
            );
        }
        Some(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .min_w_0()
                .child(stack().flex_1().min_h_0().p_4().child(header).child(path))
                .child(inspector)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_shortest_cycle_safe_bounded_and_omit_server_and_ambiguous_ids() {
        let mut entries = (0..15)
            .map(|i| Material::new(Kind::Knowledge, format!("Entry {i}"), "Detail".into()))
            .collect::<Vec<_>>();
        let ids = entries.iter().map(|m| m.id).collect::<Vec<_>>();
        for i in 0..11 {
            entries[i].links.push(ids[i + 1]);
        }
        entries[0].links.extend([ids[2], ids[12], ids[13]]);
        entries[3].links.push(ids[1]);
        entries[12].author = Some(Uuid::new_v4());
        entries.push(entries[13].clone());
        let links = Links::new(&entries);
        let routes = Routes::trace(&links, GraphView::default(), ids[0], 0);
        assert_eq!(
            routes.path(ids[4]),
            Some(vec![ids[0], ids[1], ids[3], ids[4]])
        );
        assert!(routes.path(ids[9]).is_some());
        for n in [10, 11, 12, 13, 14] {
            assert!(routes.path(ids[n]).is_none());
        }
        assert_eq!(
            routes
                .relation(&entries[1], &entries[3])
                .expect("reverse")
                .0,
            "↑"
        );
        let mut state = State::default();
        state.prerequisites();
        assert!(
            Routes::trace(&links, state.graph, ids[0], 0)
                .paths
                .is_empty()
        );
        entries[0].relations.insert(ids[1], Relation::DependsOn);
        entries[1].relations.insert(ids[2], Relation::DependsOn);
        let links = Links::new(&entries);
        assert_eq!(
            Routes::trace(&links, state.graph, ids[0], 0).path(ids[2]),
            Some(ids[0..3].to_vec())
        );
        state.dependents();
        let reverse = Routes::trace(&links, state.graph, ids[2], 0);
        assert_eq!(reverse.path(ids[0]), Some(vec![ids[2], ids[1], ids[0]]));
        assert_eq!(
            reverse
                .relation(&entries[1], &entries[0])
                .expect("reverse")
                .0,
            "↑"
        );
    }
}
