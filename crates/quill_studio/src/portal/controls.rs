//! Control roles shared by the tour and the authenticated client.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::Arc;

pub(super) use super::symbol::symbol;

pub(super) fn collection_colour(n: &Node, backdrop: u32, p: quill_design::Palette) -> u32 {
    let index = n
        .class
        .split_ascii_whitespace()
        .find_map(|name| {
            name.strip_prefix("tint-")
                .or_else(|| name.strip_prefix("graph-category-"))?
                .parse()
                .ok()
        })
        .unwrap_or(3);
    quill_design::journal::collection_ink(index, backdrop, p.text)
}

struct ActionHint(String, quill_design::Palette);
impl Render for ActionHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .bg(rgb(self.1.panel))
            .text_color(rgb(self.1.text))
            .text_size(px(13.))
            .px_2()
            .py_1()
            .rounded_md()
            .border_1()
            .border_color(rgb(self.1.border))
            .child(self.0.clone())
    }
}

impl Portal {
    pub(super) fn button(&mut self, n: &Node, parent: &Node, window: &Window) -> AnyElement {
        let ui = self.ui();
        let p = palette();
        let id = n.id;
        let key = ("action", id as usize);
        let active = n.checked || n.has("active");
        let primary = n.has("primary");
        let tab = parent.has("section-tabs") || parent.has("knowledge-nav");
        let card = n.has("knowledge-tile")
            || n.has("entry")
            || n.has("home-link")
            || parent.has("note-index")
            || n.has("journal-entry")
            || n.has("graph-node")
            || n.has("hub")
            || n.has("neighbour")
            || parent.key == "sessions";
        let hub = n.has("hub") || n.has("graph-hub");
        let selected = active || hub;
        let ink = if primary {
            p.paper
        } else if selected {
            p.accent
        } else {
            p.text
        };
        let label = if n.text.is_empty() { &n.hint } else { &n.text };
        let glyph = symbol(n);
        let control = if let Some(content) = &n.card {
            if parent.has("lane-cards") || parent.has("event") {
                let tint = collection_colour(n, p.panel, p);
                let cover = if n.has("beacon-cover") {
                    Some(include_bytes!("../../../quill_server/web/demo/beacon.png").as_slice())
                } else if n.has("chart-cover") {
                    Some(include_bytes!("../../../quill_server/web/demo/chart.png").as_slice())
                } else {
                    None
                };
                ui.control(key)
                    .w_full()
                    .min_w_0()
                    .flex_none()
                    .flex()
                    .flex_col()
                    .p_4()
                    .gap_2()
                    .rounded_lg()
                    .when(n.has("compact-card"), |v| v.p_2().gap_1())
                    .border_1()
                    .border_color(rgb(if selected { tint } else { p.border }))
                    .hover(move |v| v.border_color(rgb(tint)))
                    .when_some(cover, |v, png| {
                        // Use the same per-authorised-view cache as full illustrations.
                        let image = self.images.entry(id).or_insert_with(|| {
                            Arc::new(Image::from_bytes(ImageFormat::PNG, png.to_vec()))
                        });
                        v.child(
                            img(Arc::clone(image))
                                .w_full()
                                .h(px(95.))
                                .rounded_lg()
                                .object_fit(ObjectFit::Cover),
                        )
                    })
                    .child(ui.knowledge_body(content, tint))
            } else {
                ui.knowledge_card(key, content, selected)
            }
        } else if card {
            let mut lines = label.lines();
            let first = lines.next().unwrap_or_default();
            let metadata = n.has("knowledge-tile")
                || n.has("entry")
                || n.has("graph-node")
                || n.has("hub")
                || n.has("neighbour");
            let title = if metadata {
                lines.next().unwrap_or(first)
            } else {
                first
            };
            let sub = lines.collect::<Vec<_>>().join(" · ");
            ui.control(key)
                .w_full()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .px_3()
                .py_2()
                .border_1()
                .border_color(rgb(if selected { p.accent } else { p.border }))
                .bg(rgb(if selected { p.selected } else { p.panel }))
                .when(n.has("note-result"), |b| {
                    b.rounded_none()
                        .border_0()
                        .border_l_2()
                        .border_color(rgb(if selected { p.accent } else { p.sidebar }))
                        .bg(rgb(if selected { p.selected } else { p.sidebar }))
                })
                .when(metadata && first != title, |b| {
                    b.child(
                        ui.caption(first.to_owned())
                            .text_color(rgb(p.secondary))
                            .truncate(),
                    )
                })
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(ink))
                        .child(title.to_owned()),
                )
                .when(!sub.is_empty(), |b| b.child(ui.caption(sub).truncate()))
                .when_some(
                    n.children.iter().find(|child| child.has("note-audience")),
                    |b, audience| {
                        b.flex_none().child(
                            div()
                                .flex()
                                .items_start()
                                .gap_1()
                                .min_w_0()
                                .when_some(symbol(audience), |row, icon| {
                                    row.child(ui.glyph(icon.path(), 14., p.muted))
                                })
                                .child(ui.caption(audience.text.clone()).min_w_0().flex_1()),
                        )
                    },
                )
        } else if n.has("swatch")
            && let Some(chip) = n.value.parse().ok().and_then(|number| {
                quill_design::transcript::Swatch::new(number, vision_profile(), p.panel)
            })
        {
            ui.control(key)
                .size(px(quill_design::transcript::SWATCH_SIZE))
                .flex_none()
                .p(px(3.))
                .aria_selected(selected)
                .child(ui.swatch(chip, selected).size_full())
        } else if n.has("tool-icon")
            && let Some(glyph) = glyph
        {
            ui.tinted_icon_button(
                key,
                label.clone(),
                glyph.path(),
                if active { p.accent } else { p.muted },
            )
            .size(px(26.))
            .flex()
            .items_center()
            .justify_center()
            .when(active, |v| v.bg(rgb(p.selected)))
        } else if n.has("format-tool")
            && let Some(glyph) = glyph
        {
            ui.icon_button(key, label.clone(), glyph.path()).p(px(6.))
        } else if n.has("campaign-name") {
            ui.control(key)
                .px_2()
                .py_1()
                .max_w((window.viewport_size().width - px(240.)).clamp(px(70.), px(260.)))
                .text_color(rgb(ink))
                .child(div().truncate().child(label.clone()))
        } else if n.has("avatar") {
            ui.control(key)
                .rounded_full()
                .size(px(34.))
                .flex()
                .items_center()
                .justify_center()
                .bg(rgb(p.selected))
                .border_1()
                .border_color(rgb(p.accent))
                .text_color(rgb(p.accent))
                .child(label.clone())
        } else if n.has("tag-tab") {
            ui.control(key)
                .p_0()
                .flex_none()
                .h(px(if appearance::large() { 22. } else { 10. }))
                .w(px(if appearance::large() {
                    if n.checked { 29. } else { 22. }
                } else if n.checked {
                    19.
                } else {
                    12.
                }))
                .rounded_none()
                .when(n.value == "ic", |el| el.rounded_tr_md())
                .bg(rgb(ink::classification(n, p)))
                .when(!n.checked, |el| {
                    el.hover(|h| h.w(px(if appearance::large() { 26. } else { 16. })))
                })
        } else if n.has("line-action")
            && let Some(icon) = glyph
        {
            ui.tinted_icon_button(
                key,
                label.clone(),
                icon.path(),
                if active { p.accent } else { p.muted },
            )
            .size(px(23.))
            .flex()
            .items_center()
            .justify_center()
        } else if tab {
            ui.choice(key, label.clone(), glyph.map(Glyph::path), active)
                .px_3()
                .py_2()
        } else {
            ui.control(key)
                .flex()
                .flex_row()
                .gap_1()
                .items_center()
                .justify_center()
                .py(px(6.))
                .px_3()
                .when(primary, |b| {
                    b.bg(rgb(p.accent)).font_weight(FontWeight::SEMIBOLD)
                })
                .when(active && !primary, |b| {
                    b.bg(rgb(p.selected)).border_1().border_color(rgb(p.accent))
                })
                .text_color(rgb(ink))
                .when_some(glyph, |b, g| b.child(ui.glyph(g.path(), 15., ink)))
                .when(n.key != "close", |b| b.child(label.clone()))
        };
        let help = label.clone();
        control
            .when(
                n.has("tool-icon")
                    || n.has("campaign-name")
                    || n.has("line-action")
                    || n.has("format-tool")
                    || n.has("tag-tab")
                    || n.has("swatch"),
                |el| el.tooltip(move |_, cx| cx.new(|_| ActionHint(help.clone(), p)).into()),
            )
            .when(parent.has("journal-source"), |b| b.flex_none())
            .when(parent.has("journal-collection"), |v| {
                v.flex_1().justify_start().font_weight(FontWeight::SEMIBOLD)
            })
            .when(n.has("journal-tool"), |v| v.justify_start())
            .aria_label(if n.hint.is_empty() {
                label.clone()
            } else {
                n.hint.clone()
            })
            .when(n.disabled, |b| {
                b.tab_stop(false).opacity(0.48).cursor_default()
            })
            .when(!n.disabled, |b| {
                b.on_click(move |_, _, _| dispatch(id, "click", ""))
                    .on_key_down(move |event, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            cx.stop_propagation();
                            dispatch(id, "click", "");
                        }
                    })
            })
            .into_any_element()
    }

    pub(super) fn image(&mut self, n: &Node) -> AnyElement {
        let ui = self.ui();
        if n.has("app-logo") {
            return img("power-word-quill.svg")
                .size(px(36.))
                .flex_none()
                .into_any_element();
        }
        // Retain decoded images only for this authorised view.
        let image = if let Some(image) = self.images.get(&n.id) {
            Arc::clone(image)
        } else {
            let bytes = match n.value.as_str() {
                "/demo/chart.png" => {
                    include_bytes!("../../../quill_server/web/demo/chart.png").to_vec()
                }
                "/demo/beacon.png" => {
                    include_bytes!("../../../quill_server/web/demo/beacon.png").to_vec()
                }
                _ => {
                    let Some(raw) = n
                        .value
                        .strip_prefix("data:image/png;base64,")
                        .filter(|v| v.len() <= 16 * 1024 * 1024)
                        .and_then(|v| STANDARD.decode(v).ok())
                    else {
                        return ui.caption(n.text.clone()).into_any_element();
                    };
                    raw
                }
            };
            let image = Arc::new(Image::from_bytes(ImageFormat::PNG, bytes));
            self.images.insert(n.id, Arc::clone(&image));
            image
        };
        let id = n.id;
        div()
            .id(("illustration", id as usize))
            .w_full()
            .h(px(264.))
            .rounded_lg()
            .overflow_hidden()
            .aria_label(n.text.clone())
            .on_click(move |_, _, _| dispatch(id, "click", ""))
            .child(img(image).size_full().object_fit(ObjectFit::Contain))
            .into_any_element()
    }

    pub(super) fn theme_button(&self, _cx: &Context<Self>) -> impl IntoElement {
        let glyph = if self.theme == 1 {
            Glyph::Sun
        } else {
            Glyph::Moon
        };
        self.ui()
            .icon_button("portal-theme", "Change colour scheme", glyph.path())
            .on_click(|_, _, _| dispatch(0, "theme", ""))
    }
}
