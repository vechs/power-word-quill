//! Optional, campaign-private details for a single account of a subject.
use super::*;
use serde::{Deserialize, Serialize};
use view::{row, stack};

#[derive(Default, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Profile {
    pub aliases: Vec<String>,
    // Keep draft lines verbatim, including incomplete edits.
    pub fields: String,
}

fn pair(line: &str) -> Option<(&str, &str)> {
    let (name, value) = line.split_once([':', '：'])?;
    let (name, value) = (name.trim(), value.trim());
    (!name.is_empty() && !value.is_empty()).then_some((name, value))
}

impl Profile {
    pub fn empty(&self) -> bool {
        self.aliases.is_empty() && self.fields.trim().is_empty()
    }
    pub fn valid(&self) -> bool {
        self.aliases.len() <= 32
            && self
                .aliases
                .iter()
                .all(|s| !s.is_empty() && s.len() <= 240 && !s.contains(char::is_control))
            && self.fields.len() <= 16384
            && self
                .fields
                .lines()
                .filter(|line| !line.trim().is_empty())
                .all(|line| pair(line).is_some())
    }
    pub fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.fields.lines().filter_map(pair)
    }
}

impl Material {
    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        std::iter::once(self.title.as_str()).chain(
            self.profile
                .aliases
                .iter()
                .map(String::as_str)
                .filter(|s| *s != self.title),
        )
    }

    pub(super) fn record_details(&self) -> Option<Div> {
        let details = &self.profile;
        if self.author.is_some() || details.empty() {
            return None;
        }
        let mut panel = stack().gap_2().bg(color(PANEL)).rounded_lg().p_3();
        if !details.aliases.is_empty() {
            panel = panel.child(
                row().child(label(tr("Aliases"))).children(
                    details
                        .aliases
                        .iter()
                        .map(|alias| label(alias.clone()).text_color(color(ACCENT))),
                ),
            );
        }
        for (key, value) in details.pairs() {
            panel = panel.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        label(key.to_owned())
                            .w(px(132.))
                            .flex_none()
                            .whitespace_normal(),
                    )
                    .child(div().flex_1().min_w_0().child(value.to_owned())),
            );
        }
        Some(panel)
    }
}

impl Editor {
    pub(super) fn record_editor(&self, cx: &Context<Desktop>) -> Div {
        let open = self.details;
        stack()
            .child(
                choice("toggle-profile", tr("Private details"), open)
                    .self_start()
                    .on_click(cx.listener(|app, _, _, cx| {
                        if let Some(edit) = &mut app.materials.edit {
                            edit.details = !edit.details;
                            cx.notify();
                        }
                    })),
            )
            .when(open, |panel| {
                panel
                    .child(input(
                        "profile-aliases",
                        &self.aliases,
                        tr("Aliases (comma-separated)"),
                    ))
                    .child(
                        label(tr(
                            "One field per line, for example Owner: Mira or Reward: 30 gold.",
                        ))
                        .whitespace_normal(),
                    )
                    .child(
                        row().children(
                            quill_sync::knowledge::outline(&self.item.category)
                                .iter()
                                .copied()
                                .filter(|key| *key != "Aliases")
                                .enumerate()
                                .map(|(index, key)| {
                                    button(("add-detail", index), format!("+ {}", tr(key)))
                                        .on_click(cx.listener(move |app, _, window, cx| {
                                            let Some(edit) = &app.materials.edit else {
                                                return;
                                            };
                                            if edit.item.author.is_some() || !edit.details {
                                                return;
                                            }
                                            let fields = edit.fields.clone();
                                            fields.update(cx, |f, cx| {
                                                let mut lines = f.as_str().trim_end().to_owned();
                                                if !lines.is_empty() {
                                                    lines.push('\n');
                                                }
                                                lines.push_str(tr(key));
                                                lines.push_str(": ");
                                                f.emplace(&lines, cx);
                                            });
                                            fields.focus_handle(cx).focus(window, cx);
                                        }))
                                }),
                        ),
                    )
                    .child(card().p_3().min_h(px(74.)).child(field_view(
                        &self.fields,
                        tr("Private details"),
                        true,
                        false,
                    )))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_and_repeated_fields_are_private_and_searchable() -> Result<(), serde_json::Error> {
        let mut entry = Material::new(Kind::Knowledge, "Star".into(), "A pearl".into());
        let old = serde_json::to_value(&entry)?;
        assert!(old.get("profile").is_none());
        let read: Material = serde_json::from_value(old)?;
        assert!(read.profile.empty());
        let grant = entry.tool_revision();
        entry.profile.aliases = notebook::tags("The prize, the PRIZE,Star");
        entry.profile.fields = "Owner: Mira\nOwner：Rune\nTime: 12:30".into();
        let entry: Material = serde_json::from_value(serde_json::to_value(&entry)?)?;
        assert!(entry.valid());
        assert_eq!(entry.names().collect::<Vec<_>>(), ["Star", "The prize"]);
        assert_eq!(
            entry.profile.pairs().collect::<Vec<_>>(),
            [("Owner", "Mira"), ("Owner", "Rune"), ("Time", "12:30")]
        );
        assert!(entry.matches("priz") && entry.matches("rune"));
        assert_eq!(grant, entry.tool_revision());
        let mut remote = entry;
        remote.author = Some(Uuid::new_v4());
        assert!(remote.into_private().profile.empty());
        Ok(())
    }

    #[test]
    fn incomplete_fields_survive_draft_roundtrip_only() -> Result<(), serde_json::Error> {
        let draft = Profile {
            fields: "Place: ".into(),
            ..Profile::default()
        };
        let read: Profile = serde_json::from_str(&serde_json::to_string(&draft)?)?;
        assert_eq!(read.fields, draft.fields);
        assert!(!read.valid());
        Ok(())
    }
}
