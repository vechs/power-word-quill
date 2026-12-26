use super::*;
use quill_core::revisions::{self, Version};
pub(super) use store::RevisionStack as Stack;

impl Desktop {
    pub(super) fn merge_selection(&mut self, cx: &mut Context<Self>) {
        let ids = self.selection.ids().clone();
        self.merge_entries(self.session, &ids, cx);
    }

    pub(super) fn merge_entries(
        &mut self,
        session: Option<Uuid>,
        ids: &BTreeSet<Uuid>,
        cx: &mut Context<Self>,
    ) -> Option<Uuid> {
        if self.merging || self.importing_zip {
            return None;
        }
        let (transcript, library) = (self.transcript.as_ref()?, self.library()?);
        let selected = transcript.selected_rows(session, ids);
        let rows = self.result(selected, cx)?;
        let anchor = rows.first()?;
        if rows.len() < 2
            || rows.len() != ids.len()
            || rows.iter().any(|line| !line.shares_panel(anchor))
        {
            self.error =
                Some(tr("Choose consecutive entries from one session, speaker and actor.").into());
            cx.notify();
            return None;
        }
        let id = anchor.id;
        let session = anchor.session;
        let entries: Vec<_> = rows.iter().collect();
        let edit = self.result(library.merge_entries(&entries), cx)?;
        self.record_revision(edit);
        self.selection = Default::default();
        self.error = None;
        self.menu = None;
        self.refresh_sessions([session], cx);
        self.seek_entry(id, cx);
        Some(id)
    }

    pub(super) fn record_revision(&mut self, edit: store::Revision) {
        self.nav.offer_undo = false;
        if let Some(campaign) = self.active {
            self.revision_stack.record(campaign, edit);
        }
    }

    pub(super) fn step_revision(&mut self, redo: bool, cx: &mut Context<Self>) {
        if self.merging
            || self.importing_zip
            || self.dialog.is_some()
            || self.workspace != Workspace::Sessions
        {
            return;
        }
        let (Some(data), Some(library)) = (&self.transcript, self.library()) else {
            return;
        };
        let Some(campaign) = self.active else { return };
        let result = self
            .revision_stack
            .step(campaign, self.session, &library, data, redo);
        let Some(action) = self.result(result, cx) else {
            return;
        };
        let Some((session, id)) = action else {
            self.inform(
                if redo {
                    tr("Nothing to redo")
                } else {
                    tr("Nothing to undo")
                },
                cx,
            );
            return;
        };
        self.selection = Default::default();
        self.error = None;
        self.menu = None;
        self.refresh_sessions([session], cx);
        if let Some(audio) = &mut self.playback
            && audio.session == session
        {
            audio.wave.reset_seek();
            audio.wave.selected = Some(id);
        }
        self.nav.offer_undo = false;
        if self.review_visible() {
            self.open_review_queue(cx);
        } else {
            self.seek_entry(id, cx);
        }
    }

    pub(super) fn revision_history(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let (Some(line), Some(library)) = (self.line(id), self.library()) else {
            return;
        };
        let result = revisions::history(&library.folder, line.session, id);
        if let Some(versions) = self.result(result, cx) {
            self.menu = None;
            self.error = None;
            self.dialog = Some(Dialog::History { id, versions });
        }
    }

    fn restore_revision(&mut self, seq: u64, action: &str, cx: &mut Context<Self>) {
        let Some(Dialog::History { id, versions }) = &self.dialog else {
            return;
        };
        let id = *id;
        let (Some(current), Some(line), Some(library)) =
            (versions.last(), self.line(id), self.library())
        else {
            return;
        };
        if self.merging
            || self.importing_zip
            || self
                .transcript
                .as_ref()
                .is_none_or(|t| t.binned.contains(&id))
        {
            return;
        }
        let session = line.session;
        let result =
            revisions::restore(&library.folder, session, id, seq, current.seq).and_then(|next| {
                library.correct(&line, next.patch(current, &format!("{action} #{seq}")))
            });
        if self.result(result, cx).is_some() {
            self.refresh_sessions([session], cx);
            self.revision_history(id, cx);
        }
    }

    fn undo_revision_group(&mut self, group: Uuid, redo: bool, cx: &mut Context<Self>) {
        let Some(Dialog::History { id, .. }) = &self.dialog else {
            return;
        };
        let id = *id;
        let (Some(line), Some(library)) = (self.line(id), self.library()) else {
            return;
        };
        if self.merging || self.importing_zip {
            return;
        }
        let session = line.session;
        let result = library.undo_group(session, group, redo);
        if self.result(result, cx).is_some() {
            self.refresh_sessions([session], cx);
            self.revision_history(id, cx);
        }
    }

    pub(super) fn history_form(&self, versions: &[Version], cx: &Context<Self>) -> Div {
        let Some(current) = versions.last() else {
            return label(tr("No recorded revisions for this entry."));
        };
        let mut form = div().flex().flex_col().gap_3().child(
            label(tr(
                "Restore appends a correction and keeps previous versions and recording positions.",
            ))
            .whitespace_normal(),
        );
        if let Some(group) = current.batch {
            let redo = current.source == "Undo group";
            form = form.child(
                button(
                    "undo-group",
                    if redo {
                        tr("Redo group in session")
                    } else {
                        tr("Undo group in session")
                    },
                )
                .on_click(cx.listener(move |v, _, _, cx| v.undo_revision_group(group, redo, cx))),
            );
        }
        if versions.len() > 1 {
            let seq = versions[versions.len() - 2].seq;
            let action = if current.source.starts_with("Undo #") {
                "Redo"
            } else {
                "Undo"
            };
            form = form.child(
                button("undo-revision", tr(action))
                    .on_click(cx.listener(move |v, _, _, cx| v.restore_revision(seq, action, cx))),
            );
        }
        form.children(versions.iter().rev().map(|version| {
            let seq = version.seq;
            let actor = version
                .actor
                .as_ref()
                .map_or(String::new(), |a| format!(" · {a}"));
            let header = format!(
                "#{seq} · {} · {} · {}{actor} · {}",
                i18n::revision_label(&version.source),
                store::clock(version.time),
                version.speaker,
                tags::name(&version.tag)
            );
            card()
                .p_3()
                .flex_none()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(label(header).flex_1().whitespace_normal())
                        .when(seq == current.seq, |v| {
                            v.child(label(tr("Current")).text_color(color(ACCENT)))
                        })
                        .when(
                            version.text != current.text
                                || version.tag != current.tag
                                || version.actor != current.actor
                                || version.speaker != current.speaker
                                || version.timing != current.timing
                                || version.merged_refs != current.merged_refs,
                            |v| {
                                v.child(
                                    button(
                                        SharedString::from(format!("restore-version-{seq}")),
                                        tr("Restore"),
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| v.restore_revision(seq, "Restore", cx),
                                    )),
                                )
                            },
                        ),
                )
                .child(div().whitespace_normal().child(version.text.clone()))
        }))
    }
}
