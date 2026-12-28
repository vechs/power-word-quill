//! Host-independent GPUI projection of Knowledge.
use crate::{Entry, Knowledge, Tab};
use gpui::{Context, Div, FontWeight, Render, Role, Window, div, prelude::*, px, relative, rgb};
use quill_design::{Glyph, Palette, metrics};
use quill_ui::Controls;

impl Tab {
    fn icon(self) -> Glyph {
        match self {
            Self::Journal => Glyph::Book,
            Self::Board => Glyph::Board,
            Self::Graph => Glyph::Graph,
            Self::Timeline => Glyph::Clock,
            Self::Transfer => Glyph::Transfer,
        }
    }
}

impl Entry {
    fn collection(&self) -> &str {
        match (self.category.as_str(), self.kind.as_str()) {
            ("", "handout") => "Handout",
            ("", "note") => "Note",
            ("", _) => "Entry",
            (category, _) => category,
        }
    }
    fn icon(&self) -> Glyph {
        match self.collection() {
            "Character" | "Faction" => Glyph::Group,
            "Monster" => Glyph::D20,
            "Location" => Glyph::Pin,
            "Item" => Glyph::Sword,
            "Quest" => Glyph::Flag,
            "Lore" => Glyph::Spark,
            "Event" | "Session" => Glyph::Clock,
            "Note" => Glyph::Note,
            _ => Glyph::Book,
        }
    }
    pub(super) fn lane(&self) -> usize {
        match self.status.as_str() {
            "confirmed" => 0,
            "theory" | "statement" => 1,
            _ => 2,
        }
    }
}

#[derive(Clone, Copy)]
enum List {
    Index,
    Lane(usize),
    Dates,
}
impl List {
    fn slot(self) -> usize {
        match self {
            Self::Index => 0,
            Self::Lane(n) => 1 + n,
            Self::Dates => 4,
        }
    }
    fn indices(self, view: &Knowledge) -> &[usize] {
        match self {
            Self::Index => &view.results,
            Self::Lane(n) => &view.lanes[n],
            Self::Dates => &view.dates,
        }
    }
}

fn row() -> Div {
    div().flex().items_center().gap(px(metrics::GAP))
}
fn stack() -> Div {
    div().flex().flex_col().gap(px(metrics::GAP))
}

impl Knowledge {
    /// Replace the colour theme while preserving navigation.
    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
    }
    fn controls(&self) -> Controls {
        Controls::new(self.palette, 1.)
    }

    fn header(&self, cx: &Context<Self>) -> Div {
        let p = self.palette;
        let ui = self.controls();
        row()
            .flex_none()
            .flex_wrap()
            .p_3()
            .bg(rgb(p.sidebar))
            .border_b_1()
            .border_color(rgb(p.border))
            .child(ui.heading("Knowledge").mr_2())
            .child(
                row()
                    .id("knowledge-tabs")
                    .role(Role::TabList)
                    .flex_wrap()
                    .gap_1()
                    .children(self.available_tabs().map(|tab| {
                        ui.tab(
                            tab.as_str(),
                            tab.as_str(),
                            tab.icon().path(),
                            self.tab == tab,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.set_tab(tab);
                            cx.notify();
                        }))
                    })),
            )
            .child(div().flex_1())
            .when(!self.read_only, |bar| {
                bar.child(
                    ui.action("new", "New entry", Glyph::Add.path())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.request_edit(true);
                            cx.notify();
                        })),
                )
            })
    }
    fn card(&self, i: usize, entry: &Entry, list: List, cx: &Context<Self>) -> gpui::Stateful<Div> {
        let selected = self.selected == Some(i);
        let board = !matches!(list, List::Index);
        let p = self.palette;
        let ui = self.controls();
        ui.control(("entry", i))
            .aria_label(entry.title.clone())
            .w_full()
            .overflow_hidden()
            .flex_none()
            .flex()
            .flex_col()
            .p_2()
            .gap_1()
            .border_1()
            .bg(rgb(if selected { p.selected } else { p.panel }))
            .border_color(rgb(if selected { p.accent } else { p.border }))
            .child(
                row()
                    .child(ui.glyph(entry.icon().path(), 14., p.secondary))
                    .child(ui.caption(entry.collection().to_owned()).truncate()),
            )
            .child(
                div()
                    .text_color(rgb(if selected { p.accent } else { p.text }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(entry.title.clone()),
            )
            .when(board, |card| {
                card.child(
                    ui.caption(crate::prose::preview(&entry.text, 110))
                        .truncate(),
                )
                .when(
                    matches!(list, List::Lane(_)) && !entry.event_date.is_empty(),
                    |card| card.child(ui.caption(entry.event_date.clone())),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select(i, board);
                cx.notify();
            }))
    }
    fn select(&mut self, index: usize, read: bool) {
        if self.entry(index).is_none() {
            return;
        }
        self.history.clear();
        self.selected = Some(index);
        if read {
            self.set_tab(Tab::Journal);
        }
    }

    fn virtual_cards(&self, list: List, cx: &Context<Self>) -> gpui::UniformList {
        // GPUI measures a single row. Keep each list's geometry independent
        // of the length of its titles, prose or optional date labels.
        let height = match list {
            List::Index => 68.,
            List::Lane(_) => 108.,
            List::Dates => 88.,
        };
        gpui::uniform_list(
            ("cards", list.slot()),
            list.indices(self).len(),
            cx.processor(move |view, range: std::ops::Range<usize>, _, cx| {
                let indices = list.indices(view);
                range
                    .filter_map(|pos| {
                        let &i = indices.get(pos)?;
                        let entry = &view.snapshot.items[i];
                        let card = view.card(i, entry, list, cx);
                        let cell = div().h(px(height)).w_full().pb_2();
                        Some(if matches!(list, List::Dates) {
                            cell.flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    view.controls()
                                        .caption(entry.event_date.clone())
                                        .w(px(86.))
                                        .flex_none()
                                        .text_color(rgb(view.palette.secondary)),
                                )
                                .child(
                                    div()
                                        .border_l_2()
                                        .border_color(rgb(view.palette.border))
                                        .pl_3()
                                        .flex_1()
                                        .min_w_0()
                                        .child(card),
                                )
                        } else {
                            cell.child(card)
                        })
                    })
                    .collect()
            }),
        )
        .track_scroll(&self.scroll[list.slot()])
        .flex_1()
        .min_h_0()
        .w_full()
    }

    fn list(&self, cx: &Context<Self>) -> impl IntoElement {
        stack()
            .id("index")
            .w(relative(0.28))
            .min_w(px(145.))
            .max_w(px(320.))
            .flex_none()
            .overflow_hidden()
            .p_3()
            .border_r_1()
            .border_color(rgb(self.palette.border))
            .child(self.controls().caption(format!(
                "{}  ·  {}",
                self.snapshot.campaign,
                self.visible_count()
            )))
            .child(self.virtual_cards(List::Index, cx))
    }

    fn article(&self, i: usize, cx: &Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let ui = self.controls();
        let e = &self.snapshot.items[i];
        let transfer = self.tab == Tab::Transfer;
        let metadata = row()
            .flex_wrap()
            .child(ui.glyph(e.icon().path(), 16., p.secondary))
            .child(ui.caption(e.collection().to_owned()))
            .when(!e.status.is_empty(), |d| {
                d.child(ui.caption(e.status.clone()).text_color(rgb(p.secondary)))
            })
            .when(!e.event_date.is_empty(), |d| {
                d.child(ui.caption(e.event_date.clone()))
            })
            .child(div().flex_1())
            .when(!transfer && !self.read_only, |d| {
                d.child(
                    ui.icon_button("edit", "Edit entry", Glyph::Edit.path())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.request_edit(false);
                            cx.notify();
                        })),
                )
            });
        let article = stack()
            .id(("read", i))
            .overflow_y_scroll()
            .flex_1()
            .min_w_0()
            .p_5()
            .gap_4()
            .when(transfer, |d| {
                d.child(ui.heading("Copy to this journal")).child(
                    ui.caption(
                        "A temporary copy keeps the title, body and a link to the original.",
                    ),
                )
            })
            .child(metadata)
            .child(
                ui.heading(e.title.clone())
                    .text_size(px(26.))
                    .line_height(px(32.)),
            )
            .child(crate::prose::article(&e.text, p));
        if transfer {
            let id = e.id.clone();
            return article.child(
                row().child(
                    ui.action("copy", "Create copy", Glyph::Copy.path())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.copy_selected(&id);
                            cx.notify();
                        })),
                ),
            );
        }
        let links = self.connections();
        let related = row().flex_wrap().children(links.into_iter().map(|n| {
            let link = &self.snapshot.items[n];
            ui.button(("link", n), link.title.clone())
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.select(n, true);
                    cx.notify();
                }))
        }));
        let heading = row()
            .flex_wrap()
            .border_t_1()
            .border_color(rgb(p.border))
            .pt_3()
            .child(ui.heading("Connections"))
            .child(div().flex_1())
            .child(
                ui.button("graph", "Open graph")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.tab = Tab::Graph;
                        cx.notify();
                    })),
            );
        article
            .when(!e.tags.is_empty(), |d| {
                d.child(
                    row().flex_wrap().children(
                        e.tags
                            .iter()
                            .map(|t| ui.caption(format!("#{t}")).text_color(rgb(p.accent))),
                    ),
                )
            })
            .child(heading)
            .child(related)
    }

    fn board(&self, cx: &Context<Self>) -> Div {
        let ui = self.controls();
        div().flex().size_full().p_3().gap_3().children(
            ["Confirmed", "Theories & statements", "Unverified"]
                .into_iter()
                .enumerate()
                .map(|(n, label)| {
                    let cards = &self.lanes[n];
                    stack()
                        .id(("lane", n))
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .bg(rgb(self.palette.sidebar))
                        .rounded_md()
                        .p_2()
                        .child(
                            row()
                                .flex_wrap()
                                .child(ui.heading(label))
                                .child(ui.caption(cards.len().to_string())),
                        )
                        .child(self.virtual_cards(List::Lane(n), cx))
                }),
        )
    }
    fn timeline_panel(&self, cx: &Context<Self>) -> impl IntoElement {
        let ui = self.controls();
        let timeline = &self.dates;
        let undated = self.visible_count() - timeline.len();
        let (label, icon) = if self.newest_first {
            ("Newest first", Glyph::ArrowDownWideShort)
        } else {
            ("Oldest first", Glyph::ArrowDownShortWide)
        };
        stack()
            .id("events")
            .overflow_hidden()
            .size_full()
            .p_4()
            .child(
                row()
                    .flex_wrap()
                    .child(ui.heading("Story dates"))
                    .child(ui.caption(format!("{} dated · {undated} undated", timeline.len())))
                    .child(div().flex_1())
                    .child(
                        ui.choice("direction", label, Some(icon.path()), true)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.reverse_timeline();
                                cx.notify();
                            })),
                    ),
            )
            .child(self.virtual_cards(List::Dates, cx))
    }
}

impl Render for Knowledge {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_1().min_h_0().overflow_hidden();
        body = match (self.tab, self.selected) {
            (_, None) => body
                .items_center()
                .justify_center()
                .child(self.controls().heading(if self.query.is_empty() {
                    "No entries yet"
                } else {
                    "No matching entries"
                })),
            (Tab::Journal | Tab::Transfer, Some(i)) => {
                body.child(self.list(cx)).child(self.article(i, cx))
            }
            (Tab::Board, _) => body.child(self.board(cx)),
            (Tab::Timeline, _) => body.child(self.timeline_panel(cx)),
            (Tab::Graph, Some(i)) => body.child(self.graph(i, cx)),
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .bg(rgb(self.palette.paper))
            .text_color(rgb(self.palette.text))
            .text_size(px(metrics::BODY))
            .line_height(px(20.))
            .child(self.header(cx))
            .child(body)
    }
}

impl Knowledge {
    fn graph(&self, center: usize, cx: &Context<Self>) -> Div {
        let ui = self.controls();
        let p = self.palette;
        let entry = &self.snapshot.items[center];
        let links = self.connections();
        let count = links.len();
        let card = |i: usize| {
            let node = &self.snapshot.items[i];
            let label = if i == center {
                node.collection().to_owned()
            } else if entry.related.contains(&node.id) {
                format!("To · {}", node.collection())
            } else {
                format!("From · {}", node.collection())
            };
            ui.control(("node", i))
                .size_full()
                .flex()
                .flex_col()
                .justify_center()
                .border_1()
                .border_color(rgb(if i == center { p.accent } else { p.border }))
                .bg(rgb(if i == center { p.selected } else { p.panel }))
                .child(
                    row()
                        .child(ui.glyph(node.icon().path(), 14., p.secondary))
                        .child(ui.caption(label).truncate()),
                )
                .child(
                    ui.heading(node.title.clone())
                        .text_size(px(16.))
                        .truncate()
                        .text_color(rgb(if i == center { p.accent } else { p.text })),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    if i == center {
                        this.set_tab(Tab::Journal);
                    } else {
                        this.follow(i);
                    }
                    cx.notify();
                }))
        };
        let field = quill_ui::neighbourhood(p, card(center), links.into_iter().map(card));
        stack()
            .size_full()
            .p_3()
            .child(
                row()
                    .flex_wrap()
                    .child(ui.heading("Connections"))
                    .child(ui.caption(format!(
                        "{count} linked · Select a neighbour to follow its links"
                    )))
                    .child(div().flex_1())
                    .when(!self.history.is_empty(), |d| {
                        d.child(
                            ui.icon_button("back", "Previous node", Glyph::Back.path())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.back();
                                    cx.notify();
                                })),
                        )
                    })
                    .child(ui.button("read", "Read entry").on_click(cx.listener(
                        |this, _, _, cx| {
                            this.set_tab(Tab::Journal);
                            cx.notify();
                        },
                    ))),
            )
            .child(
                div()
                    .id("graph-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_scroll()
                    .child(field),
            )
            .child(
                div()
                    .p_2()
                    .child(ui.caption(crate::prose::preview(&entry.text, 180))),
            )
    }
}
