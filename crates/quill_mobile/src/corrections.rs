//! A single private, in-memory server speech correction. The native text
//! editor only stages fields. Publishing requires a separate explicit action.
use super::*;
use quill_sync::{Correction, CorrectionOutcome, Line};
use std::sync::mpsc::{Receiver, TryRecvError};

mod compare;

pub(super) const TAGS: [(&str, &str); 6] = [
    ("ic", "In Character"),
    ("ooc", "Out of Character"),
    ("narration", "Narration"),
    ("rules", "Rules"),
    ("table", "Table Talk"),
    ("unclassified", "Unclassified"),
];
pub(super) fn classification(tag: &str) -> &'static str {
    TAGS.iter()
        .find(|(wire, _)| *wire == tag && *wire != "unclassified")
        .map_or("", |(_, label)| tr(label))
}

#[derive(Clone, Copy, PartialEq)]
enum Field {
    Speaker,
    Actor,
    Text,
}

pub(super) struct Editor {
    draft: Correction,
    index: Option<usize>,
    pending: Option<(u64, Field)>,
    reply: Option<Receiver<CorrectionOutcome>>,
    outcome: Option<CorrectionOutcome>,
    discard: bool,
    review: Option<compare::Review>,
}

impl Editor {
    fn value(&self, field: Field) -> (&'static str, &str) {
        match field {
            Field::Speaker => (tr("Speaker"), &self.draft.speaker),
            Field::Actor => (tr("Actor"), &self.draft.actor),
            Field::Text => (
                tr(if self.draft.colour().is_some() {
                    "Highlight note"
                } else {
                    "Text"
                }),
                &self.draft.text,
            ),
        }
    }

    fn prompt(&mut self, field: Field) {
        #[cfg(target_os = "android")]
        {
            let token = uuid::Uuid::new_v4().as_u128() as u64;
            let (name, value) = self.value(field);
            if android::edit(token, name, value, field == Field::Text) {
                self.pending = Some((token, field));
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = field;
    }

    pub(super) fn receive(&mut self, token: u64, value: Option<&str>) -> bool {
        let Some((expected, field)) = self.pending else {
            return false;
        };
        if expected != token {
            return false;
        }
        self.pending = None;
        if let Some(value) = value {
            let target = match field {
                Field::Speaker => &mut self.draft.speaker,
                Field::Actor => &mut self.draft.actor,
                Field::Text => &mut self.draft.text,
            };
            *target = value.trim().into();
        }
        true
    }
}

impl Reader {
    pub(super) fn open_correction(&mut self, draft: Correction, index: Option<usize>) {
        self.dialog = Some(Dialog::Correction(Box::new(Editor {
            draft,
            index,
            pending: None,
            reply: None,
            outcome: None,
            discard: false,
            review: None,
        })));
    }

    fn set_server_swatch(&mut self, colour: u8) {
        if let Some(Dialog::Correction(editor)) = &mut self.dialog {
            editor.draft.set_colour(colour);
        }
    }

    pub(super) fn edit_pencil(
        index: usize,
        entries: &Arc<Vec<Line>>,
        owner: &gpui::Entity<Self>,
    ) -> impl IntoElement + use<> {
        const PENCIL: &[u8] = br#"<svg viewBox="0 0 24 24" xmlns="http://www.w3.org/2000/svg"><path fill="none" stroke="black" stroke-width="2" stroke-linejoin="round" d="M4 20l1-5L17 3l4 4L9 19zM14 6l4 4"/></svg>"#;
        let snapshot = Arc::clone(entries);
        let owner = owner.clone();
        div()
            .id(("edit-line", index))
            .role(Role::Button)
            .aria_label(format!(
                "{} · {} · {}",
                tr("Edit entry"),
                entries[index].speaker,
                entries[index].time
            ))
            .size(px(48.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .child(svg().data(PENCIL).size(px(20.)).text_color(rgb(GOLD)))
            .on_click(move |_, _, cx| {
                owner.update(cx, |reader, cx| {
                    if matches!(reader.page, Page::Transcript | Page::Review)
                        && reader.dialog.is_none()
                        && !reader.drawer
                        && reader.remote
                        && Arc::ptr_eq(&snapshot, &reader.state.lines)
                        && let Some(draft) = reader.state.correction(index)
                    {
                        reader.open_correction(draft, Some(index));
                        cx.notify();
                    }
                })
            })
    }

    pub(super) fn cancel_correction(&mut self) {
        if let Some(Dialog::Correction(edit)) = &mut self.dialog {
            if edit.reply.is_some() || edit.review.take().is_some() {
                return;
            }
            if edit.draft.changed(&self.state) || !edit.draft.current(&self.state) {
                edit.discard = !edit.discard;
            } else {
                self.dialog = None;
            }
        }
    }

    pub(super) fn poll_correction(&mut self) -> bool {
        let Some(Dialog::Correction(edit)) = &mut self.dialog else {
            return false;
        };
        if edit
            .review
            .as_ref()
            .is_some_and(|r| !r.server.current(&self.state))
        {
            edit.review = None;
            return true;
        }
        let Some(reply) = &edit.reply else {
            return false;
        };
        match reply.try_recv() {
            Ok(CorrectionOutcome::Saved) => self.dialog = None,
            Err(TryRecvError::Empty) => return false,
            result => {
                edit.outcome = Some(result.unwrap_or(CorrectionOutcome::Unavailable));
                edit.reply = None;
            }
        }
        true
    }

    pub(super) fn correction_sheet(
        &self,
        mut sheet: Div,
        edit: &Editor,
        cx: &Context<Self>,
    ) -> Div {
        if edit.discard {
            return sheet
                .child(title(tr("Discard unsaved changes?")))
                .child(Self::button(
                    "keep-draft",
                    tr("Keep draft"),
                    true,
                    cx,
                    Self::cancel_correction,
                ))
                .child(Self::button(
                    "discard",
                    tr("Discard draft"),
                    false,
                    cx,
                    |s| s.dialog = None,
                ));
        }
        sheet = sheet
            .child(title(tr(if edit.draft.colour().is_some() {
                "Highlight"
            } else {
                "Edit entry"
            })))
            .child(label(tr("Private draft")));
        if edit.reply.is_some() {
            return sheet.child(tr("Saving…"));
        }
        if let Some(review) = &edit.review {
            return self.compare_sheet(sheet, edit, review, cx);
        }
        let current = edit.draft.current(&self.state);
        if let Some(outcome) = edit.outcome {
            sheet = sheet.child(label(tr(if outcome == CorrectionOutcome::Conflict {
                "The session changed. Review the latest edits."
            } else {
                "Could not save. Check access and compare the latest material and source before retrying."
            })));
        } else if !current {
            sheet = sheet.child(label(tr("The session changed. Review the latest edits.")));
        }
        if !current && edit.pending.is_none() && edit.draft.latest_for_review(&self.state).is_some()
        {
            sheet = sheet.child(Self::button(
                "compare-correction",
                tr("Compare"),
                true,
                cx,
                Self::begin_comparison,
            ));
        }
        for (i, field) in [Field::Speaker, Field::Actor, Field::Text]
            .into_iter()
            .enumerate()
        {
            if edit.draft.colour().is_some() && field != Field::Text {
                continue;
            }
            let (name, value) = edit.value(field);
            let display = if field == Field::Actor && value.is_empty() {
                tr("No actor")
            } else {
                value
            };
            sheet = sheet.child(
                div()
                    .id(("edit-field", i))
                    .role(Role::Button)
                    .aria_label(format!("{name} · {display}"))
                    .bg(rgb(PAGE))
                    .min_h(px(48.))
                    .rounded_md()
                    .p_2()
                    .child(label(name))
                    .child(display.to_owned())
                    .on_click(cx.listener(move |s, _, _, _| {
                        if let Some(Dialog::Correction(edit)) = &mut s.dialog {
                            edit.prompt(field);
                        }
                    })),
            );
        }
        if let Some(colour) = edit.draft.colour() {
            sheet = self
                .swatches(
                    sheet.child(label(tr("Highlight colour"))),
                    colour,
                    cx,
                    Self::set_server_swatch,
                )
                .child(Self::button(
                    "reset-server-swatch",
                    tr("Theme quill"),
                    colour == 0,
                    cx,
                    |s| s.set_server_swatch(0),
                ));
        } else {
            sheet = sheet.child(label(tr("Classification"))).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1()
                    .children(TAGS.iter().map(|&(value, name)| {
                        Self::button(value, tr(name), edit.draft.tag == value, cx, move |s| {
                            if let Some(Dialog::Correction(edit)) = &mut s.dialog {
                                edit.draft.tag = value.to_owned();
                            }
                        })
                    })),
            );
            if current
                && !edit.draft.changed(&self.state)
                && let Some(index) = edit.index
            {
                sheet = sheet.child(Self::button(
                    "new-server-highlight",
                    format!("+ {}", tr("Highlight")),
                    false,
                    cx,
                    move |s| {
                        if let Some(Dialog::Correction(edit)) = &s.dialog
                            && edit.index == Some(index)
                            && edit.draft.current(&s.state)
                            && !edit.draft.changed(&s.state)
                            && let Some(draft) = s.state.new_highlight(index)
                        {
                            s.open_correction(draft, None);
                        }
                    },
                ));
            }
        }
        if current && edit.draft.valid() && edit.draft.changed(&self.state) {
            sheet = sheet.child(Self::button(
                "send-edit",
                tr("Save to server"),
                true,
                cx,
                |s| {
                    if let Some(Dialog::Correction(edit)) = &mut s.dialog
                        && let Some(client) = &s.client
                        && edit.reply.is_none()
                        && edit.draft.current(&s.state)
                    {
                        edit.reply = Some(client.save_correction(edit.draft.clone()));
                    }
                },
            ));
        }
        sheet.child(Self::button(
            "cancel-edit",
            tr("Cancel"),
            false,
            cx,
            Self::cancel_correction,
        ))
    }
}
