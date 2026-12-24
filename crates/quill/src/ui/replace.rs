//! Find filters the timeline. Replace has an independent preview of editable
//! dialogue in the selected session(s), unaffected by the timeline filter.
use super::*;
use quill_core::replace::Matches;

pub(super) struct Form {
    campaign: Uuid,
    session: Option<Uuid>,
    scope: String,
    find: Field,
    replacement: Field,
    _subscriptions: [Subscription; 2],
    case_sensitive: bool,
    matches: Matches,
    index: usize,
    confirming: bool,
    status: String,
}

impl Desktop {
    pub(super) fn open_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(campaign) = self.current_campaign() else {
            return;
        };
        let name = self
            .transcript
            .as_ref()
            .and_then(|data| data.sessions.iter().find(|s| Some(s.id) == self.session))
            .map_or_else(|| tr("All sessions").into(), |s| s.label());
        let scope = crate::i18n::tr_format!("{} · {name} · Dialogue only", [name], campaign.name);
        let campaign = campaign.id;
        let find = field(self.search.read(cx).as_str().to_owned(), cx);
        let replacement = field("", cx);
        let query = cx.subscribe(&find, |v, _, _: &TextChanged, cx| {
            v.scan_replacements(0, cx)
        });
        let edit = cx.subscribe(&replacement, |v, _, _: &TextChanged, cx| {
            if let Some(Dialog::Replace(form)) = &mut v.dialog {
                form.confirming = false;
                form.status.clear();
                v.error = None;
                cx.notify();
            }
        });
        window.focus(&find.focus_handle(cx), cx);
        self.dialog = Some(Dialog::Replace(Box::new(Form {
            campaign,
            session: self.session,
            scope,
            find,
            replacement,
            _subscriptions: [query, edit],
            case_sensitive: false,
            matches: Matches::default(),
            index: 0,
            confirming: false,
            status: String::new(),
        })));
        self.scan_replacements(0, cx);
    }

    fn scan_replacements(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(Dialog::Replace(form)) = &mut self.dialog else {
            return;
        };
        form.confirming = false;
        form.status.clear();
        self.error = None;
        let rows = self.transcript.iter().flat_map(|data| {
            data.display_rows(form.session)
                .filter(|line| line.foundry.is_none() && !data.binned.contains(&line.id))
                .map(|line| (line.session, line.id, line.text.as_str()))
        });
        form.matches = Matches::scan(rows, form.find.read(cx).as_str(), form.case_sensitive)
            .unwrap_or_else(|error| {
                self.error = Some(error.to_string());
                Matches::default()
            });
        form.index = if index < form.matches.count() {
            index
        } else {
            0
        };
        cx.notify();
    }

    pub(super) fn step_replacement(&mut self, previous: bool, cx: &mut Context<Self>) {
        let Some(Dialog::Replace(form)) = &mut self.dialog else {
            return;
        };
        let count = form.matches.count();
        if count > 0 {
            form.index = (form.index + if previous { count - 1 } else { 1 }) % count;
            form.confirming = false;
            cx.notify();
        }
    }

    fn apply_replace(&mut self, all: bool, cx: &mut Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let Some(Dialog::Replace(form)) = &mut self.dialog else {
            return;
        };
        cx.notify();
        if Some(form.campaign) != self.active
            || form.session != self.session
            || self.merging
            || self.importing_zip
        {
            self.error =
                Some(tr("Campaign or session unavailable. Reopen Find and Replace.").into());
            return;
        }
        let replacement = form.replacement.read(cx).as_str();
        let index = form.index;
        let changes = match form.matches.changes((!all).then_some(index), replacement) {
            Ok(changes) => changes,
            Err(error) => {
                self.error = Some(error.to_string());
                return;
            }
        };
        self.error = None;
        if changes.is_empty() {
            self.inform(tr("No text would change."), cx);
            return;
        }
        if all && !form.confirming {
            form.confirming = true;
            form.status = crate::i18n::tr_format!(
                "Change {} entries in this scope? A correction will be published for each.",
                [],
                changes.len()
            );
            return;
        }
        // Never search the new replacement again ahead of the next original hit.
        let next = if all {
            0
        } else {
            let inserted = Matches::scan(
                std::iter::once((changes[0].session, changes[0].id, replacement)),
                form.find.read(cx).as_str(),
                form.case_sensitive,
            )
            .map_or(0, |m| m.count());
            index + inserted
        };
        let result = library.replace_dialogue(form.session, &changes);
        self.refresh_sessions(changes.iter().map(|change| change.session), cx);
        self.scan_replacements(next, cx);
        if let Err(error) = result {
            self.error = Some(error.to_string());
        } else if all {
            self.inform(
                crate::i18n::tr_format!("Updated {} entries.", [], changes.len()),
                cx,
            );
        } else {
            self.inform(tr("Replaced one occurrence."), cx);
        }
    }

    pub(super) fn replace_form(&self, form: &Form, cx: &Context<Self>) -> Div {
        let count = form.matches.count();
        let replacement = form.replacement.read(cx).as_str();
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(label(form.scope.clone()).whitespace_normal());
        for (title, id, field) in [
            (tr("Find"), "replace-find", &form.find),
            (tr("Replace with"), "replace-with", &form.replacement),
        ] {
            panel = panel.child(setting_row(
                title,
                input(id, field, title).capture_action(cx.listener(
                    |v, action: &gpui_base::input::Enter, _, cx| {
                        cx.stop_propagation();
                        v.step_replacement(action.shift, cx);
                    },
                )),
            ));
        }
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    option_switch("match-case", tr("Match case"), form.case_sensitive)
                        .w(px(212.))
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(Dialog::Replace(form)) = &mut v.dialog {
                                form.case_sensitive = !form.case_sensitive;
                                v.scan_replacements(0, cx);
                            }
                        })),
                )
                .child(div().flex_1())
                .child(label(if count > 0 {
                    crate::i18n::tr_format!(
                        "{} of {count} · {} entries",
                        [count],
                        form.index + 1,
                        form.matches.entries()
                    )
                } else {
                    tr("No matches").into()
                }))
                .child(
                    tool_button("replace-prev", "previous.svg", tr("Previous match"))
                        .on_click(cx.listener(|v, _, _, cx| v.step_replacement(true, cx))),
                )
                .child(
                    tool_button("replace-next", "next.svg", tr("Next match"))
                        .on_click(cx.listener(|v, _, _, cx| v.step_replacement(false, cx))),
                ),
        );
        if let Some((id, prefix, matched, suffix)) = form.matches.preview(form.index) {
            if let Some(line) = self.line(id) {
                panel = panel.child(label(format!(
                    "{} · {} · {}",
                    store::day_label(line.time),
                    store::clock(line.time),
                    line.speaker
                )));
            }
            let after = if form.confirming {
                // Show every replacement in this particular row during confirmation.
                form.matches
                    .preview_all(form.index, replacement)
                    .unwrap_or_default()
            } else {
                format!("{prefix}{replacement}{suffix}")
            };
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .bg(color(BACKGROUND))
                    .rounded_md()
                    .p_2()
                    .child(
                        label(crate::i18n::tr_format!("Before · {matched}", [matched]))
                            .text_color(color(MUTED)),
                    )
                    .child(
                        div()
                            .whitespace_normal()
                            .child(format!("{prefix}{matched}{suffix}")),
                    )
                    .child(label(tr("After")).text_color(color(ACCENT)))
                    .child(div().whitespace_normal().child(after)),
            );
            panel = panel.child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(
                        button("replace-one", tr("Replace"))
                            .on_click(cx.listener(|v, _, _, cx| v.apply_replace(false, cx))),
                    )
                    .child(
                        button(
                            "replace-all",
                            if form.confirming {
                                tr("Confirm Replace All")
                            } else {
                                tr("Replace All…")
                            },
                        )
                        .text_color(color(if form.confirming { DANGER } else { ACCENT }))
                        .on_click(cx.listener(|v, _, _, cx| v.apply_replace(true, cx))),
                    ),
            );
        }
        panel.child(
            label(if form.status.is_empty() {
                tr("Enter finds the next match. Shift+Enter finds the previous one.").into()
            } else {
                form.status.clone()
            })
            .whitespace_normal(),
        )
    }
}
