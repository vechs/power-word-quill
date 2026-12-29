//! Single transfers use the private draft editor. Folder imports stage a
//! generation-checked batch. Files and Foundry keep their existing save and approval boundaries.
mod bundle;
mod plan;
mod providers;
mod revision;
mod vault;
use super::view::{row, stack};
use super::*;
use plan::Plan;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Endpoint {
    Journal,
    Notebook,
    Obsidian,
    Foundry,
    LegendKeeper,
    WorldAnvil,
}
use Endpoint::*;

impl Endpoint {
    const ALL: [Self; 6] = [
        Journal,
        Notebook,
        Obsidian,
        Foundry,
        LegendKeeper,
        WorldAnvil,
    ];

    fn label(self) -> &'static str {
        match self {
            Journal => "PWQ",
            Notebook => tr("Notebook"),
            Obsidian => "Obsidian",
            Foundry => tr("Foundry VTT"),
            LegendKeeper => "LegendKeeper",
            WorldAnvil => "World Anvil",
        }
    }

    fn location(self) -> &'static str {
        match self {
            Journal => tr("Campaign journal"),
            Notebook => tr("Notebook"),
            Obsidian | LegendKeeper => tr("Markdown (.md)"),
            WorldAnvil => tr("Article (.json)"),
            Foundry => tr("Journals"),
        }
    }

    fn supports(self, to: Self) -> bool {
        match self {
            Journal | Notebook => to != WorldAnvil,
            Obsidian | LegendKeeper | WorldAnvil => matches!(to, Journal | Notebook),
            // Foundry only imports GM-reviewed pages into Notebook.
            Foundry => to == Notebook,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Route {
    from: Endpoint,
    to: Endpoint,
}

impl Default for Route {
    fn default() -> Self {
        Self {
            from: Journal,
            to: Notebook,
        }
    }
}

#[derive(Default)]
pub(super) struct Transfer {
    route: Route,
    entry: Option<Key>,
    pub(super) imported: Option<Material>,
    pub(super) pending: Option<Uuid>,
    folder: Option<vault::Folder>,
    choosing: bool,
    reviewing: Option<(Key, u64)>,
    revision: Option<revision::Review>,
    bundle: Option<bundle::Batch>,
}

impl Transfer {
    pub(super) fn select(&mut self, key: Key) {
        *self = Self {
            entry: Some(key),
            ..Self::default()
        };
    }

    pub(super) fn select_note(&mut self, key: Key) {
        self.select(key);
        self.route = Route {
            from: Notebook,
            to: Journal,
        };
    }

    fn source(&mut self, from: Endpoint) {
        // Selecting the destination as source swaps the two. Otherwise keep
        // the chosen destination whenever the new source supports it.
        let preferred = if from == self.route.to {
            self.route.from
        } else {
            self.route.to
        };
        let to = [preferred, self.route.from, Journal, Notebook]
            .into_iter()
            .find(|&to| from.supports(to))
            .unwrap_or(Notebook);
        *self = Self {
            route: Route { from, to },
            ..Self::default()
        };
    }
}

impl Materials {
    fn transferable<'a>(&'a self, query: &str) -> impl Iterator<Item = &'a Material> {
        let route = self.transfer.route;
        self.all().filter(move |item| {
            (match route.from {
                Journal => item.kind == Kind::Knowledge,
                Notebook => item.kind != Kind::Knowledge,
                _ => false,
            }) && (item.author.is_none()
                || (!route.to.is_file()
                    && self.server().is_some_and(|server| server.may_edit(item))))
                && (item.matches(query)
                    || item
                        .sources
                        .iter()
                        .any(|source| source.label.to_lowercase().contains(query)))
        })
    }

    fn transfer_item(&self, query: &str) -> Option<&Material> {
        let state = &self.transfer;
        match state.route.from {
            Obsidian | LegendKeeper | WorldAnvil => state.imported.as_ref(),
            Foundry => None,
            _ => {
                let mut entries = self.transferable(query);
                let entry = match state.entry {
                    Some(key) => entries.find(|item| item.key() == key),
                    None => entries.next(),
                }?;
                // Even a hidden duplicate can make a later key-based copy
                // ambiguous. A server twin has a distinct key.
                (self
                    .all()
                    .filter(|m| m.key() == entry.key())
                    .take(2)
                    .count()
                    == 1)
                    .then_some(entry)
            }
        }
    }
}

fn transfer_button(
    id: &'static str,
    icon: &'static str,
    title: &'static str,
    primary: bool,
) -> Stateful<Div> {
    control(id)
        .flex()
        .items_center()
        .gap_2()
        .self_start()
        .flex_none()
        .min_h(px(36.))
        .px_3()
        .rounded(px(8.))
        .border_1()
        .border_color(color(if primary { ACCENT } else { BORDER }))
        .bg(color(if primary { ACCENT } else { SELECTED }))
        .text_color(color(if primary { BACKGROUND } else { TEXT }))
        .text_size(ui_px(14.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .child(glyph(icon, 16., if primary { BACKGROUND } else { TEXT }))
        .child(title)
}

fn transfer_heading(title: impl Into<SharedString>) -> Div {
    heading_style()
        .text_size(ui_px(24.))
        .line_height(ui_px(30.))
        .child(title.into())
}

fn transfer_panel() -> Div {
    stack()
        .flex_1()
        .gap(px(16.))
        .p(px(23.))
        .bg(color(PANEL))
        .rounded(px(12.))
        .border_1()
        .border_color(color(BORDER))
        .text_size(ui_px(14.))
        .line_height(ui_px(23.))
}

impl Desktop {
    fn transfer_picker(&self, source: bool, cx: &Context<Self>) -> Div {
        let state = &self.materials.transfer;
        let route = state.route;
        let (id, title, current) = if source {
            (
                "transfer-source",
                format!("01    {}", tr("Source").to_uppercase()),
                route.from,
            )
        } else {
            (
                "transfer-target",
                format!("02    {}", tr("Destination").to_uppercase()),
                route.to,
            )
        };

        let selector = control(id)
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .h(px(41.))
            .px_3()
            .rounded(px(8.))
            .border_1()
            .border_color(color(BORDER))
            .bg(color(SELECTED))
            .text_size(ui_px(14.))
            .child(current.label())
            .child(glyph("chevron-down.svg", 13., TEXT));
        stack()
            .gap(px(14.))
            .child(
                label(title)
                    .text_size(ui_px(11.))
                    .font_weight(gpui::FontWeight::BOLD),
            )
            .child(self.picker(Menu::KnowledgeProvider(source), selector, cx))
    }

    pub(in crate::ui) fn transfer_choices(&self, source: bool) -> Vec<pickers::Choice> {
        let route = self.materials.transfer.route;
        Endpoint::ALL
            .into_iter()
            .filter(|&p| source || route.from.supports(p))
            .map(|endpoint| {
                pickers::Choice::new(endpoint.label(), move |app, _, cx| {
                    let state = &mut app.materials.transfer;
                    state.reviewing = None;
                    state.revision = None;
                    state.choosing = false;
                    if source && endpoint != state.route.from {
                        state.source(endpoint);
                    } else if !source && state.route.from.supports(endpoint) {
                        state.pending = None;
                        state.route.to = endpoint;
                    }
                    cx.notify();
                })
                .current(endpoint == if source { route.from } else { route.to })
            })
            .collect()
    }

    fn transfer_source(&self, item: Option<&Material>, query: &str, cx: &Context<Self>) -> Div {
        let state = &self.materials.transfer;
        let from = state.route.from;
        let mut pane = transfer_panel().child(self.transfer_picker(true, cx));
        let crumb = item.map_or_else(
            || from.location().to_owned(),
            |item| format!("{} / {}", from.location(), collection_name(item)),
        );
        pane = pane.child(label(crumb));
        if from == Foundry {
            return pane
                .child(tr(
                    "As a GM, open a journal in Foundry and choose Copy to Notebook.",
                ))
                .child(self.transfer_world_button(cx));
        }
        if from == LegendKeeper {
            pane = pane.child(tr(
                "Choose a page exported as Markdown. Only local files are used.",
            ));
        } else if from == WorldAnvil {
            pane = pane.child(tr(
                "Choose article JSON files. Only the title and content are copied. No upload.",
            ));
        }
        if state.choosing {
            let authorised = self.visible_material_target().is_some();
            let list = div()
                .id("transfer-entries")
                .overflow_y_scroll()
                .max_h(px(350.))
                .children(
                    self.materials
                        .transferable(query)
                        .filter(|item| item.author.is_none() || authorised)
                        .enumerate()
                        .map(|(i, entry)| {
                            let key = entry.key();
                            menu_item(
                                ("transfer-entry", i),
                                format!("{}  ·  {}", collection_name(entry), entry.title),
                            )
                            .py_2()
                            .truncate()
                            .when(item.is_some_and(|v| v.key() == key), |b| {
                                b.text_color(color(ACCENT))
                            })
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    let state = &mut app.materials.transfer;
                                    state.entry = Some(key);
                                    state.choosing = false;
                                    cx.notify();
                                },
                            ))
                        }),
                );
            pane = pane.child(list);
        } else if let Some(item) = item {
            pane = pane.child(
                self.knowledge_card(item, 0, cx)
                    .rounded(px(11.))
                    .p(px(18.))
                    .bg(color(BACKGROUND)),
            );
        } else if !from.is_file() {
            pane = pane.child(label(tr("No matching materials.")));
        }
        let caption = if state.choosing {
            tr("Cancel")
        } else if from.is_file() && item.is_none() {
            from.file_prompt()
        } else {
            tr("Choose another entry")
        };
        pane.when(
            item.is_some()
                || from.is_file()
                || state.choosing
                || state.entry.is_some()
                || self
                    .materials
                    .transferable(query)
                    .any(|entry| entry.author.is_none()),
            |p| {
                p.child(
                    transfer_button("choose-transfer-entry", "folder.svg", caption, false)
                        .mt(px(6.))
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let state = &mut app.materials.transfer;
                            state.reviewing = None;
                            if from.is_file() {
                                let token = Uuid::new_v4();
                                state.imported = None;
                                state.pending = Some(token);
                                app.pick_document(Kind::Knowledge, Some((token, from)), cx);
                            } else {
                                state.choosing = !state.choosing;
                            }
                            cx.notify();
                        })),
                )
            },
        )
        .when(from.is_file(), |p| {
            p.child(
                transfer_button(
                    "choose-vault-folder",
                    "folder.svg",
                    tr("Choose folder"),
                    false,
                )
                .on_click(cx.listener(|app, _, _, cx| app.pick_vault(cx))),
            )
        })
        .child(div().mt_3().mb_2().text_color(color(MUTED)).child(tr(
            "This is a snapshot. Changes here leave the original untouched.",
        )))
    }

    fn transfer_world_button(&self, cx: &Context<Self>) -> AnyElement {
        if self.world_available() {
            transfer_button("transfer-world", "anvil.svg", tr("Open Foundry"), false)
                .on_click(cx.listener(|app, _, _, cx| app.open_world(cx)))
                .into_any_element()
        } else {
            label(tr("Register FoundryVTT in Campaign Settings.")).into_any_element()
        }
    }

    fn transfer_destination(&self, item: Option<&Material>, cx: &Context<Self>) -> Div {
        let route = self.materials.transfer.route;
        let to = route.to;
        let generation = self.materials.book.generation();
        if let Some(item) = item
            && matches!(to, Obsidian | LegendKeeper)
            && self.materials.transfer.reviewing == Some((item.key(), generation))
        {
            let key = item.key();
            return transfer_panel()
                .child(transfer_heading(tr("Review copy")))
                .child(label(format!("{} → {}", route.from.label(), to.label())))
                .child(
                    div()
                        .id("transfer-markdown-preview")
                        .overflow_y_scroll()
                        .max_h(px(350.))
                        .p_4()
                        .bg(color(BACKGROUND))
                        .rounded_lg()
                        .child(sources::markdown(item)),
                )
                .child(tr(
                    "Choose a new .md file. Existing files are never overwritten.",
                ))
                .child(
                    row()
                        .child(
                            button("transfer-cancel", tr("Cancel")).on_click(cx.listener(
                                |app, _, _, cx| {
                                    app.materials.transfer.reviewing = None;
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            transfer_button(
                                "transfer-save-file",
                                "export.svg",
                                tr("Export to Markdown"),
                                true,
                            )
                            .on_click(cx.listener(
                                move |app, _, _, cx| {
                                    if app.materials.transfer.reviewing == Some((key, generation))
                                        && app.materials.book.generation() == generation
                                        && app.materials.transfer.route == route
                                    {
                                        app.export_text_file(key, to == Obsidian, cx);
                                    }
                                },
                            )),
                        ),
                );
        }
        let mut pane = transfer_panel().child(self.transfer_picker(false, cx));
        let plan = item.map(|item| Plan::new(item, route, &self.materials.book));
        let category = plan.as_ref().map(|plan| {
            collection(
                CATEGORIES
                    .iter()
                    .position(|&c| plan.category() == c)
                    .unwrap_or(3),
            )
        });
        let crumb = match category {
            Some((name, _, _)) if to == Journal => format!("{} / {}", to.location(), name),
            _ => to.location().to_owned(),
        };
        pane = pane.child(label(crumb));
        if matches!(to, Obsidian | LegendKeeper) {
            pane = pane.child(
                transfer_button(
                    "transfer-bundle",
                    "export.svg",
                    tr("Review multiple entries"),
                    false,
                )
                .on_click(cx.listener(move |app, _, _, cx| app.open_markdown_batch(route, cx))),
            );
        }
        if let Some((item, (category_name, category_icon, category_tint))) = item.zip(category) {
            let tint = if to == Journal {
                rgb(category_tint)
            } else {
                color(ACCENT)
            };
            let (name, icon) = match to {
                Journal => (category_name, category_icon),
                Notebook => (tr("Note"), "note.svg"),
                Obsidian | LegendKeeper => (tr("Markdown"), "book.svg"),
                WorldAnvil => return pane,
                Foundry => (tr("Foundry VTT"), "anvil.svg"),
            };
            let review = if to == Foundry {
                tr("Publish to Foundry")
            } else {
                tr("New copy")
            };
            pane = pane.child(
                stack()
                    .p(px(18.))
                    .gap(px(16.))
                    .pb(px(25.))
                    .rounded(px(11.))
                    .bg(color(BACKGROUND))
                    .border_1()
                    .border_color(color(BORDER))
                    .child(
                        row()
                            .text_color(tint)
                            .child(glyph(icon, 16., ACCENT).text_color(tint))
                            .child(name)
                            .child(div().flex_1())
                            .child(
                                label(review)
                                    .bg(color(SELECTED))
                                    .text_color(color(TEXT))
                                    .px_3()
                                    .py_1()
                                    .border_1()
                                    .border_color(color(BORDER))
                                    .rounded_full(),
                            ),
                    )
                    .child(transfer_heading(item.title.clone()).line_clamp(2))
                    .child(
                        div()
                            .text_color(color(MUTED))
                            .line_clamp(4)
                            .child(item.transfer_body().chars().take(600).collect::<String>()),
                    ),
            );
        }
        let Some((item, plan)) = item.zip(plan) else {
            return pane;
        };
        let links = plan.link_titles(&self.materials.book);
        let summary = plan.summary();
        let disclosure = match to {
            Foundry => tr(
                "Only the title and text are sent. Review and approve in the paired GM’s Foundry window. The Notebook audience stays unchanged.",
            ),
            Obsidian => tr("Choose a new .md file. Existing files are never overwritten."),
            LegendKeeper => {
                tr("Save a new Markdown file, then import it in LegendKeeper. No upload.")
            }
            _ => tr("Private draft"),
        };
        pane = pane.child(
            stack()
                .gap(px(10.))
                .mt_1()
                .pt(px(18.))
                .border_t_1()
                .border_color(color(BORDER))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(tr("Included in this copy")),
                )
                .child(tr(
                    "Title and body. Access, private details, comments and approvals stay behind.",
                ))
                .when(item.transfer_body() != item.text, |d| {
                    d.child(tr("Image markers become placeholders. Image descriptions stay with the original."))
                })
                .when(!summary.is_empty(), |d| {
                    d.child(label(tr("Included / available"))).child(summary)
                })
                .when(!links.is_empty(), |d| {
                    d.child(label(tr("Links"))).child(div().id("transfer-links").max_h(px(108.)).overflow_y_scroll()
                        .children(links.into_iter().map(|title| div().truncate().child(title.to_owned()))))
                })
                .child(
                    row()
                        .flex_nowrap()
                        .child(glyph("lock.svg", 16., TEXT))
                        .child(disclosure),
                ),
        );
        if to == Foundry && !self.can_publish_foundry() {
            return pane.child(self.transfer_world_button(cx));
        }
        let key = item.key();
        let version = item.version;
        let campaign = self.active;
        let author = item.author;
        let source = author.and_then(|_| self.visible_material_target());
        let current = move |app: &Self, value: &Material| {
            route == app.materials.transfer.route
                && generation == app.materials.book.generation()
                && app.active == campaign
                && app.materials.campaign == campaign
                && value.key() == key
                && value.author == author
                && value.version == version
                && (author.is_none()
                    || source
                        .as_ref()
                        .zip(app.visible_material_target())
                        .is_some_and(|((target, user), (current, id))| {
                            *user == id && target.same(&current)
                        }))
        };
        if let Some(previous) = plan.previous {
            let id = previous.id;
            if plan.changed() {
                let current = current.clone();
                pane = pane.child(
                    transfer_button(
                        "transfer-update",
                        "chevron-right.svg",
                        tr("Review update"),
                        false,
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        if app
                            .materials
                            .transfer_item(&app.campaign_query(cx))
                            .is_some_and(|source| current(app, source))
                        {
                            app.review_transfer_update(key, id, [false; 2], cx);
                        }
                    })),
                );
            } else {
                pane = pane.child(tr("Already copied with the same title and body."));
            }
        } else if plan.ambiguous || plan.same_title {
            pane = pane.child(tr("Possible duplicates. Only a new copy is available."));
        }
        pane.child(
            transfer_button(
                "transfer-review",
                "chevron-right.svg",
                tr("Review copy"),
                true,
            )
            .mt_1()
            .on_click(cx.listener(move |app, _, _, cx| {
                let Some(source) = app
                    .materials
                    .transfer_item(&app.campaign_query(cx))
                    .filter(|v| current(app, v))
                else {
                    return;
                };
                match to {
                    Journal | Notebook => {
                        if let Some(copy) = Plan::new(source, route, &app.materials.book).copy() {
                            app.new_material(copy, cx);
                        }
                    }
                    WorldAnvil => {}
                    Obsidian | LegendKeeper => {
                        app.materials.transfer.reviewing = Some((key, generation));
                        cx.notify();
                    }
                    Foundry => app.review_material_in_foundry(source.key(), source.version, cx),
                }
            })),
        )
    }

    pub(super) fn knowledge_transfer(&self, cx: &Context<Self>) -> AnyElement {
        let query = self.campaign_query(cx);
        let state = &self.materials.transfer;
        if let Some(batch) = &state.bundle {
            return self.markdown_batch(batch, &query, cx);
        }
        let item = self
            .materials
            .transfer_item(&query)
            .filter(|item| item.author.is_none() || self.visible_material_target().is_some());
        if let Some(review) = &state.revision {
            return self.transfer_comparison(review, &query, cx);
        }
        if let Some(folder) = &state.folder {
            return self.vault_review(folder, &query, cx);
        }
        let swap = control("transfer-swap")
            .aria_label(tr("Swap source and destination"))
            .self_center()
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .w(px(45.))
            .h(px(37.))
            .rounded(px(8.))
            .bg(color(SELECTED))
            .border_1()
            .border_color(color(BORDER))
            .child(glyph("swap.svg", 15., TEXT))
            .on_click(cx.listener(|app, _, _, cx| {
                let state = &mut app.materials.transfer;
                state.source(state.route.to);
                cx.notify();
            }));
        div()
            .id("knowledge-transfer")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .items_center()
            .px_5()
            .py(px(24.))
            .child(
                stack()
                    .flex_none()
                    .w_full()
                    .max_w(px(1120.))
                    .gap(px(22.))
                    .child(self.world_templates(&query, item, cx))
                    .child(
                        row()
                            .justify_between()
                            .child(transfer_heading(tr("Copy between libraries")))
                            .when(
                                state.route.to != Foundry && state.route.from != Foundry,
                                |d| {
                                    d.child(label(if item.is_some_and(|m| m.author.is_some()) {
                                        tr("Server copy")
                                    } else {
                                        tr("Private on this device")
                                    }))
                                },
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_stretch()
                            .gap(px(11.))
                            .child(self.transfer_source(item, &query, cx))
                            .when(
                                state.route.to != state.route.from
                                    && state.route.to.supports(state.route.from),
                                |d| d.child(swap),
                            )
                            .child(self.transfer_destination(item, cx)),
                    ),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_transfer_is_a_new_unverified_text_snapshot() {
        let mut letter = Material::new(Kind::Handout, "Beacon".into(), "At dusk".into());
        letter.author = Some(Uuid::new_v4());
        letter.status = Status::Confirmed;
        letter.visibility = Audience::Selected;
        letter.recipients.push(Uuid::new_v4());
        letter.links.push(Uuid::new_v4());
        letter.session = Some(Uuid::new_v4());
        letter.line = Some(Uuid::new_v4());
        letter.event_date = Some("2027-01-08".into());
        letter.has_image = true;
        letter.sources.push(Source {
            label: "Secret".into(),
            target: SourceTarget::Markdown,
        });
        let copy = Plan::new(
            &letter,
            Route {
                from: Notebook,
                to: Journal,
            },
            &Book::default(),
        )
        .copy()
        .expect("private destination");
        assert!(copy.valid() && copy.status == Status::Unverified);
        assert_ne!(copy.id, letter.id);
        assert_eq!(copy.title, letter.title);
        assert_eq!(copy.text, letter.text);
        assert!(copy.author.is_none() && copy.visibility == Audience::Private);
        assert!(copy.recipients.is_empty() && copy.links.is_empty() && copy.sources.is_empty());
        assert!(copy.session.is_none() && copy.line.is_none() && copy.event_date.is_none());
        assert!(!copy.has_image);
    }

    #[test]
    fn importing_markdown_keeps_the_selected_destination() {
        let mut state = Transfer::default();
        state.source(Obsidian);
        assert!(state.route.to == Notebook);
        state.source(Notebook);
        assert!(state.route.to == Obsidian);
    }

    #[test]
    fn a_filtered_duplicate_source_cannot_redirect_an_export() {
        let mut m = Materials::default();
        let source = Material::new(Kind::Knowledge, "Pier".into(), "West".into());
        let mut other = source.clone();
        other.title = "Ferry".into();
        m.transfer.select(source.key());
        m.transfer.route.to = Obsidian;
        m.book.items.extend([source, other]);
        assert!(m.transfer_item("pier").is_none());
        m.book.items[1].author = Some(Uuid::new_v4());
        assert!(m.transfer_item("pier").is_some());
    }

    #[test]
    fn choosing_a_new_source_invalidates_old_pickers_and_never_substitutes_another_entry() {
        let mut materials = Materials::default();
        let note = Material::new(Kind::Note, "Ferry".into(), "Tide".into());
        let key = note.key();
        materials.book.items.push(note);
        materials.transfer.select_note(key);
        assert!(materials.transfer_item("tide").is_some());
        assert!(materials.transfer_item("unrelated").is_none());
        materials.transfer.source(Obsidian);
        materials.transfer.pending = Some(Uuid::new_v4());
        materials.transfer.source(Foundry);
        assert!(materials.transfer.pending.is_none());
        assert!(materials.transfer.route.to == Notebook);
        assert!(materials.transfer_item("").is_none());
        materials.transfer.source(Notebook);
        assert!(materials.transfer.route.to == Foundry);
    }
}
