//! GPUI Kit mounts its editors with a Window. Dialog models and their initial
//! values can be prepared before their first frame, including from async tasks.
use super::*;
use gpui::{App, EventEmitter, IntoElement, RenderOnce};
use gpui_base::input::{Enter, InputEvent, InputState, TextareaState};

pub(super) fn submits_edit(action: &Enter, shift_submits: bool) -> bool {
    !action.secondary && action.shift == shift_submits
}

pub(super) type Field = Entity<FieldState>;
pub(super) struct TextChanged;
impl EventEmitter<TextChanged> for FieldState {}

enum Editor {
    Single(Entity<InputState>),
    Multi(Entity<TextareaState>),
}

pub(super) struct FieldState {
    value: String,
    focus: FocusHandle,
    editor: Option<Editor>,
    subscription: Option<Subscription>,
    hint: &'static str,
    pending: bool,
    masked: bool,
}

pub(super) fn field(value: impl Into<String>, cx: &mut Context<Desktop>) -> Field {
    cx.new(|cx| FieldState {
        value: value.into(),
        focus: cx.focus_handle(),
        editor: None,
        subscription: None,
        hint: "",
        pending: false,
        masked: false,
    })
}

pub(super) fn password_field(cx: &mut Context<Desktop>) -> Field {
    let value = field("", cx);
    value.update(cx, |v, _| v.masked = true);
    value
}

impl Focusable for FieldState {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        match &self.editor {
            Some(Editor::Single(e)) => e.focus_handle(cx),
            Some(Editor::Multi(e)) => e.focus_handle(cx),
            None => self.focus.clone(),
        }
    }
}

impl FieldState {
    pub(super) fn focus_search(&self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle(cx), cx);
        if let Some(Editor::Single(editor)) = &self.editor {
            editor.update(cx, |state, cx| state.select_all(window, cx));
        }
    }

    pub(super) fn at_end(&self, cx: &App) -> bool {
        matches!(&self.editor, Some(Editor::Single(e)) if e.read(cx).selected_range() == (self.value.len()..self.value.len()))
    }

    pub(super) fn complete(&mut self, value: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Editor::Single(e)) = &self.editor {
            e.update(cx, |state, cx| state.replace_all(value.clone(), window, cx));
            self.value = value;
            cx.notify();
        }
    }

    pub(super) fn as_str(&self) -> &str {
        &self.value
    }

    pub(super) fn emplace(&mut self, value: &str, cx: &mut Context<Self>) {
        if self.value != value {
            self.value = value.to_owned();
            self.pending = true;
            cx.emit(TextChanged);
            cx.notify();
        }
    }

    pub(super) fn passage(&self) -> Option<&Entity<TextareaState>> {
        match &self.editor {
            Some(Editor::Multi(e)) => Some(e),
            _ => None,
        }
    }

    pub(super) fn selected_range(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<std::ops::Range<usize>> {
        let Some(Editor::Multi(e)) = &self.editor else {
            return None;
        };
        e.update(cx, |state, cx| state.selected_text_range(true, window, cx))
            .map(|s| s.range)
    }

    fn mount(
        &mut self,
        view: &FieldView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.hint != view.hint {
            self.hint = view.hint;
            match &self.editor {
                Some(Editor::Single(e)) => {
                    e.update(cx, |s, cx| s.set_placeholder(view.hint, window, cx))
                }
                Some(Editor::Multi(e)) => {
                    e.update(cx, |s, cx| s.set_placeholder(view.hint, window, cx))
                }
                None => (),
            }
        }
        if self.editor.is_none() {
            let focused = self.focus.is_focused(window);
            let editor = if view.multiline {
                let e = cx.new(|cx| {
                    let mut state = TextareaState::new(window, cx)
                        .default_value(self.value.clone())
                        .placeholder(view.hint)
                        .auto_grow(view.rows.0, view.rows.1);
                    state.set_readonly(view.readonly, cx);
                    state
                });
                if !view.readonly {
                    self.subscription =
                        Some(cx.subscribe(&e, |field, e, event: &InputEvent, cx| {
                            if matches!(event, InputEvent::Change) {
                                field.value = e.read(cx).value().to_string();
                                cx.emit(TextChanged);
                            }
                        }));
                }
                Editor::Multi(e)
            } else {
                let e = cx.new(|cx| {
                    InputState::new(window, cx)
                        .masked(self.masked)
                        .default_value(self.value.clone())
                        .placeholder(view.hint)
                });
                self.subscription = Some(cx.subscribe(&e, |field, e, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        field.value = e.read(cx).value().to_string();
                        cx.emit(TextChanged);
                    }
                }));
                Editor::Single(e)
            };
            self.editor = Some(editor);
            self.pending = false;
            if focused {
                window.focus(&self.focus_handle(cx), cx);
            }
        }
        let pending = std::mem::take(&mut self.pending);
        match self
            .editor
            .as_ref()
            .expect("Editor initialized above on first render")
        {
            Editor::Single(e) => {
                if pending {
                    e.update(cx, |s, cx| s.set_value(self.value.clone(), window, cx));
                }
                e.clone().into_any_element()
            }
            Editor::Multi(e) => {
                if pending {
                    e.update(cx, |s, cx| s.set_value(self.value.clone(), window, cx));
                }
                e.clone().into_any_element()
            }
        }
    }
}

#[derive(IntoElement)]
pub(super) struct FieldView {
    state: Field,
    hint: &'static str,
    multiline: bool,
    readonly: bool,
    rows: (usize, usize),
}

impl RenderOnce for FieldView {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        self.state
            .update(cx, |field, cx| field.mount(&self, window, cx))
    }
}

pub(super) fn field_view(
    state: &Field,
    hint: &'static str,
    multiline: bool,
    readonly: bool,
) -> FieldView {
    FieldView {
        state: state.clone(),
        hint,
        multiline,
        readonly,
        rows: (1, if readonly { 1000 } else { 12 }),
    }
}

pub(super) fn highlight_note(state: &Field) -> FieldView {
    FieldView {
        rows: (3, 12),
        ..field_view(state, tr("Add a note…"), true, false)
    }
}

pub(super) fn assistant_prompt(state: &Field) -> FieldView {
    FieldView {
        rows: (2, 6),
        ..field_view(state, tr("Ask about this campaign…"), true, false)
    }
}

pub(super) fn input(
    id: impl Into<gpui::ElementId>,
    state: &Field,
    hint: &'static str,
) -> Stateful<Div> {
    div()
        .id(id)
        .aria_label(hint)
        .text_color(color(TEXT))
        .bg(color(BACKGROUND))
        .border_1()
        .border_color(color(BORDER))
        .rounded_md()
        .px_2()
        .py(px(3.))
        .text_size(ui_px(13.))
        .line_height(ui_px(18.))
        .w_full()
        .child(field_view(state, hint, false, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_configured_primary_enter_submits() {
        for shift_submits in [false, true] {
            for shift in [false, true] {
                let enter = Enter {
                    shift,
                    secondary: false,
                };
                assert_eq!(submits_edit(&enter, shift_submits), shift == shift_submits);
                assert!(!submits_edit(
                    &Enter {
                        shift,
                        secondary: true
                    },
                    shift_submits
                ));
            }
        }
    }
}
