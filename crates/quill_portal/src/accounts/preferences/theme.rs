//! Resolve previews from the draft, without applying it to the live account.
use super::*;

impl App {
    pub(crate) fn theme_draft(&self) -> Preferences {
        let mut draft = decode(&self.profile);
        self.get("theme").clone_into(&mut draft.theme);
        draft.light = self.get("light") == "true";
        draft.contrast = self.get("contrast") == "true";
        for (i, ink) in draft.custom.iter_mut().flatten().enumerate() {
            if let Some(value) = quill_design::parse_hex(self.get(&format!("rgb{i}"))) {
                *ink = value;
            }
        }
        draft
    }

    pub(super) fn theme_options(&self) -> Vec<Node> {
        let mut draft = self.theme_draft();
        let mut options = vec![caption("h3", "Appearance")];
        if draft.contrast {
            options.push(caption(
                "small",
                "High contrast overrides the theme colours.",
            ));
        }
        let selected = draft.light;
        let mut columns = Vec::new();
        // Present Light first. Persisted custom palettes are ordered dark, light.
        for (light, mode) in [(true, "Light"), (false, "Dark")] {
            draft.light = light;
            let mut preview = group(
                "theme-preview",
                vec![
                    node("strong")
                        .class(if light { "theme-light" } else { "theme-dark" })
                        .child(
                            command(mode, if light { "a:pref-light" } else { "a:pref-dark" })
                                .checked(selected == light),
                        ),
                    group(
                        "theme-example",
                        vec![
                            caption("span", "Journal"),
                            text("span", "Glass Harbour"),
                            text("small", "Robin · 18:40"),
                        ],
                    ),
                ],
            )
            .checked(selected == light);
            preview.preview = Some(Box::new(draft.palette()));
            let mut column = group("theme-column", vec![preview]);
            if draft.theme == quill_design::CUSTOM {
                let inks = draft.custom[usize::from(light)];
                for (i, title) in ["Paper", "Text", "D20", "Quill"].into_iter().enumerate() {
                    let key = format!("rgb{}", usize::from(light) * inks.len() + i);
                    column.children.push(group(
                        "theme-ink",
                        vec![
                            labelled(title, field("textinput", &key, self.get(&key))),
                            field("color", &key, format!("#{:06x}", inks[i])),
                        ],
                    ));
                }
            }
            columns.push(column);
        }
        options.push(group("theme-grid", columns));
        options
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_follow_draft_palette_without_changing_the_profile() {
        let mut app = App::default();
        app.start_preferences();
        let saved = app.profile.clone();
        app.set("theme", quill_design::CUSTOM);
        app.tab = "Preferences".into();
        app.set("pref-tab", "1");
        app.accounts_action("a:pref-dark", "");
        assert!(!app.theme_draft().light);
        app.accounts_action("a:pref-light", "");
        app.set("rgb2", "#ffbbcc");
        app.set("rgb6", "#005599");
        let view = app.theme_options();
        let columns = &view[1].children;
        for (column, die, key, selected) in [
            (&columns[0], 0x005599, "rgb6", true),
            (&columns[1], 0xffbbcc, "rgb2", false),
        ] {
            let preview = &column.children[0];
            assert_eq!(preview.checked, selected);
            assert_eq!(preview.preview.as_ref().map(|p| p.die), Some(die));
            let row = &column.children[3].children;
            assert_eq!(row[0].children[1].key, key);
            assert_eq!(row[1].key, key);
            assert_eq!(row[1].value, format!("#{die:06x}"));
        }
        app.set("rgb2", "#ff");
        assert!(app.draft_preferences().is_none());
        assert_eq!(app.theme_draft().custom[1][2], 0x005599);
        app.set("contrast", "true");
        assert_eq!(
            app.theme_draft().palette(),
            quill_design::Palette::high_contrast(true)
        );
        assert_eq!(saved, app.profile);
    }
}
