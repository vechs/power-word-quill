//! A message owns its close button. Dismissing one never closes its parent
//! sheet, stops a capture, or changes a service's actual status.
use super::*;

pub(super) struct Banner;

impl Banner {
    pub(super) fn render(
        id: &'static str,
        text: &str,
        warning: bool,
        cx: &Context<Desktop>,
        dismiss: impl Fn(&mut Desktop) + 'static,
    ) -> Div {
        let text = i18n::diagnostic(text);
        let tint = if warning { DANGER } else { ACCENT };
        div()
            .relative()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .min_h(px(34.))
            .py_1()
            .pl_3()
            .pr(px(38.))
            .rounded_md()
            .bg(color(SIDEBAR))
            .border_1()
            .border_color(color(tint))
            .child(
                label(text.clone())
                    .id(SharedString::from(format!("banner-{id}")))
                    .role(if warning { Role::Alert } else { Role::Status })
                    .aria_label(text)
                    .text_color(color(TEXT))
                    .min_w_0()
                    .flex_1()
                    .whitespace_normal()
                    .overflow_hidden(),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(6.))
                    .flex()
                    .items_center()
                    .child(
                        tool_button(id, "window-close.svg", tr("Dismiss message")).on_click(
                            cx.listener(move |view, _, window, cx| {
                                cx.stop_propagation();
                                dismiss(view);
                                let scope = if view.dialog.is_some() {
                                    &view.dialog_scope.start
                                } else if view.review_visible() {
                                    &view.review_scope.start
                                } else {
                                    &view.focus
                                };
                                window.focus(scope, cx);
                                cx.notify();
                            }),
                        ),
                    ),
            )
    }
}

impl Desktop {
    pub(super) fn inform(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.nav.offer_undo = false;
        self.notice = Some((text.into(), Instant::now()));
        cx.notify();
    }

    pub(super) fn expire_notice(&mut self, cx: &mut Context<Self>) {
        if !self.settings.keep_notices
            && self
                .notice
                .as_ref()
                .is_some_and(|(_, at)| at.elapsed() >= Duration::from_secs(8))
        {
            self.notice = None;
            cx.notify();
        }
    }

    // Only mount on the topmost interactive surface.
    pub(super) fn message_banner(&self, cx: &Context<Self>) -> Option<Div> {
        if let Some(error) = &self.error {
            Some(Banner::render("dismiss-error", error, true, cx, |v| {
                v.error = None;
                v.notice = None;
            }))
        } else {
            self.notice.as_ref().map(|(text, _)| {
                Banner::render("dismiss-notice", text, false, cx, |v| v.notice = None).when(
                    self.nav.offer_undo
                        && self.dialog.is_none()
                        && self.workspace == Workspace::Sessions,
                    |b| {
                        b.child(button("undo-cascade", tr("Undo")).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.notice = None;
                                v.step_revision(false, cx);
                                cx.notify();
                            },
                        )))
                    },
                )
            })
        }
    }
}
