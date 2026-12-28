//! Render SVG from the same bounded, index-only geometry as native Graph.
use quill_design::graph::{MAX_CARDS, Scene};

/// Return a pan delta, an empty vector for Home, or None for unrelated keys.
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn graph_key(key: &str) -> Option<Vec<f32>> {
    use quill_design::graph::ViewportAction;
    Some(match ViewportAction::key(key)? {
        ViewportAction::Center => vec![],
        ViewportAction::Pan(x, y) => vec![x, y],
    })
}

/// Centre the selected card using the same clamping as the desktop.
#[cfg(target_family = "wasm")]
#[wasm_bindgen::prelude::wasm_bindgen]
pub fn graph_offset(fraction: f32, extent: f32, viewport: f32) -> f32 {
    quill_design::graph::center_offset(fraction, extent, viewport)
}

fn scene(payload: &str) -> Option<Scene> {
    if payload.len() > 128 * 1024 {
        return None;
    }
    let graph: Scene = serde_json::from_str(payload).ok()?;
    let count = graph.positions.len();
    ((1..=MAX_CARDS).contains(&count)
        && graph.edges.len() <= count * count
        && graph.edges.iter().all(|&(a, b)| a < count && b < count)
        && (450.0..=4096.).contains(&graph.width)
        && (214.0..=7200.).contains(&graph.height)
        && graph.positions.iter().all(|p| {
            (0.0..=1.).contains(&p.x)
                && (0.0..=1.).contains(&p.y)
                && (0.01..=0.5).contains(&p.width)
                && (20.0..=128.).contains(&p.height)
        }))
    .then_some(graph)
}

/// Resolve the paths and card styles at the current logical viewport size.
/// Labels, actions and application identifiers never enter the path payload.
#[cfg_attr(target_family = "wasm", wasm_bindgen::prelude::wasm_bindgen)]
pub fn graph_projection(payload: &str, width: f32, height: f32) -> Option<String> {
    let graph = scene(payload)?;
    if !(graph.width..=16384.).contains(&width) || !(graph.height..=16384.).contains(&height) {
        return None;
    }
    let styles = (0..graph.positions.len())
        .map(|index| graph.card_style(index))
        .collect::<Vec<_>>();
    serde_json::to_string(&(graph.svg_paths(width, height), styles)).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn fixture() -> Value {
        json!({
            "positions": quill_design::graph::graph_layout(1),
            "edges": [[0, 1]], "layered": false, "compact": false,
            "width": 740, "height": 460
        })
    }

    #[test]
    fn projection_contains_only_paint_in_control_order() -> Result<(), serde_json::Error> {
        let mut data = fixture();
        data["label"] = json!("Unauthorised");
        let project = |w| {
            let payload = graph_projection(&data.to_string(), w, 500.).expect("valid graph");
            assert!(!payload.contains("Unauthorised"));
            serde_json::from_str::<Value>(&payload)
        };
        let a = project(800.)?;
        let b = project(1100.)?;
        let [paths, styles] = [&a[0], &a[1]];
        assert_eq!(paths[0]["kind"], "grid");
        assert_eq!(paths[1]["kind"], "outbound");
        assert_eq!(paths[2]["kind"], "arrow");
        assert_ne!(paths[2]["d"], b[0][2]["d"]);
        assert_eq!(styles, &b[1]);
        assert_eq!(styles[0]["lines"], 2);
        assert_eq!(styles[1]["lines"], 1);
        Ok(())
    }

    #[test]
    fn projection_rejects_invalid_sizes_and_stale_indices() {
        let data = fixture().to_string();
        for (width, height) in [
            (739., 460.),
            (740., 459.),
            (740., f32::INFINITY),
            (f32::NAN, 460.),
        ] {
            assert!(graph_projection(&data, width, height).is_none());
        }
        let mut stale = fixture();
        stale["edges"] = json!([[0, 2]]);
        assert!(scene(&stale.to_string()).is_none());
        stale["edges"] = json!([]);
        stale["positions"][1]["width"] = json!(-1);
        assert!(scene(&stale.to_string()).is_none());
        stale["positions"] = json!(vec![quill_design::graph::graph_layout(0)[0]; 65]);
        assert!(scene(&stale.to_string()).is_none());
    }
}
