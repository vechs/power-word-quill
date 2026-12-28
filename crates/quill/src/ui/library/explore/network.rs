//! Bounded layered exploration of the private journal. Resolve each edge
//! only against the current book, including after restoring a saved view.
use super::*;
use quill_design::graph::{LayerPlan, layered_plan};

pub(super) type Network<'a> = LayerPlan<&'a Material>;

impl<'a> Links<'a> {
    pub(super) fn adjacency(&self, view: GraphView) -> BTreeMap<Uuid, Vec<&'a Material>> {
        let mut adjacency = BTreeMap::<Uuid, Vec<&Material>>::new();
        for &source in self.nodes.values() {
            for &id in &source.links {
                if id == source.id || !view.allows(source, id) {
                    continue;
                }
                if let Some(&target) = self.nodes.get(&id) {
                    if view.outbound() {
                        adjacency.entry(source.id).or_default().push(target);
                    }
                    if view.inbound() {
                        adjacency.entry(target.id).or_default().push(source);
                    }
                }
            }
        }
        adjacency
    }
}

pub(super) fn build<'a>(
    view: GraphView,
    links: &Links<'a>,
    center: &'a Material,
    first: &[&'a Material],
) -> Network<'a> {
    let adjacency = links.adjacency(view);
    layered_plan(
        center,
        first,
        view,
        |entry| entry.id,
        |entry| entry.title.to_lowercase(),
        |entry| adjacency.get(&entry.id).cloned().unwrap_or_default(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use quill_design::graph::MAX_CARDS as LIMIT;
    fn node(n: usize) -> Material {
        Material::new(Kind::Knowledge, format!("Node {n}"), "Clue".into())
    }
    #[test]
    fn prerequisite_shortcuts_are_ranked_without_dropping_edges() {
        let mut state = State::default();
        state.prerequisites();
        let mut nodes = (0..5).map(node).collect::<Vec<_>>();
        for (from, to) in [(0, 1), (0, 2), (1, 2), (2, 3), (3, 4)] {
            let id = nodes[to].id;
            nodes[from].links.push(id);
            nodes[from].relations.insert(id, Relation::DependsOn);
        }
        let links = Links::new(&nodes);
        let network = build(state.graph, &links, &nodes[0], &[&nodes[1], &nodes[2]]);
        assert_eq!(network.nodes.len(), 5);
        assert!(
            network
                .positions
                .windows(2)
                .all(|w| w[0].x + w[0].width < w[1].x)
        );
        assert!(!network.truncated);
        state.dependents();
        let (incoming, outgoing) = state.graph.neighbors(&links, &nodes[4]);
        assert_eq!(incoming.len(), 1);
        assert!(outgoing.is_empty());
        let dependents = build(state.graph, &links, &nodes[4], &incoming);
        assert_eq!(dependents.nodes.len(), 5);
        let x = |id| {
            dependents.positions[dependents
                .nodes
                .iter()
                .position(|m| m.id == id)
                .expect("node")]
            .x
        };
        assert!(nodes.windows(2).all(|pair| x(pair[0].id) > x(pair[1].id)));
    }
    #[test]
    fn wide_layers_are_bounded_and_skip_server_and_missing_targets() {
        let mut state = State::default();
        state.prerequisites();
        let mut nodes = (0..120).map(node).collect::<Vec<_>>();
        nodes[2].author = Some(Uuid::new_v4());
        for i in 0..nodes.len() {
            let id = nodes[i].id;
            nodes[1].links.push(id);
            nodes[1].relations.insert(id, Relation::DependsOn);
        }
        let network = build(state.graph, &Links::new(&nodes), &nodes[0], &[&nodes[1]]);
        assert_eq!(network.nodes.len(), LIMIT);
        assert!(network.truncated);
        assert!(network.nodes.iter().all(|v| v.author.is_none()));
        assert!(
            network
                .positions
                .windows(2)
                .all(|w| w[0].x != w[1].x || (w[0].y - w[1].y).abs() * network.height > 80.)
        );
    }
}
