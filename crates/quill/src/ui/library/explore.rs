//! Campaign-wide navigation and shared session tools.
use super::*;
mod arrange;
pub(super) use arrange::Arrangement;
mod calendar;
mod saved;
mod subjects;
pub(super) use saved::SavedView;
mod fit;
mod graph;
mod network;
mod ranges;
mod routes;
pub(super) use graph::GraphView;
use jiff::civil::{Date, Time};

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Journal,
    Board,
    Graph,
    Timeline,
    Transfer,
    Tool(Page),
}

#[derive(Default)]
pub(super) struct State {
    tab: Tab,
    focus: Option<Uuid>,
    graph: GraphView,
    fit: Option<bool>,
    viewport: GraphViewport,
    arrange: Option<arrange::Draft>,
    routes: Option<routes::Routes>,
    saved_open: bool,
    saved_name: Option<Field>,
    history: graph::History,
    filters: bool,
    search: Option<(Field, Subscription)>,
    pages: [usize; 7],
    subjects: subjects::Subjects,
    subject_search: Option<(Field, Subscription)>,
    tools: bool,
    newest_first: bool,
    moment: Option<(Key, Option<Date>)>,
    calendar: calendar::Calendar,
    period_editor: Option<calendar::PeriodEditor>,
}

impl State {
    pub(super) fn clear_search(&self, cx: &mut Context<Desktop>) {
        if let Some((f, _)) = &self.search
            && !f.read(cx).as_str().is_empty()
        {
            f.update(cx, |s, cx| s.emplace("", cx));
        }
    }
    fn center(&mut self, id: Uuid) {
        self.routes = None;
        self.arrange = None;
        self.focus = Some(id);
        self.pages[0..2].fill(0);
        self.pages[4] = 0;
        self.pages[6] = 0;
    }
}

impl Desktop {
    pub(in crate::ui) fn knowledge_tool(&self, page: Page) -> bool {
        self.workspace == Workspace::Knowledge && self.materials.explore.tab == Tab::Tool(page)
    }

    pub(in crate::ui) fn knowledge_references(&mut self) {
        self.materials.explore.tab = Tab::Tool(Page::Reference);
    }

    pub(in crate::ui) fn knowledge_reference_query(&self, cx: &Context<Self>) -> String {
        self.campaign_query(cx)
    }

    pub(super) fn campaign_query(&self, cx: &Context<Self>) -> String {
        self.materials
            .explore
            .search
            .as_ref()
            .map(|(f, _)| f.read(cx).as_str().trim().to_lowercase())
            .unwrap_or_default()
    }

    pub(in crate::ui) fn reference_query_focused(
        &self,
        window: &Window,
        cx: &Context<Self>,
    ) -> bool {
        self.materials
            .explore
            .search
            .as_ref()
            .is_some_and(|(f, _)| f.focus_handle(cx).is_focused(window))
    }

    pub(in crate::ui) fn knowledge_journal(&mut self) {
        self.materials.explore.tab = Tab::Journal;
        self.materials.explore.tools = false;
    }

    pub(super) fn knowledge_graph_focus(&mut self, id: Uuid) {
        self.materials.explore.tab = Tab::Graph;
        self.materials.explore.history = graph::History::default();
        self.materials.explore.center(id);
    }

    pub(super) fn knowledge_read(&mut self, key: Key, cx: &mut Context<Self>) {
        if self.materials.edit.is_some() || self.materials.share.is_some() {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
            cx.notify();
            return;
        }
        self.knowledge_journal();
        self.materials.explore.clear_search(cx);
        self.materials.journal.notebook = false;
        self.materials.filters[1] = Filter::default();
        self.select_material(1, key, cx);
    }

    pub(super) fn knowledge_link(&mut self, key: Key, cx: &mut Context<Self>) {
        let Some(item) = self
            .materials
            .find(key)
            .filter(|m| m.author.is_none())
            .cloned()
        else {
            return;
        };
        if self.materials.edit.is_some() || self.materials.share.is_some() {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
            cx.notify();
            return;
        }
        if self.materials.book.drafts[usize::from(item.kind == Kind::Knowledge)].is_some() {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
            cx.notify();
            return;
        }
        if item.kind == Kind::Knowledge {
            self.knowledge_read(key, cx)
        } else {
            self.open_notebook(cx)
        }
        self.edit_material(item, cx);
        if let Some(e) = &mut self.materials.edit {
            e.source_tab = sources::Tab::Knowledge;
            e.source_page = Some(0);
        }
    }

    pub(super) fn knowledge_copy(&mut self, key: Key, cx: &mut Context<Self>) {
        if self
            .materials
            .find(key)
            .is_some_and(|item| item.kind != Kind::Knowledge)
        {
            self.materials.transfer.select_note(key);
        } else {
            self.materials.transfer.select(key);
        }
        self.materials.explore.tab = Tab::Transfer;
        self.materials.explore.tools = false;
        cx.notify();
    }

    pub(super) fn knowledge_tools_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        control("toggle-knowledge-tools")
            .flex()
            .items_center()
            .gap_2()
            .py_2()
            .aria_expanded(self.materials.explore.tools)
            .child(glyph("board.svg", 15., TEXT))
            .child(tr("Session tools"))
            .on_click(cx.listener(|v, _, _, cx| {
                v.materials.explore.tools = !v.materials.explore.tools;
                cx.notify()
            }))
    }

    pub(super) fn knowledge_tools(&self, cx: &Context<Self>) -> Div {
        div().flex().flex_col().gap_1().children(
            [
                (Page::Reference, "book.svg", tr("References")),
                (Page::Highlights, "bookmark.svg", tr("Highlights")),
                (Page::Actors, "group.svg", tr("Actors")),
                (Page::Curate, "spark.svg", tr("Curate")),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, (page, icon, name))| {
                let active = self.knowledge_tool(page);
                let tint = if active { ACCENT } else { MUTED };
                control(("knowledge-tool", i))
                    .flex()
                    .items_center()
                    .py_2()
                    .gap_3()
                    .bg(color(if active { SELECTED } else { SIDEBAR }))
                    .text_color(color(tint))
                    .child(glyph(icon, 16., tint))
                    .child(name)
                    .on_click(cx.listener(move |v, _, w, cx| {
                        v.menu = None;
                        w.focus(&v.focus, cx);
                        v.materials.explore.tab = Tab::Tool(page);
                        v.materials.explore.tools = false;
                        if page == Page::Curate {
                            v.load_chapters(cx);
                        }
                        cx.notify();
                    }))
            }),
        )
    }

    fn knowledge_header(&self, cx: &Context<Self>) -> Div {
        let state = &self.materials.explore;
        let search = &state
            .search
            .as_ref()
            .expect("initialised campaign search")
            .0;
        let compact = px(self.knowledge_width) < ui_px(1150.);
        let narrow = px(self.knowledge_width) < ui_px(790.);
        let tabs = quill_design::navigation::KnowledgePage::ALL.map(|page| {
            use quill_design::navigation::KnowledgePage;
            let target = match page {
                KnowledgePage::Journal => Tab::Journal,
                KnowledgePage::Board => Tab::Board,
                KnowledgePage::Graph => Tab::Graph,
                KnowledgePage::Timeline => Tab::Timeline,
                KnowledgePage::Transfer => Tab::Transfer,
            };
            (target, page.icon().path(), tr(page.as_str()))
        });
        div()
            .flex()
            .items_center()
            .gap_1()
            .px_5()
            .py_3()
            .flex_none()
            .flex_wrap()
            .bg(color(SIDEBAR))
            .border_b_1()
            .border_color(color(BORDER))
            .when(!narrow, |bar| bar.child(heading(tr("Knowledge")).mr_4()))
            .child(
                div()
                    .id("knowledge-tabs")
                    .role(Role::TabList)
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_1()
                    .children(tabs.into_iter().enumerate().map(|(i, (next, icon, name))| {
                        let active = state.tab == next
                            || next == Tab::Journal && matches!(state.tab, Tab::Tool(_));
                        let tint = if active { ACCENT } else { TEXT };
                        control(("knowledge-tab", i))
                            .role(Role::Tab)
                            .aria_selected(active)
                            .aria_label(name)
                            .flex()
                            .items_center()
                            .gap_2()
                            .h(px(34.))
                            .border_1()
                            .border_color(color(SIDEBAR))
                            .bg(color(SIDEBAR))
                            .text_color(color(tint))
                            .when(active, |b| {
                                b.bg(color(SELECTED))
                                    .border_color(color(ACCENT).opacity(0.32))
                            })
                            .child(glyph(icon, f32::from(ui_px(16.)), tint))
                            .when(!compact || active, |tab| tab.child(name))
                            .when(compact && !active, |tab| {
                                tab.tooltip(move |_, cx| {
                                    cx.new(|_| ReferenceTooltip(name.into())).into()
                                })
                            })
                            .on_click(cx.listener(move |app, _, w, cx| {
                                app.menu = None;
                                app.highlight_menu = None;
                                w.focus(&app.focus, cx);
                                let m = &mut app.materials;
                                if next == Tab::Graph
                                    && m.explore.tab == Tab::Journal
                                    && let Some((false, id)) = m.selected[1]
                                {
                                    m.explore.history = graph::History::default();
                                    m.explore.center(id);
                                }
                                m.explore.routes = None;
                                m.explore.arrange = None;
                                m.explore.saved_name = None;
                                m.explore.period_editor = None;
                                m.explore.tab = next;
                                m.explore.tools = false;
                                cx.notify();
                            }))
                    })),
            )
            .child(div().flex_1())
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .relative()
                            .w(ui_px(if narrow { 150. } else { 205. }))
                            .child(
                                input(
                                    "campaign-journal-query",
                                    search,
                                    if narrow {
                                        tr("Search…")
                                    } else {
                                        tr("Search campaign")
                                    },
                                )
                                .aria_label(tr("Search campaign"))
                                .pl_8()
                                .h(px(37.))
                                .flex()
                                .items_center(),
                            )
                            .child(div().absolute().left_2().top(px(10.)).child(glyph(
                                "search.svg",
                                16.,
                                MUTED,
                            ))),
                    )
                    .child(
                        control("new-knowledge-entry")
                            .flex()
                            .gap_2()
                            .items_center()
                            .h(px(35.))
                            .px_3()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .bg(color(ACCENT))
                            .text_color(color(BACKGROUND))
                            .child(glyph("add.svg", f32::from(ui_px(16.)), BACKGROUND))
                            .aria_label(tr("New entry"))
                            .when(!narrow, |b| b.child(tr("New entry")))
                            .when(narrow, |b| {
                                b.tooltip(|_, cx| {
                                    cx.new(|_| ReferenceTooltip(tr("New entry").into())).into()
                                })
                            })
                            .on_click(cx.listener(|app, _, _, cx| {
                                if matches!(app.materials.explore.tab, Tab::Board)
                                    && let Some(draft) = app.materials.board.new_task()
                                {
                                    app.new_material(draft, cx);
                                    return;
                                }
                                let category = app.materials.filters[1].category;
                                app.begin_knowledge_entry(category, Status::Unverified, cx);
                            })),
                    ),
            )
    }

    pub(super) fn begin_knowledge_entry(
        &mut self,
        category: Option<&'static str>,
        status: Status,
        cx: &mut Context<Self>,
    ) {
        let mut entry = Material::new(Kind::Knowledge, String::new(), String::new());
        if let Some(name) = category.filter(|s| CATEGORIES.contains(s)) {
            entry.category = name.to_owned();
        }
        entry.status = status;
        self.new_material(entry, cx);
    }

    fn campaign_search_field(value: &str, cx: &mut Context<Self>) -> (Field, Subscription) {
        let f = field(value, cx);
        let sub = cx.subscribe(&f, |app, _, _: &TextChanged, cx| {
            let m = &mut app.materials;
            m.explore.pages.fill(0);
            m.explore.arrange = None;
            m.explore.focus = m.explore.routes.as_ref().map(|r| r.root);
            m.explore.moment = None;
            m.explore.calendar.reset();
            m.board.reset_pages();
            m.confirm = None;
            cx.notify();
        });
        (f, sub)
    }

    pub(super) fn explore_knowledge(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let ready = self.prepare_materials(cx);
        let tab = self.materials.explore.tab;
        self.materials
            .explore
            .search
            .get_or_insert_with(|| Self::campaign_search_field("", cx));
        let header = self.knowledge_header(cx);
        let strip = self.materials.explore.tools || matches!(tab, Tab::Tool(_));
        let tools = strip.then(|| {
            let mut bar = div()
                .flex()
                .flex_wrap()
                .items_center()
                .px_4()
                .gap_2()
                .py_1()
                .flex_none()
                .bg(color(SIDEBAR))
                .border_b_1()
                .border_color(color(BORDER))
                .child(self.knowledge_tools(cx).flex_row().flex_wrap());
            if matches!(tab, Tab::Tool(Page::Curate | Page::Actors)) {
                let name = self
                    .transcript
                    .as_ref()
                    .and_then(|t| t.sessions.iter().find(|s| Some(s.id) == self.session))
                    .map_or_else(|| tr("All sessions").to_owned(), |s| s.label());
                bar = bar.child(div().flex_1()).child(self.picker(
                    Menu::Sessions,
                    picker_button("knowledge-session", name).max_w(px(230.)),
                    cx,
                ));
            }
            bar
        });
        let content = match tab {
            Tab::Tool(page) => self.content(page, cx).into_any_element(),
            Tab::Journal if ready => self.knowledge_journal_page(cx),
            Tab::Board if ready => self.knowledge_board(cx),
            Tab::Graph if ready => self.knowledge_graph(cx),
            Tab::Timeline if ready => self.knowledge_timeline(cx),
            Tab::Transfer if ready => self.knowledge_transfer(cx),
            _ => self.materials_unavailable(true, cx),
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .child(header)
            .when(ready && matches!(tab, Tab::Board | Tab::Timeline), |v| {
                v.children(self.saved_views(cx))
            })
            .children(tools)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .child(content),
            )
            .into_any_element()
    }

    fn knowledge_graph(&self, cx: &Context<Self>) -> AnyElement {
        let state = &self.materials.explore;
        let query = self.campaign_query(cx);
        let links = Links::new(&self.materials.book.items);
        let mut choices = links
            .nodes
            .values()
            .copied()
            .filter(|item| {
                item.matches(&query)
                    || item
                        .sources
                        .iter()
                        .any(|s| s.label.to_lowercase().contains(&query))
            })
            .collect::<Vec<_>>();
        choices.sort_by_cached_key(|item| item.title.to_lowercase());
        if let Some(routes) = state.routes.as_ref()
            && let Some(panel) = self.route_panel(routes, &links, &choices, cx)
        {
            return panel;
        }
        let mut stage = div()
            .relative()
            .size_full()
            .min_w(ui_px(740.))
            .min_h(ui_px(460.));
        let mut footer = view::row().flex_none().px_4().py_2();
        let mut pane = div().flex().flex_1().min_h_0().min_w_0();
        let initial = self.materials.selected[1]
            .and_then(|(remote, id)| choices.iter().copied().find(|m| !remote && m.id == id))
            .or_else(|| {
                self.materials.book.items.iter().find(|m| {
                    m.author.is_none()
                        && links.nodes.contains_key(&m.id)
                        && !m.links.is_empty()
                        && m.matches(&query)
                })
            })
            .or_else(|| choices.first().copied());
        if let Some(center) = state
            .focus
            .and_then(|id| links.nodes.get(&id).copied())
            .or(initial)
        {
            let view = state.graph;
            let (incoming, outgoing) = view.neighbors(&links, center);
            let neighbors = distinct_neighbors(&incoming, &outgoing);
            let ring = Slice::new(
                &neighbors,
                state.pages[0],
                if view.depth() > 0 {
                    12
                } else if view.expanded {
                    4
                } else {
                    8
                },
            );
            let mut truncated = false;
            let mut height = 460.;
            let (visible, original) = if view.depth() > 0 {
                let layers = network::Network::build(view, &links, center, ring.items);
                stage = stage.min_w(ui_px(layers.width)).min_h(ui_px(layers.height));
                height = layers.height;
                truncated = layers.truncated;
                (layers.nodes, layers.positions)
            } else {
                if view.expanded {
                    height = 770.;
                    stage = stage.min_w(ui_px(935.)).min_h(ui_px(height));
                }
                view.layout(&links, center, ring.items)
            };
            let canvas = arrange::Canvas::new(&visible, original, view, ring.number, height);
            let draft = state
                .arrange
                .as_ref()
                .filter(|draft| draft.matches(&canvas));
            let mut layout = canvas.layout(&self.materials.book, draft);
            let compact = view.depth() == 0
                && draft.is_none()
                && state.fit.unwrap_or_else(|| {
                    canvas.automatic(&layout)
                        && fit::small(
                            view,
                            state.viewport.scroll.bounds().size,
                            self.knowledge_width,
                        )
                });
            let narrow = px(self.knowledge_width) < ui_px(1150.);
            if let Some(draft) = draft {
                stage = draft.stage(stage, cx);
            } else {
                if visible.len() > 1 {
                    footer = footer.child(canvas.edit_button(&layout, narrow, cx));
                }
                if compact {
                    stage = stage.min_w(px(450.)).min_h(ui_px(fit::HEIGHT));
                    layout = canvas.defaults_for_overview();
                    fit::project(&mut layout, view.expanded);
                }
            }
            // The edge endpoints and buttons must use the same scaled heights.
            for pos in &mut layout {
                pos.height = f32::from(ui_px(pos.height));
            }
            stage =
                stage
                    .child(graph_canvas(&visible, &layout, view, &state.viewport))
                    .children(visible.iter().zip(layout).enumerate().map(
                        |(index, (item, pos))| {
                            graph_node(item, center.id, index, pos, draft, compact, cx)
                        },
                    ));
            if let Some(draft) = draft {
                return graph_stage(
                    stage,
                    draft.footer(cx),
                    &state.viewport.scroll,
                    format!("graph-layout-{}", center.id),
                    if view.depth() > 0 {
                        tr("Drag vertically or select two cards in a layer to swap them.")
                    } else {
                        tr("Drag cards or select two to swap them.")
                    },
                )
                .into_any_element();
            }
            let root = center.id;
            let initial = initial.map_or(root, |item| item.id);
            footer = footer
                .children(state.history.controls(root, cx))
                .child(
                    graph_action(narrow, "graph-recenter", "pin.svg", tr("Recenter")).on_click(
                        cx.listener(move |app, _, _, cx| {
                            let state = &mut app.materials.explore;
                            state.viewport.last.set(None);
                            state.follow(root, initial);
                            state.pages[2] = 0;
                            cx.notify();
                        }),
                    ),
                )
                .child(self.find_path_button(center.id, narrow, cx))
                .child(if narrow {
                    tool_button("graph-session-tools", "board.svg", tr("Session tools"))
                        .aria_expanded(state.tools)
                        .on_click(cx.listener(|app, _, _, cx| {
                            let state = &mut app.materials.explore;
                            state.tools = !state.tools;
                            cx.notify();
                        }))
                } else {
                    self.knowledge_tools_button(cx)
                })
                .when(view.depth() == 0, |s| s.child(ring.pager(0, cx)));
            let key = center.key();
            let mut inspector = sidebar(SharedString::from(format!("graph-details-{}", center.id)))
                .child(collection_badge(center, collection_name(center)))
                .child(display_heading(center.title.clone()))
                .child(summary(center))
                .child(self.graph_filters(center.id, compact, cx))
                .when(truncated, |s| {
                    s.child(
                        label(tr("Showing 64 entries. Select a node to explore further."))
                            .whitespace_normal(),
                    )
                })
                .when(view.depth() > 0, |s| s.child(ring.pager(0, cx)))
                .child(
                    view::row()
                        .child(read_action(key, cx))
                        .child(self.focus_timeline_button(center, cx))
                        .when(center.kind == Kind::Knowledge, |r| {
                            r.child(
                                explore_action("graph-discuss", "note.svg", tr("Discuss"))
                                    .on_click(cx.listener(move |app, _, _, cx| {
                                        app.knowledge_read(key, cx);
                                        app.materials.journal.sources = false;
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .children(self.inspector_sources(center, cx))
                .child(divider())
                .child(
                    view::row()
                        .child(heading(tr("Connections")).flex_1())
                        .child(
                            explore_action("graph-link", "add.svg", tr("Link"))
                                .text_color(color(ACCENT))
                                .on_click(
                                    cx.listener(move |app, _, _, cx| app.knowledge_link(key, cx)),
                                ),
                        ),
                );
            let on_ring = |m: &&Material| ring.items.iter().any(|item| item.id == m.id);
            for item in outgoing.iter().copied().filter(on_ring) {
                inspector = inspector.child(
                    div()
                        .flex_none()
                        .child(
                            view::row()
                                .child(label(center.relation(item.id).label()))
                                .child(link_chip(item, Some(root), 1, cx)),
                        )
                        .child(
                            label(format!(
                                "{} · {}",
                                entry_origin(item),
                                collection_name(item)
                            ))
                            .mt_1()
                            .ml_2()
                            .truncate(),
                        ),
                );
            }
            if !incoming.is_empty() {
                inspector = inspector
                    .child(divider())
                    .child(heading(tr("Linked from")))
                    .child(
                        view::row().children(incoming.iter().copied().filter(on_ring).map(|m| {
                            view::row()
                                .child(link_chip(m, Some(root), 0, cx))
                                .child(label(m.relation(center.id).label()))
                        })),
                    );
            }
            let shared = links.shared_evidence(center);
            for (column, title, items) in [
                (4, tr("Shared evidence"), &shared),
                (2, tr("Explore links"), &choices),
            ] {
                let page = Slice::new(items, state.pages[column], 8);
                if !items.is_empty() {
                    inspector = inspector
                        .child(divider())
                        .child(heading(title))
                        .child(
                            view::row().children(
                                page.items
                                    .iter()
                                    .map(|m| link_chip(m, Some(root), column, cx)),
                            ),
                        )
                        .child(page.pager(column, cx));
                }
            }
            pane = pane
                .child(graph_stage(
                    stage,
                    footer,
                    &state.viewport.scroll,
                    format!("graph-{}-{}-{}", center.id, view.depth(), ring.number),
                    tr("Choose a node to follow its links."),
                ))
                .child(inspector);
        } else {
            let msg = if query.is_empty() {
                tr("Link a private note or journal entry to start a graph.")
            } else {
                tr("No matches")
            };
            state.viewport.last.set(None);
            stage = stage
                .child(graph_canvas(&[], &[], state.graph, &state.viewport))
                .child(
                    div()
                        .absolute()
                        .size_full()
                        .flex()
                        .justify_center()
                        .items_center()
                        .child(label(msg)),
                );
            pane = pane.child(graph_stage(
                stage,
                footer.child(self.knowledge_tools_button(cx)),
                &state.viewport.scroll,
                "empty-graph".into(),
                tr("Choose a node to follow its links."),
            ));
        }
        pane.into_any_element()
    }

    pub(in crate::ui) fn order_choices(&self) -> Vec<pickers::Choice> {
        [tr("Oldest first"), tr("Newest first")]
            .into_iter()
            .enumerate()
            .map(|(i, title)| {
                pickers::Choice::new(title, move |app, _, cx| {
                    let state = &mut app.materials.explore;
                    state.newest_first = i == 1;
                    state.moment = None;
                    state.pages[3] = 0;
                    cx.notify();
                })
                .current(self.materials.explore.newest_first == (i == 1))
            })
            .collect()
    }

    fn inspector_sources(&self, item: &Material, cx: &Context<Self>) -> Option<Div> {
        if item.author.is_some() {
            return None;
        }
        let primary = self.material_source(item, 0, cx);
        let evidence = inspector_evidence(item);
        if primary.is_none() && evidence.is_empty() {
            return None;
        }
        let page = Slice::new(&evidence, self.materials.explore.pages[6], 6);
        Some(
            view::stack()
                .flex_none()
                .child(divider())
                .child(
                    view::row()
                        .child(heading(tr("Sources")).flex_1())
                        .child(page.pager(6, cx)),
                )
                .children(primary)
                .when(!page.items.is_empty(), |panel| {
                    panel.child(self.source_buttons(
                        item.id,
                        0,
                        false,
                        page.items.iter().copied(),
                        cx,
                    ))
                }),
        )
    }

    fn knowledge_timeline(&self, cx: &Context<Self>) -> AnyElement {
        let state = &self.materials.explore;
        let query = self.campaign_query(cx);
        let links = Links::new(&self.materials.book.items);
        let linked = links.linked_notes();
        let mut events = Vec::new();
        let highlights = self
            .transcript
            .iter()
            .flat_map(|d| &d.highlights)
            .map(|(session, h)| ((*session, h.id), h.line))
            .collect::<BTreeMap<_, _>>();
        for item in self.materials.all().filter(|item| {
            let included = if state.subjects.active() {
                state.subjects.includes(&links, item)
            } else {
                item.kind == Kind::Knowledge || item.author.is_none() && linked.contains(&item.id)
            };
            included && item.matches(&query)
        }) {
            let sources = item
                .session
                .zip(item.line)
                .into_iter()
                .chain(item.sources.iter().filter_map(|s| match s.target {
                    SourceTarget::Passage { session, line, .. } => Some((session, line)),
                    SourceTarget::Highlight { session, id } => {
                        Some((session, *highlights.get(&(session, id))?))
                    }
                    _ => None,
                }))
                .filter_map(|(session, id)| {
                    self.citation_time(session, id)
                        .map(|time| (time, session, id))
                });
            state.calendar.append(item, sources, &mut events);
        }
        order_events(&mut events, state.newest_first);
        let (calendar, window) =
            state
                .calendar
                .render(&mut events, state.period_editor.as_ref(), cx);
        let page = Slice::new(&events, state.pages[3], 60);
        let first = page.items.first();
        let month = first
            .filter(|_| window.is_none())
            .and_then(|(m, _)| m.day)
            .map_or_else(
                || tr("Timeline").to_owned(),
                |d| i18n::date_label(d, i18n::DateLabel::Month),
            );
        let title = self
            .current_campaign()
            .map_or_else(|| month.clone(), |c| format!("{month} · {}", c.name));
        let mut list = div()
            .id(SharedString::from(format!(
                "knowledge-timeline-{}-{}",
                page.number, state.newest_first
            )))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .px(px(30.))
            .pt(px(22.))
            .child(
                view::row()
                    .flex_none()
                    .mb_5()
                    .child(display_heading(title).flex_1().min_w_0().truncate())
                    .child(page.pager(3, cx))
                    .child(self.knowledge_tools_button(cx))
                    .child(self.bookmark_button(cx))
                    .child(
                        self.picker(
                            Menu::KnowledgeOrder,
                            picker_button(
                                "timeline-order",
                                if state.newest_first {
                                    tr("Newest first")
                                } else {
                                    tr("Oldest first")
                                },
                            )
                            .py_2(),
                            cx,
                        ),
                    ),
            )
            .child(self.timeline_subjects(&links, cx))
            .child(calendar);
        if events.is_empty() {
            return list
                .child(label(
                    if query.is_empty() && !state.subjects.active() && state.calendar.unfiltered() {
                        tr("Add a journal entry to start a timeline.")
                    } else {
                        tr("No matches")
                    },
                ))
                .into_any_element();
        }
        let selected = page
            .items
            .iter()
            .find(|(evt, m)| Some((m.key(), evt.day)) == state.moment)
            .or(first);
        let scale = state
            .calendar
            .bars
            .then(|| ranges::Scale::new(page.items, window))
            .flatten();
        if let Some(axis) = &scale {
            list = list.child(axis.heading());
        }
        for (index, (moment, item)) in page.items.iter().enumerate() {
            let key = item.key();
            let selected_key = (key, moment.day);
            let current = selected.is_some_and(|(m, i)| (i.key(), m.day) == selected_key);
            let activate = cx.listener(move |app, event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 || event.is_keyboard() {
                    app.knowledge_read(key, cx);
                } else {
                    app.materials.explore.moment = Some(selected_key);
                    app.materials.explore.pages[6] = 0;
                    cx.notify();
                }
            });
            list = list.children(state.subjects.badges(&links, item));
            if let Some(axis) = &scale {
                list = list.child(axis.row(index, item, moment, current).on_click(activate));
                continue;
            }
            let day = moment.day.map_or_else(
                || tr("Undated").to_owned(),
                |d| i18n::date_label(d, i18n::DateLabel::DayAndYear),
            );
            let tint = rgb(collection_color(item));
            let date = div()
                .flex_none()
                .w(px(122.))
                .text_right()
                .pt_4()
                .child(heading_style().text_size(ui_px(16.)).child(day))
                .when_some(moment.end, |el, end| {
                    el.child(
                        label(format!(
                            "→ {}",
                            i18n::date_label(end, i18n::DateLabel::DayAndYear)
                        ))
                        .text_color(tint),
                    )
                })
                .child(label(moment.label))
                .when_some(moment.time, |d, time| d.child(label(moment.times(time))));
            let rail = div()
                .flex_none()
                .w(px(60.))
                .relative()
                .flex()
                .flex_col()
                .items_center()
                .child(
                    div()
                        .absolute()
                        .h_full()
                        .w(px(1.))
                        .bg(color(BORDER))
                        .when(moment.end.is_some(), |bar| {
                            bar.w(px(4.)).rounded_full().bg(tint)
                        }),
                )
                .child(
                    div()
                        .mt(px(17.))
                        .size(px(26.))
                        .rounded_full()
                        .border_1()
                        .border_color(tint)
                        .bg(color(BACKGROUND))
                        .flex()
                        .justify_center()
                        .items_center()
                        .child(div().size(px(12.)).rounded_full().bg(tint)),
                );
            let event = control(("knowledge-event", index))
                .p_0()
                .flex_1()
                .min_w_0()
                .mb_5()
                .aria_label(item.title.clone())
                .aria_selected(current)
                .when(current, |e| e.border_1().border_color(tint))
                .child(self.knowledge_card(item, index, cx))
                .on_click(activate);
            list = list.child(
                div()
                    .flex()
                    .flex_none()
                    .child(date)
                    .child(rail)
                    .child(event),
            );
        }
        let mut pane = div().flex().flex_1().min_w_0().min_h_0().child(list);
        if let Some((moment, item)) = selected {
            let key = item.key();
            let mut inspector = sidebar(SharedString::from(format!("story-{}-{}", key.0, key.1)))
                .child(
                    label(tr("At this point in the story").to_uppercase())
                        .text_size(ui_px(11.))
                        .font_weight(gpui::FontWeight::BOLD),
                )
                .children(self.knowledge_cover(item, 155.))
                .child(display_heading(item.title.clone()))
                .child(summary(item))
                .map(|panel| {
                    if !moment.anchors.is_empty() {
                        panel.child(self.recording_links(moment, cx))
                    } else {
                        panel.children(self.inspector_sources(item, cx))
                    }
                });
            if !key.0 {
                inspector = inspector.child(
                    view::row()
                        .child(self.linked_event(item, cx))
                        .child(self.focus_timeline_button(item, cx)),
                );
                let (incoming, outgoing) = links.neighbors(item.id);
                let related = distinct_neighbors(&incoming, &outgoing);
                if !related.is_empty() {
                    inspector = inspector.child(
                        view::row()
                            .children(related.iter().take(8).map(|m| link_chip(m, None, 3, cx))),
                    );
                }
            }
            inspector =
                inspector
                    .child(divider())
                    .child(view::row().child(read_action(key, cx)).when(!key.0, |r| {
                        r.child(
                            explore_action(
                                "story-graph",
                                "knowledge.svg",
                                tr("Explore connections"),
                            )
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    app.knowledge_graph_focus(key.1);
                                    cx.notify();
                                },
                            )),
                        )
                    }));
            pane = pane.child(inspector);
        }
        pane.into_any_element()
    }
}

fn order_events(events: &mut [(Moment, &Material)], newest: bool) {
    events.sort_by(|(a, x), (b, y)| {
        let dates = (a.day, a.time).cmp(&(b.day, b.time));
        a.day
            .is_none()
            .cmp(&b.day.is_none())
            .then(if newest { dates.reverse() } else { dates })
            .then_with(|| x.key().cmp(&y.key()))
    });
}

fn distinct_neighbors<'a>(
    incoming: &[&'a Material],
    outgoing: &[&'a Material],
) -> Vec<&'a Material> {
    let mut seen = BTreeSet::new();
    outgoing
        .iter()
        .chain(incoming)
        .copied()
        .filter(|item| seen.insert(item.id))
        .collect()
}

fn display_heading(text: impl Into<SharedString>) -> Div {
    heading(text)
        .flex_none()
        .text_size(ui_px(23.))
        .line_height(ui_px(28.))
}

fn summary(item: &Material) -> Div {
    div()
        .flex_none()
        .whitespace_normal()
        .text_size(ui_px(14.))
        .line_height(ui_px(21.))
        .line_clamp(7)
        .child(item.preview_text(600))
}

fn divider() -> Div {
    div().flex_none().h(px(1.)).my_1().bg(color(BORDER))
}

fn sidebar(id: SharedString) -> Stateful<Div> {
    div()
        .id(id)
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap_4()
        .w(px(308.))
        .flex_none()
        .min_h_0()
        .px_5()
        .py_6()
        .bg(color(SIDEBAR))
        .border_l_1()
        .border_color(color(BORDER))
}

fn graph_action(
    narrow: bool,
    id: &'static str,
    icon: &'static str,
    text: &'static str,
) -> Stateful<Div> {
    if narrow {
        tool_button(id, icon, text)
    } else {
        explore_action(id, icon, text)
    }
}

fn explore_action(
    id: impl Into<gpui::ElementId>,
    icon: &'static str,
    text: &'static str,
) -> Stateful<Div> {
    control(id)
        .flex()
        .items_center()
        .gap_2()
        .py_2()
        .px_3()
        .border_1()
        .border_color(color(BORDER))
        .aria_label(text)
        .child(glyph(icon, 15., TEXT))
        .child(text)
}

fn read_action(key: Key, cx: &Context<Desktop>) -> Stateful<Div> {
    control("knowledge-read")
        .flex()
        .items_center()
        .gap_2()
        .py_2()
        .px_3()
        .aria_label(tr("Read entry"))
        .bg(color(ACCENT))
        .text_color(color(BACKGROUND))
        .child(glyph("book.svg", 15., BACKGROUND))
        .child(tr("Read entry"))
        .on_click(cx.listener(move |app, _, _, cx| app.knowledge_read(key, cx)))
}

fn collection_badge(item: &Material, text: &'static str) -> Div {
    let tint = rgb(collection_color(item));
    div()
        .flex()
        .items_center()
        .gap_1()
        .text_size(ui_px(12.))
        .line_height(ui_px(17.))
        .text_color(tint)
        .child(glyph(collection_icon(item), 15., TEXT).text_color(tint))
        .child(div().min_w_0().truncate().child(text))
}

fn link_chip(
    item: &Material,
    origin: Option<Uuid>,
    column: usize,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    let id = item.id;
    let title = item.title.clone();
    control(SharedString::from(format!("link-{column}-{id}")))
        .flex()
        .items_center()
        .gap_1()
        .py_1()
        .max_w(px(258.))
        .border_1()
        .border_color(color(BORDER))
        .child(glyph(collection_icon(item), 14., TEXT))
        .child(div().min_w_0().truncate().child(title.clone()))
        .aria_label(title.clone())
        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.clone())).into())
        .on_click(cx.listener(move |app, _, _, cx| {
            if let Some(root) = origin {
                app.materials.explore.follow(root, id);
            } else {
                app.knowledge_graph_focus(id);
            }
            cx.notify();
        }))
}

// Keep navigation in the viewport. A long translated hint must never
// cover a node, even when the user scrolls a large dependency diagram.
fn graph_stage(
    stage: Div,
    footer: Div,
    scroll: &gpui::ScrollHandle,
    id: String,
    hint: &'static str,
) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(
            view::row()
                .flex_none()
                .px_4()
                .pt_2()
                .child(display_heading(tr("Connections")))
                .child(label(hint).whitespace_normal()),
        )
        .child(
            div()
                .id(SharedString::from(id))
                .track_scroll(scroll)
                .overflow_scroll()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .child(stage),
        )
        .child(footer)
}

// The canvas and the interactive controls share the same geometry. The
// fractional widths leave room for every card at the minimum stage size.
#[derive(Clone, Copy, PartialEq)]
struct Position {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

fn graph_layout(count: usize) -> Vec<Position> {
    const RING: [(f32, f32); 8] = [
        (0.49, 0.16),
        (0.78, 0.30),
        (0.89, 0.50),
        (0.75, 0.69),
        (0.50, 0.84),
        (0.25, 0.72),
        (0.12, 0.54),
        (0.2, 0.34),
    ];
    let center = Position {
        x: 0.50,
        y: 0.49,
        width: 0.22,
        height: 102.,
    };
    std::iter::once(center)
        .chain((0..count).map(|index| {
            let (x, y) = RING[(index * 8 / count + 1) % 8];
            Position {
                x,
                y,
                width: 0.19,
                height: 72.,
            }
        }))
        .collect()
}

fn graph_node(
    item: &Material,
    from: Uuid,
    index: usize,
    pos: Position,
    draft: Option<&arrange::Draft>,
    compact: bool,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    let key = item.key();
    let center = index == 0;
    let title = item.title.clone();
    let node = control(("graph-node", index))
        .absolute()
        .left(gpui::relative(pos.x - pos.width * 0.5))
        .top(gpui::relative(pos.y))
        .w(gpui::relative(pos.width))
        .mt(px(-pos.height * 0.5))
        .h(px(pos.height))
        .flex()
        .flex_col()
        .justify_center()
        .gap_1()
        .rounded_lg()
        .border_1()
        .when(compact, |node| node.px_1().py_0().overflow_hidden())
        .when(!compact, |node| node.px_4())
        .border_color(color(BORDER).blend(color(MUTED).alpha(0.22)))
        .when(center, |node| {
            node.border_color(color(ACCENT))
                .text_color(color(ACCENT))
                .bg(color(PANEL).blend(color(ACCENT).alpha(0.14)))
        })
        .when(compact, |node| {
            let two_lines = px(pos.height) >= ui_px(42.);
            node.child(
                div()
                    .text_size(ui_px(if center { 16. } else { 14. }))
                    .line_height(ui_px(18.))
                    .font_weight(if center {
                        gpui::FontWeight::BOLD
                    } else {
                        gpui::FontWeight::MEDIUM
                    })
                    .text_center()
                    .when(two_lines, |v| v.line_clamp(2))
                    .when(!two_lines, |v| v.truncate())
                    .child(title.clone()),
            )
        })
        .when(!compact, |node| {
            node.child(collection_badge(item, entry_origin(item)))
                .child(
                    heading_style()
                        .text_size(ui_px(if center { 22. } else { 17. }))
                        .line_height(ui_px(if center { 25. } else { 21. }))
                        .when(center, |title| title.line_clamp(2))
                        .when(!center, |title| title.truncate())
                        .child(title.clone()),
                )
        })
        .aria_label(title.clone())
        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.clone())).into());
    if let Some(draft) = draft {
        return draft.node(node, item, cx);
    }
    node.on_click(cx.listener(move |app, _, _, cx| {
        if center {
            app.knowledge_read(key, cx);
        } else {
            app.materials.explore.follow(from, key.1);
            cx.notify();
        }
    }))
}

#[derive(Clone, Copy, PartialEq)]
struct GraphFrame {
    id: Uuid,
    view: GraphView,
    extent: gpui::Point<gpui::Pixels>,
    size: gpui::Size<gpui::Pixels>,
}

#[derive(Default, Clone)]
struct GraphViewport {
    scroll: gpui::ScrollHandle,
    last: std::rc::Rc<std::cell::Cell<Option<GraphFrame>>>,
}

fn graph_offset(fraction: f32, extent: gpui::Pixels, visible: gpui::Pixels) -> gpui::Pixels {
    (visible * 0.5 - (extent + visible) * fraction).clamp(-extent, px(0.))
}

impl GraphViewport {
    fn center_once(&self, id: Uuid, pos: Position, view: GraphView, window: &Window) {
        let extent = self.scroll.max_offset();
        let size = self.scroll.bounds().size;
        let frame = GraphFrame {
            id,
            view,
            extent,
            size,
        };
        // Ordinary repaints must never steal the reader's scroll position.
        let previous = self.last.replace(Some(frame));
        if previous == Some(frame) {
            return;
        }
        let resized = previous.is_none_or(|last| last.size != size);
        let offset = gpui::point(
            graph_offset(pos.x, extent.x, size.width),
            graph_offset(pos.y, extent.y, size.height),
        );
        let moved = self.scroll.offset() != offset;
        if moved {
            self.scroll.set_offset(offset);
        }
        if resized || moved {
            window.on_next_frame(|window, _| window.refresh());
        }
    }
}

fn graph_canvas(
    visible: &[&Material],
    positions: &[Position],
    view: GraphView,
    viewport: &GraphViewport,
) -> impl IntoElement + use<> {
    let viewport = viewport.clone();
    let center = visible
        .first()
        .zip(positions.first())
        .map(|(item, pos)| (item.id, *pos));
    use gpui::{PathBuilder, point};
    let mut edges = vec![];
    for (from, source) in visible.iter().enumerate() {
        for (to, target) in visible.iter().enumerate() {
            if from != to
                && source.links.contains(&target.id)
                && view.draw(visible[0], source, target)
            {
                edges.push((positions[from], positions[to], from == 0, to == 0));
            }
        }
    }
    gpui::canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if let Some((id, pos)) = center {
                viewport.center_once(id, pos, view, window);
            }
            let width = f32::from(bounds.size.width);
            let height = f32::from(bounds.size.height);
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let mut dots = PathBuilder::stroke(px(1.3)).dash_array(&[px(1.3), px(19.7)]);
            for y in (10..height as usize).step_by(21) {
                dots.move_to(at(10., y as f32));
                dots.line_to(at(width, y as f32));
            }
            if let Ok(path) = dots.build() {
                window.paint_path(path, color(MUTED).alpha(0.26));
            }
            for (a, b, outbound, inbound) in edges {
                let dx = (b.x - a.x) * width;
                let dy = (b.y - a.y) * height;
                let length = dx.hypot(dy);
                if length < 1. {
                    continue;
                }
                let (ux, uy) = (dx / length, dy / length);
                // Intersect the centre-to-centre ray with each card's edge.
                let inset = |p: Position| {
                    0.5 / (ux.abs() / (p.width * width)).max(uy.abs() / p.height) + 2.
                };
                let (x, y) = (b.x * width - ux * inset(b), b.y * height - uy * inset(b));
                let mut line = if outbound {
                    PathBuilder::stroke(px(1.8))
                } else {
                    PathBuilder::stroke(px(1.3)).dash_array(&[px(5.), px(5.)])
                };
                let (x, y, ux, uy) = if view.depth() > 0 && a.x != b.x {
                    let sign = dx.signum();
                    let x0 = (a.x + sign * a.width * 0.5) * width;
                    let x = (b.x - sign * b.width * 0.5) * width - sign * 2.;
                    let y = b.y * height;
                    line.move_to(at(x0, a.y * height));
                    if dx.abs() > a.width * width * 2. {
                        let bridge = 82. + (a.x * 12.).round();
                        line.line_to(at(x0 + sign * 16., a.y * height));
                        line.line_to(at(x0 + sign * 16., bridge));
                        line.line_to(at(x - sign * 18., bridge));
                        line.line_to(at(x - sign * 18., y));
                    } else {
                        line.line_to(at(x0 + sign * 10., a.y * height));
                        line.line_to(at(x - sign * 12., y));
                    }
                    (x, y, sign, 0.)
                } else {
                    line.move_to(at(
                        a.x * width + ux * inset(a),
                        a.y * height + uy * inset(a),
                    ));
                    (x, y, ux, uy)
                };
                line.line_to(at(x, y));
                if let Ok(path) = line.build() {
                    let tint = if outbound {
                        color(ACCENT).alpha(0.85)
                    } else if inbound {
                        color(ACCENT).alpha(0.60)
                    } else {
                        color(MUTED).alpha(0.42)
                    };
                    window.paint_path(path, tint);
                }
                let mut arrow = PathBuilder::fill();
                arrow.move_to(at(x, y));
                arrow.line_to(at(x - ux * 11. + uy * 5., y - uy * 11. - ux * 5.));
                arrow.line_to(at(x - ux * 11. - uy * 5., y - uy * 11. + ux * 5.));
                arrow.close();
                if let Ok(path) = arrow.build() {
                    window.paint_path(path, color(ACCENT).alpha(0.88));
                }
            }
        },
    )
    .absolute()
    .size_full()
}

fn inspector_evidence(item: &Material) -> Vec<&Source> {
    // Hide a repeated primary citation only if its original wording also agrees.
    // A different saved digest needs the Journal's changed-source warning.
    item.sources
        .iter()
        .filter(|source| {
            !matches!(&source.target, SourceTarget::Passage {session,line,digest}
            if Some(*session) == item.session && Some(*line) == item.line && *digest == item.digest)
        })
        .collect()
}

struct Slice<'a, T> {
    items: &'a [T],
    number: usize,
    count: usize,
}

impl<'a, T> Slice<'a, T> {
    fn new(all: &'a [T], wanted: usize, limit: usize) -> Self {
        let count = all.len().div_ceil(limit);
        let number = wanted.min(count.saturating_sub(1));
        let start = number * limit;
        Self {
            items: &all[start..(start + limit).min(all.len())],
            number,
            count,
        }
    }
    fn pager(&self, col: usize, cx: &Context<Desktop>) -> Div {
        let mut row = div().flex().flex_none().items_center().gap_1();
        if self.count > 1 {
            let n = self.number;
            let choice = |id: &'static str, title: &'static str, to: usize| {
                button((id, col), title).on_click(cx.listener(move |app, _, _, cx| {
                    app.materials.explore.pages[col] = to;
                    if col == 3 {
                        app.materials.explore.pages[6] = 0;
                    }
                    cx.notify();
                }))
            };
            row = row
                .when(n > 0, |r| {
                    r.child(choice("prev-link", tr("Previous"), n - 1))
                })
                .child(label(format!("{} / {}", n + 1, self.count)))
                .when(n + 1 < self.count, |r| {
                    r.child(choice("next-link", tr("Next"), n + 1))
                });
        }
        row
    }
}

struct Links<'a> {
    nodes: BTreeMap<Uuid, &'a Material>,
}
impl<'a> Links<'a> {
    fn new(items: &'a [Material]) -> Self {
        // A remote copy may have the same UUID as a private entry. Never
        // resolve server-supplied links against this computer's local book.
        let mut nodes = BTreeMap::new();
        let mut duplicate = BTreeSet::new();
        for item in items
            .iter()
            .filter(|m| m.author.is_none() && !m.id.is_nil())
        {
            if nodes.insert(item.id, item).is_some() {
                duplicate.insert(item.id);
            }
        }
        for id in duplicate {
            nodes.remove(&id);
        }
        Self { nodes }
    }
    fn neighbors(&self, id: Uuid) -> (Vec<&'a Material>, Vec<&'a Material>) {
        let mut incoming = vec![];
        let mut outgoing = vec![];
        if let Some(center) = self.nodes.get(&id) {
            let targets = center.links.iter().copied().collect::<BTreeSet<_>>();
            for &item in self.nodes.values().filter(|m| m.id != id) {
                if item.links.contains(&id) {
                    incoming.push(item);
                }
                if targets.contains(&item.id) {
                    outgoing.push(item);
                }
            }
            for list in [&mut incoming, &mut outgoing] {
                list.sort_by_cached_key(|m| m.title.to_lowercase());
            }
        }
        (incoming, outgoing)
    }
    // Imported Markdown and Foundry labels are display names, not identities.
    // A shared citation is weaker than an explicit edge, so show it separately.
    fn shared_evidence(&self, center: &Material) -> Vec<&'a Material> {
        let passages = |m: &Material| {
            m.session
                .zip(m.line)
                .into_iter()
                .chain(m.sources.iter().filter_map(|s| match s.target {
                    SourceTarget::Passage { session, line, .. } => Some((session, line)),
                    _ => None,
                }))
                .collect::<BTreeSet<_>>()
        };
        let lines = passages(center);
        let sources = center
            .sources
            .iter()
            .filter(|s| {
                matches!(
                    s.target,
                    SourceTarget::Highlight { .. } | SourceTarget::Reference { .. }
                )
            })
            .collect::<Vec<_>>();
        if lines.is_empty() && sources.is_empty() {
            return vec![];
        }
        let mut related = self
            .nodes
            .values()
            .copied()
            .filter(|m| {
                m.id != center.id
                    && ((!lines.is_empty() && !lines.is_disjoint(&passages(m)))
                        || m.sources
                            .iter()
                            .any(|s| sources.iter().any(|other| s.target == other.target)))
            })
            .collect::<Vec<_>>();
        related.sort_by_cached_key(|m| m.title.to_lowercase());
        related
    }
    fn linked_notes(&self) -> BTreeSet<Uuid> {
        let mut linked = BTreeSet::new();
        for item in self.nodes.values() {
            for target in item.links.iter().filter_map(|id| self.nodes.get(id)) {
                if item.kind == Kind::Knowledge && target.kind != Kind::Knowledge {
                    linked.insert(target.id);
                } else if item.kind != Kind::Knowledge && target.kind == Kind::Knowledge {
                    linked.insert(item.id);
                }
            }
        }
        linked
    }
}

struct Moment {
    anchors: Vec<(Time, Uuid, Uuid)>,
    day: Option<Date>,
    end: Option<Date>,
    time: Option<Time>,
    label: &'static str,
}
impl Moment {
    fn new(item: &Material, source: Option<f64>) -> Self {
        if let Some(moment) = Self::story(item).or_else(|| source.and_then(Self::recording)) {
            moment
        } else if let Some(t) = item
            .created
            .and_then(|s| jiff::Timestamp::from_second(s).ok())
        {
            let local = t.to_zoned_datetime(jiff::tz::TimeZone::system());
            Self {
                anchors: Vec::new(),
                day: Some(local.date()),
                end: None,
                time: Some(local.time()),
                label: tr("Created"),
            }
        } else {
            Self {
                anchors: Vec::new(),
                day: None,
                end: None,
                time: None,
                label: tr("Undated"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn demo_graph_opens_with_a_full_ring_and_reaches_the_whole_notebook() -> StorageResult<()> {
        let folder = tempfile::tempdir()?;
        let mut sample = serde_json::from_str(include_str!(
            "../../../../quill_server/web/demo/lantern-coast.json"
        ))?;
        demo_book(folder.path(), &mut sample)?;
        let book = Book::read(&folder.path().join("Notebook.json"))?;
        let links = Links::new(&book.items);
        let center = book
            .items
            .iter()
            .find(|m| !m.links.is_empty())
            .expect("hub");
        assert_eq!(center.title, "The Hollow Beacon");
        let view = GraphView::default();
        let (incoming, outgoing) = view.neighbors(&links, center);
        let ring = distinct_neighbors(&incoming, &outgoing);
        assert_eq!(ring.len(), 8);
        let mut reached = BTreeSet::from([center.id]);
        for node in ring {
            reached.insert(node.id);
            let (incoming, outgoing) = view.neighbors(&links, node);
            reached.extend(
                distinct_neighbors(&incoming, &outgoing)
                    .iter()
                    .map(|m| m.id),
            );
        }
        assert_eq!(reached.len(), book.items.len());
        Ok(())
    }

    #[test]
    fn graph_separates_directions_and_ignores_cycles_missing_and_remote_links() {
        let mut entry = Material::new(Kind::Knowledge, "Ferry".into(), "Crossing".into());
        let mut note = Material::new(Kind::Note, "Map".into(), "Path".into());
        let mut handout = Material::new(Kind::Handout, "Poster".into(), "Clue".into());
        let mut remote = note.clone();
        remote.author = Some(Uuid::new_v4());
        remote.links.push(entry.id);
        let (center, inbound, outbound) = (entry.id, handout.id, note.id);
        entry.links = vec![center, outbound, outbound, Uuid::new_v4()];
        note.links.push(center);
        handout.links.push(center);
        let items = [entry, note, handout, remote];
        let links = Links::new(&items);
        let (back, forward) = links.neighbors(center);
        assert_eq!(
            back.iter().map(|m| m.id).collect::<Vec<_>>(),
            [outbound, inbound]
        );
        assert_eq!(forward.len(), 1);
        assert_eq!(distinct_neighbors(&back, &forward).len(), 2);
        assert_eq!(forward[0].key(), (false, outbound));
        assert_eq!(links.linked_notes(), BTreeSet::from([inbound, outbound]));
    }

    #[test]
    fn graph_center_keeps_the_selected_card_in_the_viewport() {
        assert_eq!(graph_offset(0.5, px(300.), px(600.)), px(-150.));
        assert_eq!(graph_offset(0.02, px(300.), px(600.)), px(0.));
        assert_eq!(graph_offset(0.98, px(300.), px(600.)), px(-300.));
        assert_eq!(graph_offset(0.8, px(0.), px(600.)), px(0.));
    }

    #[test]
    fn graph_ring_cards_never_overlap_at_minimum_size() {
        for count in 0..=8 {
            let cards = graph_layout(count);
            for (i, a) in cards.iter().enumerate() {
                for b in &cards[i + 1..] {
                    assert!(
                        (a.x - b.x).abs() > (a.width + b.width) * 0.5
                            || (a.y - b.y).abs() * 460. > (a.height + b.height) * 0.5
                    );
                }
            }
        }
    }

    #[test]
    fn inspector_paginates_all_sources_without_masking_changed_citations() {
        let mut item = Material::new(Kind::Knowledge, "Charts".into(), "Clue".into());
        let session = Uuid::new_v4();
        let line = Uuid::new_v4();
        item.session = Some(session);
        item.line = Some(line);
        let mut add = |session, digest| {
            item.sources.push(Source {
                label: "Source".into(),
                target: SourceTarget::Passage {
                    session,
                    line,
                    digest,
                },
            })
        };
        add(session, None);
        add(session, Some("different".into()));
        add(Uuid::new_v4(), None);
        for i in 0..5 {
            item.sources.push(Source {
                label: i.to_string(),
                target: SourceTarget::Markdown,
            });
        }
        let evidence = inspector_evidence(&item);
        assert_eq!(evidence.len(), 7);
        assert_eq!(Slice::new(&evidence, 1, 6).items[0].label, "4");
        assert!(matches!(
            &evidence[0].target,
            SourceTarget::Passage {
                digest: Some(_),
                ..
            }
        ));
    }

    #[test]
    fn timeline_keeps_undated_last_in_both_directions() {
        let mut old = Material::new(Kind::Knowledge, "First".into(), "A".into());
        old.event_date = Some("1900-01-01".into());
        let mut new = Material::new(Kind::Knowledge, "Second".into(), "B".into());
        new.event_date = Some("1910-01-01".into());
        let mut missing = Material::new(Kind::Note, "Unknown".into(), "C".into());
        missing.created = None;
        let mut events = [&missing, &new, &old].map(|m| (Moment::new(m, None), m));
        order_events(&mut events, false);
        assert_eq!(events[0].1.id, old.id);
        assert_eq!(events[2].1.id, missing.id);
        order_events(&mut events, true);
        assert_eq!(events[0].1.id, new.id);
        assert_eq!(events[2].1.id, missing.id);
    }

    #[test]
    fn evidence_requires_an_exact_citation_and_never_relies_on_display_names() {
        let mut entry = Material::new(Kind::Knowledge, "Crossing".into(), "Clue".into());
        let id = entry.id;
        let session = Uuid::new_v4();
        entry.session = Some(session);
        entry.line = Some(Uuid::new_v4());
        let citation = |target| Source {
            label: "Dock".into(),
            target,
        };
        entry.sources = vec![
            citation(SourceTarget::Markdown),
            citation(SourceTarget::Foundry),
            citation(SourceTarget::Highlight { session, id }),
            citation(SourceTarget::Reference {
                document: id,
                section: 0,
                heading: "Dock".into(),
                digest: None,
            }),
        ];
        let mut line = Material::new(Kind::Note, "A".into(), "Clue".into());
        line.session = entry.session;
        line.line = entry.line;
        let mut highlight = Material::new(Kind::Note, "B".into(), "Clue".into());
        highlight.sources.push(Source {
            label: "Updated title".into(),
            target: SourceTarget::Highlight { session, id },
        });
        let mut reference = Material::new(Kind::Note, "C".into(), "Clue".into());
        reference.sources.push(entry.sources[3].clone());
        let mut unrelated = Material::new(Kind::Note, "D".into(), "Clue".into());
        unrelated.session = Some(Uuid::new_v4());
        unrelated.line = entry.line;
        unrelated.sources = vec![
            citation(SourceTarget::Markdown),
            citation(SourceTarget::Foundry),
            citation(SourceTarget::Reference {
                document: id,
                section: 1,
                heading: "Dock".into(),
                digest: None,
            }),
        ];
        let items = [entry, line, highlight, reference, unrelated];
        let links = Links::new(&items);
        assert_eq!(
            links
                .shared_evidence(&items[0])
                .iter()
                .map(|m| m.title.as_str())
                .collect::<Vec<_>>(),
            ["A", "B", "C"]
        );
    }

    #[test]
    fn event_date_precedes_evidence_and_creation_and_old_notes_can_be_undated() {
        let mut item = Material::new(Kind::Knowledge, "Departure".into(), "Sailing".into());
        item.event_date = Some("1910-07-02".into());
        item.created = Some(1_700_000_000);
        let source = 1000.;
        assert_eq!(
            Moment::new(&item, Some(source)).day,
            Date::new(1910, 7, 2).ok()
        );
        item.event_date = Some("Invalid".into());
        assert_eq!(
            Moment::new(&item, Some(source)).day,
            Some(store::day(source))
        );
        assert!(Moment::new(&item, None).day.is_some());
        item.created = None;
        assert!(Moment::new(&item, None).day.is_none());
    }
}
