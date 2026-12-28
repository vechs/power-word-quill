//! A reusable one-hop view over any set of linked objects.
//! Callers supply the node bodies, labels, glyphs and interaction handlers.

use gpui::{Div, IntoElement, PathBuilder, Styled, div, point, prelude::*, px, relative, rgb};
use quill_design::Palette;

const CARD_HEIGHT: f32 = 68.;
const CARD_WIDTH: f32 = 0.28;

fn position(n: usize, count: usize) -> (f32, f32) {
    let col = n % 2;
    let rows = (count + 1 - col) / 2;
    (
        if col == 0 { 0.17 } else { 0.83 },
        (n / 2 + 1) as f32 / (rows + 1) as f32,
    )
}

/// Draw a focus card with connected cards in alternating columns. Children
/// should fill their bounds. Place inside a scrollable surface for narrow
/// windows and high-degree nodes. The graph owns no data or interaction state.
pub fn neighbourhood<E: IntoElement>(
    palette: Palette,
    center: E,
    links: impl ExactSizeIterator<Item = E>,
) -> Div {
    let count = links.len();
    let height = 360_f32.max(104. * count.div_ceil(2) as f32);
    let surface = gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let w = f32::from(bounds.size.width);
            let h = f32::from(bounds.size.height);
            let at = |x, y| bounds.origin + point(px(x), px(y));
            let mut dots = PathBuilder::stroke(px(1.4)).dash_array(&[px(1.4), px(20.)]);
            for y in (10..h as usize).step_by(21) {
                dots.move_to(at(0., y as f32));
                dots.line_to(at(w, y as f32));
            }
            if let Ok(path) = dots.build() {
                window.paint_path(path, rgb(palette.border));
            }
            let mut lines = PathBuilder::stroke(px(1.6));
            for n in 0..count {
                let (x, y) = position(n, count);
                lines.move_to(at(w * 0.5, h * 0.5));
                lines.line_to(at(w * x, h * y));
            }
            if count > 0
                && let Ok(path) = lines.build()
            {
                window.paint_path(path, rgb(palette.muted));
            }
        },
    )
    .absolute()
    .size_full();
    let place = |(x, y): (f32, f32), node: E| {
        div()
            .absolute()
            .left(relative(x - CARD_WIDTH / 2.))
            .top(relative(y))
            .mt(px(-CARD_HEIGHT / 2.))
            .w(relative(CARD_WIDTH))
            .h(px(CARD_HEIGHT))
            .child(node)
    };
    div()
        .relative()
        .min_w(px(quill_design::metrics::GRAPH_MIN_WIDTH))
        .w_full()
        .h(px(height))
        .min_h_full()
        .child(surface)
        .child(place((0.5, 0.5), center))
        .children(
            links
                .enumerate()
                .map(|(i, node)| place(position(i, count), node)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_columns_do_not_overlap() {
        for count in 1..100_usize {
            let height = 360_f32.max(104. * count.div_ceil(2) as f32);
            for i in 0..count {
                let (x, y) = position(i, count);
                assert!((x - 0.5).abs() > CARD_WIDTH);
                assert!((0.5 - (y - 0.5).abs()) * height >= CARD_HEIGHT / 2.);
                if i >= 2 {
                    assert!((y - position(i - 2, count).1) * height >= CARD_HEIGHT);
                }
            }
        }
    }
}
