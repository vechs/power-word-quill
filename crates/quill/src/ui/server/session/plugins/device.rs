//! Local packages use the same fields as server pages, with a separate save destination.
use super::*;
use quill_design::plugins::{Entry, Presentation, Slot};
use quill_plugin_library::{CATALOG_URL, Catalog, Library as DeviceLibrary};
use quill_ui::plugins::{LibraryAction, LibraryCard};

pub(in crate::ui) struct DevicePlugins {
    library: Option<DeviceLibrary>,
    pages: Vec<Page>,
    remote: Vec<Shortcut>,
    refreshing: bool,
    pub(in crate::ui) workspace: Option<Box<Editor>>,
}

impl DevicePlugins {
    pub(in crate::ui) fn open(active: bool) -> Self {
        let library = active
            .then(Settings::path)
            .transpose()
            .ok()
            .flatten()
            .and_then(|p| DeviceLibrary::open(&p.with_file_name("plugins")).ok());
        let pages = library
            .as_ref()
            .map(DeviceLibrary::pages)
            .unwrap_or_default();
        Self {
            library,
            pages,
            remote: Vec::new(),
            refreshing: false,
            workspace: None,
        }
    }
}

/// Store only the label and the routing key. Plugin drafts and server settings
/// never travel with a menu item.
#[derive(Clone)]
pub(in crate::ui) struct Shortcut {
    pub(in crate::ui) title: String,
    pub(in crate::ui) publisher: String,
    icon: quill_design::Glyph,
    slot: Slot,
    path: String,
    server: Option<Arc<AtomicBool>>,
}

impl Shortcut {
    fn new(page: &Page, slot: Slot, server: Option<Arc<AtomicBool>>) -> Self {
        Self {
            title: page.link_title().into(),
            publisher: page.publisher.clone(),
            icon: page.icon,
            slot,
            path: page.path(),
            server,
        }
    }
}

impl Desktop {
    pub(in crate::ui::server::session) fn remember_plugin_links(&mut self, profile: &Preferences) {
        let billing = self
            .server
            .account
            .as_deref()
            .and_then(signin::plan_url)
            .is_some();
        self.plugins.remote.clear();
        for page in account_pages(&profile.plugins) {
            if page.is_plan() && (!billing || profile.plan_page().as_ref() != Some(&page)) {
                continue;
            }
            for slot in &page.navigation {
                self.plugins.remote.push(Shortcut::new(
                    &page,
                    *slot,
                    Some(Arc::clone(&self.server.stop)),
                ));
            }
        }
    }

    fn current_shortcut(&self, scope: &Arc<AtomicBool>) -> bool {
        self.server.can_manage()
            && Arc::ptr_eq(scope, &self.server.stop)
            && !scope.load(Ordering::Acquire)
    }

    pub(in crate::ui) fn plugin_links_at(&self, slot: Slot) -> Vec<Shortcut> {
        if self.demo_host.is_some() {
            return Vec::new();
        }
        self.plugins
            .pages
            .iter()
            .filter(|p| p.contributes(slot))
            .map(|p| Shortcut::new(p, slot, None))
            .chain(
                self.plugins
                    .remote
                    .iter()
                    .filter(|p| {
                        p.slot == slot
                            && p.server.as_ref().is_some_and(|s| self.current_shortcut(s))
                    })
                    .cloned(),
            )
            .collect()
    }

    pub(in crate::ui) fn activate_shortcut(&mut self, target: &Shortcut, cx: &mut Context<Self>) {
        if self.wizard_navigation_guarded() || self.demo_host.is_some() {
            return;
        }
        if let Some(scope) = &target.server {
            if self.current_shortcut(scope) {
                self.menu = None;
                self.load_plugin_settings(
                    Some(AccountPage::Preferences),
                    Some((target.slot, target.path.clone())),
                    cx,
                );
            }
        } else if let Some(page) = self
            .plugins
            .pages
            .iter()
            .find(|p| p.path() == target.path && p.contributes(target.slot))
            .cloned()
        {
            self.open_device_plugin(page, cx);
        }
    }

    pub(in crate::ui) fn plugin_nav_width(&self) -> gpui::Pixels {
        ui_px(if self.plugin_links_at(Slot::Navbar).is_empty() {
            0.
        } else {
            38.
        })
    }

    pub(in crate::ui) fn device_plugin_links(
        &self,
        slot: Slot,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let mut pages = self.plugin_links_at(slot);
        let page = pages.pop()?;
        let id = if slot == Slot::Navbar {
            "device-navbar"
        } else {
            "device-knowledge"
        };
        if !pages.is_empty() {
            return Some(self.picker(
                Menu::DevicePages(slot),
                tool_button(id, "ellipsis.svg", tr("Plugins")),
                cx,
            ));
        }
        let active = self
            .plugins
            .workspace
            .as_ref()
            .is_some_and(|e| page.server.is_none() && e.page.path() == page.path);
        Some(
            tool_button(
                id,
                page.icon.path(),
                format!("{} · {}", page.publisher, page.title),
            )
            .when(active, |d| d.border_1().border_color(color(ACCENT)))
            .on_click(cx.listener(move |v, _, _, cx| v.activate_shortcut(&page, cx))),
        )
    }

    pub(in crate::ui) fn device_plugin_library(&mut self, cx: &mut Context<Self>) {
        if self.demo_host.is_some() || self.wizard_navigation_guarded() {
            return;
        }
        self.dialog = Some(Dialog::Plugins {
            removing: None,
            editor: None,
        });
        self.menu = None;
        cx.notify();
    }

    pub(in crate::ui) fn open_device_plugin(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.demo_host.is_some()
            || !self.plugins.pages.contains(&page)
            || self.wizard_navigation_guarded()
        {
            return;
        }
        self.menu = None;
        self.hide_campaign_search();
        let editor = Box::new(Editor::open(page, cx));
        if editor.page.presentation == Presentation::Workspace {
            self.dialog = None;
            self.plugins.workspace = Some(editor);
        } else {
            self.dialog = Some(Dialog::Plugins {
                removing: None,
                editor: Some(editor),
            });
        }
        cx.notify();
    }

    fn device_library_action(
        &mut self,
        entry: &Entry,
        action: LibraryAction,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::Plugins {
            removing,
            editor: None,
        }) = &mut self.dialog
        else {
            return;
        };
        let Some(lib) = &mut self.plugins.library else {
            return;
        };
        if !lib.entries().contains(entry) {
            return;
        }
        let id = &entry.id;
        let result = match action {
            LibraryAction::Open(page) => return self.open_device_plugin(*page, cx),
            LibraryAction::Install => lib.install(id),
            LibraryAction::Enable(enable) => lib.set_enabled(id, enable),
            LibraryAction::Confirm => {
                *removing = Some(id.clone());
                cx.notify();
                return;
            }
            LibraryAction::Cancel => {
                *removing = None;
                cx.notify();
                return;
            }
            LibraryAction::Remove if removing.as_ref() == Some(id) => lib.uninstall(id),
            LibraryAction::Remove => return,
        };
        if result.is_err() {
            self.error = Some(tr("Could not change this plugin on this device.").into());
        } else {
            *removing = None;
            self.plugins.pages = lib.pages();
            if self
                .plugins
                .workspace
                .as_ref()
                .is_some_and(|e| !self.plugins.pages.contains(&e.page))
            {
                self.plugins.workspace = None;
            }
        }
        cx.notify();
    }

    fn refresh_device_library(&mut self, cx: &mut Context<Self>) {
        if self.plugins.refreshing
            || !matches!(self.dialog, Some(Dialog::Plugins { editor: None, .. }))
        {
            return;
        }
        self.plugins.refreshing = true;
        let task = self.runtime.spawn_blocking(|| Catalog::fetch(CATALOG_URL));
        cx.spawn(async move |this, cx| {
            let catalog = task.await.ok().and_then(Result::ok);
            let _ = this.update(cx, |v, cx| {
                v.plugins.refreshing = false;
                if let Some(lib) = &mut v.plugins.library
                    && !catalog.is_some_and(|c| lib.refresh(c).is_ok())
                {
                    v.error =
                        Some(tr("Refresh failed. The saved catalogue is still available.").into());
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn save_device_plugin(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let editor = match &self.dialog {
            Some(Dialog::Plugins { editor, .. }) => editor.as_deref(),
            None => self.plugins.workspace.as_deref(),
            _ => None,
        };
        let Some(editor) = editor.filter(|e| e.id == id) else {
            return;
        };
        let Some(lib) = &mut self.plugins.library else {
            return;
        };
        if lib.save(&editor.page, &editor.draft(cx)).is_err() {
            self.error = Some(tr("Could not save plugin settings on this device.").into());
        } else {
            self.plugins.pages = lib.pages();
            if self.dialog.is_some() {
                self.dialog = None;
            } else {
                self.plugins.workspace = None;
            }
            self.inform(tr("Saved on this device"), cx);
        }
        cx.notify();
    }

    fn device_plugin_fields(
        &self,
        editor: &Editor,
        cx: &Context<Self>,
    ) -> (Div, Option<Stateful<Div>>) {
        let id = editor.id;
        let mut panel = div().flex().flex_col().gap_3().child(
            label(format!(
                "{} · {}",
                editor.page.publisher,
                tr("On this device")
            ))
            .whitespace_normal(),
        );
        if !editor.page.text.is_empty() {
            panel = panel.child(div().whitespace_normal().child(editor.page.text.clone()));
        }
        let save = (editor.page.component == Component::Form).then(|| {
            button("save-device-plugin", tr("Save"))
                .on_click(cx.listener(move |v, _, _, cx| v.save_device_plugin(id, cx)))
        });
        (editor.fields(panel, cx), save)
    }

    pub(in crate::ui) fn device_plugin_workspace(
        &self,
        editor: &Editor,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (panel, save) = self.device_plugin_fields(editor, cx);
        div()
            .id("device-plugin-workspace")
            .size_full()
            .overflow_y_scroll()
            .p_5()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .mx_auto()
                    .max_w(ui_px(720.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(glyph(editor.page.icon.path(), 22., ACCENT))
                            .child(heading(editor.page.title.clone()).flex_1())
                            .child(
                                button("device-plugin-back", tr("Back")).on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.plugins.workspace = None;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(card().p_4().child(panel))
                    .child(div().flex().justify_end().children(save)),
            )
    }

    pub(in crate::ui) fn device_plugin_modal(
        &self,
        removing: Option<&str>,
        editor: Option<&Editor>,
        cx: &Context<Self>,
    ) -> (String, Div, Option<Stateful<Div>>) {
        if let Some(editor) = editor {
            let (mut panel, save) = self.device_plugin_fields(editor, cx);
            if editor.page.presentation == Presentation::Inline {
                panel = panel.child(
                    button("device-plugin-library", tr("Back to library"))
                        .on_click(cx.listener(|v, _, _, cx| v.device_plugin_library(cx))),
                );
            }
            return (editor.page.title.clone(), panel, save);
        }
        let title = tr("Plugin library").to_owned();
        let Some(lib) = &self.plugins.library else {
            return (
                title,
                div().child(tr("Cannot open the local plugin library.")),
                None,
            );
        };
        let panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        label(tr(
                            "Installed plugins and their settings stay on this device.",
                        ))
                        .flex_1()
                        .whitespace_normal(),
                    )
                    .when(self.plugins.refreshing, |d| {
                        d.child(label(tr("Refreshing…")))
                    })
                    .when(!self.plugins.refreshing, |d| {
                        d.child(
                            refresh_button("refresh-plugin-catalogue")
                                .on_click(cx.listener(|v, _, _, cx| v.refresh_device_library(cx))),
                        )
                    }),
            )
            .children(lib.entries().into_iter().enumerate().map(|(index, entry)| {
                let selected = entry.clone();
                let submit = cx.listener(move |v, action: &LibraryAction, _, cx| {
                    v.device_library_action(&selected, action.clone(), cx)
                });
                controls().library_card(
                    LibraryCard {
                        index,
                        pages: &lib.pages_for(&entry.id),
                        confirming: removing == Some(entry.id.as_str()),
                        entry: &entry,
                    },
                    tr,
                    move |act, w, cx| submit(&act, w, cx),
                )
            }));
        (title, panel, None)
    }
}

#[cfg(pwq_knowledge_capture)]
impl Desktop {
    pub(in crate::ui) fn capture_device_plugin(
        &mut self,
        name: &str,
        root: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        self.demo_host = None;
        self.dialog = None;
        self.go_to(crate::ui::Workspace::Sessions, cx);
        self.plugins.library = Some(
            DeviceLibrary::open(&root.join("device-plugin-fixture")).expect("synthetic library"),
        );
        let lib = self.plugins.library.as_mut().expect("temporary library");
        let (id, slot) = match name {
            "Device-library" => return self.device_plugin_library(cx),
            "Device-workspace" => ("table-checklist", Slot::Navbar),
            _ => ("story-prompts", Slot::Knowledge),
        };
        lib.install(id).expect("test installation");
        self.plugins.pages = lib.pages();
        if slot == Slot::Knowledge {
            self.go_to(crate::ui::Workspace::Knowledge, cx);
        }
        let page = self
            .plugin_links_at(slot)
            .pop()
            .expect("visible synthetic page");
        self.activate_shortcut(&page, cx);
    }
}
