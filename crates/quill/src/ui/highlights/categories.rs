//! Campaign-local display names. Stable swatch numbers remain the on-disk
//! and saved-search contract, including across renames and vision profiles.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(in crate::ui) struct Categories {
    pub names: [String; 10],
    pub identities: bool,
}

pub(super) struct Editor {
    names: [Field; 10],
    identities: bool,
}

impl Categories {
    pub(in crate::ui) fn valid(&self) -> bool {
        let mut used = BTreeSet::new();
        self.names.iter().filter(|n| !n.is_empty()).all(|name| {
            let name = name.to_lowercase();
            !name.starts_with(|c: char| !c.is_alphabetic())
                && !matches!(name.as_str(), "and" | "or" | "not")
                && name.chars().count() <= 32
                && name
                    .chars()
                    .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
                && used.insert(name.clone())
                && quill_core::search::Query::parse(&format!("colour:\"{name}\"")).is_none()
        })
    }

    pub fn label(&self, index: usize, base: &str) -> String {
        match index
            .checked_sub(1)
            .and_then(|i| self.names.get(i))
            .filter(|name| !name.is_empty())
        {
            Some(name) => format!("{name} · {base}"),
            None => base.to_owned(),
        }
    }

    pub fn identity(&self, name: &str, surface: gpui::Rgba) -> Option<gpui::Rgba> {
        if !self.identities || name.trim().is_empty() {
            return None;
        }
        // A fixed hash avoids changing assignments when the roster changes or
        // when a new process starts. Text always provides the actual identity.
        let hash = name
            .trim()
            .to_lowercase()
            .bytes()
            .fold(2166136261u32, |h, c| {
                (h ^ u32::from(c)).wrapping_mul(16777619)
            });
        let ink = SWATCHES[vision_profile()][hash as usize % 10];
        Some(rgb(vision::readable(ink, vision::raw(surface))))
    }

    pub fn resolve(&self, text: &str) -> String {
        if self.names.iter().all(String::is_empty) || !text.contains(':') {
            return text.into();
        }
        let mut result = String::with_capacity(text.len());
        let mut rest = text;
        let mut colour = false;
        let mut group = false;
        while !rest.is_empty() {
            if let Some(c) = rest
                .chars()
                .next()
                .filter(|c| c.is_whitespace() || matches!(c, '(' | ')' | '-'))
            {
                result.push(c);
                rest = &rest[c.len_utf8()..];
                match c {
                    '(' => {
                        group = colour;
                        colour = false;
                    }
                    ')' => {
                        group = false;
                        colour = false;
                    }
                    _ => {}
                }
                continue;
            }
            let quoted = rest.starts_with('"');
            let len = if quoted {
                let mut escaped = false;
                let mut end = rest.len();
                for (i, ch) in rest.char_indices().skip(1) {
                    if escaped {
                        escaped = false;
                    } else if ch == '\\' {
                        escaped = true;
                    } else if ch == '"' {
                        end = i + 1;
                        break;
                    }
                }
                end
            } else {
                rest.find(|c: char| c.is_whitespace() || matches!(c, '(' | ')' | '"' | ':'))
                    .unwrap_or(rest.len())
            };
            let word = &rest[..len];
            rest = &rest[len..];
            if !quoted && rest.starts_with(':') {
                colour = word.eq_ignore_ascii_case("colour") || word.eq_ignore_ascii_case("color");
                result.push_str(word);
                result.push(':');
                rest = &rest[1..];
                continue;
            }
            let value = if quoted {
                word.strip_prefix('"')
                    .and_then(|v| v.strip_suffix('"'))
                    .unwrap_or(word)
            } else {
                word
            };
            if (colour || group)
                && !value.is_empty()
                && let Some(i) = self
                    .names
                    .iter()
                    .position(|name| name.to_lowercase() == value.to_lowercase())
            {
                result.push_str(&(i + 1).to_string());
            } else {
                result.push_str(word);
            }
            colour = false;
        }
        result
    }
}

impl Desktop {
    pub(in crate::ui) fn load_categories(&mut self, cx: &mut Context<Self>) {
        self.highlight_view.edit = None;
        self.highlight_view.categories = self
            .library()
            .and_then(|library| {
                self.result(
                    store::read(&library.folder.join("highlight-categories.json")),
                    cx,
                )
            })
            .flatten()
            .unwrap_or_default();
        self.apply_find(cx);
    }

    pub(super) fn category_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        tool_button("categories", "settings.svg", tr("Campaign colours"))
            .aria_expanded(self.highlight_view.edit.is_some())
            .on_click(cx.listener(|app, _, _, cx| {
                let view = &mut app.highlight_view;
                if view.edit.take().is_none() {
                    view.edit = Some(Editor {
                        names: std::array::from_fn(|i| field(view.categories.names[i].clone(), cx)),
                        identities: view.categories.identities,
                    });
                }
                cx.notify();
            }))
    }

    pub(super) fn category_editor(&self, cx: &Context<Self>) -> Option<Div> {
        let edit = self.highlight_view.edit.as_ref()?;
        let rows = edit.names.iter().enumerate().map(|(i, name)| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(sample(i, color(PANEL)).size(px(22.)))
                .child(label((i + 1).to_string()).w(px(18.)))
                .child(input(("category-name", i), name, colours()[i + 1]).flex_1())
        });
        let identities = option_switch(
            "identity-colours",
            tr("Colour speakers and actors"),
            edit.identities,
        )
        .on_click(cx.listener(|app, _, _, cx| {
            if let Some(e) = &mut app.highlight_view.edit {
                e.identities = !e.identities;
            }
            cx.notify();
        }));
        let save = button("save-categories", tr("Save"))
            .on_click(cx.listener(|app, _, _, cx| app.store_categories(cx)));
        let cancel =
            button("cancel-categories", tr("Cancel")).on_click(cx.listener(|app, _, _, cx| {
                app.highlight_view.edit = None;
                cx.notify();
            }));
        Some(
            card()
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(heading(tr("Campaign colours")))
                .child(identities)
                .child(
                    label(tr(
                        "Name swatches to search by category, such as colour:Clue.",
                    ))
                    .whitespace_normal(),
                )
                .children(rows)
                .child(div().flex().justify_end().gap_1().child(cancel).child(save)),
        )
    }

    fn store_categories(&mut self, cx: &mut Context<Self>) {
        let (Some(library), Some(edit)) = (self.library(), &self.highlight_view.edit) else {
            return;
        };
        let categories = Categories {
            names: std::array::from_fn(|i| edit.names[i].read(cx).as_str().trim().to_owned()),
            identities: edit.identities,
        };
        if !categories.valid() {
            self.error=Some(tr("Use unique names up to 32 characters starting with a letter. Avoid colour names and search operators.").into());
        } else if self
            .result(
                store::write(
                    &library.folder.join("highlight-categories.json"),
                    &categories,
                ),
                cx,
            )
            .is_some()
        {
            self.highlight_view.categories = categories;
            self.highlight_view.edit = None;
            self.apply_find(cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouped_categories_preserve_other_filters_quoted_text_and_numeric_swatches() {
        let mut labels = Categories::default();
        labels.names[0] = "Clue".into();
        labels.names[9] = "Next step".into();
        assert!(labels.valid());
        let raw = r#"-colour:clue OR (COLOR:("Next step" theme red) AND speaker:"colour:clue")"#;
        let result = labels.resolve(raw);
        assert_eq!(
            result,
            r#"-colour:1 OR (COLOR:(10 theme red) AND speaker:"colour:clue")"#
        );
        assert!(quill_core::search::Query::parse(&result).is_some());
        assert_eq!(labels.resolve(r#"colour:"Clue"#), r#"colour:"Clue"#);
        assert_eq!(
            labels.resolve("colour:1 colour:theme colour:yellow"),
            "colour:1 colour:theme colour:yellow"
        );
        for bad in ["CluE", "yellow", "10", "theme", "OR", "a:b"] {
            labels.names[1] = bad.into();
            assert!(!labels.valid(), "{bad}");
        }
    }
}
