//! Render account pages in GPUI. Only text entry uses Android's input bridge.
use super::*;
use quill_design::plugins::{Component, Page as PluginPage, account_pages};

pub(super) struct Editor {
    id: uuid::Uuid,
    page: PluginPage,
    values: Vec<String>,
    pending: Option<(u64, usize)>,
}

impl Editor {
    fn open(page: PluginPage) -> Self {
        Self {
            id: uuid::Uuid::new_v4(),
            values: page.controls.iter().map(|c| c.initial.clone()).collect(),
            page,
            pending: None,
        }
    }

    fn prompt(&mut self, index: usize) {
        #[cfg(target_os = "android")]
        if let Some(control) = self.page.controls.get(index)
            && control.kind == quill_design::plugins::Kind::Text
        {
            let token = uuid::Uuid::new_v4().as_u128() as u64;
            if android::edit(token, &control.label, &self.values[index], false) {
                self.pending = Some((token, index));
            }
        }
        #[cfg(not(target_os = "android"))]
        let _ = index;
    }
}

impl Reader {
    fn plugin_online(&self) -> bool {
        let a = &self.appearance;
        self.page == Page::Settings
            && a.pending.is_none()
            && a.connected
            && !a.scope.is_empty()
            && self.account_client().is_some_and(|client| {
                let state = client.state();
                state.status == Status::Connected && state.account_id == a.scope
            })
    }

    pub(super) fn plugin_links(&self, cx: &Context<Self>) -> Vec<gpui::Stateful<Div>> {
        let Some(base) = &self.appearance.base else {
            return vec![];
        };
        if !self.plugin_online() {
            return vec![];
        }
        let controls = Controls::new(colours(), 1.25);
        account_pages(base.plugins())
            .into_iter()
            .filter(|page| page.component != Component::Plan)
            .enumerate()
            .map(|(index, page)| {
                let scope = self.appearance.scope.clone();
                controls
                    .plugin_page(index, &page)
                    .on_click(cx.listener(move |r, _, _, cx| {
                        if r.plugin_online()
                            && r.appearance.scope == scope
                            && r.appearance.plugin.is_none()
                            && r.appearance
                                .base
                                .as_ref()
                                .is_some_and(|base| account_pages(base.plugins()).contains(&page))
                        {
                            r.appearance.plugin = Some(Editor::open(page.clone()));
                            cx.notify();
                        }
                    }))
            })
            .collect()
    }

    pub(crate) fn close_plugin(&mut self) -> bool {
        self.appearance.plugin.take().is_some()
    }

    pub(crate) fn accept_plugin_input(&mut self, token: u64, value: Option<&str>) -> bool {
        let Some(editor) = &mut self.appearance.plugin else {
            return false;
        };
        let Some((expected, index)) = editor.pending else {
            return false;
        };
        if expected != token {
            return false;
        }
        editor.pending = None;
        if let Some(value) = value {
            editor.values[index] = value.to_owned();
        }
        true
    }

    fn save_plugin(&mut self) {
        if self.plugin_online()
            && let Some(client) = self.account_client()
            && let Some(editor) = &self.appearance.plugin
            && editor.pending.is_none()
            && let Some(body) = editor.page.submission(&editor.values)
        {
            self.appearance.pending =
                Some(client.save_plugin_page(&self.appearance.scope, editor.page.path(), body));
            self.close_plugin();
        }
    }

    pub(crate) fn plugin_form(&self, cx: &Context<Self>) -> Option<Div> {
        let editor = self.appearance.plugin.as_ref()?;
        if !self.plugin_online() {
            return None;
        }
        let controls = Controls::new(colours(), 1.25);
        let id = editor.id;
        let mut panel = card().child(label(editor.page.publisher.clone())).child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .child(editor.page.title.clone()),
        );
        if !editor.page.text.is_empty() {
            panel = panel.child(label(editor.page.text.clone()).whitespace_normal());
        }
        for (i, control) in editor.page.controls.iter().enumerate() {
            let change = cx.listener(move |r, value: &String, _, cx| {
                if let Some(editor) = &mut r.appearance.plugin
                    && id == editor.id
                {
                    editor.values[i].clone_from(value);
                    cx.notify();
                }
            });
            let value = &editor.values[i];
            panel = panel.child(controls.plugin_control(
                i,
                control,
                value,
                move |v, w, cx| change(&v, w, cx),
                || {
                    controls
                        .button(
                            ("plugin-text", i),
                            if value.is_empty() {
                                tr("Text").to_owned()
                            } else {
                                value.clone()
                            },
                        )
                        .min_h(px(metrics::TOUCH))
                        .aria_label(control.label.clone())
                        .whitespace_normal()
                        .on_click(cx.listener(move |r, _, _, _| {
                            if let Some(editor) = &mut r.appearance.plugin
                                && id == editor.id
                            {
                                editor.prompt(i);
                            }
                        }))
                        .into_any_element()
                },
            ));
        }
        if editor.page.component == Component::Form {
            panel = if editor.page.submission(&editor.values).is_some() {
                panel.child(Self::button(
                    "plugin-save",
                    tr("Save"),
                    true,
                    cx,
                    Self::save_plugin,
                ))
            } else {
                panel.child(label(tr("Text is too long.")))
            };
        }
        Some(
            panel.child(Self::button("plugin-back", tr("Back"), false, cx, |r| {
                r.close_plugin();
            })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn plugin_keyboard_reply_stays_in_the_open_editor() {
        let page=account_pages(&json!([{"id":"compass","version":"1.0","name":"Compass","pages":[
            {"id":"options","title":"Options","location":"account","component":"form","revision":4,
             "controls":[{"key":"town","type":"text","label":"Town"},{"key":"pin","type":"toggle","label":"Pin"}]}
        ]}])).pop().expect("page");
        let mut r = Reader::new(Preferences::default());
        r.page = Page::Settings;
        let mut editor = Editor::open(page);
        editor.pending = Some((10, 0));
        r.appearance.plugin = Some(editor);
        assert!(!r.accept_plugin_input(11, Some("old")));
        assert!(r.accept_plugin_input(10, Some("Beacon")));
        assert!(!r.accept_plugin_input(10, Some("duplicate")));
        let editor = r.appearance.plugin.as_ref().expect("editor");
        assert_eq!(
            editor.page.submission(&editor.values),
            Some(json!({"version":"1.0","revision":4,"values":{"town":"Beacon","pin":false}}))
        );
        assert!(r.back());
        assert!(r.appearance.plugin.is_none());
        assert!(!r.accept_plugin_input(10, Some("late")));
    }
}
