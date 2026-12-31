// Both desktop and portal tests drive their actual adapters through this
// sequence. A nonzero starting page makes accidental page resets visible.
fn check_graph_controls(mut dispatch: impl FnMut(GraphAction, usize) -> (GraphInspector, usize)) {
    use GraphAction::{Deeper, Fewer, Fit, Layers, Relationships, TwoHops, ZoomIn, ZoomOut};
    let mut apply = |action, first_page| {
        let (state, page) = dispatch(action, 2);
        assert_eq!(page, if first_page { 0 } else { 2 }, "{action:?}");
        state
    };

    assert!(apply(Fit, false).compact);
    assert!(!apply(Fit, false).compact);
    assert!(apply(Relationships, false).relationships);
    assert_eq!(Direction::from_edges(false, false), None);
    for (direction, symbol) in [
        (Direction::Incoming, "←"),
        (Direction::Outgoing, "→"),
        (Direction::Both, "↔"),
    ] {
        let state = apply(GraphAction::Direction(direction), true);
        assert_eq!(state.view.direction, direction);
        assert_eq!(state.view.direction.symbol(), symbol);
        assert_eq!(
            Direction::from_edges(direction.inbound(), direction.outbound()),
            Some(direction)
        );
    }
    for relation in Relation::ALL.into_iter().map(Some).chain([None]) {
        let state = apply(GraphAction::Relation(relation), true);
        assert_eq!(state.view.relation, relation);
        assert_eq!(state.bookmark(true).view.relation, relation);
        assert_eq!(state.untyped_bookmark().view.relation, None);
    }
    assert!(!apply(Relationships, false).relationships);
    assert_eq!(apply(TwoHops, true).view.limit(), 4);
    let state = apply(Layers, true);
    assert_eq!(state.view.limit(), 12);
    assert_eq!(state.depth_label("Layers"), "Layers · 4");
    assert!(!state.checked(TwoHops));
    assert!(!state.enabled(Fit));
    assert_eq!(state.untyped_bookmark(), state);
    let mut legacy = state;
    legacy.view.layers = 255;
    legacy.view.zoom = 127;
    legacy.view.expanded = true;
    let restored = legacy.untyped_bookmark();
    assert_eq!(restored.view.layers, 8);
    assert_eq!(restored.view.zoom, 3);
    assert!(!restored.view.expanded);
    for expected in ["115%", "130%", "145%", "145%"] {
        assert_eq!(apply(ZoomIn, false).view.zoom_label(), expected);
    }
    for expected in ["130%", "115%", "100%", "85%", "85%"] {
        assert_eq!(apply(ZoomOut, false).view.zoom_label(), expected);
    }
    for expected in [5, 6, 7, 8, 8] {
        assert_eq!(apply(Deeper, false).view.depth(), expected);
    }
    for expected in [7, 6, 5, 4, 3, 2, 1, 1] {
        assert_eq!(apply(Fewer, false).view.depth(), expected);
    }
    assert!(apply(TwoHops, true).checked(TwoHops));
    assert_eq!(apply(TwoHops, true).view.limit(), 8);
}

// The same sibling link must disappear in a directional ring and return
// in Layers. Input order differs from display order on purpose.
const TITLES: [&str; 4] = ["Harbour", "Tide", "Beacon", "Cliff"];
const TARGETS: [&[usize]; 4] = [&[1, 2], &[], &[1, 3], &[]];

fn check_graph_edges(titles: &[&str], edges: &[(usize, usize)], layered: bool) {
    assert_eq!(titles, ["Harbour", "Beacon", "Tide", "Cliff"]);
    if layered {
        assert_eq!(edges, [(0, 1), (0, 2), (1, 2), (1, 3)]);
    } else {
        assert_eq!(edges, [(0, 1), (0, 2), (1, 3)]);
    }
}
