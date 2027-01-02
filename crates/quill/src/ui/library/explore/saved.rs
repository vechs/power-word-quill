//! Named filters contain navigation preferences only. Rebuild from the current
//! authorised catalogue on every visit, including when the user is offline.
use super::*;
use serde::{Deserialize, Serialize};
use view::{row, stack};

#[derive(Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
enum Screen {
    Board(board::BoardView),
    Timeline {
        calendar: calendar::Calendar,
        #[serde(default)]
        subjects: subjects::Subjects,
        newest_first: bool,
    },
}

#[derive(Clone, Serialize, Deserialize)]
pub(in crate::ui::library) struct SavedView {
    id: Uuid,
    name: String,
    query: String,
    screen: Screen,
}

impl SavedView {
    pub(in crate::ui::library) fn valid_unique(
        &self,
        ids: &mut BTreeSet<Uuid>,
        names: &mut BTreeSet<String>,
    ) -> bool {
        !self.id.is_nil()
            && ids.insert(self.id)
            && !self.name.is_empty()
            && self.name == self.name.trim()
            && self.name.chars().count() <= 64
            && !self.name.contains(char::is_control)
            && names.insert(self.name.to_lowercase())
            && self.query.chars().count() <= 1024
            && !self.query.contains(char::is_control)
            && match self.screen {
                Screen::Board(view) => view.checked() == view,
                Screen::Timeline {
                    calendar, subjects, ..
                } => calendar.shareable() && subjects.valid(),
            }
    }

    fn capture(name: &str, query: &str, materials: &Materials) -> Result<Self, &'static str> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 64
            || name.contains(char::is_control)
            || materials
                .book
                .saved_views
                .iter()
                .any(|v| v.name.to_lowercase() == name.to_lowercase())
        {
            return Err(tr("Choose a unique view name of up to 64 characters."));
        }
        let screen = match materials.explore.tab {
            Tab::Board => Screen::Board(materials.board.view.checked()),
            Tab::Timeline => Screen::Timeline {
                calendar: materials.explore.calendar,
                subjects: materials.explore.subjects,
                newest_first: materials.explore.newest_first,
            },
            _ => return Err(tr("Could not save view.")),
        };
        Ok(Self {
            id: Uuid::new_v4(),
            name: name.to_owned(),
            query: query.trim().to_owned(),
            screen,
        })
    }

    fn apply(&self, materials: &mut Materials) {
        let state = &mut materials.explore;
        materials.board.reset_pages();
        state.moment = None;
        state.focus = None;
        state.pages.fill(0);
        state.saved_name = None;
        state.period_editor = None;
        state.tools = false;
        materials.confirm = None;
        match self.screen {
            Screen::Board(view) => {
                state.tab = Tab::Board;
                materials.board.view = view.checked();
                state.calendar.reset();
            }
            Screen::Timeline {
                calendar,
                subjects,
                newest_first,
            } => {
                state.tab = Tab::Timeline;
                state.subject_search = None;
                state.subjects = subjects;
                state.calendar = calendar;
                state.newest_first = newest_first;
            }
        }
    }
}

impl Desktop {
    pub(in crate::ui::library) fn bookmark_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let open = self.materials.explore.saved_name.is_some();
        named_tool("knowledge-bookmarks", quill_design::tools::Tool::SavedViews)
            .aria_expanded(open)
            .when(open, |v| v.bg(color(SELECTED)))
            .on_click(cx.listener(|app, _, _, cx| {
                let f = &mut app.materials.explore.saved_name;
                *f = f.is_none().then(|| field("", cx));
                cx.notify();
            }))
    }

    fn save_workspace(&mut self, remove: Option<Uuid>, cx: &mut Context<Self>) {
        let m = &mut self.materials;
        let Some(path) = m.path.as_deref() else {
            return;
        };
        let (Some(name), Some((search, _))) = (&m.explore.saved_name, &m.explore.search) else {
            return;
        };
        let result = if let Some(id) = remove {
            m.book
                .change(path, |b| b.saved_views.retain(|v| v.id != id))
        } else {
            match SavedView::capture(name.read(cx).as_str(), search.read(cx).as_str(), m) {
                Ok(view) => m.book.change(path, |b| b.saved_views.insert(0, view)),
                Err(message) => {
                    self.error = Some(message.into());
                    cx.notify();
                    return;
                }
            }
        };
        if result.is_err() {
            self.error = Some(tr("Could not save view.").into());
        } else if remove.is_none() {
            name.update(cx, |f, cx| f.emplace("", cx));
        }
        cx.notify();
    }

    pub(super) fn saved_views(&self, cx: &Context<Self>) -> Option<Div> {
        let m = &self.materials;
        let name = m.explore.saved_name.as_ref()?;
        let campaign = m.campaign;
        let mut pane = stack()
            .flex_none()
            .px_5()
            .py_2()
            .gap_2()
            .bg(color(SIDEBAR))
            .child(
                row()
                    .child(heading(tr("Saved views")))
                    .child(
                        input("new-view", name, tr("View name"))
                            .flex_1()
                            .min_w(px(120.)),
                    )
                    .child(
                        button("save-current-view", tr("Save view")).on_click(cx.listener(
                            move |app, _, _, cx| {
                                if app.active == campaign && app.materials.campaign == campaign {
                                    app.save_workspace(None, cx);
                                }
                            },
                        )),
                    )
                    .child(
                        named_tool("close-views", quill_design::tools::Tool::Close).on_click(
                            cx.listener(|app, _, _, cx| {
                                app.materials.explore.saved_name = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(label(tr(
                "Saves your search and display settings in this campaign on this device.",
            )));
        if !m.book.saved_views.is_empty() {
            pane = pane.child(
                stack()
                    .gap_1()
                    .id("saved-workspaces")
                    .max_h(ui_px(150.))
                    .overflow_y_scroll()
                    .children(m.book.saved_views.iter().enumerate().map(|(i, view)| {
                        let id = view.id;
                        let (icon, description) = match view.screen {
                            Screen::Board(b) => ("board.svg", b.label()),
                            Screen::Timeline { newest_first, .. } => (
                                "clock.svg",
                                if newest_first {
                                    tr("Newest first")
                                } else {
                                    tr("Oldest first")
                                },
                            ),
                        };
                        row()
                            .flex_none()
                            .child(glyph(icon, 16., ACCENT))
                            .child(
                                button(("open-saved", i), view.name.clone())
                                    .truncate()
                                    .min_w_0()
                                    .flex_1()
                                    .on_click(cx.listener(move |app, _, w, cx| {
                                        let m = &mut app.materials;
                                        if app.active == campaign
                                            && m.campaign == campaign
                                            && let Some(v) = m
                                                .book
                                                .saved_views
                                                .iter()
                                                .find(|v| v.id == id)
                                                .cloned()
                                        {
                                            // Replace the field and subscription together. A queued
                                            // TextChanged event would otherwise reset the saved date.
                                            m.explore.search =
                                                Some(Self::campaign_search_field(&v.query, cx));
                                            v.apply(m);
                                            w.focus(&app.focus, cx);
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(label(description))
                            .when(!view.query.is_empty(), |r| {
                                r.child(label(view.query.clone()).truncate().max_w(ui_px(160.)))
                            })
                            .child(
                                named_tool(("forget-saved", i), quill_design::tools::Tool::Remove)
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        if app.active == campaign
                                            && app.materials.campaign == campaign
                                        {
                                            app.save_workspace(Some(id), cx);
                                        }
                                    })),
                            )
                    })),
            );
        }
        Some(pane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn views_store_navigation_only_and_restore_after_reopening() -> StorageResult<()> {
        let mut m = Materials::default();
        m.explore.tab = Tab::Timeline;
        m.explore.newest_first = true;
        m.explore.calendar = serde_json::from_str(
            r#"{"clock":"Story","open":true,"bars":true,"month":"2026-10-01","day":"2026-10-08"}"#,
        )?;
        let timeline = SavedView::capture("  First crossing ", " anchor ", &m).expect("timeline");
        assert_eq!(timeline.name, "First crossing");
        assert_eq!(timeline.query, "anchor");
        m.book.saved_views.push(timeline.clone());
        assert!(SavedView::capture("FIRST CROSSING", "", &m).is_err());
        assert!(SavedView::capture("  ", "", &m).is_err());
        m.explore.tab = Tab::Board;
        m.board.view = serde_json::from_str(
            r#"{"group":"Quests","focus":2,"compact":true,"skip_empty":true}"#,
        )?;
        let board = SavedView::capture("Blocked", "", &m).expect("board");
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("Notebook.json");
        m.book
            .change(&file, |book| book.saved_views = vec![timeline, board])?;
        let mut state = Materials::default();
        let book = Book::read(&file)?;
        book.saved_views[0].apply(&mut state);
        assert!(state.explore.calendar == m.explore.calendar && state.explore.newest_first);
        assert!(state.explore.tab == Tab::Timeline);
        book.saved_views[1].apply(&mut state);
        assert!(state.board.view == m.board.view && state.explore.tab == Tab::Board);
        assert!(state.book.items.is_empty());
        Ok(())
    }
}
