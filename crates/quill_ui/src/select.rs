//! GPUI Kit provides focus, assistive activation, keyboard opening and popup
//! positioning. Keep only transient list state here, never the committed value.
use super::Controls;
use gpui::{
    App, Context, ElementId, Entity, FocusHandle, MouseButton, RenderOnce, Role, ScrollHandle,
    SharedString, Window, div, prelude::*, px, rgb,
};
use gpui_base::{
    Popup, Select,
    actions::{SelectDown, SelectUp},
};
use quill_design::{Glyph, metrics};
use std::rc::Rc;

#[derive(Default)]
struct Cursor(Option<usize>);

impl Cursor {
    fn step(&mut self, count: usize, forward: bool) {
        if let Some(index) = self.0
            && count > 0
        {
            let next = if forward {
                index + 1
            } else {
                index + count - 1
            };
            self.0 = Some(next % count);
        }
    }
}

struct State {
    cursor: Cursor,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl State {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        cx.on_blur(&focus, window, |state, _, cx| {
            if state.cursor.0.take().is_some() {
                cx.notify();
            }
        })
        .detach();
        Self {
            focus,
            scroll: ScrollHandle::new(),
            cursor: Cursor::default(),
        }
    }

    fn set(&mut self, index: Option<usize>, cx: &mut Context<Self>) {
        self.cursor.0 = index;
        if let Some(index) = index {
            self.scroll.scroll_to_item(index);
        }
        cx.notify();
    }
}

type Callback = Rc<dyn Fn(usize, &mut Window, &mut App)>;

#[derive(IntoElement)]
struct Dropdown {
    controls: Controls,
    id: ElementId,
    label: SharedString,
    options: Vec<SharedString>,
    selected: usize,
    callback: Callback,
}

impl Controls {
    /// Single selection for short lists. The host supplies the current
    /// index on every render. Only confirmation emits a new index.
    pub fn select(
        self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: usize,
        on_select: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        Dropdown {
            controls: self,
            id: id.into(),
            label: label.into(),
            options: options.into_iter().map(Into::into).collect(),
            selected,
            callback: Rc::new(on_select),
        }
    }
}

fn step(state: &Entity<State>, count: usize, forward: bool, cx: &mut App) {
    state.update(cx, |s, cx| {
        s.cursor.step(count, forward);
        s.set(s.cursor.0, cx);
    });
}

impl RenderOnce for Dropdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self {
            controls,
            id,
            label,
            options,
            selected,
            callback,
        } = self;
        let state = window.use_keyed_state((id.clone(), "options"), cx, State::new);
        let focus = state.read(cx).focus.clone();
        let p = controls.palette;
        let count = options.len();
        let cursor = state.read(cx).cursor.0.filter(|i| *i < count);
        let open = cursor.is_some();
        let current = options.get(selected).cloned().unwrap_or_default();
        let show = {
            let state = state.clone();
            move |show: bool, _: &mut Window, cx: &mut App| {
                let index =
                    (show && count > 0).then_some(if selected < count { selected } else { 0 });
                state.update(cx, |s, cx| s.set(index, cx));
            }
        };
        let choose = {
            let state = state.clone();
            move |index: usize, window: &mut Window, cx: &mut App| {
                state.update(cx, |s, cx| s.set(None, cx));
                callback(index, window, cx);
            }
        };
        let trigger = div()
            .id("trigger")
            .when(cfg!(target_os = "android"), |el| {
                el.min_h(px(metrics::TOUCH))
            })
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .rounded_md()
            .px_2()
            .py(px(3.))
            .bg(rgb(p.panel))
            .border_1()
            .border_color(rgb(if focus.is_focused(window) || open {
                p.accent
            } else {
                p.border
            }))
            .text_size(px(13. * controls.scale))
            .line_height(px(18. * controls.scale))
            .child(if current.is_empty() {
                label.clone()
            } else {
                current.clone()
            })
            .child(controls.glyph(Glyph::ChevronDown.path(), 12., p.muted))
            .when(count == 0, |b| b.opacity(0.5))
            .when(count > 0, |b| {
                let focus = focus.clone();
                let show = show.clone();
                b.cursor_pointer()
                    .hover(|s| s.bg(rgb(p.border)))
                    .on_click(move |_, window, cx| {
                        focus.focus(window, cx);
                        show(!open, window, cx);
                    })
            });
        let mut popup = Popup::new("popup", trigger).offset(px(4.));
        if open {
            let content = div()
                .id("choices")
                .role(Role::ListBox)
                .aria_label(label.clone())
                .flex()
                .flex_col()
                .p_1()
                .bg(rgb(p.sidebar))
                .border_1()
                .border_color(rgb(p.border))
                .rounded_md()
                .shadow_md()
                .min_w(px(160.))
                .max_h(px(240.))
                .overflow_y_scroll()
                .track_scroll(&state.read(cx).scroll)
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .children(options.into_iter().enumerate().map(|(i, value)| {
                    let choose = choose.clone();
                    controls
                        .menu_item(("choice", i), value)
                        .when(cfg!(target_os = "android"), |el| {
                            el.min_h(px(metrics::TOUCH))
                        })
                        .flex_none()
                        .role(Role::ListBoxOption)
                        .aria_selected(selected == i)
                        .tab_stop(false)
                        .when(i == selected, |b| {
                            b.text_color(rgb(p.accent))
                                .font_weight(gpui::FontWeight::BOLD)
                        })
                        .when(cursor == Some(i), |b| {
                            b.bg(rgb(p.border)).aria_active_descendant()
                        })
                        .on_click(move |_, window, cx| choose(i, window, cx))
                }));
            popup = popup.content(content);
        }
        let up = state.clone();
        div()
            .id((id.clone(), "field"))
            .on_action(move |_: &SelectUp, _, cx| step(&up, count, false, cx))
            .on_action(move |_: &SelectDown, _, cx| step(&state, count, true, cx))
            .child(
                Select::new(id)
                    .accessibility_label(label)
                    .accessibility_value(current)
                    .disabled(count == 0)
                    .open(open)
                    .focus_handle(&focus)
                    .on_open_change(show)
                    .on_confirm(move |window, cx| {
                        if let Some(i) = cursor {
                            choose(i, window, cx)
                        }
                    })
                    .child(popup),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keyboard_wraps_without_assuming_three_or_more_options() {
        for count in [1, 2, 4] {
            let mut cursor = Cursor(Some(0));
            cursor.step(count, false);
            assert_eq!(cursor.0, Some(count - 1));
            cursor.step(count, true);
            assert_eq!(cursor.0, Some(0));
        }
        let mut closed = Cursor::default();
        closed.step(0, true);
        assert_eq!(closed.0, None);
    }
}
