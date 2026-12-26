//! Small-screen projection for radial diagrams. Keep the user's full-sized
//! arrangement intact and share the projected rectangles with edge drawing.
use super::*;
pub(super) const HEIGHT: f32 = 214.;

pub(super) fn small(view: GraphView, measured: gpui::Size<gpui::Pixels>, fallback: f32) -> bool {
    let width = if view.expanded { 935. } else { 740. };
    let height = if view.expanded { 770. } else { 460. };
    if measured.width <= px(0.) || measured.height <= px(0.) {
        return px(fallback - 308.) < ui_px(width);
    }
    measured.width < ui_px(width) || measured.height < ui_px(height)
}

pub(super) fn project(layout: &mut [Position], expanded: bool) {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn verify(layout: &[Position]) {
        for (i, p) in layout.iter().enumerate() {
            assert!(p.x - p.width * 0.5 > 0. && p.x + p.width * 0.5 < 1.);
            assert!(p.y * HEIGHT > p.height * 0.5 && (1. - p.y) * HEIGHT > p.height * 0.5);
            for other in layout.iter().skip(i + 1) {
                assert!(
                    (p.x - other.x).abs() > (p.width + other.width) * 0.5
                        || (p.y - other.y).abs() * HEIGHT > (p.height + other.height) * 0.5
                );
            }
        }
    }

    #[test]
    fn all_ring_sizes_and_dense_two_hops_clear_edges_at_minimum_height() {
        for count in 0..=8 {
            let mut layout = graph_layout(count);
            project(&mut layout, false);
            verify(&layout);
        }
        let mut items = (0..17)
            .map(|n| Material::new(Kind::Knowledge, n.to_string(), "Clue".into()))
            .collect::<Vec<_>>();
        items[0].links = items[1..=4].iter().map(|m| m.id).collect();
        for i in 0..4 {
            items[i + 1].links = items[5 + i * 3..8 + i * 3].iter().map(|m| m.id).collect();
        }
        let mut view = GraphView::default();
        view.expanded = true;
        let links = Links::new(&items);
        let (_, mut layout) =
            view.layout(&links, &items[0], &items[1..5].iter().collect::<Vec<_>>());
        assert_eq!(layout.len(), 17);
        project(&mut layout, true);
        verify(&layout);
    }
}
