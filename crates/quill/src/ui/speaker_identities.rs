//! Edit a single speaker's private aliases without changing a saved campaign.
use super::*;
use crate::identity::{self, MAX_BINDINGS};
use quill_design::Glyph;

pub(super) struct Editor {
    pub parent: Option<Box<Dialog>>,
    index: usize,
    speaker: String,
    rows: Vec<Row>,
}

struct Row {
    input: Field,
    // Existing IDs outside the detection range and numeric text aliases keep
    // their saved interpretation until the value is edited.
    override_id: Option<bool>,
    _changes: Subscription,
}

fn suggest_id(text: &str) -> bool {
    (17..=19).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit())
}

fn decode(value: &str) -> (&str, Option<bool>) {
    if let Some((prefix, id)) = value.split_once(':')
        && prefix.eq_ignore_ascii_case("discord")
    {
        (id, Some(true))
    } else {
        (value, suggest_id(value).then_some(false))
    }
}

fn encode(value: &str, override_id: Option<bool>) -> Result<String, &'static str> {
    if override_id.unwrap_or_else(|| suggest_id(value)) {
        Ok(format!("discord:{value}"))
    } else if identity::key(value).starts_with("discord:") {
        Err(tr("Enter the ID without the discord: prefix."))
    } else {
        Ok(value.to_owned())
    }
}

impl Row {
    fn new(value: &str, cx: &mut Context<Desktop>) -> Self {
        let (text, override_id) = decode(value);
        let input = field(text, cx);
        let changes = cx.subscribe(&input, |app, changed, _: &TextChanged, cx| {
            if let Some(Dialog::SpeakerIdentities(editor)) = &mut app.dialog
                && let Some(row) = editor.rows.iter_mut().find(|row| row.input == changed)
            {
                row.override_id = None;
                cx.notify();
            }
        });
        Self {
            input,
            override_id,
            _changes: changes,
        }
    }

    fn view(&self, index: usize, cx: &Context<Desktop>) -> Div {
        let text = self.input.read(cx).as_str().trim();
        let candidate = suggest_id(text);
        let id = self.override_id.unwrap_or(candidate);
        let (icon, hint) = if id {
            (Glyph::Fingerprint, tr("Discord ID · use as alias"))
        } else if candidate {
            (Glyph::InputText, tr("Alias · use as Discord ID"))
        } else {
            (Glyph::InputText, tr("Alias"))
        };
        let prefix = if id || candidate {
            tool_button(("identity-kind", index), icon.path(), hint)
                .on_click(cx.listener(move |app, _, _, cx| {
                    if let Some(Dialog::SpeakerIdentities(editor)) = &mut app.dialog
                        && let Some(row) = editor.rows.get_mut(index)
                    {
                        row.override_id = Some(!id);
                        cx.notify();
                    }
                }))
                .into_any_element()
        } else {
            div()
                .w(px(24.))
                .flex_none()
                .flex()
                .justify_center()
                .child(glyph(icon.path(), f32::from(ui_px(16.)), MUTED))
                .into_any_element()
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap_2()
            .child(prefix)
            .child(
                input(
                    ("identity-value", index),
                    &self.input,
                    tr("Alias or Discord ID"),
                )
                .aria_label(format!(
                    "{} {}",
                    if id { tr("Discord ID") } else { tr("Alias") },
                    index + 1
                ))
                .flex_1()
                .min_w_0(),
            )
            .child(
                tool_button(("identity-remove", index), "remove.svg", tr("Remove")).on_click(
                    cx.listener(move |app, _, _, cx| {
                        if let Some(Dialog::SpeakerIdentities(editor)) = &mut app.dialog {
                            editor.rows.remove(index);
                            cx.notify();
                        }
                    }),
                ),
            )
    }
}

impl Editor {
    pub(super) fn dialog(&self, cx: &Context<Desktop>) -> (String, Div, Option<Stateful<Div>>) {
        let count = self.rows.len();
        let form = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_2()
                    .child(div().min_w_0().truncate().child(self.speaker.clone()))
                    .child(label(format!("{count} / {MAX_BINDINGS}"))),
            )
            .children(self.rows.iter().enumerate().map(|(i, row)| row.view(i, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(label(tr("Private until you approve sync")))
                    .when(count < MAX_BINDINGS, |row| {
                        row.child(tool_button("identity-add", "add.svg", tr("Add")).on_click(
                            cx.listener(|app, _, window, cx| {
                                if let Some(Dialog::SpeakerIdentities(editor)) = &mut app.dialog
                                    && editor.rows.len() < MAX_BINDINGS
                                {
                                    let row = Row::new("", cx);
                                    window.focus(&row.input.focus_handle(cx), cx);
                                    editor.rows.push(row);
                                    cx.notify();
                                }
                            }),
                        ))
                    }),
            );
        (
            tr("Discord aliases and IDs").into(),
            form,
            Some(
                button("identity-done", tr("Done"))
                    .on_click(cx.listener(|app, _, window, cx| app.apply_identities(window, cx))),
            ),
        )
    }

    fn apply(&mut self, cx: &Context<Desktop>) -> std::io::Result<()> {
        let Some(Dialog::Campaign { members, .. }) = self.parent.as_deref_mut() else {
            return Ok(());
        };
        let mut aliases = Vec::new();
        for row in &self.rows {
            let value = row.input.read(cx).as_str().trim();
            if !value.is_empty() {
                aliases.push(encode(value, row.override_id).map_err(std::io::Error::other)?);
            }
        }
        let mut used = BTreeSet::new();
        for (i, member) in members.iter().enumerate() {
            used.insert(identity::key(member.speaker.read(cx).as_str()));
            if i != self.index {
                used.extend(member.aliases.iter().map(|a| identity::key(a)));
            }
        }
        identity::validate_aliases(&aliases, &mut used)?;
        members[self.index].aliases = aliases;
        Ok(())
    }
}

impl Desktop {
    pub(super) fn edit_identities(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::Campaign { members, .. }) = &self.dialog else {
            return;
        };
        let Some(member) = members.get(index) else {
            return;
        };
        let speaker = member.speaker.read(cx).as_str().trim().to_owned();
        let mut rows: Vec<_> = member.aliases.iter().map(|s| Row::new(s, cx)).collect();
        if rows.is_empty() {
            rows.push(Row::new("", cx));
        }
        window.focus(&rows[0].input.focus_handle(cx), cx);
        self.error = None;
        self.dialog = Some(Dialog::SpeakerIdentities(Editor {
            parent: self.dialog.take().map(Box::new),
            index,
            speaker,
            rows,
        }));
        cx.notify();
    }

    fn apply_identities(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Dialog::SpeakerIdentities(editor)) = &mut self.dialog {
            if let Err(error) = editor.apply(cx) {
                self.error = Some(error.to_string());
                cx.notify();
                return;
            }
            self.error = None;
            self.close_dialog(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_detection_preserves_explicit_aliases_and_old_accounts() {
        for text in [
            "",
            "1234567890123456",
            "12345678901234567890",
            "1234567890123456A",
            "Robin",
        ] {
            assert!(!suggest_id(text));
        }
        for text in [
            "12345678901234567",
            "123456789012345678",
            "1234567890123456789",
        ] {
            assert_eq!(encode(text, None), Ok(format!("discord:{text}")));
            assert_eq!(decode(text), (text, Some(false)));
            assert_eq!(encode(text, Some(false)), Ok(text.to_owned()));
        }
        for saved in [
            "Harbour, East",
            "discord:123456789012345",
            "discord:1234567890123456789",
            "1234567890123456789",
        ] {
            let (text, mode) = decode(saved);
            assert_eq!(encode(text, mode), Ok(saved.to_owned()));
        }
        assert!(encode("Discord:123456789012345678", None).is_err());
    }
}
