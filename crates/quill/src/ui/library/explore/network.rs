//! Bounded layered exploration of the private journal. Resolve each edge
//! only against the current book, including after restoring a saved view.
use super::*;
use std::collections::VecDeque;

const LIMIT: usize = 64;
pub(super) struct Network<'a> {
    pub(super) nodes: Vec<&'a Material>,
    pub(super) positions: Vec<Position>,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) truncated: bool,
}

// For prerequisites, a shortcut from A to C must not put C next to B
// if A also depends on B and B on C. Fall back to discovery depths for
// a damaged legacy graph containing a cycle.
fn ranks(out: &[Vec<usize>], levels: &mut [usize]) {
    let mut incoming = vec![0usize; levels.len()];
    for &to in out.iter().flatten() {
        incoming[to] += 1;
    }
    let mut queue: VecDeque<_> = incoming
        .iter()
        .enumerate()
        .filter_map(|(i, n)| (*n == 0).then_some(i))
        .collect();
    let mut next = vec![0; levels.len()];
    while let Some(i) = queue.pop_front() {
        for &to in &out[i] {
            next[to] = next[to].max(next[i] + 1);
            incoming[to] -= 1;
            if incoming[to] == 0 {
                queue.push_back(to);
            }
        }
    }
    if incoming.iter().all(|n| *n == 0) {
        levels.copy_from_slice(&next);
    }
}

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

impl<'a> Network<'a> {
    pub(super) fn build(
        view: GraphView,
        links: &Links<'a>,
        center: &'a Material,
        first: &[&'a Material],
    ) -> Self {
        let adjacency = links.adjacency(view);
        let mut nodes = vec![center];
        let mut seen = BTreeMap::from([(center.id, 0usize)]);
        let mut levels = vec![0];
        let mut truncated = false;
        let mut cursor = 0;
        'walk: while cursor < nodes.len() {
            let depth = levels[cursor];
            if depth >= view.depth() {
                break;
            }
            let mut next = if cursor == 0 {
                first.to_vec()
            } else {
                adjacency
                    .get(&nodes[cursor].id)
                    .cloned()
                    .unwrap_or_default()
            };
            next.sort_by_cached_key(|v| (v.title.to_lowercase(), v.id));
            for v in next {
                if seen.contains_key(&v.id) {
                    continue;
                }
                if nodes.len() == LIMIT {
                    truncated = true;
                    break 'walk;
                }
                seen.insert(v.id, nodes.len());
                nodes.push(v);
                levels.push(depth + 1);
            }
            cursor += 1;
        }
        if view.dependencies() {
            let out = nodes
                .iter()
                .map(|item| {
                    adjacency
                        .get(&item.id)
                        .into_iter()
                        .flatten()
                        .filter_map(|x| seen.get(&x.id).copied())
                        .collect()
                })
                .collect::<Vec<_>>();
            ranks(&out, &mut levels);
        }
        let cols = 1 + levels.iter().copied().max().unwrap_or_default();
        let mut totals = vec![0; cols];
        for &level in &levels {
            totals[level] += 1;
        }
        let zoom = view.scale();
        let width = (cols as f32 * 246. * zoom + 32.).max(680.);
        let height =
            (totals.iter().max().copied().unwrap_or_default() as f32 * 108. + 166.).max(560.);
        let mut rows = vec![0; cols];
        let positions = levels
            .into_iter()
            .enumerate()
            .map(|(index, level)| {
                let row = rows[level];
                rows[level] += 1;
                Position {
                    x: (level as f32 + 0.5) / cols as f32,
                    y: (92. + (row as f32 + 0.5) * 108.) / height,
                    width: 194. * zoom / width,
                    height: if index == 0 { 100. } else { 80. },
                }
            })
            .collect();
        Self {
            nodes,
            positions,
            width,
            height,
            truncated,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let network = Network::build(state.graph, &links, &nodes[0], &[&nodes[1], &nodes[2]]);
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
        let dependents = Network::build(state.graph, &links, &nodes[4], &incoming);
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
        let mut levels = [0, 1, 2];
        ranks(&[vec![1], vec![2], vec![0]], &mut levels);
        assert_eq!(levels, [0, 1, 2]);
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
        let network = Network::build(state.graph, &Links::new(&nodes), &nodes[0], &[&nodes[1]]);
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
