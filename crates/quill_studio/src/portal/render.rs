//! Layout lives in GPUI. Server and tour share the same reading, navigation,
//! form and dialog components, including the desktop palette and graph.
use super::ink::{classification, sticky_colours};
use super::*;
use quill_design::Palette;
use std::rc::Rc;

trait Presentation {
    fn horizontal(&self) -> bool;
    fn inline_text(&self, p: Palette) -> Option<AnyElement>;
    fn is_board(&self) -> bool;
}
impl Presentation for Node {
    fn horizontal(&self) -> bool {
        matches!(self.kind.as_str(), "header" | "tr")
            || matches!(self.key.as_str(), "account" | "account-menu")
            || self.class.split_ascii_whitespace().any(|class| {
                matches!(
                    class,
                    "actions"
                        | "campaign-picker"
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

    fn inline_text(&self, p: Palette) -> Option<AnyElement> {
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
        let mut targets = Vec::new();
        let mut ranges = Vec::new();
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
                "button" if child.has("journal-link") => {
                    targets.push(child.id);
                    ranges.push(start..line.len());
                    style.color = Some(rgb(p.accent).into());
                    style.font_weight = Some(if child.has("bold") {
                        FontWeight::BOLD
                    } else {
                        FontWeight::SEMIBOLD
                    });
                    style.font_style = child.has("italic").then_some(FontStyle::Italic);
                    style.underline = Some(UnderlineStyle {
                        thickness: px(1.),
                        ..Default::default()
                    });
                }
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
        let styled = StyledText::new(line).with_highlights(spans);
        if ranges.is_empty() {
            return Some(styled.into_any_element());
        }
        Some(
            InteractiveText::new(("journal-inline", self.id as usize), styled)
                .on_click(ranges, move |index, _, _| {
                    dispatch(targets[index], "click", "")
                })
                .into_any_element(),
        )
    }

    fn is_board(&self) -> bool {
        self.has("lanes") || self.has("knowledge-lanes")
    }
}

impl Portal {
    fn graph(&mut self, node: &Node, window: &Window) -> Option<AnyElement> {
        let mut cards = node.children.iter().filter(|child| child.kind == "button");
        let hub = cards.find(|child| child.has("hub") || child.has("graph-hub"))?;
        let links = node
            .children
            .iter()
            .filter(|child| child.kind == "button" && child.id != hub.id)
            .map(|child| self.button(child, node, window))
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
                    .child(self.button(hub, node, window))
                    .children(links)
                    .into_any_element(),
            );
        }
        let layout = node.graph.as_ref()?;
        let cards = node.children.iter().filter_map(|n| {
            n.card.as_ref().map(|card| {
                (
                    n.id,
                    card.title.as_str(),
                    card.category.as_str(),
                    card.origin.as_str(),
                )
            })
        });
        let height = (f32::from(window.viewport_size().height) - 330.).max(460.);
        Some(
            div()
                .id(("graph", node.id as usize))
                .w_full()
                .min_w_0()
                .h(px(height))
                .overflow_scroll()
                .child(
                    self.ui()
                        .graph_scene(layout, cards, |id| dispatch(id, "click", "")),
                )
                .into_any_element(),
        )
    }

    fn group(&mut self, n: &Node, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = palette();
        let compact = window.viewport_size().width < px(830.);
        let horizontal =
            n.horizontal() && !(compact && (n.has("event") || n.has("knowledge-event")));
        let board = n.is_board();
        let note = n.has("notebook");
        let lane = n.has("lane") || n.has("knowledge-lane");
        let card = n.kind == "article" || n.has("card") || n.kind == "fieldset";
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
            .text_size(px(quill_design::metrics::BODY * appearance::scale()))
            .line_height(px(20. * appearance::scale()));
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
        if n.has("wizard-grid") {
            container = container.flex_row().flex_wrap().items_start().gap_3();
        }
        if n.has("wizard-header") {
            container = container.pb_3().border_b_1().border_color(rgb(p.border));
        }
        if n.has("campaign-picker") {
            container = container
                .flex_nowrap()
                .gap_0()
                .rounded_md()
                .bg(rgb(p.panel));
        }
        if n.has("swatch-grid") {
            use quill_design::transcript::{SWATCH_COLUMNS, SWATCH_SIZE};
            container = container.gap_0().w(px(SWATCH_COLUMNS as f32 * SWATCH_SIZE));
        }
        if n.has("swatch-row") {
            container = container.gap_0().flex_nowrap();
        }
        if !compact && (board || note || n.key == "library") {
            container = container.flex_row().items_start().gap_4();
        }
        if window.viewport_size().width >= px(1100.) {
            if n.has("timeline-page") {
                container = container.flex_row().items_start().gap_0();
            } else if n.has("story") {
                container = container.flex_1().min_w_0().px_3();
            } else if n.has("story-inspector") {
                container = container
                    .w(px(quill_design::journal::ASIDE_WIDTH))
                    .bg(rgb(p.sidebar))
                    .p_5()
                    .gap_4();
            }
        }
        if n.has("moment") {
            container = container.items_end().gap_1();
        }
        if n.has("event") && !compact {
            container = container.flex_nowrap().items_start().gap_4().pb_3();
        }
        if window.viewport_size().width >= px(1200.) {
            if n.has("graph-explorer") {
                container = container.flex_row_reverse().items_start().gap_0();
            } else if n.has("graph-stage") {
                container = container.flex_1().min_w_0();
            } else if n.has("graph-inspector") {
                container = container
                    .w(px(quill_design::journal::ASIDE_WIDTH))
                    .max_h(px(
                        (f32::from(window.viewport_size().height) - 235.).max(460.)
                    ));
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
        if n.has("notebook-browser") && !compact {
            container = container.pt_1();
        }
        if n.has("note-index") {
            container = container
                .when(!compact, |v| v.w(px(quill_design::composer::INDEX_WIDTH)))
                .max_h(if compact {
                    px(240.)
                } else {
                    (window.viewport_size().height - px(228.)).max(px(220.))
                });
        }
        if n.has("note-page") {
            container = container.when(!compact, |el| el.flex_1());
        }
        if n.has("board-page") {
            container = container.px_1().gap_5();
        }
        if board && !compact {
            container = container
                .items_stretch()
                .gap_5()
                .h((window.viewport_size().height - px(294.)).max(px(340.)));
        }
        if n.has("lane-header") {
            let tint = controls::collection_colour(n, p.paper, p);
            container = container
                .flex_nowrap()
                .py_1()
                .child(div().size(px(9.)).rounded_full().flex_none().bg(rgb(tint)));
        }
        if n.has("lane-cards") {
            container = container.gap_3().when(!compact, |v| v.flex_1().min_h_0());
        }
        if lane {
            let width = px(quill_design::board::MIN_WIDTH);
            container = container
                .when(compact, |v| v.w_full())
                .when(!compact, |v| v.min_w(width).flex_basis(width).flex_grow_1())
                .rounded_xl()
                .p_3()
                .border_1()
                .border_color(rgb(p.border))
                .bg(rgb(p.paper))
                .gap_2();
        }
        if n.has("turn") {
            container = container
                .bg(rgb(p.panel))
                .rounded_lg()
                .border_1()
                .border_color(rgb(p.border))
                .gap_0();
        }
        if n.has("tag-rail") {
            container = container
                .absolute()
                .top_0()
                .right_0()
                .w(px(if appearance::large() { 22. } else { 12. }))
                .items_start()
                .gap_0();
        }
        if n.has("turn-heading") {
            container = container.w_full().gap_1();
        }
        if n.has("line-meta") {
            container = container.gap_1();
        }
        if n.has("speech") {
            container = container
                .relative()
                .min_h(px(if appearance::large() { 134. } else { 62. }))
                .pl_3()
                .pr(px(25.))
                .py_2()
                .gap_1()
                .when(n.has("continuation"), |v| {
                    v.border_t_1().border_color(rgb(p.border))
                });
        }
        if n.has("graph-inspector") {
            container = container
                .bg(rgb(p.sidebar))
                .border_l_1()
                .border_color(rgb(p.border))
                .p_4()
                .gap_3();
        } else if n.has("note-secret") {
            container = container.bg(rgb(p.selected)).rounded_lg().p_4();
        } else if card && !n.has("speech") && !n.has("journal-article") {
            container = container
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.border))
                .rounded_lg()
                .p_4()
                .gap_3()
                .when(line, |v| v.gap_1().py_3())
                .when(n.has("roll"), |v| v.border_color(rgb(p.accent)));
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
        if n.has("dialogue-text") {
            container = container
                .text_size(px(appearance::dialogue()))
                .line_height(px(appearance::dialogue() * 1.5));
        }
        if n.has("kicker") || n.has("demo-badge") || n.has("note-tags") {
            container = container
                .text_color(rgb(p.accent))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.));
        }
        if matches!(n.kind.as_str(), "th" | "td") {
            container = container
                .flex_1()
                .min_w_0()
                .p_1()
                .border_b_1()
                .border_color(rgb(p.border));
            if n.kind == "th" {
                container = container.font_weight(FontWeight::SEMIBOLD);
            }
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
            "strong" if n.has("secret-title") => container
                .font_family(quill_ui::heading_family())
                .font_weight(FontWeight::BOLD)
                .text_size(px(17.)),
            "strong" | "b" => container
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(p.accent)),
            "small" if n.has("classification") => container
                .text_color(rgb(classification(n, p)))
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
        if n.class.contains("journal-") {
            use quill_design::journal;
            // The library navigation consumes 256 logical pixels outside
            // compact mode. Stack the rails when the page cannot fit both.
            let narrow = window.viewport_size().width < px(journal::INLINE_ASIDE + 256.);
            if n.has("journal-layout") {
                container = container
                    .w_full()
                    .gap_0()
                    .when(!narrow, |v| v.flex_row().items_start());
            } else if n.has("journal-collections") || n.has("journal-inspector") {
                let index = n.has("journal-collections");
                let width = if n.has("note-index") {
                    quill_design::composer::INDEX_WIDTH
                } else if index {
                    journal::INDEX_WIDTH
                } else {
                    journal::ASIDE_WIDTH
                };
                container = container
                    .bg(rgb(p.sidebar))
                    .border_color(rgb(p.border))
                    .when(index, |v| v.p_4().gap_1().border_r_1())
                    .when(n.has("note-index"), |v| v.gap_2().p_3())
                    .when(!index, |v| v.p_5().gap_5().border_l_1())
                    .when(!narrow, |v| {
                        v.w(px(width))
                            .max_h((window.viewport_size().height - px(200.)).max(px(260.)))
                    })
                    .when(narrow && index, |v| v.max_h(px(240.)));
            } else if n.has("journal-page") {
                container = container
                    .items_center()
                    .when(narrow, |v| v.w_full().flex_none());
            } else if n.has("journal-article") {
                container = container
                    .w_full()
                    .max_w(px(journal::ARTICLE_WIDTH))
                    .gap_5()
                    .p_6();
            } else if n.has("journal-title") {
                container = container
                    .text_size(px(journal::TITLE_SIZE))
                    .line_height(px(44.));
            } else if n.has("journal-collection") {
                container = container.flex_nowrap().min_h(px(journal::ROW_HEIGHT));
            } else if n.has("journal-tabs") || n.has("journal-reactions") {
                container = container.pb_4().border_b_1().border_color(rgb(p.border));
            } else if n.has("journal-comment") {
                container = container.flex_row().items_start();
            } else if n.has("journal-comment-body") {
                container = container.flex_1().gap_1();
            } else if n.has("journal-avatar") {
                container = container
                    .size(px(28.))
                    .rounded_full()
                    .items_center()
                    .justify_center()
                    .bg(rgb(p.selected))
                    .text_color(rgb(p.accent));
            } else if n.has("journal-status") {
                let ink = if n.has("confirmed") {
                    journal::collection_ink(5, p.panel, p.text)
                } else if n.has("disputed") {
                    p.danger
                } else {
                    p.accent
                };
                container = container
                    .rounded_full()
                    .bg(rgb(p.panel))
                    .px_2()
                    .py_1()
                    .text_color(rgb(ink));
            } else if n.has("journal-source") {
                container = container
                    .items_start()
                    .bg(rgb(p.sidebar))
                    .border_l_2()
                    .border_color(rgb(p.accent))
                    .p_3();
            }
        }
        if n.kind == "blockquote" {
            container = container.bg(rgb(p.sidebar)).rounded_none().px_4().py_3();
        }
        if n.has("note-kind") {
            container = container
                .rounded_md()
                .bg(rgb(p.selected))
                .text_color(rgb(p.text))
                .px_2()
                .py_1();
        }
        if n.has("notebook-article") {
            container = container.p_3().gap_5();
        }
        if n.has("note-owner") {
            container = container.flex_1();
        }
        if n.has("line-source") || n.has("roll-label") || n.has("library-notice") {
            let ink = if n.has("line-source") {
                p.muted
            } else {
                p.accent
            };
            container = container
                .flex_row()
                .items_center()
                .gap_1()
                .when_some(controls::symbol(n), |v, g| {
                    v.child(self.ui().glyph(g.path(), 14., ink))
                });
        } else if n.has("tag-tab") {
            // Non-editors receive a colour-only marker beside the plain label.
            return div()
                .w(px(if appearance::large() {
                    if n.checked { 29. } else { 22. }
                } else if n.checked {
                    19.
                } else {
                    12.
                }))
                .h(px(if appearance::large() { 22. } else { 10. }))
                .bg(rgb(classification(n, p)))
                .into_any_element();
        } else if n.has("line-marker") || n.has("recording-day") {
            return container
                .flex_row()
                .items_center()
                .py_0()
                .text_size(px(12.))
                .text_color(rgb(p.muted))
                .child(n.text.clone())
                .child(div().flex_1().h(px(1.)).bg(rgb(p.border)))
                .into_any_element();
        }
        if n.has("graph-badge") {
            let tint = controls::collection_colour(n, p.sidebar, p);
            container = container
                .flex_row()
                .items_center()
                .text_color(rgb(tint))
                .font_weight(FontWeight::SEMIBOLD)
                .when_some(controls::symbol(n), |v, g| {
                    v.child(self.ui().glyph(g.path(), 15., tint))
                });
        }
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
            // Wide Notebook layouts already show the index beside the note.
            if !compact && n.has("note-page") && child.has("index-return") {
                continue;
            }
            // The same Rust controls are hosted above the scrolling page.
            #[cfg(target_family = "wasm")]
            if child.has("section-tabs") || child.has("knowledge-nav") {
                continue;
            }
            if n.key == "account" && child.has("avatar") {
                container = container.child(self.theme_button(cx));
            }
            if compact && header && matches!(child.kind.as_str(), "strong" | "small") {
                continue;
            }
            if n.has("graph-inspector") && matches!(child.kind.as_str(), "h2" | "h3") {
                container = container.child(
                    div()
                        .font_family(quill_ui::heading_family())
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(23.))
                        .line_height(px(30.))
                        .when(child.kind == "h3", |v| {
                            v.mt_2()
                                .pt_3()
                                .border_t_1()
                                .border_color(rgb(p.border))
                                .text_color(rgb(p.accent))
                        })
                        .child(child.text.clone()),
                );
                continue;
            }
            if n.has("lane-header") && child.kind == "h3" {
                container = container.child(
                    div()
                        .text_color(rgb(p.text))
                        .font_weight(FontWeight::BOLD)
                        .child(child.text.clone()),
                );
                continue;
            }
            if (n.has("board-tools") || n.has("wizard-header")) && child.kind == "h2" {
                container = container.child(
                    div()
                        .when(!compact, |v| v.flex_1())
                        .when(compact, |v| v.w_full())
                        .font_family(quill_ui::heading_family())
                        .text_size(px(23.))
                        .line_height(px(30.))
                        .font_weight(FontWeight::BOLD)
                        .child(child.text.clone()),
                );
                continue;
            }
            if n.has("turn-heading") && child.has("classification") {
                container = container.child(div().flex_1());
            }
            let mut element = self.node(child, n, window, cx);
            if n.has("wizard-grid") {
                let width = if child.has("wizard-stat") { 130. } else { 192. };
                element = div()
                    .w(px(width * appearance::scale()))
                    .max_w_full()
                    .child(element)
                    .into_any_element();
            }
            if n.has("graph-stage") && child.has("row") {
                element = div().px_4().child(element).into_any_element();
            }
            if n.has("lane-header") && child.kind == "small" {
                element = div().flex_1().child(element).into_any_element();
            }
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
                element = if child.has("moment") {
                    let tint = controls::collection_colour(n, p.paper, p);
                    div()
                        .flex()
                        .items_center()
                        .gap_4()
                        .pt_4()
                        .child(div().w(px(122.)).child(element))
                        .child(div().rounded_full().size(px(12.)).bg(rgb(tint)))
                        .into_any_element()
                } else if child.kind == "timestamp" {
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

        if n.has("session-feed") {
            let visible = std::rc::Rc::clone(&self.leading_turn);
            let scroll = self.scroll.clone();
            let turns = n
                .children
                .iter()
                .enumerate()
                .filter_map(|(index, child)| {
                    if child.has("turn") {
                        Some((index, child.children.first()?.id))
                    } else {
                        None
                    }
                })
                .collect::<Vec<_>>();
            container = container.on_children_prepainted(move |bounds, _, _| {
                let viewport = scroll.bounds();
                visible.set(
                    turns
                        .iter()
                        .find_map(|&(i, id)| {
                            let rect = bounds.get(i)?;
                            (rect.bottom() > viewport.top() && rect.top() < viewport.bottom())
                                .then_some(id)
                        })
                        .unwrap_or_default(),
                );
            });
        }
        let scroller = side
            || (n.has("lane-cards") && !compact)
            || gate
            || sheet
            || n.has("graph-inspector")
            || n.key == "page"
            || n.has("note-index")
            || n.has("journal-collections")
            || n.has("journal-inspector");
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
        if let Some(cost) = n.action_pips {
            return div()
                .flex()
                .items_center()
                .gap_2()
                .text_color(rgb(palette().accent))
                .child(n.text.clone())
                .child(self.ui().action_pips(cost))
                .into_any_element();
        }
        if n.kind == "button" {
            return self.button(n, parent, window);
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
        let p = palette();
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
            .text_size(px(quill_design::metrics::BODY * appearance::scale()))
            .line_height(px(20. * appearance::scale()))
            .when(modal, |el| el.p_4().justify_center().items_center());
        // The shared browser form is the only interactive Preferences surface.
        if root.route == "preferences" {
            return layout;
        }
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
