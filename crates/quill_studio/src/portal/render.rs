//! Layout lives in GPUI. Server and tour share the same reading, navigation,
//! form and dialog components, including the desktop palette and graph.
use super::*;
use quill_design::{
    Palette, mix,
    transcript::{INKS, TABS, readable, tag_index, tint},
};
use std::rc::Rc;

// The server uses 1–10 for sticky notes and 0 for the theme quill.
// A card and its inline excerpt should always use the same tint.
fn sticky_colours(n: &Node, p: Palette) -> (u32, u32) {
    let ink = n
        .value
        .parse::<usize>()
        .ok()
        .and_then(|v| v.checked_sub(1))
        .and_then(|i| INKS.get(i))
        .copied()
        .unwrap_or(p.quill);
    let bg = mix(p.panel, ink, tint(ink, p.panel, p.text, false));
    (readable(ink, bg), bg)
}

trait Presentation {
    fn horizontal(&self) -> bool;
    fn inline_text(&self, p: Palette) -> Option<StyledText>;
    fn is_board(&self) -> bool;
}
impl Presentation for Node {
    fn horizontal(&self) -> bool {
        self.kind == "header"
            || matches!(self.key.as_str(), "account" | "account-menu")
            || self.class.split_ascii_whitespace().any(|class| {
                matches!(
                    class,
                    "actions"
                        | "row"
                        | "toolbar"
                        | "reaction-row"
                        | "pwq-player"
                        | "pwq-speed"
                        | "pwq-volume"
                        | "comment-actions"
                        | "note-toolbar"
                        | "note-tags"
                        | "event"
                        | "knowledge-event"
                        | "emoji-grid"
                )
            })
    }

    fn inline_text(&self, p: Palette) -> Option<StyledText> {
        if self.children.is_empty()
            || !matches!(
                self.kind.as_str(),
                "p" | "li" | "small" | "blockquote" | "span" | "h1" | "h2" | "h3"
            )
        {
            return None;
        }
        let mut line = String::new();
        let mut spans = Vec::new();
        for child in &self.children {
            if !child.children.is_empty() {
                return None;
            }
            let start = line.len();
            line.push_str(&child.text);
            let mut style = HighlightStyle::default();
            match child.kind.as_str() {
                "strong" | "b" => style.font_weight = Some(FontWeight::BOLD),
                "em" | "i" => style.font_style = Some(FontStyle::Italic),
                "mark" if child.has("sticky") => {
                    let (ink, bg) = sticky_colours(child, p);
                    style.color = Some(rgb(ink).into());
                    style.background_color = Some(rgb(bg).into());
                    style.font_weight = Some(FontWeight::MEDIUM);
                }
                "text" | "timestamp" | "span" => continue,
                "br" => {
                    line.push('\n');
                    continue;
                }
                _ => return None,
            }
            spans.push((start..line.len(), style));
        }
        Some(StyledText::new(line).with_highlights(spans))
    }

    fn is_board(&self) -> bool {
        self.has("lanes") || self.has("knowledge-lanes")
    }
}

impl Portal {
    fn graph(&self, node: &Node, window: &Window) -> Option<AnyElement> {
        let mut cards = node.children.iter().filter(|child| child.kind == "button");
        let hub = cards.find(|child| child.has("hub") || child.has("graph-hub"))?;
        let links = node
            .children
            .iter()
            .filter(|child| child.kind == "button" && child.id != hub.id)
            .map(|child| self.button(child, node))
            .collect::<Vec<_>>();
        // Below 900 px the server sidebar can leave less than 560 px for
        // the canvas. Keep every action in its original reading order.
        if window.viewport_size().width < px(900.) {
            return Some(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(self.button(hub, node))
                    .children(links)
                    .into_any_element(),
            );
        }
        let height = 360_f32.max(104. * links.len().div_ceil(2) as f32);
        Some(
            div()
                .id(("graph", node.id as usize))
                .min_w_0()
                .when(window.viewport_size().width >= px(1200.), |v| v.flex_1())
                .when(window.viewport_size().width < px(1200.), |v| {
                    v.w_full().flex_none()
                })
                .h(px(height))
                .overflow_x_scroll()
                .child(quill_ui::neighbourhood(
                    palette(self.theme),
                    self.button(hub, node),
                    links.into_iter(),
                ))
                .into_any_element(),
        )
    }

    fn group(&mut self, n: &Node, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = palette(self.theme);
        let compact = window.viewport_size().width < px(830.);
        let horizontal =
            n.horizontal() && !(compact && (n.has("event") || n.has("knowledge-event")));
        let board = n.is_board();
        let note = n.has("notebook");
        let lane = n.has("lane") || n.has("knowledge-lane");
        let card =
            n.kind == "article" || n.has("card") || n.has("note-secret") || n.kind == "fieldset";
        let header = n.kind == "header";
        let gate = n.key == "gate";
        let sheet = n.kind == "dialog";
        let side = n.kind == "nav";
        let line = n.key.starts_with("line-");
        let anchor = if n.id != 0 && self.focus == Some(n.id) && !gate {
            let anchor = ScrollAnchor::for_handle(self.scroll.clone());
            anchor.scroll_to(window, cx);
            self.focus = None;
            Some(anchor)
        } else {
            None
        };
        let mut container = div()
            .min_w_0()
            .flex()
            .flex_col()
            .flex_none()
            .gap_2()
            .text_size(px(quill_design::metrics::BODY))
            .line_height(px(20.));
        if horizontal {
            container = container
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap_2()
                .when(n.has("section-tabs") || n.has("knowledge-nav"), |v| {
                    v.pb_3().border_b_1().border_color(rgb(p.border)).mb_1()
                });
        }
        if !compact && (board || note || n.key == "library") {
            container = container.flex_row().items_start().gap_4();
        }
        if window.viewport_size().width >= px(1200.) {
            if n.has("graph-explorer") {
                container = container.flex_row_reverse().items_start().gap_4();
            } else if n.has("graph-inspector") {
                container = container.w(px(288.));
            }
        }
        if n.key == "library" {
            container = container.flex_1().min_h_0().w_full().gap_0();
        }
        if n.key == "page" {
            container = container
                .flex_1()
                .min_h_0()
                .min_w_0()
                .p_5()
                .when(compact, |v| v.p_2())
                .when(!compact, |el| el.h_full());
        }
        if side {
            container = container
                .bg(rgb(p.sidebar))
                .p_3()
                .border_r_1()
                .border_color(rgb(p.border))
                .when(!compact, |v| v.w(px(256.)).h_full())
                .when(compact, |v| v.max_h(px(170.)).w_full());
        }
        if header {
            container = container
                .bg(rgb(p.sidebar))
                .border_b_1()
                .border_color(rgb(p.border))
                .px_5()
                .py_3()
                .gap_3()
                .when(compact, |v| v.p_2().gap_1());
        }
        if n.has("note-index") {
            container = container
                .when(!compact, |v| v.w(px(272.)))
                .max_h(if compact {
                    px(240.)
                } else {
                    (window.viewport_size().height - px(228.)).max(px(220.))
                });
        }
        if n.has("note-page") {
            container = container.when(!compact, |el| el.flex_1());
        }
        if lane {
            let width = ((f32::from(window.viewport_size().width) - 76.) / 3.).clamp(230., 360.);
            container = container
                .when(compact, |v| v.w_full())
                .when(!compact, |v| v.w(px(width)))
                .rounded_lg()
                .p_3()
                .bg(rgb(p.sidebar))
                .gap_3();
        }
        if n.has("turn") {
            container = container
                .bg(rgb(p.panel))
                .rounded_lg()
                .border_1()
                .border_color(rgb(p.border))
                .gap_0();
        }
        if n.has("speech") {
            container = container
                .px_3()
                .py_2()
                .gap_1()
                .when(n.has("continuation"), |v| {
                    v.border_t_1().border_color(rgb(p.border))
                });
        }
        if card && !n.has("speech") {
            container = container
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.border))
                .rounded_lg()
                .p_4()
                .gap_3()
                .when(line, |v| v.gap_1().py_3())
                .when(n.has("roll") || n.has("note-secret"), |v| {
                    v.border_color(rgb(p.accent))
                });
        }
        if gate {
            let intro = n.children.iter().any(|c| c.has("intro"));
            container = container
                .flex_1()
                .min_h_0()
                .items_center()
                .px_4()
                .pt(px(
                    (f32::from(window.viewport_size().height) * 0.11).min(100.)
                ))
                .pb_6()
                .gap_6()
                .when(intro && !compact, |el| {
                    el.flex_row().items_start().justify_center().gap_8()
                });
        }
        if n.key == "login" || n.has("intro") {
            container =
                container
                    .w_full()
                    .max_w(px(410.))
                    .gap_4()
                    .p_6()
                    .when(n.key == "login", |el| {
                        el.border_1()
                            .rounded_xl()
                            .bg(rgb(p.sidebar))
                            .border_color(rgb(p.border))
                    });
        }
        if sheet {
            container = container
                .w_full()
                .max_w(px(760.))
                .max_h((window.viewport_size().height - px(48.)).max(px(160.)))
                .p_5()
                .gap_3()
                .bg(rgb(p.sidebar))
                .border_1()
                .border_color(rgb(p.border))
                .rounded_xl();
        }
        if matches!(n.key.as_str(), "notice" | "problem") {
            container = container
                .bg(rgb(p.selected))
                .text_color(rgb(p.text))
                .px_4()
                .py_2();
        }
        if n.kind == "label" {
            container = container.gap_1().font_weight(FontWeight::MEDIUM);
            if n.children
                .iter()
                .any(|c| matches!(c.kind.as_str(), "checkbox" | "radio"))
            {
                container = container.flex_row().items_center().gap_2();
            }
        }
        if n.has("kicker") || n.has("demo-badge") || n.has("note-tags") {
            container = container
                .text_color(rgb(p.accent))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.));
        }
        if n.has("spacer") {
            container = container.flex_1();
        }
        if matches!(n.kind.as_str(), "h1" | "h2") {
            container = container.font_family(quill_ui::heading_family());
        }
        container = match n.kind.as_str() {
            "h1" => container
                .text_size(px(26.))
                .line_height(px(34.))
                .font_weight(FontWeight::SEMIBOLD),
            "h2" => container
                .text_size(px(19.))
                .line_height(px(26.))
                .font_weight(FontWeight::SEMIBOLD),
            "h3" | "legend" => container
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.accent))
                .py_1(),
            "strong" | "b" => container
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.accent)),
            "small" if n.has("classification") => container
                .text_color(rgb(readable(TABS[0][tag_index(&n.value)], p.panel)))
                .font_weight(FontWeight::MEDIUM)
                .text_size(px(13.)),
            "mark" if n.has("sticky") => {
                let (ink, bg) = sticky_colours(n, p);
                container
                    .bg(rgb(bg))
                    .rounded_md()
                    .px_2()
                    .py_1()
                    .border_l_2()
                    .border_color(rgb(ink))
            }
            "small" | "timestamp" => container
                .text_color(rgb(p.muted))
                .text_size(px(12.))
                .line_height(px(17.)),
            "blockquote" | "mark" => container
                .bg(rgb(p.selected))
                .rounded_md()
                .px_2()
                .py_1()
                .border_l_2()
                .border_color(rgb(p.accent)),
            "hr" => container.h(px(1.)).bg(rgb(p.border)),
            "li" => container.pl_3().border_l_2().border_color(rgb(p.border)),
            _ => container,
        };
        if let [label, clock] = n.children.as_slice()
            && clock.key == "clock"
        {
            let timer = self
                .countdown
                .get_or_insert_with(|| cx.new(|_| Countdown(clock.text.clone())));
            return container
                .flex_row()
                .child(label.text.clone())
                .child(timer.clone())
                .into_any_element();
        }
        if let Some(text) = n.inline_text(p) {
            return container.child(text).into_any_element();
        }
        if !n.text.is_empty() {
            container = container.child(n.text.clone());
        }
        for child in &n.children {
            // The same Rust controls are hosted above the scrolling page.
            #[cfg(target_family = "wasm")]
            if child.has("section-tabs") || child.has("knowledge-nav") {
                continue;
            }
            if compact && header && matches!(child.kind.as_str(), "strong" | "small") {
                continue;
            }
            let mut element = self.node(child, n, window, cx);
            if fields::is_field(&child.kind)
                && !matches!(child.kind.as_str(), "checkbox" | "radio" | "file")
            {
                element = div()
                    .flex()
                    .flex_none()
                    .min_w_0()
                    .when(horizontal, |el| {
                        el.w(px(if child.kind == "search" { 240. } else { 180. }))
                    })
                    .when(!horizontal, |el| el.w_full())
                    .child(element)
                    .into_any_element();
            }
            if !compact && (n.has("event") || n.has("knowledge-event")) {
                element = if child.kind == "timestamp" {
                    div()
                        .w(px(116.))
                        .flex_none()
                        .text_color(rgb(p.secondary))
                        .child(element)
                        .into_any_element()
                } else {
                    div().flex_1().min_w_0().child(element).into_any_element()
                };
            }
            container = container.child(element);
        }
        if header {
            container = container.child(self.theme_button(cx));
        }
        let scroller = side || gate || sheet || n.key == "page" || n.has("note-index");
        if scroller || (board && !compact) {
            return container
                .id(("region", n.id as usize))
                .when(board, |c| c.overflow_x_scroll())
                .when(scroller, |c| c.overflow_y_scroll())
                .when(n.key == "page", |c| c.track_scroll(&self.scroll))
                .into_any_element();
        }
        container
            .id(("group", n.id as usize))
            .anchor_scroll(anchor)
            .into_any_element()
    }

    fn node(
        &mut self,
        n: &Node,
        parent: &Node,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if n.kind == "button" {
            return self.button(n, parent);
        }
        if fields::is_field(&n.kind) {
            return self.field(n, window, cx);
        }
        if n.kind == "img" {
            return self.image(n);
        }
        if (n.has("constellation") || n.has("knowledge-graph"))
            && !n.has("as-list")
            && let Some(graph) = self.graph(n, window)
        {
            return graph;
        }
        self.group(n, window, cx)
    }
}

impl Render for Portal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(self.theme);
        let root = Rc::clone(&self.root);
        let modal = root.children.iter().any(|n| n.kind == "dialog");
        if !modal
            && let Some(view) = root
                .children
                .iter()
                .find(|n| n.key == "library")
                .and_then(|n| n.children.iter().find(|n| n.key == "page"))
                .and_then(|n| n.children.first())
                .and_then(|n| n.children.first())
            && self.page != view.id
        {
            self.page = view.id;
            self.scroll.set_offset(point(px(0.), px(0.)));
        }
        let mut layout = div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(p.paper))
            .text_color(rgb(p.text))
            .text_size(px(quill_design::metrics::BODY))
            .line_height(px(20.))
            .when(modal, |el| el.p_4().justify_center().items_center());
        for n in &root.children {
            #[cfg(target_family = "wasm")]
            if n.key == "library" {
                let theme = self.theme;
                // Use the actual header and notice layout rather than duplicating
                // GPUI metrics in CSS. A 2D context cannot share the GPU canvas.
                layout = layout.child(
                    gpui::canvas(
                        move |bounds, _, _| {
                            semantics::position_navigation(bounds.origin.y.into(), theme)
                        },
                        |_, (), _, _| {},
                    )
                    .w_full()
                    .flex_none()
                    .h(px(semantics::navigation_height())),
                );
            }
            layout = layout.child(self.node(n, &root, window, cx));
        }
        layout
    }
}
