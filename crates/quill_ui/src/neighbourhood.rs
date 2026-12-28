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
use quill_design::graph::Position;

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
        let ui_px = |v: f32| px(v * self.scale);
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
            .rounded_lg()
            .border_1()
            .when(compact, |node| node.px_1().py_0().overflow_hidden())
            .when(!compact, |node| node.px_4())
            .border_color(rgb(self.palette.border).blend(rgb(self.palette.muted).alpha(0.22)))
            .when(center, |node| {
                node.border_color(rgb(self.palette.accent))
                    .text_color(rgb(self.palette.accent))
                    .bg(rgb(self.palette.panel).blend(rgb(self.palette.accent).alpha(0.14)))
            })
            .when(compact, |node| {
                let two_lines = px(pos.height) >= ui_px(42.);
                node.child(
                    div()
                        .text_size(ui_px(if center { 16. } else { 14. }))
                        .line_height(ui_px(18.))
                        .font_weight(if center {
                            gpui::FontWeight::BOLD
                        } else {
                            gpui::FontWeight::MEDIUM
                        })
                        .text_center()
                        .when(two_lines, |v| v.line_clamp(2))
                        .when(!two_lines, |v| v.truncate())
                        .child(title.clone()),
                )
            })
            .when(!compact, |node| {
                node.child(badge).child(
                    self.heading_style()
                        .text_size(ui_px(if center { 22. } else { 17. }))
                        .line_height(ui_px(if center { 25. } else { 21. }))
                        .when(center, |title| title.line_clamp(2))
                        .when(!center, |title| title.truncate())
                        .child(title),
                )
            })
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
    let edges: Vec<_> = indices
        .iter()
        .filter_map(|&(from, to)| {
            Some((
                *positions.get(from)?,
                *positions.get(to)?,
                from == 0,
                to == 0,
            ))
        })
        .collect();
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            on_paint(window);
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut dots = PathBuilder::stroke(px(1.3)).dash_array(&[px(1.3), px(19.7)]);
            for y in (10..height as usize).step_by(21) {
                dots.move_to(at(10., y as f32));
                dots.line_to(at(width, y as f32));
            }
            if let Ok(path) = dots.build() {
                window.paint_path(path, rgb(p.muted).alpha(0.26));
            }
            for (a, b, outbound, inbound) in edges {
                let dx = (b.x - a.x) * width;
                let dy = (b.y - a.y) * height;
                let length = dx.hypot(dy);
                if length < 1. {
                    continue;
                }
                let (ux, uy) = (dx / length, dy / length);
                // Intersect the centre-to-centre ray with each card's edge.
                let inset = |p: Position| {
                    0.5 / (ux.abs() / (p.width * width)).max(uy.abs() / p.height) + 2.
                };
                let (x, y) = (b.x * width - ux * inset(b), b.y * height - uy * inset(b));
                let mut line = if outbound {
                    PathBuilder::stroke(px(1.8))
                } else {
                    PathBuilder::stroke(px(1.3)).dash_array(&[px(5.), px(5.)])
                };
                let (x, y, ux, uy) = if layered && a.x != b.x {
                    let sign = dx.signum();
                    let x0 = (a.x + sign * a.width * 0.5) * width;
                    let x = (b.x - sign * b.width * 0.5) * width - sign * 2.;
                    let y = b.y * height;
                    line.move_to(at(x0, a.y * height));
                    if dx.abs() > a.width * width * 2. {
                        let bridge = 82. + (a.x * 12.).round();
                        line.line_to(at(x0 + sign * 16., a.y * height));
                        line.line_to(at(x0 + sign * 16., bridge));
                        line.line_to(at(x - sign * 18., bridge));
                        line.line_to(at(x - sign * 18., y));
                    } else {
                        line.line_to(at(x0 + sign * 10., a.y * height));
                        line.line_to(at(x - sign * 12., y));
                    }
                    (x, y, sign, 0.)
                } else {
                    line.move_to(at(
                        a.x * width + ux * inset(a),
                        a.y * height + uy * inset(a),
                    ));
                    (x, y, ux, uy)
                };
                line.line_to(at(x, y));
                if let Ok(path) = line.build() {
                    let tint = if outbound {
                        rgb(p.accent).alpha(0.85)
                    } else if inbound {
                        rgb(p.accent).alpha(0.60)
                    } else {
                        rgb(p.muted).alpha(0.42)
                    };
                    window.paint_path(path, tint);
                }
                let mut arrow = PathBuilder::fill();
                arrow.move_to(at(x, y));
                arrow.line_to(at(x - ux * 11. + uy * 5., y - uy * 11. - ux * 5.));
                arrow.line_to(at(x - ux * 11. - uy * 5., y - uy * 11. + ux * 5.));
                arrow.close();
                if let Ok(path) = arrow.build() {
                    window.paint_path(path, rgb(p.accent).alpha(0.88));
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
