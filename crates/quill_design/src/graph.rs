//! Authorised, index-only Knowledge graph layout and route search.
mod cards;
pub use cards::*;
mod projection;
pub use projection::*;
mod history;
pub use history::*;
mod controls;
pub use controls::*;
mod drawing;
pub use drawing::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// Local geometry, independent of record keys. Edges address only visible cards.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scene {
    /// Visible positions in control order, hub first.
    pub positions: Vec<Position>,
    /// Directed source and destination indices.
    pub edges: Vec<(usize, usize)>,
    /// Route longer links around columns.
    pub layered: bool,
    /// Use the narrow title-only rendering.
    pub compact: bool,
    /// Minimum logical width.
    pub width: f32,
    /// Minimum logical height.
    pub height: f32,
}
/// The canvas and the interactive controls share the same geometry. The
/// fractional widths leave room for every card at the minimum stage size.
#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct Position {
    /// Centre as a fraction of canvas width.
    pub x: f32,
    /// Centre as a fraction of canvas height.
    pub y: f32,
    /// Fraction of canvas width.
    pub width: f32,
    /// Card height in logical pixels.
    pub height: f32,
}

/// Place a hub and up to eight direct neighbours.
pub fn graph_layout(count: usize) -> Vec<Position> {
    const RING: [(f32, f32); 8] = [
        (0.49, 0.16),
        (0.78, 0.30),
        (0.89, 0.50),
        (0.75, 0.69),
        (0.50, 0.84),
        (0.25, 0.72),
        (0.12, 0.54),
        (0.2, 0.34),
    ];
    let center = Position {
        x: 0.50,
        y: 0.49,
        width: 0.22,
        height: 102.,
    };
    std::iter::once(center)
        .chain((0..count).map(|index| {
            let (x, y) = RING[(index * 8 / count + 1) % 8];
            Position {
                x,
                y,
                width: 0.19,
                height: 72.,
            }
        }))
        .collect()
}

/// Apply the compact projection to a one or two-hop layout.
pub fn project(layout: &mut [Position], expanded: bool) {
    let total = layout.len().saturating_sub(1);
    for (i, p) in layout.iter_mut().enumerate() {
        if expanded {
            if i == 0 {
                *p = Position {
                    x: 0.5,
                    y: 0.5,
                    width: 0.20,
                    height: 50.,
                };
            } else if p.x < 0.2 || p.x > 0.8 {
                // Distinct levels aligned to the three indirect cards on each arm.
                let n = if p.y < 0.5 {
                    ((p.y - 0.17) / 0.125).round()
                } else {
                    3. + ((p.y - 0.58) / 0.125).round()
                };
                p.y = 0.1 + 0.16 * n;
                p.height = 28.;
            } else {
                p.y = if p.y < 0.5 { 0.26 } else { 0.74 };
                p.height = 44.;
            }
        } else if i == 0 {
            *p = Position {
                x: 0.5,
                y: 0.5,
                width: 0.28,
                height: 62.,
            };
        } else {
            const RING: [(f32, f32); 8] = [
                (0.5, 0.16),
                (0.83, 0.16),
                (0.83, 0.5),
                (0.83, 0.84),
                (0.5, 0.84),
                (0.17, 0.84),
                (0.17, 0.5),
                (0.17, 0.16),
            ];
            let (x, y) = RING[((i - 1) * 8 / total + 1) % 8];
            *p = Position {
                x,
                y,
                width: 0.265,
                height: 54.,
            };
        }
    }
}

/// Place a bounded set of reachable nodes in columns by hop distance.
pub fn layers(levels: Vec<usize>, zoom: f32) -> (Vec<Position>, f32, f32) {
    let cols = 1 + levels.iter().copied().max().unwrap_or_default();
    let mut totals = vec![0; cols];
    for &level in &levels {
        totals[level] += 1;
    }

    let width = (cols as f32 * 246. * zoom + 32.).max(680.);
    let height = (totals.iter().max().copied().unwrap_or_default() as f32 * 108. + 166.).max(560.);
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
    (positions, width, height)
}

/// Find minimum-hop routes over explicit links of the authorised graph only.
pub fn trace<Id: Ord + Copy, I: IntoIterator<Item = Id>>(
    root: Id,
    adjacency: impl Fn(Id) -> I,
) -> BTreeMap<Id, (usize, Id)> {
    const MAX_STEPS: usize = 8;
    let mut paths = BTreeMap::new();
    let mut queue = VecDeque::from([(root, 0)]);
    while let Some((from, depth)) = queue.pop_front() {
        if depth >= MAX_STEPS {
            continue;
        }
        for next in adjacency(from) {
            if next != root
                && let std::collections::btree_map::Entry::Vacant(slot) = paths.entry(next)
            {
                slot.insert((depth + 1, from));
                queue.push_back((next, depth + 1));
            }
        }
    }
    paths
}

/// Lay out at most four direct branches and three additional nodes per branch.
pub fn two_hops<T: Copy, K: Ord>(
    center: T,
    ring: &[T],
    id: impl Fn(T) -> K + Copy,
    neighbours: impl Fn(T) -> Vec<T>,
) -> (Vec<T>, Vec<Position>) {
    let ring = &ring[..ring.len().min(4)];
    let mut visible = std::iter::once(center)
        .chain(ring.iter().copied())
        .collect::<Vec<_>>();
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
    let mut seen: std::collections::BTreeSet<_> = visible.iter().copied().map(id).collect();
    for (i, item) in ring.iter().enumerate() {
        let candidates = neighbours(*item);
        for (n, next) in candidates
            .into_iter()
            .filter(|m| seen.insert(id(*m)))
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_hops_keeps_shared_targets_unique() {
        let (nodes, positions) = two_hops(0, &[1, 2], |i| i, |i| vec![0, 1, i, 3, 4, 5, 6]);
        assert_eq!(nodes, [0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(positions.len(), nodes.len());
    }
    #[test]
    fn paths_ignore_cycles_and_stop_after_eight_steps() {
        let map = trace(0usize, |i| [0, i + 1]);
        assert_eq!(map.get(&8), Some(&(8, 7)));
        assert_eq!(map.len(), 8);
    }
}
