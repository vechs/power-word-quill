//! The host resolves extension links against current grants. Identifiers stay
//! inside Rust, behind disposable control handles, never in URL or history.
use super::*;
use quill_design::{
    Glyph,
    plugins::{Component, Page, Presentation, Slot, account_pages},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    Account,
    Workspace,
    Campaign,
}

impl App {
    fn surfaces(&self) -> Vec<(Scope, Page)> {
        if !self.administration_available() || self.connection.online == Some(false) {
            return Vec::new();
        }
        account_pages(self.directory_plugins())
            .into_iter()
            .filter(|p| !p.is_plan() || self.plan_page().as_ref() == Some(p))
            .map(|p| (Scope::Account, p))
            .chain(
                self.workspace_plugins()
                    .into_iter()
                    .map(|p| (Scope::Workspace, p)),
            )
            .chain(
                self.campaign_plugins()
                    .into_iter()
                    .map(|p| (Scope::Campaign, p)),
            )
            .collect()
    }

    pub(crate) fn plugin_links(&self, slot: Slot) -> Vec<Node> {
        self.surfaces()
            .into_iter()
            .filter(|(_, p)| p.contributes(slot) && !(p.is_plan() && slot == Slot::AccountMenu))
            .map(|(_, p)| self.plugin_link(&p))
            .collect()
    }

    /// A busy installation must not displace the host's pinned controls.
    pub(crate) fn plugin_shortcut(&self, slot: Slot) -> Option<Node> {
        let mut links = self.plugin_links(slot);
        if links.len() < 2 {
            return links.pop();
        }
        let action = match slot {
            Slot::Knowledge => "x:extensions-knowledge",
            Slot::Navbar => "x:extensions-navbar",
            Slot::AccountMenu => return None,
        };
        Some(tool_icon("Menu", action, Glyph::Ellipsis).class("plugin-link tool-icon"))
    }

    pub(super) fn plugin_link(&self, page: &Page) -> Node {
        let key = page.discovery_key();
        button(page.link_title(), format!("a:surface:{key}"))
            .glyph(page.icon.path())
            .hint(format!("{} · {}", page.publisher, page.title))
            .class("plugin-link")
            .checked(self.get("plugin-surface") == key)
    }

    pub(super) fn active_surface(&self) -> Option<(Scope, Page)> {
        let key = self.fields.get("plugin-surface")?;
        // Billing displays its own busy, error and retry UI while the
        // capabilities request is in flight. Do not expose stale actions.
        if let Some(page) = self.plan_page()
            && page.presentation != Presentation::Inline
            && page.discovery_key() == *key
        {
            return Some((Scope::Account, page));
        }
        self.surfaces()
            .into_iter()
            .find(|(_, p)| !p.is_plan() && p.discovery_key() == *key)
    }

    pub(super) fn open_surface(&mut self, key: &str) {
        if self.protect_draft()
            || !matches!(self.modal.as_str(), "" | "x:status")
            || self.get("plugin-surface") == key
        {
            return;
        }
        let Some((scope, page)) = self
            .surfaces()
            .into_iter()
            .find(|(_, p)| p.discovery_key() == key)
        else {
            return;
        };
        if self.modal == "x:status" {
            if scope != Scope::Campaign
                || page.presentation == Presentation::Inline
                || !page.navigation.is_empty()
            {
                return;
            }
            self.close();
        }
        if page.is_plan() && page.presentation == Presentation::Inline {
            self.end_surface();
            self.billing_action("a:plan");
            return;
        }
        self.end_surface();
        if page.presentation == Presentation::Inline {
            match scope {
                Scope::Campaign => self.open("x:status"),
                Scope::Workspace => self.go("WorkspaceAdmin"),
                Scope::Account => {
                    self.set("plugin-inline", key);
                    self.request("a:plugin-settings", "GET", "/account/settings", Value::Null);
                }
            }
            return;
        }
        self.drawer = false;
        if page.presentation == Presentation::Modal {
            self.modal = "a:surface".into();
        }
        self.set("plugin-surface", key);
        // The capabilities payload deliberately excludes account preferences.
        if page.is_plan() {
            self.discover_plan();
        } else if page.component == Component::Form {
            self.set("plugin-loading", true);
            self.request("a:plugin-settings", "GET", "/account/settings", Value::Null);
        }
    }

    pub(super) fn surface_settings(&mut self, data: Value) {
        if let Some(key) = self.fields.remove("plugin-inline") {
            if self.protect_draft()
                || !self.surfaces().iter().any(|(s, p)| {
                    *s == Scope::Account
                        && p.discovery_key() == key
                        && p.presentation == Presentation::Inline
                })
            {
                return;
            }
            if let Some(index) = account_pages(&data["plugins"])
                .iter()
                .position(|p| p.presentation == Presentation::Inline && key == p.discovery_key())
            {
                self.profile = data;
                self.start_preferences();
                self.plugin_action(&index.to_string());
            }
            return;
        }
        self.fields.remove("plugin-loading");
        if let Some((Scope::Account, page)) = self.active_surface()
            && let Some(form) = account_pages(&data["plugins"]).into_iter().find(|p| {
                p.component == Component::Form
                    && p.discovery_key() == page.discovery_key()
                    && p.presentation == page.presentation
            })
        {
            if !self.profile.is_object() {
                self.profile = data;
            } else {
                self.profile["plugins"] = data["plugins"].clone();
            }
            self.start_plugin_form(&form);
        }
    }

    pub(super) fn end_surface(&mut self) {
        self.form_epoch += 1;
        self.fields.retain(|key, _| !key.starts_with("plugin-"));
        if self.modal == "a:surface" {
            self.modal.clear();
        }
        self.notice.clear();
    }

    pub(crate) fn surface_view(&self) -> Option<Node> {
        self.fields.get("plugin-surface")?;
        let modal = self.modal == "a:surface";
        let mut header = vec![];
        if !modal {
            header.push(
                command("Back", "a:plugin:back")
                    .glyph(Glyph::Back.path())
                    .disabled(self.get("plugin-saving") == "true"),
            );
        }
        let mut title = self.message("Unavailable").to_owned();
        let mut content = Vec::new();
        if let Some((scope, page)) = self.active_surface() {
            title.clone_from(&page.title);
            if !modal {
                header.push(text("h1", &title).class("pref-title"));
            }
            let body = match scope {
                Scope::Workspace => self.workspace_card(&page),
                Scope::Campaign => self.campaign_card(&page, self.campaign_session_count()),
                Scope::Account if page.is_plan() => {
                    group("pref-fields plugin-body", vec![self.plan_panel()])
                }
                Scope::Account if page.component == Component::Form => {
                    if self.get("plugin-loading") == "true" {
                        caption("p", "Loading…")
                    } else if let Some(form) = self.current_plugin() {
                        self.plugin_fields(&form, &mut header)
                    } else {
                        caption("p", "Unavailable")
                    }
                }
                Scope::Account => self.plugin_fields(&page, &mut header),
            };
            content.push(body);
        } else if !modal {
            content.push(caption("p", "Unavailable"));
        }
        if modal {
            if !header.is_empty() {
                content.push(row(header));
            }
            Some(dialog(
                &title,
                vec![group("preferences plugin-workspace", content)],
            ))
        } else {
            content.insert(0, row(header));
            Some(group("preferences plugin-workspace", content))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue(pages: &Value) -> Value {
        json!({"plugins":[{"id":"compass","version":"1.0","name":"Compass","pages":pages}]})
    }

    fn app(pages: &Value) -> App {
        let mut app = App {
            logged_in: true,
            profile: json!({"version":4}),
            tab: "Transcript".into(),
            selected: json!({"id":"s","campaign_id":"c","campaign":"Table","access":{"transcript":true}}),
            workspace: json!({"id":"w","name":"Library"}),
            ..App::default()
        };
        app.catalog = json!({"sessions":[app.selected]});
        app.plan_reply("a:capabilities:0", catalogue(pages));
        app
    }

    #[test]
    fn account_forms_load_real_values_and_only_save_their_own_revision() {
        let form = json!({"location":"account","id":"reading","title":"Reading","component":"form",
            "controls":[{"type":"text","label":"Label","key":"title"}],
            "presentation":"modal","navigation":["account-menu"],"revision":0});
        let mut app = app(&json!([form]));
        app.set("k:query", "parent");
        let link = &app.plugin_links(Slot::AccountMenu)[0];
        app.action(&link.action, "");
        assert_eq!(app.modal, "a:surface");
        assert_eq!(app.effects[0]["path"], "/account/settings");
        app.action("a:plugin:save", "");
        assert_eq!(app.effects.len(), 1);
        let mut stored = form;
        stored["revision"] = json!(17);
        stored["values"] = json!({"title":"Morning"});
        app.accounts_reply("a:plugin-settings", catalogue(&json!([stored])));
        assert_eq!(app.get("plugin-0"), "Morning");
        app.set("plugin-0", "Evening");
        app.action("a:plugin:save", "");
        app.action("a:plugin:save", "");
        assert_eq!(app.effects.len(), 2);
        assert_eq!(app.effects[1]["body"]["revision"], 17);
        assert_eq!(app.effects[1]["body"]["values"], json!({"title":"Evening"}));
        app.accounts_reply("a:plugin-saved", json!({"saved":true}));
        assert!(app.modal.is_empty());
        assert_eq!(app.get("k:query"), "parent");
        app.action(&link.action, "");
        app.plan_reply("a:capabilities:check:0", json!({"plugins":[]}));
        assert!(app.modal.is_empty());
        assert!(app.active_surface().is_none());
        app.action(&link.action, "");
        assert_eq!(app.effects.len(), 3);
    }

    #[test]
    fn dashboard_actions_are_scoped_to_the_visible_page_and_current_grants() {
        let mut app = app(&json!([
            {"location":"campaign","id":"read","title":"Read","component":"dashboard",
             "presentation":"workspace","navigation":["navbar"],
             "sections":[{"component":"action","action":"campaign.sessions"}]},
            {"location":"campaign","id":"notes","title":"Notes","component":"dashboard",
             "presentation":"modal","navigation":["knowledge"],
             "sections":[{"component":"action","action":"campaign.notebook"}]},
            {"location":"workspace","id":"guide","title":"Guide","component":"information",
             "presentation":"workspace","navigation":["navbar"]}
        ]));
        assert!(app.campaign_cards(1).is_empty());
        assert_eq!(app.plugin_links(Slot::Navbar).len(), 2);
        app.workspace["library_access"] = json!(false);
        let links = app.plugin_links(Slot::Navbar);
        assert_eq!(links.len(), 1);
        app.action(&links[0].action, "");
        assert!(app.watching_plan());
        app.action("x:plugin-notebook", "");
        assert_eq!(app.tab, "Transcript");
        app.action("a:plugin:back", "");
        let shortcut = &app.plugin_links(Slot::Knowledge)[0];
        app.action(&shortcut.action, "");
        assert_eq!(app.modal, "a:surface");
        app.catalog["sessions"] = json!([]);
        app.action("x:plugin-notebook", "");
        assert_eq!(app.tab, "Transcript");
        assert!(app.plugin_links(Slot::Knowledge).is_empty());
        assert!(!app.watching_plan());
        app.action("close", "");
        assert!(app.modal.is_empty());
        app.catalog["sessions"] = json!([app.selected]);
        app.action(&shortcut.action, "");
        app.action("x:plugin-notebook", "");
        assert_eq!(app.tab, "Notebook");
        app.demo = true;
        assert!(app.plugin_links(Slot::Navbar).is_empty());
    }
}
