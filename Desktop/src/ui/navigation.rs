//! Tab order for stacked views. The editor may be above Review Queue, which
//! in turn sits above the main transcript. Only the top layer is interactive.
use super::*;

pub(super) struct FocusScope {
    pub start: FocusHandle,
    end: FocusHandle,
}

impl FocusScope {
    pub fn new(cx: &Context<Desktop>) -> Self {
        Self {
            start: cx.focus_handle(),
            end: cx.focus_handle(),
        }
    }

    // A non-tab-stop after the last control lets Shift+Tab wrap backwards
    // without walking the potentially very long list behind the dialog.
    pub fn end(&self) -> Div {
        div().absolute().track_focus(&self.end)
    }
}

impl Desktop {
    fn top_scope(&self) -> Option<&FocusScope> {
        if self.dialog.is_some() {
            Some(&self.dialog_scope)
        } else if self.review_queue.is_some() {
            Some(&self.review_scope)
        } else {
            None
        }
    }

    pub(super) fn sync_focus(&mut self, window: &mut Window, cx: &Context<Self>) {
        let layer = (self.dialog.is_some(), self.review_queue.is_some());
        if self.focus_layer == layer {
            return;
        }
        self.focus_layer = layer;
        let this = cx.weak_entity();
        // Wait for the new controls to be mounted. An explicitly focused
        // field (for example the transcript editor) takes priority.
        window.on_next_frame(move |window, cx| {
            let Some(view) = this.upgrade() else { return };
            let view = view.read(cx);
            if view.menu.is_some() || view.focus_layer != layer {
                return;
            }
            let target = view.top_scope().map_or(&view.focus, |s| &s.start);
            if !target.contains_focused(window, cx) {
                window.focus(&target.clone(), cx);
            }
        });
    }

    pub(super) fn move_focus(&self, backwards: bool, window: &mut Window, cx: &mut Context<Self>) {
        let advance = |window: &mut Window, cx: &mut Context<Self>| {
            if backwards {
                window.focus_prev(cx)
            } else {
                window.focus_next(cx)
            }
        };
        advance(window, cx);
        if let Some(scope) = self.top_scope()
            && !scope.start.contains_focused(window, cx)
        {
            window.focus(if backwards { &scope.end } else { &scope.start }, cx);
            advance(window, cx);
            if !scope.start.contains_focused(window, cx) {
                window.focus(&scope.start, cx);
            }
        }
    }
}
