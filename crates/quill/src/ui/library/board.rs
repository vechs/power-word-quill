//! Knowledge collections share visual identity and cards across views.
use super::*;
use chrono::{DateTime, Local, NaiveDate};
use std::cell::RefCell;
use view::{row, stack};

#[derive(Default)]
pub(super) struct Board {
    by_collection: bool,
    pages: [usize; 10],
    covers: RefCell<BTreeMap<Uuid, Arc<gpui::Image>>>,
}
impl Board {
    pub(super) fn reset_pages(&mut self) {
        self.pages.fill(0);
    }
    pub(super) fn invalidate(&self, id: Uuid) {
        self.covers.borrow_mut().remove(&id);
    }
}

pub(super) fn collection(i: usize) -> (&'static str, &'static str, u32) {
    let (name, icon, tint) = match i {
        0 => ("Sessions", "audio-bars.svg", 0xaacaff),
        1 => ("Characters", "group.svg", 0xffab96),
        2 => ("Monsters", "die.svg", 0xffada2),
        3 => ("Lore", "book.svg", 0xd6b7ff),
        4 => ("Locations", "pin.svg", 0xffda76),
        5 => ("Factions", "flag.svg", 0x8ae1c8),
        6 => ("Items", "bookmark.svg", 0xb5d2ff),
        7 => ("Quests", "spark.svg", 0xffda76),
        8 => ("Timeline", "clock.svg", 0x8ae1c8),
        _ => ("Notebook", "note.svg", 0xd6b7ff),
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
        CATEGORIES
            .iter()
            .position(|&c| item.category == c)
            .unwrap_or(3)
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

fn lane(status: Status) -> usize {
    match status {
        Status::Confirmed => 0,
        Status::Theory => 2,
        Status::Statement | Status::Unverified | Status::Contradiction => 1,
    }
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
    day.map_or_else(|| tr("Undated").into(), |d| d.format("%d %b").to_string())
}

impl Desktop {
    pub(in crate::ui) fn board_choices(&self) -> Vec<pickers::Choice> {
        [tr("Group by status"), tr("Group by collection")]
            .into_iter()
            .enumerate()
            .map(|(i, title)| {
                pickers::Choice::new(title, move |app, _, cx| {
                    let state = &mut app.materials.board;
                    state.by_collection = i == 1;
                    state.reset_pages();
                    cx.notify();
                })
                .current(self.materials.board.by_collection == (i == 1))
            })
            .collect()
    }

    pub(super) fn knowledge_cover(&self, item: &Material, height: f32) -> Option<AnyElement> {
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
                    .text_size(px(14.))
                    .line_height(px(22.))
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
        let by_category = board.by_collection;
        let name = self
            .current_campaign()
            .map_or_else(|| tr("Board").to_owned(), |c| c.name.clone());
        let mut columns: Vec<Vec<&Material>> = vec![Vec::new(); if by_category { 10 } else { 3 }];
        for item in self.materials.all().filter(|v| v.matches(&query)) {
            let i = if by_category {
                collection_index(item)
            } else {
                lane(item.status)
            };
            columns[i].push(item);
        }
        let grouping = if by_category {
            tr("Group by collection")
        } else {
            tr("Group by status")
        };
        let header = row()
            .flex_none()
            .child(
                heading(name)
                    .text_size(px(23.))
                    .line_height(px(30.))
                    .flex_1(),
            )
            .child(self.knowledge_tools_button(cx))
            .child(self.picker(
                Menu::KnowledgeGroup,
                picker_button("knowledge-grouping", grouping).py_2(),
                cx,
            ));
        let lanes = div()
            .id("knowledge-lanes")
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap_5()
            .overflow_x_scroll()
            .children(columns.into_iter().enumerate().map(|(i, items)| {
                let (name, tint, status) = if by_category {
                    let (name, _, tint) = collection(i);
                    (name, tint, Status::Unverified)
                } else {
                    match i {
                        0 => (tr("Confirmed"), collection(5).2, Status::Confirmed),
                        1 => (tr("Open questions"), collection(0).2, Status::Unverified),
                        _ => (tr("Player theories"), collection(3).2, Status::Theory),
                    }
                };
                let category = if by_category {
                    CATEGORIES.get(i).copied()
                } else {
                    None
                };
                let add = tool_button(("board-new", i), "add.svg", tr("New entry")).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if by_category && category.is_none() {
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
                    .child(add);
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
                                        control(("board-entry", i * per_page + j))
                                            .flex_none()
                                            .p_0()
                                            .bg(color(BACKGROUND))
                                            .aria_label(item.title.clone())
                                            .child(self.knowledge_card(item, j, cx))
                                            .on_click(cx.listener(move |v, _, _, cx| {
                                                v.knowledge_read(key, cx)
                                            }))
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
    fn an_open_question_never_counts_as_confirmation() {
        for status in Status::ALL {
            assert_eq!(lane(status) == 0, status == Status::Confirmed);
        }
        assert_eq!(lane(Status::Theory), 2);
    }
}
