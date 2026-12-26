//! Knowledge collections share visual identity and cards across views.
use super::*;
mod editorial;
mod work;
use chrono::{DateTime, Local, NaiveDate};
use quill_sync::knowledge as rules;
use std::cell::RefCell;
use view::{row, stack};
pub(super) use work::Progress;
use work::{Group, Tasks};

#[derive(Clone, Copy, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct BoardView {
    group: Group,
    compact: bool,
    focus: Option<usize>,
    skip_empty: bool,
}

impl BoardView {
    pub(super) fn checked(mut self) -> Self {
        self.focus = self.focus.filter(|&lane| lane < self.lanes());
        self
    }

    pub(super) fn label(self) -> &'static str {
        self.group.label()
    }

    fn lanes(self) -> usize {
        match self.group {
            Group::Status => 3,
            Group::Collection => 10,
            Group::Editorial | Group::Quests | Group::Investigations => 4,
        }
    }

    fn visible(self, index: usize, empty: bool) -> bool {
        self.focus
            .filter(|&lane| lane < self.lanes())
            .map_or(!empty || !self.skip_empty, |lane| lane == index)
    }

    fn group_by(&mut self, group: Group) {
        if group != self.group {
            self.group = group;
            self.focus = None;
        }
    }
}

#[derive(Default)]
pub(super) struct Board {
    pub(super) view: BoardView,
    pages: [usize; 10],
    covers: RefCell<BTreeMap<Uuid, Arc<gpui::Image>>>,
}
impl Board {
    pub(super) fn new_task(&self) -> Option<Material> {
        self.view.group.task(0)
    }
    pub(super) fn reset_pages(&mut self) {
        self.pages.fill(0);
    }
    pub(super) fn invalidate(&self, id: Uuid) {
        self.covers.borrow_mut().remove(&id);
    }
}

pub(super) fn collection(i: usize) -> (&'static str, &'static str, u32) {
    let tint = rules::collection_tint(i);
    let (name, icon) = match i {
        0 => ("Sessions", "audio-bars.svg"),
        1 => ("Characters", "group.svg"),
        2 => ("Monsters", "die.svg"),
        3 => ("Lore", "book.svg"),
        4 => ("Locations", "pin.svg"),
        5 => ("Factions", "flag.svg"),
        6 => ("Items", "bookmark.svg"),
        7 => ("Quests", "spark.svg"),
        8 => ("Timeline", "clock.svg"),
        _ => ("Notebook", "note.svg"),
    };
    let bg = u32::from(color(PANEL)) >> 8;
    let foreground = u32::from(color(TEXT)) >> 8;
    let tint = if palette::contrast(tint, bg) < 4.5 {
        palette::mix(tint, foreground, 70)
    } else {
        tint
    };
    (tr(name), icon, tint)
}

pub(super) fn collection_index(item: &Material) -> usize {
    if item.kind != Kind::Knowledge {
        CATEGORIES.len()
    } else {
        match rules::collection_index(&item.category) {
            i if i < CATEGORIES.len() => i,
            _ => 3, // A legacy claim can never enter the Notebook filter.
        }
    }
}
pub(super) fn collection_name(item: &Material) -> &'static str {
    collection(collection_index(item)).0
}
pub(super) fn collection_icon(item: &Material) -> &'static str {
    collection(collection_index(item)).1
}
pub(super) fn collection_color(item: &Material) -> u32 {
    collection(collection_index(item)).2
}
pub(super) fn entry_origin(item: &Material) -> &'static str {
    if item.author.is_some() {
        return tr("Server copy");
    }
    item.sources
        .iter()
        .find_map(|s| match s.target {
            SourceTarget::Markdown => Some(tr("Markdown")),
            SourceTarget::Foundry => Some(tr("Foundry VTT")),
            _ => None,
        })
        .unwrap_or("PWQ")
}

fn caption(item: &Material) -> String {
    let day = item
        .event_date
        .as_deref()
        .and_then(|s| NaiveDate::parse_from_str(s, "%Y-%m-%d").ok())
        .or_else(|| {
            item.created
                .and_then(|t| DateTime::from_timestamp(t, 0))
                .map(|s| s.with_timezone(&Local).date_naive())
        });
    day.map_or_else(
        || tr("Undated").into(),
        |d| i18n::date_label(d, i18n::DateLabel::Day),
    )
}

fn compact_card(item: &Material) -> Div {
    let tint = rgb(collection_color(item));
    card()
        .flex()
        .flex_col()
        .p_2()
        .gap_1()
        .w_full()
        .min_w_0()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(glyph(collection_icon(item), 16., TEXT).text_color(tint))
                .child(heading(item.title.clone()).flex_1().min_w_0().truncate()),
        )
        .child(
            row()
                .gap_1()
                .child(label(collection_name(item)).text_color(tint))
                .child(label(entry_origin(item)))
                .when(item.kind == Kind::Knowledge, |v| {
                    v.child(label(item.status.label()))
                }),
        )
}

impl Desktop {
    pub(in crate::ui) fn board_choices(&self) -> Vec<pickers::Choice> {
        [
            Group::Status,
            Group::Collection,
            Group::Editorial,
            Group::Quests,
            Group::Investigations,
        ]
        .into_iter()
        .map(|group| {
            pickers::Choice::new(group.label(), move |app, _, cx| {
                let state = &mut app.materials.board;
                state.view.group_by(group);
                state.reset_pages();
                cx.notify();
            })
            .current(self.materials.board.view.group == group)
        })
        .collect()
    }

    pub(super) fn knowledge_image(&self, item: &Material) -> Option<Arc<gpui::Image>> {
        let data = item.png.as_deref()?;
        if item.author.is_some() {
            return None;
        }
        let mut cache = self.materials.board.covers.borrow_mut();
        let image = if let Some(image) = cache.get(&item.id) {
            Arc::clone(image)
        } else {
            let image = decode_image(data)?;
            if cache.len() >= 96 {
                cache.pop_first();
            }
            cache.insert(item.id, Arc::clone(&image));
            image
        };
        Some(image)
    }
    pub(super) fn knowledge_cover(&self, item: &Material, height: f32) -> Option<AnyElement> {
        let image = self.knowledge_image(item)?;
        Some(
            div()
                .w_full()
                .h(px(height))
                .rounded_lg()
                .overflow_hidden()
                .flex_none()
                .child(
                    gpui::img(image)
                        .rounded_lg()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover),
                )
                .into_any_element(),
        )
    }

    pub(super) fn knowledge_card(
        &self,
        item: &Material,
        _index: usize,
        _cx: &Context<Self>,
    ) -> Div {
        let tint = rgb(collection_color(item));
        let preview = item.preview_text(150);
        let count = if item.author.is_none() {
            Some(
                self.materials
                    .book
                    .discussions
                    .get(&item.id)
                    .map_or(0, |s| s.total),
            )
        } else {
            None
        };
        let links = item.links.len() + item.sources.len() + usize::from(item.line.is_some());
        card()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .w_full()
            .min_w_0()
            .text_color(color(TEXT))
            .children(self.knowledge_cover(item, 95.))
            .child(
                row()
                    .gap_1()
                    .text_color(tint)
                    .child(glyph(collection_icon(item), 16., TEXT).text_color(tint))
                    .child(collection_name(item))
                    .child(div().flex_1())
                    .child(label(entry_origin(item))),
            )
            .child(heading_style().truncate().child(item.title.clone()))
            .child(
                div()
                    .whitespace_normal()
                    .text_size(ui_px(14.))
                    .line_height(ui_px(22.))
                    .line_clamp(3)
                    .child(preview),
            )
            .child(
                row()
                    .text_color(color(MUTED))
                    .child(label(caption(item)))
                    .when(
                        item.kind == Kind::Knowledge
                            && matches!(item.status, Status::Contradiction | Status::Statement),
                        |r| r.child(label(item.status.label())),
                    )
                    .child(div().flex_1())
                    .child(glyph("link.svg", 15., MUTED))
                    .child(links.to_string())
                    .when_some(count, |r, n| {
                        r.child(glyph("note.svg", 15., MUTED).ml_2())
                            .child(n.to_string())
                    }),
            )
    }

    pub(super) fn knowledge_board(&self, cx: &Context<Self>) -> AnyElement {
        let board = &self.materials.board;
        let query = self.campaign_query(cx);
        let view = board.view;
        let group = view.group;
        let by_category = group == Group::Collection;
        let name = self
            .current_campaign()
            .map_or_else(|| tr("Board").to_owned(), |c| c.name.clone());
        let mut columns: Vec<Vec<&Material>> = vec![Vec::new(); view.lanes()];
        let tasks = Tasks::new(if group.tracks() {
            &self.materials.book.items
        } else {
            &[]
        });
        let accounts = (group == Group::Editorial)
            .then(|| editorial::Accounts::new(&self.materials.book.items));
        for item in self.materials.all().filter(|v| v.matches(&query)) {
            if let Some(i) = tasks.lane(group, item) {
                columns[i].push(item);
            }
        }
        let grouping = group.label();
        let header = row()
            .flex_none()
            .child(
                heading(name)
                    .text_size(ui_px(23.))
                    .line_height(ui_px(30.))
                    .flex_1(),
            )
            .child(self.knowledge_tools_button(cx))
            .child(self.bookmark_button(cx))
            .child(
                tool_button(
                    "board-compact",
                    if view.compact {
                        "expand-vertical.svg"
                    } else {
                        "collapse-vertical.svg"
                    },
                    if view.compact {
                        tr("Detailed cards")
                    } else {
                        tr("Compact cards")
                    },
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    let prefs = &mut app.materials.board.view;
                    prefs.compact = !prefs.compact;
                    cx.notify();
                })),
            )
            .when(view.focus.is_none(), |bar| {
                bar.child(
                    tool_button(
                        "board-empty",
                        "panel.svg",
                        if view.skip_empty {
                            tr("Show empty columns")
                        } else {
                            tr("Hide empty columns")
                        },
                    )
                    .when(view.skip_empty, |b| b.bg(color(SELECTED)))
                    .on_click(cx.listener(|app, _, _, cx| {
                        let prefs = &mut app.materials.board.view;
                        prefs.skip_empty = !prefs.skip_empty;
                        cx.notify();
                    })),
                )
            })
            .child(self.picker(
                Menu::KnowledgeGroup,
                picker_button("knowledge-grouping", grouping).py_2(),
                cx,
            ));
        let no_matches =
            view.focus.is_none() && view.skip_empty && columns.iter().all(Vec::is_empty);
        let visible = columns
            .into_iter()
            .enumerate()
            .filter(|(i, items)| view.visible(*i, items.is_empty()));
        let lanes = div()
            .id(("knowledge-lanes", view.focus.map_or(0, |i| i + 1)))
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_5()
            .overflow_x_scroll()
            .when(no_matches, |v| v.child(label(tr("No matches"))))
            .children(visible.map(|(i, items)| {
                let (name, tint, status) = if group.tracks() {
                    (
                        [
                            Progress::Ready.label(),
                            Progress::Active.label(),
                            tr("Blocked"),
                            Progress::Done.label(),
                        ][i],
                        collection([0, 7, 2, 5][i]).2,
                        Status::Unverified,
                    )
                } else if group == Group::Editorial {
                    (
                        editorial::title(i),
                        collection([2, 7, 0, 5][i]).2,
                        Status::Unverified,
                    )
                } else if by_category {
                    let (name, _, tint) = collection(i);
                    (name, tint, Status::Unverified)
                } else {
                    (
                        tr(Status::LANES[i]),
                        collection([5, 0, 3][i]).2,
                        Status::DEFAULTS[i],
                    )
                };
                let category = if by_category {
                    CATEGORIES.get(i).copied()
                } else {
                    None
                };
                let add = tool_button(("board-new", i), "add.svg", tr("New entry")).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if let Some(draft) = group.task(i) {
                            v.new_material(draft, cx);
                        } else if by_category && category.is_none() {
                            v.new_material(
                                Material::new(Kind::Note, String::new(), String::new()),
                                cx,
                            );
                        } else {
                            v.begin_knowledge_entry(category, status, cx);
                        }
                    }),
                );
                let header = row()
                    .flex_none()
                    .py_1()
                    .child(div().size(px(9.)).rounded_full().bg(rgb(tint)))
                    .child(div().font_weight(gpui::FontWeight::BOLD).child(name))
                    .child(label(items.len().to_string()))
                    .child(div().flex_1())
                    .child(
                        tool_button(
                            ("board-focus", i),
                            if view.focus == Some(i) {
                                "window-restore.svg"
                            } else {
                                "window-max.svg"
                            },
                            if view.focus == Some(i) {
                                tr("Restore columns")
                            } else {
                                tr("Focus column")
                            },
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let prefs = &mut app.materials.board.view;
                            if prefs.group == group {
                                prefs.focus = (prefs.focus != Some(i)).then_some(i);
                            }
                            cx.notify();
                        })),
                    )
                    .when(
                        group != Group::Editorial && (!group.tracks() || i != 2),
                        |h| h.child(add),
                    );
                // Ten collection columns must fit in the bounded cover cache.
                let per_page = if by_category { 8 } else { 16 };
                let last = items.len().saturating_sub(1) / per_page;
                let page = board.pages[i].min(last);
                let mut column = stack()
                    .flex_1()
                    .min_w(px(295.))
                    .h_full()
                    .rounded_xl()
                    .border_1()
                    .border_color(color(BORDER))
                    .bg(color(BACKGROUND))
                    .p_3()
                    .child(header)
                    .child(
                        div()
                            .id((
                                if by_category {
                                    "board-category"
                                } else {
                                    "board-status"
                                },
                                i * 1000000 + page,
                            ))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .children(
                                items
                                    .iter()
                                    .skip(page * per_page)
                                    .take(per_page)
                                    .enumerate()
                                    .map(|(j, item)| {
                                        let key = item.key();
                                        let card = control(("board-entry", i * per_page + j))
                                            .flex_none()
                                            .p_0()
                                            .bg(color(BACKGROUND))
                                            .aria_label(item.title.clone())
                                            .child(if view.compact {
                                                compact_card(item)
                                            } else {
                                                self.knowledge_card(item, j, cx)
                                            })
                                            .on_click(cx.listener(move |v, _, _, cx| {
                                                v.knowledge_read(key, cx)
                                            }));
                                        stack()
                                            .flex_none()
                                            .gap_1()
                                            .child(card)
                                            .when(group.tracks(), |e| {
                                                e.child(self.task_actions(
                                                    item,
                                                    i * per_page + j,
                                                    i == 2,
                                                    &tasks,
                                                    cx,
                                                ))
                                            })
                                            .when_some(accounts.as_ref(), |entry, accounts| {
                                                entry.child(self.editorial_actions(
                                                    item,
                                                    i * per_page + j,
                                                    accounts,
                                                    cx,
                                                ))
                                            })
                                    }),
                            ),
                    );
                if last > 0 {
                    column = column.child(
                        row().justify_between().children(
                            [
                                (page > 0, page.saturating_sub(1), tr("Previous")),
                                (page < last, page + 1, tr("Next")),
                            ]
                            .into_iter()
                            .filter(|a| a.0)
                            .map(|(_, to, text)| {
                                button(("board-page", i * 2 + usize::from(to > page)), text)
                                    .on_click(cx.listener(move |v, _, _, cx| {
                                        v.materials.board.pages[i] = to;
                                        cx.notify()
                                    }))
                            }),
                        ),
                    );
                }
                column
            }));
        stack()
            .flex_1()
            .min_h_0()
            .px_6()
            .py_5()
            .gap_5()
            .child(header)
            .child(lanes)
            .into_any_element()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn focused_column_stays_visible_when_empty_and_resets_on_group_change() {
        let mut view = BoardView {
            group: Group::Collection,
            focus: Some(8),
            skip_empty: true,
            compact: true,
        };
        assert!(view.visible(8, true));
        assert!(!view.visible(2, false));
        view.group_by(Group::Collection);
        assert_eq!(view.focus, Some(8));
        view.group_by(Group::Quests);
        assert_eq!(view.focus, None);
        assert!(view.compact && !view.visible(0, true) && view.visible(1, false));
        assert_eq!(view.lanes(), 4);
    }

    #[test]
    fn an_open_question_never_counts_as_confirmation() {
        for status in Status::ALL {
            assert_eq!(status.lane() == 0, status == Status::Confirmed);
        }
        assert_eq!(Status::Theory.lane(), 2);
    }
}
