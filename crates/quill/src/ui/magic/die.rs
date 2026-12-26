use super::*;
use gpui::{PathBuilder, Rgba, point};
use std::f32::consts::TAU;

// A unit icosahedron viewed square-on to face 0. The other six vertices
// and ten triangles are antipodal, so the centre face lands upright.
const VERTICES: [[f32; 3]; 6] = [
    [0., -0.607062, 0.794654],
    [0.525731, 0.303531, 0.794654],
    [-0.525731, 0.303531, 0.794654],
    [0., 0.982247, 0.187592],
    [-0.850651, -0.491123, 0.187592],
    [0.850651, -0.491123, 0.187592],
];
const FACES: [[usize; 3]; 10] = [
    [0, 1, 2],
    [1, 2, 3],
    [2, 0, 4],
    [0, 1, 5],
    [0, 4, 9],
    [0, 5, 9],
    [1, 3, 10],
    [1, 5, 10],
    [2, 3, 11],
    [2, 4, 11],
];

fn project(turn: f32) -> [[f32; 3]; 12] {
    let (s, c) = (turn * TAU).sin_cos();
    let (sy, cy) = (turn * TAU * 1.6).sin_cos();
    std::array::from_fn(|i| {
        let [x, y, z] = VERTICES[i % 6];
        let sign = if i < 6 { 1. } else { -1. };
        let height = c * y - s * z;
        let depth = s * y + c * z;
        [
            sign * (cy * x + sy * depth),
            sign * height,
            sign * (cy * depth - sy * x),
        ]
    })
}

#[derive(Clone, Copy)]
pub(in crate::ui) struct Colours {
    body: Rgba,
    pub(in crate::ui) label: Rgba,
    edge: Rgba,
}

impl Colours {
    pub(in crate::ui) fn new(style: Option<DieStyle>, body: Rgba, label: Rgba) -> Self {
        let Some(style) = style else {
            return Self {
                body,
                label,
                edge: rgb(0x160a27).alpha(0.7),
            };
        };
        let body = rgb(style.body);
        let label = style.label.map_or_else(
            || vision::on_fill(body),
            |ink| rgb(vision::readable(ink, style.body)),
        );
        let edge = style
            .edge
            .map_or_else(|| vision::on_fill(body).alpha(0.55), rgb);
        Self { body, label, edge }
    }
}

pub(in crate::ui) fn paint(
    w: &mut Window,
    center: Point<Pixels>,
    radius: f32,
    turn: f32,
    colours: Colours,
) {
    let vertices = project(turn);
    let mut edges = PathBuilder::stroke(px(0.8));
    for indices in FACES {
        // For a regular solid the centroid is parallel to the face normal.
        // Pick the visible triangle of each opposite pair.
        let depth = indices.iter().map(|i| vertices[*i][2]).sum::<f32>();
        if depth.abs() < 0.001 {
            continue;
        }
        let mut fill = PathBuilder::fill();
        for (n, i) in indices.into_iter().enumerate() {
            let [x, y, _] = vertices[if depth > 0. { i } else { (i + 6) % 12 }];
            let p = center + point(px(x * radius), px(y * radius));
            if n == 0 {
                fill.move_to(p);
                edges.move_to(p);
            } else {
                fill.line_to(p);
                edges.line_to(p);
            }
        }
        fill.close();
        edges.close();
        if let Ok(path) = fill.build() {
            let shade = (0.74 - 0.31 * depth.abs()).max(0.);
            w.paint_path(path, colours.body.blend(rgb(0x180d31).alpha(shade)));
        }
    }
    if let Ok(path) = edges.build() {
        w.paint_path(path, colours.edge);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn player_ink_respects_contrast_and_preserves_the_surface_and_edges() {
        let style = DieStyle {
            body: 0x222244,
            label: Some(0xffcc88),
            edge: Some(0x8888aa),
        };
        let render = |label| Colours::new(Some(DieStyle { label, ..style }), rgb(0), rgb(0));
        let colours = render(style.label);
        assert_eq!(vision::raw(colours.body), style.body);
        assert_eq!(vision::raw(colours.label), 0xffcc88);
        assert_eq!(vision::raw(colours.edge), 0x8888aa);
        for label in [None, Some(style.body), Some(0)] {
            assert!(palette::contrast(vision::raw(render(label).label), style.body) >= 4.5);
        }
    }

    #[test]
    fn all_twenty_faces_are_equilateral_during_the_tumble() {
        for rotation in [0., 0.12, 0.38, 1.] {
            let points = project(rotation);
            let mut edges = BTreeSet::new();
            for [a, b, c] in FACES {
                for (i, j) in [(a, b), (b, c), (c, a)] {
                    let distance = (0..3)
                        .map(|k| (points[i][k] - points[j][k]).powi(2))
                        .sum::<f32>()
                        .sqrt();
                    assert!((distance - 1.051462).abs() < 0.0001);
                    for offset in [0, 6] {
                        let (x, y) = ((i + offset) % 12, (j + offset) % 12);
                        edges.insert((x.min(y), x.max(y)));
                    }
                }
            }
            assert_eq!(edges.len(), 30);
        }
    }
}
