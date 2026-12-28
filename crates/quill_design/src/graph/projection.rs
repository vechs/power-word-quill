//! The graph host resolves permissions and identities before projection.
//! The presentation layer owns traversal order, bounds and visible arrows.
use crate::knowledge::Direction;
use std::collections::{BTreeMap, VecDeque};

/// Maximum cards, including the hub, in a layered diagram.
pub const MAX_CARDS: usize = 64;

/// Return whether a known, permitted edge belongs in the current diagram.
/// Directional radial views show movement across hops, never across siblings.
pub fn show_edge(direction: Direction, layered: bool, from: u8, to: u8) -> bool {
    layered
        || match direction {
            Direction::Both => true,
            Direction::Incoming => from > to,
            Direction::Outgoing => from < to,
        }
}

/// Minimum stage dimensions in logical pixels for radial views.
pub const fn radial_size(expanded: bool, compact: bool) -> (f32, f32) {
    if compact {
        (450., 214.)
    } else if expanded {
        (935., 770.)
    } else {
        (740., 460.)
    }
}

/// Host-independent scroll distance from the start to centre a card.
pub fn center_offset(fraction: f32, extent: f32, viewport: f32) -> f32 {
    ((extent + viewport) * fraction - viewport / 2.).clamp(0., extent.max(0.))
}

/// Visible entries and their automatic layered layout, in control order.
#[derive(Debug)]
pub struct LayerPlan<T> {
    /// Centre followed by reachable entries on this page.
    pub nodes: Vec<T>,
    /// One rectangle per visible entry.
    pub positions: Vec<super::Position>,
    /// Minimum stage width in logical pixels.
    pub width: f32,
    /// Minimum stage height in logical pixels.
    pub height: f32,
    /// At least one reachable entry did not fit the card budget.
    pub truncated: bool,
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

/// Traverse explicit links in stable display order. The first hop uses the
/// active page, then each following level uses the authorised adjacency list.
/// Dependencies can opt into prerequisite ranking after discovery.
pub fn layered_plan<T: Copy, Id: Ord>(
    root: T,
    first: &[T],
    view: super::GraphView,
    key: impl Fn(T) -> Id,
    title: impl Fn(T) -> String,
    adjacent: impl Fn(T) -> Vec<T>,
) -> LayerPlan<T> {
    let mut nodes = vec![root];
    let mut seen = BTreeMap::from([(key(root), 0)]);
    let mut levels = vec![0];
    let mut truncated = false;
    let mut cursor = 0;
    'walk: while cursor < nodes.len() && levels[cursor] < view.depth() {
        let mut next = if cursor == 0 {
            first.to_vec()
        } else {
            adjacent(nodes[cursor])
        };
        next.sort_by_cached_key(|&item| (title(item), key(item)));
        for item in next {
            if let std::collections::btree_map::Entry::Vacant(slot) = seen.entry(key(item)) {
                if nodes.len() == MAX_CARDS {
                    truncated = true;
                    break 'walk;
                }
                slot.insert(nodes.len());
                nodes.push(item);
                levels.push(levels[cursor] + 1);
            }
        }
        cursor += 1;
    }
    if view.dependencies() {
        let out = nodes
            .iter()
            .map(|&node| {
                adjacent(node)
                    .into_iter()
                    .filter_map(|next| seen.get(&key(next)).copied())
                    .collect()
            })
            .collect::<Vec<_>>();
        ranks(&out, &mut levels);
    }
    let (positions, width, height) = super::layers(levels, view.scale());
    LayerPlan {
        nodes,
        positions,
        width,
        height,
        truncated,
    }
}

/// Graph shortcuts are scoped to the focused viewport. Hosts retain native
/// scrolling and pointer capture, and map these deltas to their coordinate system.
#[derive(Debug, PartialEq)]
pub enum ViewportAction {
    /// Bring the current hub into view without changing the selection.
    Center,
    /// Scroll by a logical pixel offset.
    Pan(f32, f32),
}

impl ViewportAction {
    /// Accept GPUI names and DOM KeyboardEvent.key for unmodified keystrokes.
    pub fn key(key: &str) -> Option<Self> {
        const STEP: f32 = 64.;
        Some(match key {
            "home" | "Home" => Self::Center,
            "left" | "ArrowLeft" => Self::Pan(-STEP, 0.),
            "right" | "ArrowRight" => Self::Pan(STEP, 0.),
            "up" | "ArrowUp" => Self::Pan(0., -STEP),
            "down" | "ArrowDown" => Self::Pan(0., STEP),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layered_layout_is_stable_across_host_orders_and_cycles() {
        let plan = |first: &[usize]| {
            layered_plan(
                0,
                first,
                super::super::GraphView {
                    layers: 4,
                    ..Default::default()
                },
                |n| n,
                |n| ["Centre", "Entry", "Entry", "Beyond"][n].into(),
                |_| vec![3, 0, 3],
            )
        };
        let a = plan(&[2, 1, 1]);
        let b = plan(&[1, 2]);
        assert_eq!(a.nodes, [0, 1, 2, 3]);
        assert_eq!(a.nodes, b.nodes);
        assert_eq!(a.positions, b.positions);
        let mut levels = [0, 1, 2];
        ranks(&[vec![1], vec![2], vec![0]], &mut levels);
        assert_eq!(levels, [0, 1, 2]);
    }

    #[test]
    fn directional_radial_arrows_use_depth_instead_of_display_order() {
        for dir in [Direction::Incoming, Direction::Outgoing] {
            assert!(!show_edge(dir, false, 1, 1));
            assert!(show_edge(dir, true, 1, 1));
        }
        assert!(show_edge(Direction::Incoming, false, 2, 1));
        assert!(show_edge(Direction::Outgoing, false, 0, 1));
    }

    #[test]
    fn keyboard_bindings_are_equal_on_gpui_and_the_web() {
        for (native, dom) in [
            ("left", "ArrowLeft"),
            ("right", "ArrowRight"),
            ("up", "ArrowUp"),
            ("down", "ArrowDown"),
            ("home", "Home"),
        ] {
            assert!(ViewportAction::key(native).is_some());
            assert_eq!(ViewportAction::key(native), ViewportAction::key(dom));
        }
        assert_eq!(ViewportAction::key("Enter"), None);
    }
}
