//! Compare a private correction with a freshly authorised revision. Only
//! individual choices pass into the next draft. The Save action stays separate.
use super::*;
use quill_sync::CorrectionField as Choice;

pub(super) struct Review {
    pub(super) server: Correction,
    selected: Vec<Choice>,
}

fn description(field: Choice, draft: &Correction) -> (&'static str, String) {
    match field {
        Choice::Speaker => (tr("Speaker"), draft.speaker.clone()),
        Choice::Actor => (
            tr("Actor"),
            if draft.actor.is_empty() {
                tr("No actor").into()
            } else {
                format!("“{}”", draft.actor)
            },
        ),
        Choice::Text => (
            tr(if draft.colour().is_some() {
                "Highlight note"
            } else {
                "Text"
            }),
            draft.text.clone(),
        ),
        Choice::Tag => (
            tr("Classification"),
            TAGS.iter()
                .find(|(tag, _)| *tag == draft.tag)
                .map_or_else(|| draft.tag.clone(), |(_, label)| tr(label).into()),
        ),
        Choice::Colour => (
            tr("Colour"),
            match draft.colour() {
                Some(n @ 1..=10) => n.to_string(),
                _ => tr("Theme quill").into(),
            },
        ),
    }
}

impl Reader {
    pub(super) fn begin_comparison(&mut self) {
        if let Some(Dialog::Correction(edit)) = &mut self.dialog
            && edit.pending.is_none()
            && edit.reply.is_none()
            && edit.discard.is_none()
            && let Some(server) = edit.draft.latest_for_review(&self.state)
        {
            edit.review = Some(Review {
                server,
                selected: Vec::new(),
            });
        }
    }

    fn apply_comparison(&mut self) {
        if let Some(Dialog::Correction(edit)) = &self.dialog
            && let Some(review) = &edit.review
            && let Some(draft) =
                edit.draft
                    .stage_fields(&self.state, &review.server, &review.selected)
        {
            // The original row index may have moved while the draft was open.
            self.open_correction(draft, None);
        }
    }

    pub(super) fn compare_sheet(
        &self,
        mut sheet: Div,
        edit: &Editor,
        review: &Review,
        cx: &Context<Self>,
    ) -> Div {
        let cancel = Self::button("stop-comparing", tr("Back"), false, cx, |r| {
            if let Some(Dialog::Correction(edit)) = &mut r.dialog {
                edit.review = None;
            }
        });
        if !review.server.current(&self.state) {
            return sheet
                .child(gpui::text!(tr(
                    "The session changed. Review the latest edits."
                )))
                .child(cancel);
        }
        let fields: &[Choice] = if review.server.colour().is_some() {
            &[Choice::Text, Choice::Colour]
        } else {
            &[Choice::Speaker, Choice::Actor, Choice::Text, Choice::Tag]
        };
        sheet = sheet.child(gpui::text!(tr(
            "Choose the draft fields to keep. All other fields use the server copy."
        )));
        let mut differs = false;
        for (i, &field) in fields.iter().enumerate() {
            let (label, latest) = description(field, &review.server);
            let (_, draft) = description(field, &edit.draft);
            // A campaign actor may literally be named like the localised
            // empty-state label. Compare wire values before hiding a choice.
            if match field {
                Choice::Actor => edit.draft.actor == review.server.actor,
                Choice::Tag => edit.draft.tag == review.server.tag,
                _ => latest == draft,
            } {
                continue;
            }
            differs = true;
            sheet = sheet.child(gpui::text!(id = ("compare-field", i), label));
            for (mine, source, value) in [
                (false, tr("Server copy"), latest),
                (true, tr("Private draft"), draft),
            ] {
                let selected = review.selected.contains(&field) == mine;
                sheet = sheet.child(
                    div()
                        .id(("field-choice", i * 2 + usize::from(mine)))
                        .role(Role::Button)
                        .aria_label(format!("{label} · {source} · {value}"))
                        .aria_selected(selected)
                        .min_h(px(48.))
                        .p_2()
                        .rounded_md()
                        .border_2()
                        .bg(rgb(colours().paper))
                        .border_color(rgb(if selected {
                            colours().accent
                        } else {
                            colours().border
                        }))
                        .child(
                            div()
                                .text_color(rgb(if selected {
                                    colours().accent
                                } else {
                                    colours().muted
                                }))
                                .child(if selected {
                                    format!("✓ {source}")
                                } else {
                                    source.into()
                                }),
                        )
                        .child(value)
                        .on_click(cx.listener(move |reader, _, _, cx| {
                            if let Some(Dialog::Correction(edit)) = &mut reader.dialog
                                && let Some(review) = &mut edit.review
                                && review.server.current(&reader.state)
                            {
                                review.selected.retain(|s| *s != field);
                                if mine {
                                    review.selected.push(field);
                                }
                                cx.notify();
                            }
                        })),
                );
            }
        }
        if !differs {
            sheet = sheet.child(gpui::text!(tr("Your draft matches the server copy.")));
        }
        if !review.selected.is_empty() {
            sheet = sheet.child(Self::button(
                "stage-review",
                tr("Apply selected"),
                true,
                cx,
                Self::apply_comparison,
            ));
        }
        sheet.child(cancel)
    }
}
