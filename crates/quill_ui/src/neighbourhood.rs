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

use super::Controls;
use gpui::{Stateful, Window};
use quill_design::graph::{self, CardStyle, Ink, Pen, Position};

impl Controls {
    /// Desktop, full WASM and lazy WASM nodes have the same position and frame.
    /// Hosts supply the badge, activation binding and optional arrangement tools.
    pub fn graph_node(
        self,
        index: usize,
        pos: Position,
        compact: bool,
        title: String,
        badge: Div,
    ) -> Stateful<Div> {
        let center = index == 0;
        let style = CardStyle::new(index, compact, pos.height, self.scale);
        let heading = if compact {
            div()
                .font_weight(if center {
                    gpui::FontWeight::BOLD
                } else {
                    gpui::FontWeight::MEDIUM
                })
                .text_center()
        } else {
            self.heading_style()
        }
        .text_size(px(style.title_size))
        .line_height(px(style.line_height))
        .when(style.lines > 1, |v| v.line_clamp(usize::from(style.lines)))
        .when(style.lines == 1, |v| v.truncate())
        .child(title);
        self.control(("graph-node", index))
            .absolute()
            .left(gpui::relative(pos.x - pos.width * 0.5))
            .top(gpui::relative(pos.y))
            .w(gpui::relative(pos.width))
            .mt(px(-pos.height * 0.5))
            .h(px(pos.height))
            .flex()
            .flex_col()
            .justify_center()
            .gap_1()
            .rounded(gpui::rems(style.radius / 16.))
            .border_1()
            .px(gpui::rems(style.padding / 16.))
            .when(compact, |node| node.py_0().overflow_hidden())
            .border_color(
                rgb(self.palette.border).blend(rgb(self.palette.muted).alpha(style.border_blend)),
            )
            .when(center, |node| {
                node.border_color(rgb(self.palette.accent))
                    .text_color(rgb(self.palette.accent))
                    .bg(rgb(self.palette.panel)
                        .blend(rgb(self.palette.accent).alpha(style.accent_blend)))
            })
            .when(!compact, |node| node.child(badge))
            .child(heading)
    }
}

/// Paint directed edges, connectors and the shared background grid.
pub fn canvas<F: FnOnce(&mut Window) + 'static>(
    p: Palette,
    positions: &[Position],
    indices: &[(usize, usize)],
    layered: bool,
    on_paint: F,
) -> impl IntoElement + use<F> {
    let positions = positions.to_vec();
    let edges = indices.to_vec();
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            on_paint(window);
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let stroke = |pen: Pen| {
                let path = PathBuilder::stroke(px(pen.width));
                match pen.dasharray {
                    Some(dashes) => path.dash_array(&dashes.map(px)),
                    None => path,
                }
            };
            let color = |pen: Pen| {
                let tint = match pen.kind {
                    Ink::Related | Ink::Grid => p.muted,
                    _ => p.accent,
                };
                rgb(tint).alpha(pen.opacity)
            };
            let (grid, rows) = graph::grid(width, height);
            let mut dots = stroke(grid);
            for [(x0, y0), (x1, y1)] in rows {
                dots.move_to(at(x0, y0));
                dots.line_to(at(x1, y1));
            }
            if let Ok(path) = dots.build() {
                window.paint_path(path, color(grid));
            }
            for edge in graph::connectors(&positions, &edges, layered, width, height) {
                let mut line = stroke(edge.stroke);
                let [(x, y), rest @ ..] = edge.line.as_slice() else {
                    continue;
                };
                line.move_to(at(*x, *y));
                for &(x, y) in rest {
                    line.line_to(at(x, y));
                }
                if let Ok(path) = line.build() {
                    window.paint_path(path, color(edge.stroke));
                }
                let mut arrow = PathBuilder::fill();
                let [(x, y), (xa, ya), (xb, yb)] = edge.arrow;
                arrow.move_to(at(x, y));
                arrow.line_to(at(xa, ya));
                arrow.line_to(at(xb, yb));
                arrow.close();
                if let Ok(path) = arrow.build() {
                    window.paint_path(path, color(edge.fill));
                }
            }
        },
    )
    .absolute()
    .size_full()
}

impl Controls {
    /// Draw a projected neighbourhood from safe display values. Both WASM hosts
    /// use the desktop node and canvas with host-specific input bindings.
    pub fn graph_scene<'a>(
        self,
        scene: &quill_design::graph::Scene,
        cards: impl Iterator<Item = (u32, &'a str, &'a str, &'a str)>,
        activate: impl Fn(u32) + Copy + 'static,
    ) -> Div {
        let p = self.palette;
        div()
            .relative()
            .size_full()
            .min_w(px(scene.width))
            .min_h(px(scene.height))
            .child(canvas(
                p,
                &scene.positions,
                &scene.edges,
                scene.layered,
                |_| {},
            ))
            .children(cards.zip(&scene.positions).enumerate().map(
                |(i, ((id, title, category, origin), &pos))| {
                    let index = quill_design::journal::COLLECTIONS
                        .iter()
                        .position(|v| *v == category)
                        .unwrap_or(quill_design::journal::CATEGORIES.len());
                    let ink = quill_design::journal::collection_ink(index, p.panel, p.text);
                    let glyph = quill_design::knowledge::collection_glyph(category);
                    let badge = div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(rgb(ink))
                        .child(self.glyph(glyph.path(), 15., ink))
                        .child(div().min_w_0().truncate().child(origin.to_owned()));
                    self.graph_node(i, pos, scene.compact, title.to_owned(), badge)
                        .aria_label(format!("{title}, {category}"))
                        .tab_stop(false)
                        .on_click(move |_, _, _| activate(id))
                },
            ))
    }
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
