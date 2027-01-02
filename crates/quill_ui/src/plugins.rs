//! Native controls for declarative pages. Both native shells pass an input
//! adapter for text. Neither loads plugin code or a browser surface.
use super::*;
use quill_design::plugins::{Control, Kind, Page};

impl Controls {
    /// Stable action identity belongs to the surface, not to remote content.
    pub fn plugin_page(self, index: usize, page: &Page) -> Stateful<Div> {
        let label = format!("{} · {}", page.publisher, page.title);
        self.control(("plugin-page", index))
            .flex()
            .items_center()
            .gap_2()
            .aria_label(label.clone())
            .when(cfg!(target_os = "android"), |d| d.min_h(px(metrics::TOUCH)))
            .child(self.glyph(page.icon.path(), metrics::ICON, self.palette.accent))
            .child(div().flex_1().whitespace_normal().child(label))
    }

    /// Text uses each host's keyboard and focus handling. Select and toggle
    /// dispatch only staged values through a host-owned listener.
    pub fn plugin_control(
        self,
        index: usize,
        control: &Control,
        value: &str,
        change: impl Fn(String, &mut gpui::Window, &mut gpui::App) + 'static,
        text_input: impl FnOnce() -> gpui::AnyElement,
    ) -> gpui::AnyElement {
        let label = control.label.clone();
        let field = match &control.kind {
            Kind::Toggle => {
                let checked = value == "true";
                return self
                    .control(("plugin-toggle", index))
                    .role(Role::CheckBox)
                    .aria_label(label.clone())
                    .aria_toggled(checked.into())
                    .when(cfg!(target_os = "android"), |d| d.min_h(px(metrics::TOUCH)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.glyph(
                        if checked {
                            Glyph::Check.path()
                        } else {
                            Glyph::Remove.path()
                        },
                        metrics::ICON,
                        if checked {
                            self.palette.accent
                        } else {
                            self.palette.muted
                        },
                    ))
                    .child(div().flex_1().whitespace_normal().child(label))
                    .on_click(move |_, window, cx| change((!checked).to_string(), window, cx))
                    .into_any_element();
            }
            Kind::Select(options) => {
                let selected = options.iter().position(|s| s == value).unwrap_or_default();
                let items = options.clone();
                self.select(
                    ("plugin-select", index),
                    label.clone(),
                    options.clone(),
                    selected,
                    move |index, w, cx| {
                        if let Some(value) = items.get(index) {
                            change(value.clone(), w, cx)
                        }
                    },
                )
                .into_any_element()
            }
            Kind::Text => text_input(),
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(label)
            .child(field)
            .into_any_element()
    }
}
