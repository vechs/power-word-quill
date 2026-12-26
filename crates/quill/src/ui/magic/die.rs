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

pub(in crate::ui) fn paint(
    w: &mut Window,
    center: Point<Pixels>,
    radius: f32,
    turn: f32,
    color: Rgba,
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
            w.paint_path(path, color.blend(rgb(0x180d31).alpha(shade)));
        }
    }
    if let Ok(path) = edges.build() {
        w.paint_path(path, rgb(0x160a27).alpha(0.7));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
