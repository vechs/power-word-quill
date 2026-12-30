//! Campaign-local spelling preferences. Apply changes only on Save campaign.
use super::*;
use quill_core::review::learning::{Memory, Rule};
use std::path::Path;

pub(super) struct Draft {
    memory: Memory,
    heard: Field,
    written: Field,
    invalid: bool,
    rules: Vec<Rule>,
    expanded: bool,
    scroll: gpui::ScrollHandle,
    changed: bool,
}

impl Draft {
    #[cfg(pwq_knowledge_capture)]
    pub(super) fn expand_for_capture(&mut self) -> gpui::ScrollHandle {
        self.expanded = true;
        self.scroll.clone()
    }

    #[cfg(pwq_knowledge_capture)]
    pub(super) fn sample(cx: &mut Context<Desktop>) -> Self {
        let folder = tempfile::tempdir().expect("temporary spelling fixture");
        let mut memory = Memory::default();
        memory.enabled = true;
        memory.save(folder.path()).expect("seed review");
        let session = Uuid::new_v4();
        for (from, to) in [
            ("nettl", "Nettle"),
            ("finsh", "Finch"),
            ("marra", "Mara"),
            ("orrin", "Orin"),
            ("nettl", "Nettle"),
            ("lanturn", "Lantern"),
            ("harbur", "Harbour"),
        ] {
            quill_core::review::learning::record_edit(
                folder.path(),
                session,
                Uuid::new_v4(),
                from,
                to,
            )
            .expect("sample edit");
        }
        Self::new(Memory::load(folder.path()).expect("review"), cx)
    }

    pub(super) fn new(memory: Memory, cx: &mut Context<Desktop>) -> Self {
        Self {
            rules: memory.rules(),
            memory,
            heard: field("", cx),
            written: field("", cx),
            expanded: false,
            scroll: gpui::ScrollHandle::new(),
            invalid: false,
            changed: false,
        }
    }

    pub(super) fn save(&self, folder: &Path) -> StorageResult<()> {
        if self.changed {
            self.memory.save(folder)?;
        }
        Ok(())
    }

    fn update(view: &mut Desktop, cx: &mut Context<Desktop>, edit: impl FnOnce(&mut Memory)) {
        if let Some(Dialog::Campaign {
            learning: Some(draft),
            ..
        }) = &mut view.dialog
        {
            edit(&mut draft.memory);
            draft.rules = draft.memory.rules();
            draft.changed = true;
            cx.notify();
        }
    }

    pub(super) fn form(&self, cx: &Context<Desktop>) -> Div {
        let enabled = self.memory.enabled;
        let count = self.rules.len();
        let expanded = self.expanded;
        div()
            .flex()
            .flex_col()
            .flex_none()
            .rounded_md()
            .bg(color(BACKGROUND))
            .p_2()
            .gap_1()
            .child(
                option_switch("learn-spellings", tr("Learn from corrections"), enabled).on_click(
                    cx.listener(|view, _, _, cx| {
                        Self::update(view, cx, |memory| memory.enabled = !memory.enabled);
                    }),
                ),
            )
            .when(enabled, |form| {
                form.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            input("heard-as", &self.heard, tr("Heard as"))
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(label("→"))
                        .child(
                            input("written-as", &self.written, tr("Preferred spelling"))
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(
                            tool_button("add-pronunciation", "add.svg", tr("Add pronunciation"))
                                .on_click(cx.listener(Self::add)),
                        ),
                )
            })
            .when(enabled && self.invalid, |form| {
                form.child(
                    label(tr(
                        "Enter a new pair of different spellings, up to three words each.",
                    ))
                    .text_color(color(DANGER))
                    .whitespace_normal(),
                )
            })
            .when(count > 0, |form| form.child(self.controls(cx)))
            .when(count > 0 && expanded, |form| form.child(self.list(cx)))
    }

    fn list(&self, cx: &Context<Desktop>) -> Div {
        const VISIBLE_ROWS: usize = 4;
        let overflow = self.rules.len() > VISIBLE_ROWS;
        let row_height = ui_px(18.) + px(10.);
        div()
            .relative()
            .flex_none()
            // Consume leftover wheel events at either end of this list, after
            // the inner scroll view has handled them, before the campaign form.
            .when(overflow, |list| {
                list.on_scroll(|_, _, cx| cx.stop_propagation())
            })
            .child(
                div()
                    .id("learned-spellings")
                    .flex()
                    .flex_col()
                    .track_scroll(&self.scroll)
                    .overflow_y_scroll()
                    .when(overflow, |list| {
                        list.pr_3().h(row_height * VISIBLE_ROWS as f32)
                    })
                    .children(
                        self.rules.iter().enumerate().map(|(i, rule)| {
                            rule_row(i, rule, self.memory.enabled, cx).h(row_height)
                        }),
                    ),
            )
            .when(overflow, |list| {
                list.child(
                    div().absolute().inset_0().child(
                        gpui_base::Scrollbar::vertical(&self.scroll)
                            .mode(gpui_base::ScrollbarMode::Always)
                            .viewport_from_layout(),
                    ),
                )
            })
    }

    fn add(view: &mut Desktop, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Desktop>) {
        let Some(Dialog::Campaign {
            learning: Some(draft),
            ..
        }) = &mut view.dialog
        else {
            return;
        };
        draft.invalid = !draft.memory.add_pronunciation(
            draft.heard.read(cx).as_str(),
            draft.written.read(cx).as_str(),
        );
        if !draft.invalid {
            for input in [&draft.heard, &draft.written] {
                input.update(cx, |field, cx| field.emplace("", cx));
            }
            draft.changed = true;
            draft.expanded = true;
            draft.rules = draft.memory.rules();
        }
        cx.notify();
    }

    fn controls(&self, cx: &Context<Desktop>) -> Div {
        let count = self.rules.len();
        let arrow = if self.expanded {
            "chevron-down.svg"
        } else {
            "chevron-right.svg"
        };
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(
                button(
                    "inspect-spellings",
                    crate::i18n::tr_format!("Learned spellings · {count}", [count]),
                )
                .flex()
                .items_center()
                .gap_1()
                .whitespace_nowrap()
                .aria_expanded(self.expanded)
                .child(glyph(arrow, 12., MUTED))
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(Dialog::Campaign {
                        learning: Some(draft),
                        ..
                    }) = &mut v.dialog
                    {
                        draft.expanded = !draft.expanded;
                        cx.notify();
                    }
                })),
            )
            .when(self.expanded, |bar| {
                bar.child(
                    button("clear-spellings", tr("Forget all"))
                        .text_color(color(DANGER))
                        .on_click(cx.listener(|v, _, _, cx| Self::update(v, cx, Memory::clear))),
                )
            })
    }
}

fn counter(
    id: (&'static str, usize),
    count: usize,
    icon: &'static str,
    hint: &'static str,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w(ui_px(44.))
        .flex()
        .items_center()
        .justify_end()
        .gap(px(3.))
        .child(label(count.to_string()))
        .child(glyph(icon, 13., MUTED))
        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(hint.into())).into())
}

fn status(rule: &Rule, enabled: bool) -> (&'static str, &'static str) {
    if rule.paused {
        (
            "pause.svg",
            tr("Paused. Resume to use this spelling again."),
        )
    } else if rule.active {
        (
            "spark.svg",
            tr("Active. Review Queue can suggest this spelling."),
        )
    } else if !enabled {
        (
            "clock.svg",
            tr("Inactive. Learning is off for this campaign."),
        )
    } else {
        (
            "clock.svg",
            tr("Inactive. Too few corrections or competing spellings."),
        )
    }
}

fn rule_row(i: usize, rule: &Rule, enabled: bool, cx: &Context<Desktop>) -> Div {
    let Rule {
        from,
        to,
        pronunciation,
        edits,
        accepted,
        rejections,
        active,
        paused,
    } = rule;
    let name = if *pronunciation {
        format!("{} · {from} → {to}", tr("Pronunciation"))
    } else {
        format!("{from} → {to}")
    };
    let (status_icon, state) = status(rule, enabled);
    let key = (from.clone(), to.clone());
    let evidence = crate::i18n::tr_format!(
        "Edits {edits} · Accepted {accepted} · Dismissed {rejections}",
        [edits, accepted, rejections]
    );
    let score = rule.score();
    let percentage = format!("{score}%");
    let score = crate::i18n::tr_format!("Spelling score {score}%", [score]);
    let (icon, action) = if *paused {
        ("play.svg", tr("Resume"))
    } else {
        ("pause.svg", tr("Pause"))
    };
    let suspend = !paused;
    let pause_key = key.clone();
    let toggle = tool_button(("pause-spelling", i), icon, action)
        .aria_label(format!("{action} {name} · {state} · {score} · {evidence}"))
        .on_click(cx.listener(move |v, _, _, cx| {
            Draft::update(v, cx, |memory| {
                memory.set_paused(&pause_key.0, &pause_key.1, suspend)
            });
        }));
    let remove = tool_button(("forget-spelling", i), "remove.svg", tr("Remove"))
        .aria_label(format!("{} {name} · {state} · {evidence}", tr("Remove")))
        .on_click(cx.listener(move |v, _, _, cx| {
            Draft::update(v, cx, |memory| memory.forget(&key.0, &key.1));
        }));
    let tint = if *active { ACCENT } else { MUTED };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_1()
        .child(
            div()
                .id(("spelling-pair", i))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(color(tint))
                .child(name.clone())
                .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(name.clone())).into()),
        )
        .child(counter(
            ("spelling-edits", i),
            *edits,
            "wand-magic.svg",
            tr("Edits made directly in transcripts"),
        ))
        .child(counter(
            ("spelling-accepted", i),
            *accepted,
            "check.svg",
            tr("Suggestions accepted in the Review Queue"),
        ))
        .child(counter(
            ("spelling-dismissed", i),
            *rejections,
            "close.svg",
            tr("Suggestions dismissed to keep the original wording"),
        ))
        .child(
            div()
                .id(("spelling-status", i))
                .flex_none()
                .w(ui_px(20.))
                .flex()
                .justify_center()
                .child(glyph(status_icon, 14., tint))
                .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(state.into())).into()),
        )
        .child(
            label(percentage)
                .id(("spelling-score", i))
                .flex_none()
                .w(ui_px(37.))
                .text_right()
                .tooltip(|_, cx| {
                    cx.new(|_| ReferenceTooltip(tr("Spelling score").into()))
                        .into()
                }),
        )
        .child(toggle)
        .child(remove)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inactive_spelling_explains_disabled_learning_separately_from_weak_support() {
        let mut rule = Rule {
            from: "nettl".into(),
            to: "Nettle".into(),
            pronunciation: false,
            edits: 1,
            accepted: 0,
            rejections: 0,
            paused: false,
            active: false,
        };
        assert_ne!(status(&rule, false).1, status(&rule, true).1);
        assert_eq!(status(&rule, true).0, "clock.svg");
        rule.edits += 1;
        rule.active = true;
        assert_eq!(status(&rule, true).0, "spark.svg");
        rule.active = false;
        rule.paused = true;
        assert_eq!(status(&rule, true).0, "pause.svg");
    }
}
