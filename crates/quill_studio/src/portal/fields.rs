//! Kit owns text, cursor and IME state. Host snapshots update existing fields
//! in place. Removing a form drops its entities, subscriptions and undo history.
use super::*;
use gpui_base::input::{
    Enter, InputBaseState, InputEvent, InputModeKind, InputState, RopeExt, TextareaState,
};
use gpui_base::slider::{
    Slider, SliderEvent, SliderIndicator, SliderState, SliderThumb, SliderTrack,
};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct Fields {
    find_scroll: ScrollHandle,
    inputs: HashMap<u32, Entity<InputState>>,
    areas: HashMap<u32, Entity<TextareaState>>,
    ranges: HashMap<u32, (Entity<SliderState>, FocusHandle)>,
}

pub(super) use super::kind::is_field;
use super::kind::single_line;

fn placeholder(node: &Node) -> &str {
    match node.kind.as_str() {
        "date" => "YYYY-MM-DD",
        "datetime-local" => "YYYY-MM-DDTHH:MM",
        _ => &node.hint,
    }
}

fn text_events<M: InputModeKind>(
    cx: &mut Context<Portal>,
    id: u32,
    field: &Entity<InputBaseState<M>>,
    multiline: bool,
) {
    cx.subscribe(field, move |_, field, event: &InputEvent, cx| match event {
        InputEvent::Change => dispatch(id, "input", &field.read(cx).value()),
        InputEvent::Focus => dispatch(id, "focus", ""),
        InputEvent::PressEnter {
            secondary: false,
            shift: false,
        } if !multiline => dispatch(id, "enter", ""),
        _ => {}
    })
    .detach();
}

// Never import a password from a host snapshot. An empty field in the
// controller explicitly clears local contents after e.g. a failed sign-in.
fn replacement(node: &Node) -> Option<&str> {
    match node.kind.as_str() {
        "password" if node.checked => None,
        "password" => Some(""),
        _ => Some(&node.value),
    }
}

fn update_text<M: InputModeKind>(
    field: &Entity<InputBaseState<M>>,
    node: &Node,
    focus: u32,
    window: &mut Window,
    cx: &mut Context<Portal>,
) {
    field.update(cx, |state, cx| {
        state.set_disabled(node.disabled, cx);
        state.set_readonly(node.readonly, cx);
        if let Some(value) = replacement(node)
            && state.text() != value
        {
            state.set_value(value.to_owned(), window, cx);
            if node.kind == "textarea" {
                let start = state.text().offset_utf16_to_offset(node.start);
                let end = state.text().offset_utf16_to_offset(node.end);
                state.set_selected_range(start.min(end)..start.max(end), cx);
            }
        }
        if !node.disabled
            && focus == node.id
            && focus != 0
            && !state.focus_handle(cx).is_focused(window)
        {
            state.focus(window, cx);
        }
    });
}

fn can_suggest(field: &Entity<InputState>, window: &Window, cx: &Context<Portal>) -> bool {
    let value = field.read(cx);
    field.focus_handle(cx).is_focused(window)
        && !value.is_composing()
        && value.selected_range().start == value.text().len()
}

impl Fields {
    fn collect(
        &mut self,
        prev: &mut Self,
        node: &Node,
        focus: u32,
        window: &mut Window,
        cx: &mut Context<Portal>,
    ) {
        let id = node.id;
        match node.kind.as_str() {
            kind if single_line(kind) => {
                let masked = kind == "password";
                if node.has("session-find") && !node.options.is_empty() {
                    self.find_scroll = std::mem::take(&mut prev.find_scroll);
                    self.find_scroll
                        .scroll_to_item(node.options.iter().position(|c| c.selected).unwrap_or(0));
                }
                let field = prev
                    .inputs
                    .remove(&id)
                    .filter(|entry| {
                        entry.read(cx).context_menu_capabilities().is_masked() == masked
                    })
                    .unwrap_or_else(|| {
                        let field = cx.new(|cx| {
                            InputState::new(window, cx)
                                .placeholder(placeholder(node).to_owned())
                                .masked(masked)
                        });
                        text_events(cx, id, &field, false);
                        if node.has("session-find") {
                            // Selection and IME changes can affect the popup
                            // without changing the applied transcript query.
                            let mut shown = false;
                            cx.observe_in(&field, window, move |_, entity, window, cx| {
                                let show = can_suggest(&entity, window, cx);
                                if shown != show {
                                    shown = show;
                                    cx.notify();
                                }
                            })
                            .detach();
                        }
                        field
                    });
                update_text(&field, node, focus, window, cx);
                self.inputs.insert(id, field);
            }
            "textarea" => {
                let field = prev.areas.remove(&id).unwrap_or_else(|| {
                    let field = cx.new(|cx| {
                        TextareaState::new(window, cx)
                            .auto_grow(3, 12)
                            .placeholder(node.hint.clone())
                    });
                    text_events(cx, id, &field, true);
                    let mut last = None;
                    cx.observe_in(&field, window, move |_, entity, window, cx| {
                        let state = entity.read(cx);
                        if !state.focus_handle(cx).is_focused(window) {
                            return;
                        }
                        let bytes = state.selected_range();
                        let range = (
                            state.text().offset_to_offset_utf16(bytes.start),
                            state.text().offset_to_offset_utf16(bytes.end),
                        );
                        if last.replace(range) != Some(range) {
                            dispatch(id, "selection", &format!("{},{}", range.0, range.1));
                        }
                    })
                    .detach();
                    field
                });
                update_text(&field, node, focus, window, cx);
                self.areas.insert(id, field);
            }
            "range" => {
                let (state, handle) = prev.ranges.remove(&id).unwrap_or_else(|| {
                    let state = cx.new(|_| SliderState::new());
                    cx.subscribe(&state, move |_, _, event: &SliderEvent, _| {
                        if let SliderEvent::Change(value) = event {
                            dispatch(id, "input", &value.to_string());
                        }
                    })
                    .detach();
                    (state, cx.focus_handle().tab_stop(true))
                });
                let (min, max, step, value) = slider_limits(node);
                state.update(cx, |s, cx| {
                    if s.min_value() != min {
                        s.set_min(min, window, cx);
                    }
                    if s.max_value() != max {
                        s.set_max(max, window, cx);
                    }
                    if s.step_value() != step {
                        s.set_step(step, window, cx);
                    }
                    if s.value().end() != value {
                        s.set_value(value, window, cx);
                    }
                });
                self.ranges.insert(id, (state, handle));
            }
            _ => {
                for child in &node.children {
                    self.collect(prev, child, focus, window, cx)
                }
            }
        }
    }
}

fn editor_keys(el: Div, node: &Node) -> Div {
    let (id, submit, shift) = (node.id, node.submit, node.shift);
    el.capture_action(move |event: &Enter, _, cx| {
        if submit && !event.secondary && event.shift == shift {
            cx.stop_propagation();
            dispatch(id, if shift { "shift-enter" } else { "enter" }, "");
        } else if event.secondary && !submit {
            cx.stop_propagation();
            dispatch(id, "preview", "");
        }
    })
    .capture_key_down(move |event, _, cx| {
        let mods = event.keystroke.modifiers;
        if submit || mods.shift || mods.alt || !(mods.platform || mods.control) {
            return;
        }
        let action = match event.keystroke.key.as_str() {
            "b" => "bold",
            "i" => "italic",
            _ => return,
        };
        cx.stop_propagation();
        if !event.is_held {
            dispatch(id, action, "");
        }
    })
}

impl Portal {
    pub(super) fn sync_fields(&mut self, root: &Node, window: &mut Window, cx: &mut Context<Self>) {
        let mut previous = std::mem::take(&mut self.fields);
        self.fields
            .collect(&mut previous, root, root.focus, window, cx);
    }

    fn find_menu(&self, node: &Node) -> Deferred {
        let id = node.id;
        let p = palette(self.theme);
        let choices = node.options.iter().enumerate().map(|(index, c)| {
            let hint = c.label != c.value && !c.value.starts_with('"');
            div()
                .id(("find-option", index))
                .role(Role::MenuItem)
                .aria_selected(c.selected)
                .aria_label(if hint {
                    format!("{} {}", c.label, c.value)
                } else {
                    c.label.clone()
                })
                .flex_none()
                .h(px(26.))
                .w_full()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .rounded_sm()
                .cursor_pointer()
                .hover(|row| row.bg(rgb(p.border)))
                .when(c.selected, |row| row.bg(rgb(p.selected)))
                .child(div().flex_1().truncate().child(c.label.clone()))
                .when(hint, |row| {
                    row.child(div().text_color(rgb(p.accent)).child(c.value.clone()))
                })
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    dispatch(id, "choose", &index.to_string());
                })
        });
        deferred(
            div()
                .absolute()
                .top(px(32.))
                .left_0()
                .w(px(290.))
                .p_1()
                .bg(rgb(p.panel))
                .border_1()
                .border_color(rgb(p.border))
                .rounded_md()
                .occlude()
                .shadow_lg()
                .child(
                    div()
                        .id(("find-options", id))
                        .flex()
                        .flex_col()
                        .h(px(26. * node.options.len().min(7) as f32))
                        .overflow_y_scroll()
                        .track_scroll(&self.fields.find_scroll)
                        .children(choices),
                ),
        )
    }

    pub(super) fn field(&self, node: &Node, window: &Window, cx: &Context<Self>) -> AnyElement {
        let id = node.id;
        let p = palette(self.theme);
        let ui = self.ui();
        let frame = |focus: FocusHandle| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w(px(100.))
                .flex_auto()
                .px_2()
                .py_1()
                .min_h(px(32.))
                .bg(rgb(p.panel))
                .border_1()
                .rounded_md()
                .border_color(rgb(if focus.is_focused(window) {
                    p.accent
                } else {
                    p.border
                }))
                .when(node.disabled, |el| el.opacity(0.55))
                .when(!node.disabled, |el| {
                    el.cursor_text()
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            if !focus.is_focused(window) {
                                focus.focus(window, cx);
                            }
                        })
                })
        };
        if let Some(field) = self.fields.inputs.get(&id) {
            let offering = node.has("session-find")
                && !node.options.is_empty()
                && can_suggest(field, window, cx);
            return frame(field.focus_handle(cx))
                .when(
                    node.has("session-find") && !offering && !node.options.is_empty(),
                    |el| el.capture_action(|_: &Enter, _, cx| cx.stop_propagation()),
                )
                .when(node.kind == "search", |el| {
                    el.child(ui.glyph(Glyph::Search.path(), 15., p.muted))
                })
                .when(offering, |el| {
                    el.relative()
                        .capture_key_down(move |event, _, cx| {
                            if event.keystroke.modifiers.modified() {
                                return;
                            }
                            let intent = match event.keystroke.key.as_str() {
                                "up" => "previous",
                                "down" => "next",
                                "escape" => "dismiss",
                                _ => return,
                            };
                            cx.stop_propagation();
                            dispatch(id, intent, "");
                        })
                        .child(self.find_menu(node))
                })
                .child(div().flex_1().min_w_0().child(field.clone()))
                .into_any_element();
        }
        if let Some(field) = self.fields.areas.get(&id) {
            return editor_keys(frame(field.focus_handle(cx)), node)
                .child(div().flex_1().min_w_0().child(field.clone()))
                .into_any_element();
        }
        if let Some((state, handle)) = self.fields.ranges.get(&id) {
            // Preserve the desktop player's four-pixel track and ten-pixel thumb.
            // Kit handles dragging, step rounding, focus keys and assistive actions.
            let disabled = node.disabled || node.readonly;
            let filled = relative(state.read(cx).percentage().end);
            let track = SliderIndicator::new(state)
                .absolute()
                .top(px(8.))
                .w_full()
                .h(px(4.))
                .rounded_full()
                .bg(rgb(p.border))
                .child(div().w(filled).h_full().rounded_full().bg(rgb(p.accent)));
            let thumb = SliderThumb::new(state)
                .disabled(disabled)
                .absolute()
                .left(filled)
                .ml(px(-5.))
                .top(px(5.))
                .size(px(10.))
                .rounded_full()
                .bg(rgb(p.accent));
            let control = Slider::new(state)
                .disabled(disabled)
                .accessibility_label(node.hint.clone())
                .min_w(px(if node.has("pwq-seek") { 160. } else { 80. }))
                .flex_1()
                .h(px(20.))
                .rounded_md()
                .child(
                    SliderTrack::new(state)
                        .disabled(disabled)
                        .relative()
                        .size_full()
                        .child(track)
                        .child(thumb),
                );
            return if disabled {
                control.opacity(0.55)
            } else {
                let control = control.track_focus(handle).cursor_pointer();
                if handle.is_focused(window) {
                    control.bg(rgb(p.selected))
                } else {
                    control
                }
            }
            .into_any_element();
        }
        choice(ui, node)
    }
}

fn choice(ui: Controls, node: &Node) -> AnyElement {
    let id = node.id;
    let key = ("portal-control", id);
    let enabled = !node.disabled && !node.readonly;
    match node.kind.as_str() {
        "checkbox" | "radio" => ui
            .checkbox(key, node.hint.clone(), node.checked)
            .when(node.kind == "radio", |b| {
                b.rounded_full().role(Role::RadioButton)
            })
            .when(!enabled, |b| b.tab_stop(false).opacity(0.55))
            .when(enabled, |b| {
                b.on_click(move |_, _, _| dispatch(id, "click", ""))
            })
            .into_any_element(),
        "select" if node.multiple => div()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(node.options.iter().enumerate().map(|(i, opt)| {
                let value = opt.value.clone();
                ui.choice(
                    (ElementId::from(key), i.to_string()),
                    opt.label.clone(),
                    None,
                    opt.selected,
                )
                .when(!enabled || opt.disabled, |b| {
                    b.tab_stop(false).opacity(0.55)
                })
                .when(enabled && !opt.disabled, |b| {
                    b.on_click(move |_, _, _| dispatch(id, "change", &value))
                })
            }))
            .into_any_element(),
        "select" => {
            let selected = node
                .options
                .iter()
                .find(|o| o.selected)
                .or_else(|| node.options.iter().find(|o| o.value == node.value));
            let label = selected.map_or_else(|| node.hint.clone(), |o| o.label.clone());
            let choices: Vec<_> = node.options.iter().filter(|o| !o.disabled).collect();
            if !enabled || choices.is_empty() {
                return ui.caption(label).opacity(0.7).into_any_element();
            }
            let index = choices
                .iter()
                .position(|o| o.selected)
                .or_else(|| choices.iter().position(|o| o.value == node.value))
                .unwrap_or(choices.len());
            let values: Vec<_> = choices.iter().map(|o| o.value.clone()).collect();
            ui.select(
                key,
                label,
                choices.iter().map(|o| o.label.clone()),
                index,
                move |i, _, _| {
                    if let Some(value) = values.get(i) {
                        dispatch(id, "change", value);
                    }
                },
            )
            .into_any_element()
        }
        "file" => ui
            .choice(
                key,
                if node.text.is_empty() {
                    "Choose file".to_string()
                } else {
                    node.text.clone()
                },
                Some(Glyph::Folder.path()),
                false,
            )
            .when(!enabled, |b| b.tab_stop(false).opacity(0.55))
            .when(enabled, |b| {
                b.on_click(move |_, _, _| dispatch(id, "click", ""))
            })
            .into_any_element(),
        _ => ui.caption(node.value.clone()).into_any_element(),
    }
}

fn slider_limits(node: &Node) -> (f32, f32, f32, f32) {
    let finite = |s: &str, fallback| {
        s.parse::<f32>()
            .ok()
            .filter(|v| v.is_finite())
            .unwrap_or(fallback)
    };
    let min = finite(&node.min, 0.);
    let max = finite(&node.max, 100.).max(min);
    let step = finite(&node.step, 1.);
    let value = finite(&node.value, min).clamp(min, max);
    (min, max, if step > 0. { step } else { 1. }, value)
}

#[cfg(test)]
mod tests {
    use super::{Node, is_field, replacement, slider_limits};

    #[test]
    fn controller_input_types_exclude_plain_text_and_hidden_fields() {
        for kind in [
            "email",
            "textinput",
            "search",
            "password",
            "textarea",
            "radio",
            "checkbox",
            "range",
            "file",
            "date",
            "datetime-local",
            "number",
            "select",
        ] {
            assert!(is_field(kind), "{kind}");
        }
        for kind in ["text", "hidden", "button", "script"] {
            assert!(!is_field(kind), "{kind}");
        }
    }
    #[test]
    fn login_secrets_never_come_back_from_a_refresh() {
        let mut n = Node {
            kind: "password".into(),
            checked: true,
            value: "synthetic".into(),
            ..Default::default()
        };
        assert_eq!(replacement(&n), None);
        n.checked = false;
        assert_eq!(replacement(&n), Some(""));
        n.kind = "search".into();
        assert_eq!(replacement(&n), Some("synthetic"));
    }

    #[test]
    fn media_seek_preserves_fractional_steps_and_clamps_unknown_durations() {
        let mut n = Node {
            kind: "range".into(),
            max: "3800.75".into(),
            step: "0.1".into(),
            value: "301.5".into(),
            ..Default::default()
        };
        assert_eq!(slider_limits(&n), (0., 3800.75, 0.1, 301.5));
        n.max = "1".into();
        assert_eq!(slider_limits(&n), (0., 1., 0.1, 1.));
        n.step = "0".into();
        n.max = "NaN".into();
        assert_eq!(slider_limits(&n), (0., 100., 1., 100.));
    }
}
