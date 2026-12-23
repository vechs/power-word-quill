//! Campaign-local spelling preferences. Apply changes only on Save campaign.
use super::*;
use quill_core::review::learning::{Memory, Rule};
use std::path::Path;

#[derive(Default)]
pub(super) struct Draft {
    memory: Memory,
    rules: Vec<Rule>,
    expanded: bool,
    changed: bool,
}

impl Draft {
    pub(super) fn load(folder: &Path) -> StorageResult<Self> {
        let memory = Memory::load(folder)?;
        Ok(Self {
            rules: memory.rules(),
            memory,
            ..Self::default()
        })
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
        let hint = tr(
            "After two matching edits, suggest that spelling in Review Queue. Each dismissal counts against it. Stored locally for this campaign.",
        );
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
            .when(enabled, |form| form.child(label(hint).whitespace_normal()))
            .when(count > 0, |form| form.child(self.controls(cx)))
            .when(count > 0 && expanded, |form| {
                form.child(
                    div()
                        .id("learned-spellings")
                        .flex()
                        .flex_col()
                        .gap_1()
                        .max_h(px(160.))
                        .overflow_y_scroll()
                        .children(
                            self.rules
                                .iter()
                                .enumerate()
                                .map(|(i, rule)| rule_row(i, rule, cx)),
                        ),
                )
            })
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

fn rule_row(i: usize, rule: &Rule, cx: &Context<Desktop>) -> Div {
    let Rule {
        from,
        to,
        edits,
        rejections,
        active,
    } = rule;
    let name = format!("{from} → {to}");
    let state = if *active {
        tr("ACTIVE")
    } else {
        tr("INACTIVE")
    };
    let key = (from.clone(), to.clone());
    let evidence = crate::i18n::tr_format!(
        "Edits {edits} · Dismissed {rejections}",
        [edits, rejections]
    );
    let remove = tool_button(("forget-spelling", i), "remove.svg", tr("Remove"))
        .aria_label(format!("{} {name} · {state} · {evidence}", tr("Remove")))
        .on_click(cx.listener(move |v, _, _, cx| {
            Draft::update(v, cx, |memory| memory.forget(&key.0, &key.1));
        }));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .child(
            div()
                .w(px(12.))
                .flex_none()
                .when(*active, |mark| mark.child(glyph("check.svg", 12., ACCENT))),
        )
        .child(
            div()
                .flex_1()
                .whitespace_normal()
                .text_color(color(if *active { ACCENT } else { MUTED }))
                .child(name),
        )
        .child(label(evidence).whitespace_normal())
        .child(remove)
}
