//! Find filters the timeline. Replace has an independent preview of editable
//! dialogue in the selected session(s), unaffected by the timeline filter.
use super::*;
use quill_core::{replace::Matches, storage::Index};
use std::collections::HashSet;

fn scan_rows(
    data: &Transcript,
    session: Option<Uuid>,
    query: &str,
    case_sensitive: bool,
) -> StorageResult<Matches> {
    let rows = data
        .display_rows(session)
        .filter(|line| line.foundry.is_none() && !data.binned.contains(&line.id))
        .map(|line| (line.session, line.id, line.text.as_str()));
    Matches::scan(rows, query, case_sensitive)
}

// Open the cursor only for this pass. Dropping the query task must never
// leave a snapshot pinned while the user reviews or confirms replacements.
fn scan_archive(
    library: &Library,
    session: Option<Uuid>,
    visible: Option<&HashSet<Uuid>>,
    query: &str,
    case_sensitive: bool,
) -> StorageResult<Matches> {
    let index = match session {
        Some(id) => Index::open_session(&library.folder, id),
        None => Index::open(&library.folder),
    };
    let result = index.and_then(|index| {
        Matches::scan_with(query, case_sensitive, |add| {
            index.visit_dialogue(|session, id, text| {
                if visible.is_none_or(|allowed| allowed.contains(&id)) {
                    add(session, id, text);
                }
                Ok(())
            })
        })
    });
    result.or_else(|_| {
        let data = match session {
            Some(id) => library.load_session_view(id)?,
            None => library.load_view()?,
        };
        scan_rows(&data, session, query, case_sensitive)
    })
}

pub(super) struct Form {
    campaign: Uuid,
    session: Option<Uuid>,
    scope: String,
    find: Field,
    replacement: Field,
    _subscriptions: [Subscription; 2],
    case_sensitive: bool,
    matches: Matches,
    pending: Option<Task<()>>,
    visible: Option<Arc<HashSet<Uuid>>>,
    index: usize,
    confirming: bool,
    status: String,
}

impl Form {
    fn set_matches(&mut self, matches: Matches, index: usize) {
        self.index = if index < matches.count() { index } else { 0 };
        self.matches = matches;
    }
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
        // Only merged copies can be hidden by display order in All Sessions.
        // Keep that scope fixed through the preview. Writes recheck it.
        let visible = self.transcript.as_ref().and_then(|data| {
            (self.session.is_none()
                && data.pages.is_some()
                && data.sessions.iter().any(|s| s.merged_name.is_some()))
            .then(|| {
                Arc::new(
                    data.display_indices(None)
                        .map(|i| data.directory()[i].id)
                        .chain(data.lines.iter().map(|line| line.id))
                        .collect(),
                )
            })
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
            pending: None,
            visible,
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
        form.pending = None;
        form.matches = Matches::default();
        form.index = 0;
        cx.notify();
        let query = form.find.read(cx).as_str();
        let Some(data) = &self.transcript else { return };
        if query.is_empty() {
            return;
        }
        let session = form.session;
        let case_sensitive = form.case_sensitive;
        let Some(pages) = &data.pages else {
            match scan_rows(data, session, query, case_sensitive) {
                Ok(matches) => form.set_matches(matches, index),
                Err(error) => self.error = Some(error.to_string()),
            }
            return;
        };
        let query = query.to_owned();
        let visible = form.visible.as_ref().map(Arc::clone);
        let library = pages.library.clone();
        let campaign = form.campaign;
        let runtime = self.runtime.clone();
        // Replacing this task cancels both the timer and delivery of an older
        // result. The worker only keeps rows with literal matches.
        form.pending = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let worker = runtime.spawn_blocking(move || {
                scan_archive(
                    &library,
                    session,
                    visible.as_deref(),
                    &query,
                    case_sensitive,
                )
                .map_err(|error| error.to_string())
            });
            let result = worker.await.map_err(|e| e.to_string()).and_then(|m| m);
            let _ = this.update(cx, |v, cx| {
                let Some(Dialog::Replace(current)) = &mut v.dialog else {
                    return;
                };
                if current.campaign != campaign
                    || v.active != Some(campaign)
                    || v.session != session
                {
                    return;
                }
                current.pending = None;
                match result {
                    Ok(matches) => current.set_matches(matches, index),
                    Err(error) => v.error = Some(error),
                }
                cx.notify();
            });
        }));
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
                .child(label(if form.pending.is_some() {
                    tr("Searching…").into()
                } else if count > 0 {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexed_replacement_scan_preserves_scope_and_visibility() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let sessions = [Uuid::new_v4(), Uuid::new_v4()];
        let mut visible = HashSet::new();
        for session in sessions {
            library.package(session)?;
            let mut feed = Feed::open(&library, session)?;
            for i in 0..3 {
                let line: Line = serde_json::from_value(json!({
                    "id":Uuid::new_v4(),"session":session,"sessionStart":1.,
                    "time":i+2,"speaker":"Robin","source":"Discord","text":"Écho écho"
                }))?;
                feed.speech(&line, 0.)?;
                if i == 2 {
                    library.set_line_bin(&line, true)?;
                }
                if i != 1 {
                    visible.insert(line.id);
                }
            }
            feed.publish_due(100.)?;
        }
        let all = scan_archive(&library, None, None, "Écho", false)?;
        assert_eq!((all.entries(), all.count()), (4, 8));
        let scoped = scan_archive(&library, Some(sessions[0]), None, "Écho", true)?;
        assert_eq!((scoped.entries(), scoped.count()), (2, 2));
        let filtered = scan_archive(&library, None, Some(&visible), "écho", false)?;
        assert_eq!((filtered.entries(), filtered.count()), (2, 4));
        assert!(
            filtered
                .changes(None, "echo")?
                .iter()
                .all(|ch| visible.contains(&ch.id))
        );
        Ok(())
    }
}
