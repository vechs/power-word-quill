//! Each signed-in Preferences dialog owns its account plugin draft.
pub(super) mod scope;
use super::*;
use quill_design::plugins::{Component, Kind, Page, account_pages};

pub(super) mod device;

pub(in crate::ui) struct Editor {
    id: Uuid,
    pub(super) page: Page,
    inputs: Vec<Option<Field>>,
    values: Vec<String>,
}

impl Editor {
    fn open(page: Page, cx: &mut Context<Desktop>) -> Self {
        Self {
            id: Uuid::new_v4(),
            inputs: page
                .controls
                .iter()
                .map(|item| (item.kind == Kind::Text).then(|| field(item.initial.clone(), cx)))
                .collect(),
            values: page
                .controls
                .iter()
                .map(|item| item.initial.clone())
                .collect(),
            page,
        }
    }

    pub(super) fn render(
        &self,
        saving: bool,
        dashboard: Option<&scope::Snapshot>,
        cx: &Context<Desktop>,
    ) -> (String, Div, Option<Stateful<Div>>) {
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(label(self.page.publisher.clone()).whitespace_normal());
        if saving {
            return (
                self.page.title.clone(),
                panel.child(label(tr("Saving…"))),
                None,
            );
        }
        panel = panel.child(button("plugin-return", tr("Back")).on_click(cx.listener(
            |v, _, _, cx| {
                if let Some(Dialog::Personal(f)) = &mut v.dialog
                    && !f.saving
                {
                    f.plugin = None;
                    cx.notify();
                }
            },
        )));
        if !self.page.text.is_empty() {
            panel = panel.child(label(self.page.text.clone()).whitespace_normal());
        }
        if self.page.component == Component::Dashboard
            && let Some(scope) = dashboard
        {
            panel = panel.child(scope.panel(self, cx));
        }
        panel = self.fields(panel, cx);
        (
            self.page.title.clone(),
            panel,
            (self.page.component == Component::Form).then(|| {
                button("plugin-save", tr("Save"))
                    .on_click(cx.listener(|v, _, _, cx| v.save_plugin(cx)))
            }),
        )
    }

    fn fields(&self, mut panel: Div, cx: &Context<Desktop>) -> Div {
        let id = self.id;
        for (i, control) in self.page.controls.iter().enumerate() {
            let change = cx.listener(move |v, value: &String, _, cx| {
                let active = match &mut v.dialog {
                    Some(Dialog::Personal(f)) if !f.saving => f.plugin.as_mut(),
                    Some(Dialog::Plugins { editor, .. }) => editor.as_deref_mut(),
                    None => v.plugins.workspace.as_deref_mut(),
                    _ => None,
                };
                if let Some(editor) = active
                    && editor.id == id
                    && let Some(slot) = editor.values.get_mut(i)
                {
                    slot.clone_from(value);
                    cx.notify();
                }
            });
            panel = panel.child(controls().plugin_control(
                i,
                control,
                &self.values[i],
                move |value, window, cx| change(&value, window, cx),
                || {
                    self.inputs[i].as_ref().map_or_else(
                        || div().into_any_element(),
                        |field| {
                            input(("plugin-text", i), field, tr("Text"))
                                .aria_label(control.label.clone())
                                .into_any_element()
                        },
                    )
                },
            ));
        }
        panel
    }

    fn draft(&self, cx: &Context<Desktop>) -> Vec<String> {
        self.inputs
            .iter()
            .zip(&self.values)
            .map(|(input, value)| {
                input
                    .as_ref()
                    .map_or_else(|| value.clone(), |f| f.read(cx).as_str().to_owned())
            })
            .collect()
    }
}

impl Desktop {
    #[cfg(pwq_knowledge_capture)]
    pub(in crate::ui) fn capture_plugin(&mut self, cx: &mut Context<Self>) {
        self.capture_usage(cx);
        if let Some(Dialog::Personal(form)) = &mut self.dialog {
            let pages = serde_json::json!([{"id":"reading","version":"1.0.0","name":"Reading preferences","pages":[
                {"id":"digest","title":"Session digest","location":"account","component":"form","revision":1,
                "text":"Save your digest preferences on this server. This example never sends email.",
                "controls":[{"type":"toggle","key":"summary","label":"Include a summary"},
                    {"type":"select","key":"frequency","label":"Frequency","options":["Weekly","Monthly"]},
                    {"type":"text","key":"signature","label":"Closing line"}],
                "values":{"summary":true,"frequency":"Monthly","signature":"See you at the table"}}
            ]}]);
            let page = account_pages(&pages).pop().expect("example plugin");
            form.usage = None;
            form.plugin = Some(Editor::open(page, cx));
        }
    }

    pub(super) fn plugin_buttons(&self, form: &Personal, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        let dialog = form.id;
        self.plugin_pages(form)
            .into_iter()
            .enumerate()
            .map(|(index, page)| {
                controls()
                    .plugin_page(index, &page)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.activate_account_plugin(dialog, &page, cx);
                    }))
            })
            .collect()
    }

    pub(super) fn activate_account_plugin(
        &mut self,
        dialog: Uuid,
        page: &Page,
        cx: &mut Context<Self>,
    ) {
        if let Some(Dialog::Personal(current)) = &self.dialog
            && self.server.can_manage()
            && self.plugin_pages(current).contains(page)
            && let Some(Dialog::Personal(form)) = &mut self.dialog
            && form.id == dialog
            && !form.saving
            && form.plugin.is_none()
            && Arc::ptr_eq(&form.scope, &self.server.stop)
        {
            if page.is_plan() && form.profile.plan_page().as_ref() == Some(page) {
                self.load_usage(cx);
            } else if !page.is_plan() {
                form.plugin = Some(Editor::open(page.clone(), cx));
                cx.notify();
            }
        }
    }

    pub(in crate::ui) fn server_plugin_workspace(&self) -> Option<&Personal> {
        let Some(Dialog::Personal(form)) = &self.dialog else {
            return None;
        };
        let presentation = if let Some(editor) = &form.plugin {
            editor.page.presentation
        } else if form.usage.is_some() {
            form.profile.plan_page()?.presentation
        } else {
            return None;
        };
        (presentation == quill_design::plugins::Presentation::Workspace).then_some(form)
    }

    pub(in crate::ui) fn server_plugin_body(
        &self,
        form: &Personal,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let (name, body, save) = self.personal_form(form, cx);
        div()
            .id("server-plugin-workspace")
            .size_full()
            .overflow_y_scroll()
            .p_5()
            .child(
                div()
                    .mx_auto()
                    .max_w(ui_px(860.))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(heading(name))
                    .children(self.message_banner(cx))
                    .child(body)
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(button("close-plugin-workspace", tr("Close")).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.dialog = None;
                                    cx.notify();
                                }),
                            ))
                            .children(save),
                    ),
            )
    }

    fn save_plugin(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::Personal(form)) = &mut self.dialog else {
            return;
        };
        let Some(editor) = &form.plugin else {
            return;
        };
        let Some(api) = self
            .server
            .account
            .as_ref()
            .and_then(|url| self.server.client_for(url, &self.server.stop))
        else {
            return;
        };
        if form.saving || !Arc::ptr_eq(&form.scope, &self.server.stop) {
            return;
        }
        let draft = editor.draft(cx);
        let Some(payload) = editor.page.submission(&draft) else {
            self.error = Some(tr("Text is too long.").into());
            cx.notify();
            return;
        };
        form.saving = true;
        let path = editor.page.path();
        let id = form.id;
        let stop = Arc::clone(&form.scope);
        let req = self.runtime.spawn_blocking(move || {
            api.send_json::<serde_json::Value>(&path, &payload, 16 * 1024)
                .is_ok_and(|response| response["saved"] == true)
        });
        cx.spawn(async move |this, cx| {
            let saved = req.await.unwrap_or(false);
            let _ = this.update(cx, |v, cx| {
                if !Arc::ptr_eq(&stop, &v.server.stop) || stop.load(Ordering::Acquire) {
                    return;
                }
                if let Some(Dialog::Personal(form)) = &mut v.dialog
                    && form.id == id
                {
                    if saved {
                        if let Some(editor) = form.plugin.take() {
                            editor.page.acknowledge(&mut form.profile.plugins, &draft);
                        }
                        form.saving = false;
                    } else {
                        form.saving = false;
                        v.error = Some(
                            tr("Reopen account settings to review the latest changes.").into(),
                        );
                    }
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn only_a_missing_inventory_can_use_the_legacy_managed_plan() {
        let mut data = json!({"version":1,"username":"robin","display_name":"Robin",
            "default_visibility":"private","managed_billing":true,"preferences":{}});
        let parse = |data| serde_json::from_value::<Preferences>(data).expect("synthetic account");
        assert!(parse(data.clone()).plan_page().is_some());
        for invalid in [json!(null), json!({}), json!([])] {
            data["plugins"] = invalid;
            assert!(parse(data.clone()).plan_page().is_none());
            let mobile = serde_json::from_value::<quill_sync::AccountPreferences>(data.clone())
                .expect("mobile");
            assert_eq!(mobile.plugins(), &json!([]));
        }
    }

    #[test]
    fn native_forms_are_independent_of_managed_billing_and_profile_settings() {
        let mut account:Preferences=serde_json::from_value(json!({
            "version":1,"username":"robin","display_name":"Robin","default_visibility":"private",
            "plugins":[{"id":"compass","name":"Compass","version":"1.0","pages":[
            {"location":"account","id":"appearance","title":"Compass layout","component":"form","revision":2,
              "controls":[{"type":"toggle","key":"labels","label":"Labels"}]}]}]})).expect("synthetic profile");
        assert!(!account.managed_billing);
        let pages = account_pages(&account.plugins);
        let values = ["true".to_string()];
        assert_eq!(
            pages[0].submission(&values),
            Some(json!({"revision":2,"version":"1.0","values":{"labels":true}}))
        );
        assert!(pages[0].acknowledge(&mut account.plugins, &values));
        assert!(!pages[0].acknowledge(&mut account.plugins, &values));
        assert_eq!(account.version, 1);
    }
}
