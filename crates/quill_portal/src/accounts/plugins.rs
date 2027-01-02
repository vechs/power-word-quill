//! Plain declarative account forms. Route, submit command and labels are host-owned.
use super::*;
use quill_design::plugins::{Component, Kind, Page, Presentation, account_pages};

impl App {
    fn plugin_pages(&self) -> Vec<Page> {
        if !self.administration_available() {
            return Vec::new();
        }
        account_pages(&self.profile["plugins"])
    }

    pub(super) fn plugin_list(&self) -> Vec<Node> {
        self.plugin_pages()
            .into_iter()
            .enumerate()
            .filter(|(_, page)| {
                !page.is_plan()
                    && (page.presentation == Presentation::Inline || page.navigation.is_empty())
            })
            .map(|(index, page)| {
                if page.presentation != Presentation::Inline {
                    return self.plugin_link(&page);
                }
                button(
                    format!("{} · {}", page.publisher, page.title),
                    format!("a:plugin:{index}"),
                )
                .glyph(page.icon.path())
            })
            .collect()
    }

    pub(super) fn current_plugin(&self) -> Option<Page> {
        if self.fields.contains_key("plugin-surface") {
            let (_, active) = self.active_surface()?;
            return self.plugin_pages().into_iter().find(|page| {
                page.component == Component::Form
                    && page.presentation == active.presentation
                    && page.discovery_key() == active.discovery_key()
                    && page.draft_key() == self.get("plugin-draft")
            });
        }
        let index = self.get("plugin-index").parse::<usize>().ok()?;
        self.plugin_pages()
            .into_iter()
            .nth(index)
            .filter(|page| !page.is_plan() && page.draft_key() == self.get("plugin-draft"))
    }

    pub(super) fn plugin_action(&mut self, action: &str) {
        let extension = self.fields.contains_key("plugin-surface");
        if (!extension && (self.tab != "Preferences" || !self.modal.is_empty()))
            || self.get("plugin-saving") == "true"
        {
            return;
        }
        if action == "back" {
            self.end_surface();
            return;
        }
        if action == "save" {
            let Some(page) = self.current_plugin() else {
                return;
            };
            let values = (0..page.controls.len())
                .map(|i| self.get(&format!("plugin-{i}")).to_owned())
                .collect::<Vec<_>>();
            if let Some(payload) = page.submission(&values) {
                self.set("plugin-saving", true);
                self.request(
                    "a:plugin-saved",
                    "POST",
                    &format!("/{}", page.path()),
                    payload,
                );
            }
        } else if !extension
            && self.current_plugin().is_none()
            && let Ok(index) = action.parse::<usize>()
            && let Some(page) = self.plugin_pages().get(index)
            && !page.is_plan()
            && page.presentation == Presentation::Inline
        {
            self.fields.retain(|key, _| !key.starts_with("plugin-"));
            self.set("plugin-index", index);
            self.start_plugin_form(page);
        }
    }

    pub(super) fn start_plugin_form(&mut self, page: &Page) {
        self.set("plugin-draft", page.draft_key());
        for (i, control) in page.controls.iter().enumerate() {
            self.set(&format!("plugin-{i}"), &control.initial);
        }
    }

    pub(super) fn plugin_view(&self) -> Option<Node> {
        let page = self.current_plugin()?;
        let saving = self.get("plugin-saving") == "true";
        let mut header = vec![
            command("Back", "a:plugin:back").disabled(saving),
            text("h1", page.title.clone()).class("pref-title"),
        ];
        let form = self.plugin_fields(&page, &mut header);
        Some(group("preferences", vec![row(header), form]))
    }

    pub(super) fn plugin_fields(&self, page: &Page, header: &mut Vec<Node>) -> Node {
        let saving = self.get("plugin-saving") == "true";
        let mut options = vec![text("strong", page.publisher.clone()).glyph(page.icon.path())];
        if !page.text.is_empty() {
            options.push(text("p", page.text.clone()));
        }
        if page.component == Component::Form {
            let mut values = Vec::new();
            for (i, control) in page.controls.iter().enumerate() {
                let key = format!("plugin-{i}");
                let value = self.get(&key);
                values.push(value.to_owned());
                let input = match &control.kind {
                    Kind::Toggle => field("checkbox", &key, "").checked(value == "true"),
                    Kind::Select(options) => select(
                        &key,
                        value,
                        options.iter().map(|s| (s.clone(), s.clone())).collect(),
                    ),
                    Kind::Text => field("textinput", &key, value),
                };
                options.push(label(&control.label, input.disabled(saving)));
            }
            header.push(
                primary(if saving { "Saving…" } else { "Save" }, "a:plugin:save")
                    .disabled(saving || page.submission(&values).is_none()),
            );
        }
        group("pref-fields plugin-body", options)
    }

    pub(super) fn plugin_response(&mut self, success: bool) {
        if self.get("plugin-saving") != "true" {
            return;
        }
        if !success {
            self.fields.remove("plugin-saving");
            self.notice = "Reopen account settings to review the latest changes.".into();
            return;
        }
        // Preserve other unsaved Preferences edits. Advance the plugin
        // revision only on a confirmed commit, never on a lost response.
        if let Some(page) = self.current_plugin() {
            let values = (0..page.controls.len())
                .map(|i| self.get(&format!("plugin-{i}")).to_owned())
                .collect::<Vec<_>>();
            page.acknowledge(&mut self.profile["plugins"], &values);
        }
        self.end_surface();
        self.notice = "Saved".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plugin_form_commits_once_preserves_profile_and_never_provides_a_route() {
        let mut app = App {
            logged_in: true,
            profile: json!({"plugins":[{"id":"compass","name":"Compass","version":"1.0","pages":[
            {"location":"account","id":"appearance","title":"Compass layout","component":"form","revision":2,
              "controls":[{"type":"toggle","key":"labels","label":"Labels"}]}]}]}),
            ..App::default()
        };
        app.start_preferences();
        app.effects.clear();
        assert!(format!("{:?}", app.preferences_view()).contains("Compass layout"));
        app.accounts_action("a:plugin:0", "");
        app.set("plugin-0", "true");
        app.accounts_action("a:plugin:save", "");
        app.accounts_action("a:plugin:save", "");
        assert_eq!(app.effects.len(), 1);
        assert_eq!(app.effects[0]["path"], "/plugins/compass/pages/appearance");
        assert_eq!(
            app.effects[0]["body"],
            json!({"revision":2,"version":"1.0","values":{"labels":true}})
        );
        app.accounts_reply("a:plugin-saved", json!({"saved":true}));
        app.accounts_action("a:plugin:0", "");
        assert_eq!(app.get("plugin-0"), "true");
        app.profile["plugins"][0]["pages"][0]["revision"] = json!(10);
        app.accounts_action("a:plugin:save", "");
        assert!(app.plugin_view().is_none());
        assert_eq!(app.effects.len(), 1);
        app.accounts_action("a:plugin:0", "");
        assert!(app.plugin_view().is_some());
        app.demo = true;
        app.accounts_action("a:plugin:save", "");
        assert!(app.plugin_view().is_none());
        assert_eq!(app.effects.len(), 1);
    }
}
