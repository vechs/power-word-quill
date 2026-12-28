//! Small-screen projection for radial diagrams. Keep the user's full-sized
//! arrangement intact and share the projected rectangles with edge drawing.
use super::*;
#[cfg(test)]
const HEIGHT: f32 = quill_design::graph::radial_size(false, true).1;

pub(super) fn small(view: GraphView, measured: gpui::Size<gpui::Pixels>, fallback: f32) -> bool {
    let (width, height) = quill_design::graph::radial_size(view.expanded, false);
    if measured.width <= px(0.) || measured.height <= px(0.) {
        return px(fallback - 308.) < ui_px(width);
    }
    measured.width < ui_px(width) || measured.height < ui_px(height)
}

pub(super) use quill_design::graph::project;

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
        let view = GraphView {
            expanded: true,
            ..GraphView::default()
        };
        let links = Links::new(&items);
        let (_, mut layout) =
            view.layout(&links, &items[0], &items[1..5].iter().collect::<Vec<_>>());
        assert_eq!(layout.len(), 17);
        project(&mut layout, true);
        verify(&layout);
    }
}
