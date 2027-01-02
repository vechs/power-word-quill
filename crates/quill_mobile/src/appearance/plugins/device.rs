//! Installed pages never borrow the signed-in profile or submit its credentials.
use super::*;
use quill_design::plugins::{Entry, Presentation, Slot};
use quill_plugin_library::{CATALOG_URL, Catalog, Library};
use quill_ui::plugins::{LibraryAction, LibraryCard};

#[derive(Default)]
pub(crate) struct DevicePlugins {
    library: Option<Library>,
    pages: Vec<PluginPage>,
    pub(super) editor: Option<Editor>,
    removing: Option<String>,
    notice: Option<&'static str>,
    refresh: Option<Receiver<Option<Catalog>>>,
}

impl DevicePlugins {
    #[cfg(any(target_os = "android", test))]
    pub(crate) fn open(path: &std::path::Path) -> Self {
        let library = Library::open(path).ok();
        let pages = library.as_ref().map(Library::pages).unwrap_or_default();
        Self {
            library,
            pages,
            ..Default::default()
        }
    }

    pub(crate) fn dismiss(&mut self) -> bool {
        self.notice = None;
        self.editor.take().is_some() || self.removing.take().is_some()
    }

    pub(crate) fn full_page(&self) -> bool {
        self.editor
            .as_ref()
            .is_some_and(|e| e.page.presentation == Presentation::Workspace)
    }

    pub(crate) fn poll(&mut self) -> bool {
        let Some(receiver) = &self.refresh else {
            return false;
        };
        let catalog = match receiver.try_recv() {
            Err(TryRecvError::Empty) => return false,
            result => result.ok().flatten(),
        };
        self.refresh = None;
        self.notice = if let Some(lib) = &mut self.library
            && catalog.is_some_and(|c| lib.refresh(c).is_ok())
        {
            Some("Library updated")
        } else {
            Some("Refresh failed. The saved catalogue is still available.")
        };
        true
    }
}

impl Reader {
    fn refresh_device_library(&mut self) {
        if self.device_plugins.refresh.is_some() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        self.device_plugins.refresh = Some(rx);
        self.device_plugins.notice = None;
        std::thread::spawn(move || {
            let _ = tx.send(Catalog::fetch(CATALOG_URL).ok());
        });
    }

    fn open_device_plugin(&mut self, page: PluginPage) {
        if !self.device_plugins.pages.contains(&page) {
            return;
        }
        if page.presentation != Presentation::Modal {
            self.goto(Page::Plugins);
            if self.page != Page::Plugins {
                return;
            }
        }
        self.drawer = false;
        self.account_open = false;
        self.device_plugins.dismiss();
        self.device_plugins.editor = Some(Editor::open(page));
    }

    pub(crate) fn device_shortcuts(
        &self,
        slot: Slot,
        cx: &Context<Self>,
    ) -> Vec<gpui::Stateful<Div>> {
        let controls = Controls::new(colours(), 1.2);
        self.device_plugins
            .pages
            .iter()
            .cloned()
            .map(|p| (None, p))
            .chain(
                self.online_account_pages()
                    .into_iter()
                    .map(|p| (Some(self.appearance.scope.clone()), p)),
            )
            .filter(|(_, page)| page.contributes(slot))
            .enumerate()
            .map(|(i, (scope, page))| {
                let path = page.path();
                controls
                    .control((
                        match slot {
                            Slot::Navbar => "drawer-plugin",
                            Slot::Knowledge => "knowledge-plugin",
                            Slot::AccountMenu => "account-plugin",
                        },
                        i,
                    ))
                    .min_h(px(metrics::TOUCH))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .aria_label(format!("{} · {}", page.publisher, page.link_title()))
                    .child(controls.glyph(page.icon.path(), 18., colours().accent))
                    .child(
                        div()
                            .flex_1()
                            .whitespace_normal()
                            .child(page.link_title().to_owned()),
                    )
                    .on_click(cx.listener(move |r, _, _, cx| {
                        if let Some(scope) = &scope {
                            if r.appearance.scope != *scope || !r.plugin_online() {
                                return;
                            }
                            r.goto(Page::Settings);
                            if r.page != Page::Settings {
                                return;
                            }
                            r.refresh_appearance();
                            if r.appearance.pending.is_some() {
                                r.appearance.shortcut = Some((slot, path.clone()));
                            }
                        } else if let Some(p) = r
                            .device_plugins
                            .pages
                            .iter()
                            .find(|p| p.path() == path && p.contributes(slot))
                            .cloned()
                        {
                            r.open_device_plugin(p);
                        }
                        cx.notify();
                    }))
            })
            .collect()
    }

    fn device_library_action(&mut self, entry: &Entry, action: LibraryAction) {
        if self.page != Page::Plugins || self.device_plugins.editor.is_some() {
            return;
        }
        let state = &mut self.device_plugins;
        let Some(lib) = &mut state.library else {
            return;
        };
        if !lib.entries().contains(entry) {
            return;
        }
        state.notice = None;
        let id = &entry.id;
        let result = match action {
            LibraryAction::Open(page) => return self.open_device_plugin(*page),
            LibraryAction::Install => lib.install(id),
            LibraryAction::Enable(enabled) => lib.set_enabled(id, enabled),
            LibraryAction::Confirm => {
                state.removing = Some(id.clone());
                return;
            }
            LibraryAction::Cancel => {
                state.removing = None;
                return;
            }
            LibraryAction::Remove if state.removing.as_ref() == Some(id) => lib.uninstall(id),
            LibraryAction::Remove => return,
        };
        if result.is_ok() {
            state.removing = None;
            state.pages = lib.pages();
        } else {
            state.notice = Some("Could not change this plugin on this device.");
        }
    }

    fn save_device_plugin(&mut self, id: uuid::Uuid) {
        let state = &mut self.device_plugins;
        if let Some(editor) = &state.editor
            && editor.id == id
            && editor.pending.is_none()
            && let Some(lib) = &mut state.library
        {
            if lib.save(&editor.page, &editor.values).is_ok() {
                state.pages = lib.pages();
                state.editor = None;
                state.notice = Some("Saved on this device");
            } else {
                state.notice = Some("Could not save plugin settings on this device.");
            }
        }
    }

    fn device_plugin_form(&self, editor: &Editor, cx: &Context<Self>) -> Div {
        let id = editor.id;
        let panel = card()
            .gap_2()
            .child(title(editor.page.title.clone()))
            .child(
                label(format!(
                    "{} · {}",
                    editor.page.publisher,
                    tr("On this device")
                ))
                .whitespace_normal(),
            )
            .when(!editor.page.text.is_empty(), |d| {
                d.child(div().whitespace_normal().child(editor.page.text.clone()))
            });
        Self::plugin_fields(panel, editor, cx)
            .when_some(self.device_plugins.notice, |d, n| d.child(label(tr(n))))
            .when(editor.page.component == Component::Form, |d| {
                d.child(Self::button(
                    "device-save",
                    tr("Save"),
                    true,
                    cx,
                    move |r| r.save_device_plugin(id),
                ))
            })
            .child(Self::button("device-close", tr("Back"), false, cx, |r| {
                r.device_plugins.dismiss();
            }))
    }

    pub(crate) fn device_plugin_overlay(&self, cx: &Context<Self>) -> Option<Div> {
        let body = if let Some(editor) = &self.device_plugins.editor {
            if editor.page.presentation != Presentation::Modal {
                return None;
            }
            self.device_plugin_form(editor, cx)
        } else if self.server_presentation() == Some(Presentation::Modal) {
            self.plugin_form(cx)?
        } else {
            return None;
        };
        Some(
            div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgba(0x0e0914bb))
                .p_4()
                .flex()
                .items_center()
                .child(
                    div()
                        .id("plugin-overlay")
                        .w_full()
                        .max_h_full()
                        .overflow_y_scroll()
                        .child(body),
                ),
        )
    }

    pub(crate) fn device_library(&self, cx: &Context<Self>) -> Div {
        let state = &self.device_plugins;
        if let Some(editor) = &state.editor
            && editor.page.presentation != Presentation::Modal
        {
            return self.device_plugin_form(editor, cx);
        }
        let Some(lib) = &state.library else {
            return card().child(tr("Cannot open the local plugin library."));
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .flex_none()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        label(tr(
                            "Installed plugins and their settings stay on this device.",
                        ))
                        .flex_1()
                        .whitespace_normal(),
                    )
                    .when(state.refresh.is_some(), |d| {
                        d.child(label(tr("Refreshing…")))
                    })
                    .when(state.refresh.is_none(), |d| {
                        d.child(Self::refresh_button(
                            "refresh-plugins",
                            cx,
                            Self::refresh_device_library,
                        ))
                    }),
            )
            .when_some(state.notice, |d, n| d.child(label(tr(n))))
            .children(lib.entries().into_iter().enumerate().map(|(index, entry)| {
                let selected = entry.clone();
                let submit = cx.listener(move |r, act: &LibraryAction, _, cx| {
                    r.device_library_action(&selected, act.clone());
                    cx.notify();
                });
                Controls::new(colours(), 1.2).library_card(
                    LibraryCard {
                        index,
                        pages: &lib.pages_for(&entry.id),
                        entry: &entry,
                        confirming: state.removing.as_ref() == Some(&entry.id),
                    },
                    tr,
                    move |act, w, cx| submit(&act, w, cx),
                )
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn offline_workspace_saves_and_reopens_without_an_account() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut reader = Reader::new(Preferences::default());
        reader.device_plugins = DevicePlugins::open(&dir);
        reader.goto(Page::Plugins);
        let entry = reader
            .device_plugins
            .library
            .as_ref()
            .expect("library")
            .entries()
            .into_iter()
            .find(|e| e.id == "table-checklist")
            .expect("sample");
        reader.device_library_action(&entry, LibraryAction::Install);
        let page = reader
            .device_plugins
            .pages
            .first()
            .expect("local page")
            .clone();
        reader.open_device_plugin(page);
        assert!(reader.device_plugins.full_page());
        let editor = reader.device_plugins.editor.as_mut().expect("open");
        let id = editor.id;
        editor.pending = Some((123, 0));
        assert!(reader.accept_plugin_input(123, Some("Lighthouse")));
        reader.save_device_plugin(id);
        reader.device_plugins = DevicePlugins::open(&dir);
        assert_eq!(
            reader.device_plugins.pages[0].controls[0].initial,
            "Lighthouse"
        );
        assert!(reader.appearance.base.is_none());
        std::fs::remove_dir_all(&dir).expect("synthetic cleanup");
    }

    #[test]
    fn leaving_settings_disarms_pending_server_shortcuts() {
        let mut reader = Reader::new(Preferences::default());
        reader.goto(Page::Settings);
        reader.appearance.shortcut = Some((Slot::Navbar, "plugins/account/pages/usage".into()));
        assert!(reader.back());
        assert!(reader.appearance.shortcut.is_none());
        reader.open_server_shortcut(Slot::Navbar, "plugins/account/pages/usage");
        assert!(reader.appearance.plugin.is_none());
    }

    #[test]
    fn inactive_plugins_cannot_be_reopened_from_a_stale_shortcut() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut reader = Reader::new(Preferences::default());
        reader.device_plugins = DevicePlugins::open(&dir);
        let selected = |reader: &Reader| {
            reader
                .device_plugins
                .library
                .as_ref()
                .expect("sample library")
                .entries()
                .into_iter()
                .find(|entry| entry.id == "story-prompts")
                .expect("sample modal")
        };
        reader.goto(Page::Plugins);
        reader.device_library_action(&selected(&reader), LibraryAction::Install);
        let page = reader.device_plugins.pages[0].clone();
        assert!(page.contributes(Slot::Knowledge));
        reader.goto(Page::Knowledge);
        reader.open_device_plugin(page.clone());
        assert!(reader.device_plugins.editor.is_some());
        assert!(reader.back());
        assert_eq!(reader.page, Page::Knowledge);
        reader.goto(Page::Plugins);
        reader.device_library_action(&selected(&reader), LibraryAction::Enable(false));
        reader.open_device_plugin(page);
        assert!(reader.device_plugins.editor.is_none());
        reader.device_library_action(&selected(&reader), LibraryAction::Remove);
        assert!(selected(&reader).installed.is_some());
        reader.device_library_action(&selected(&reader), LibraryAction::Confirm);
        reader.device_library_action(&selected(&reader), LibraryAction::Remove);
        assert!(selected(&reader).installed.is_none());
        std::fs::remove_dir_all(&dir).expect("synthetic cleanup");
    }
}
