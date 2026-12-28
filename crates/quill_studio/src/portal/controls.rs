//! Control roles shared by the tour and the authenticated client.
use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use std::sync::Arc;

pub(super) fn symbol(node: &Node) -> Option<Glyph> {
    if node.has("format-tool") {
        return quill_design::composer::FORMATS
            .iter()
            .find(|tool| tool.glyph.path() == node.glyph)
            .map(|tool| tool.glyph);
    }
    Some(match node.glyph.as_str() {
        "edit" => Glyph::Edit,
        "home" | "home.svg" => Glyph::Home,
        "globe" | "globe.svg" => Glyph::Globe,
        "book.svg" => Glyph::Book,
        "add" => Glyph::Add,
        "refresh" => Glyph::Refresh,
        "delete" => Glyph::Bin,
        "accept" => Glyph::Check,
        "stop" => Glyph::Close,
        "ascending" => Glyph::ArrowDownShortWide,
        "descending" => Glyph::ArrowDownWideShort,
        "next" => Glyph::Next,
        "previous" => Glyph::Previous,
        "search" => Glyph::Search,
        "note" => Glyph::Note,
        "bookmark" => Glyph::Bookmark,
        "eye" => Glyph::Eye,
        "eye-closed" => Glyph::EyeClosed,
        "highlight" => Glyph::Quill,
        _ if node.key == "close" => Glyph::Close,
        _ if node.has("cue") => Glyph::Play,
        _ => match node.message.unwrap_or_default() {
            "Home" => Glyph::Home,
            "Sessions" | "Transcript" => Glyph::Headphones,
            "Knowledge" | "Graph" => Glyph::Graph,
            "Foundry" => Glyph::Fort,
            "Board" => Glyph::Board,
            "Audio" => Glyph::AudioBars,
            "Jobs" => Glyph::Checklist,
            "Timeline" => Glyph::Clock,
            "Notebook" | "Journal" | "Open entry" => Glyph::Book,
            "Transfer" => Glyph::Transfer,
            "New entry" | "New material" | "New campaign" => Glyph::Add,
            "Save" | "Confirm" => Glyph::Check,
            "Sign in" => Glyph::Next,
            _ => return None,
        },
    })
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
    pub(super) fn button(&self, n: &Node, parent: &Node) -> AnyElement {
        let ui = self.ui();
        let p = palette(self.theme);
        let id = n.id;
        let key = ("action", id as usize);
        let active = n.checked || n.has("active");
        let primary = n.has("primary");
        let tab = parent.has("section-tabs") || parent.has("knowledge-nav");
        let card = n.has("knowledge-tile")
            || n.has("entry")
            || n.has("home-link")
            || parent.has("note-index")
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
            ui.control(key)
                .w_full()
                .min_w_0()
                .px_3()
                .py_2()
                .border_1()
                .border_color(rgb(if selected { p.accent } else { p.border }))
                .bg(rgb(if selected { p.selected } else { p.panel }))
                .text_color(rgb(ink))
                .child(ui.knowledge_body(content, p.secondary))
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
        } else if n.has("format-tool")
            && let Some(glyph) = glyph
        {
            ui.icon_button(key, label.clone(), glyph.path()).p(px(6.))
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
        } else if n.has("line-action")
            && let Some(icon) = glyph
        {
            ui.icon_button(key, label.clone(), icon.path())
                .size(px(30.))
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
            .when(n.has("line-action") || n.has("format-tool"), |el| {
                el.tooltip(move |_, cx| cx.new(|_| ActionHint(help.clone(), p)).into())
            })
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

    pub(super) fn theme_button(&self, cx: &Context<Self>) -> impl IntoElement {
        let glyph = if self.theme == 1 {
            Glyph::Sun
        } else {
            Glyph::Moon
        };
        self.ui()
            .icon_button("portal-theme", "Change colour scheme", glyph.path())
            .on_click(cx.listener(|host, _, _, cx| {
                host.theme = (host.theme + 1) % 3;
                quill_ui::apply_theme(
                    palette(host.theme),
                    if host.theme == 1 {
                        gpui_base::ThemeAppearance::Light
                    } else {
                        gpui_base::ThemeAppearance::Dark
                    },
                    cx,
                );
                cx.notify();
            }))
    }
}
