use super::*;

const PER_PAGE: usize = MAX_SELECTION;

impl Decision {
    fn label(self) -> &'static str {
        match self {
            Self::Skip => tr("Skip"),
            Self::Copy => tr("New copy"),
            Self::Update(_, _) => tr("Review update"),
            Self::Link(_) => tr("Link existing"),
        }
    }
}

impl Preview {
    fn label(self) -> &'static str {
        match self {
            Self::New => tr("New"),
            Self::Current => tr("Current"),
            Self::Conflict => tr("Conflict"),
            Self::Changes(_) => tr("Changes"),
        }
    }

    fn summary(batch: &[Page]) -> String {
        let mut groups = BTreeMap::new();
        for page in batch {
            *groups.entry(page.preview.label()).or_insert(0) += 1;
        }
        let counts = groups
            .into_iter()
            .map(|(label, count)| format!("{label} {count}"))
            .collect::<Vec<_>>();
        format!("{}  ·  {}", tr("Preview"), counts.join("  ·  "))
    }
}

impl Desktop {
    pub(in super::super) fn vault_review(
        &self,
        folder: &Folder,
        query: &str,
        cx: &Context<Self>,
    ) -> AnyElement {
        let state = &self.materials.transfer;
        let heading = row()
            .child(transfer_heading(format!(
                "{} → {}",
                state.route.from.label(),
                state.route.to.location()
            )))
            .child(label(tr("Private on this device")))
            .child(div().flex_1())
            .when(state.pending.is_some(), |d| d.child(tr("Loading…")))
            .when(!folder.pages.is_empty(), |d| {
                d.child(
                    button("vault-back", tr("Back")).on_click(cx.listener(|app, _, _, cx| {
                        let state = &mut app.materials.transfer;
                        state.pending = None;
                        if let Some(folder) = &mut state.folder {
                            folder.pages.clear();
                        }
                        cx.notify();
                    })),
                )
            })
            .child(
                button("vault-cancel", tr("Cancel")).on_click(cx.listener(|app, _, _, cx| {
                    let state = &mut app.materials.transfer;
                    state.folder = None;
                    state.pending = None;
                    cx.notify();
                })),
            );
        let content = if folder.pages.is_empty() {
            self.vault_selection(folder, query, cx)
        } else {
            self.vault_pages(folder, cx)
        };
        div()
            .id("vault-import")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .child(
                stack()
                    .w_full()
                    .max_w(px(1120.))
                    .mx_auto()
                    .child(heading)
                    .child(content),
            )
            .into_any_element()
    }

    fn vault_selection(&self, folder: &Folder, query: &str, cx: &Context<Self>) -> Div {
        let matches: Vec<_> = folder
            .index
            .notes
            .iter()
            .enumerate()
            .filter(|(i, _)| !folder.saved_only || folder.mapped.contains(i))
            .filter(|(_, name)| query.is_empty() || name.to_lowercase().contains(query))
            .collect();
        let pages = matches.len().div_ceil(PER_PAGE).max(1);
        let page = folder.page.min(pages - 1);
        let mut controls = row().child(label(format!(
            "{}  ·  {}/{}",
            folder.index.source.location(),
            folder.selected.len(),
            MAX_SELECTION
        )));
        for (id, title, next) in [
            ("vault-prev", tr("Previous"), page.checked_sub(1)),
            (
                "vault-next",
                tr("Next"),
                (page + 1 < pages).then_some(page + 1),
            ),
        ] {
            if let Some(next) = next {
                controls = controls.child(button(id, title).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(folder) = &mut app.materials.transfer.folder {
                            folder.page = next;
                        }
                        cx.notify();
                    },
                )));
            }
        }
        controls = controls.child(label(format!("{} / {pages}", page + 1)));
        if folder.saved_only
            && !matches.is_empty()
            && folder.selected.is_empty()
            && self.materials.transfer.pending.is_none()
        {
            let visible: BTreeSet<_> = matches
                .iter()
                .skip(page * PER_PAGE)
                .take(PER_PAGE)
                .map(|(i, _)| *i)
                .collect();
            controls = controls.child(
                button("vault-select-page", tr("Select this page")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        let state = &mut app.materials.transfer;
                        if state.pending.is_none()
                            && let Some(folder) = &mut state.folder
                            && folder.saved_only
                            && folder.selected.is_empty()
                            && visible.is_subset(&folder.mapped)
                        {
                            folder.selected.clone_from(&visible);
                            cx.notify();
                        }
                    },
                )),
            );
        }
        if !folder.selected.is_empty() && self.materials.transfer.pending.is_none() {
            controls = controls.child(
                transfer_button("vault-review", "chevron-right.svg", tr("Review"), true).on_click(
                    cx.listener(|app, _, _, cx| {
                        app.load_selection(cx);
                        cx.notify();
                    }),
                ),
            );
        }
        let list = div()
            .id(("folder-page", page))
            .max_h(px(420.))
            .overflow_y_scroll()
            .when(matches.is_empty(), |d| {
                d.child(label(tr("No matching materials.")))
            })
            .children(
                matches
                    .into_iter()
                    .skip(page * PER_PAGE)
                    .take(PER_PAGE)
                    .map(|(i, name)| {
                        let selected = folder.selected.contains(&i);
                        menu_item(
                            ("vault-file", i),
                            format!("{}  {name}", if selected { "☑" } else { "☐" }),
                        )
                        .when(selected, |d| {
                            d.text_color(color(ACCENT)).bg(color(SELECTED))
                        })
                        .on_click(cx.listener(move |app, _, _, cx| {
                            let state = &mut app.materials.transfer;
                            state.pending = None;
                            if let Some(folder) = &mut state.folder {
                                if !folder.selected.remove(&i)
                                    && folder.selected.len() < MAX_SELECTION
                                {
                                    folder.selected.insert(i);
                                }
                                if folder.invalid == Some(i) {
                                    folder.invalid = None;
                                }
                            }
                            cx.notify();
                        }))
                    }),
            );
        transfer_panel()
            .child(tr(
                "Search by filename. Choose up to 24 files to review. The folder stays untouched.",
            ))
            .when_some(folder.invalid, |panel, index| {
                panel.child(
                    row()
                        .child(folder.index.notes[index].clone())
                        .child(folder.index.source.file_error())
                        .child(button("vault-deselect-invalid", tr("Deselect")).on_click(
                            cx.listener(move |app, _, _, cx| {
                                let state = &mut app.materials.transfer;
                                if let Some(folder) = &mut state.folder
                                    && folder.invalid == Some(index)
                                {
                                    state.pending = None;
                                    folder.selected.remove(&index);
                                    folder.invalid = None;
                                }
                                cx.notify();
                            }),
                        )),
                )
            })
            .when(!folder.mapped.is_empty(), |panel| {
                let mut filters = row();
                for (saved, text) in [(false, tr("All")), (true, tr("Saved copies"))] {
                    let n = if saved {
                        folder.mapped.len()
                    } else {
                        folder.index.notes.len()
                    };
                    filters = filters.child(
                        choice(
                            ("vault-filter", usize::from(saved)),
                            format!("{text} · {n}"),
                            folder.saved_only == saved,
                        )
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(folder) = &mut app.materials.transfer.folder {
                                folder.saved_only = saved;
                                folder.page = 0;
                                cx.notify();
                            }
                        })),
                    );
                }
                panel.child(filters)
            })
            .child(controls)
            .child(list)
    }

    fn vault_pages(&self, folder: &Folder, cx: &Context<Self>) -> Div {
        let state = &self.materials.transfer;
        if folder.generation != self.materials.book.generation() {
            return transfer_panel().child(tr(
                "Could not save these changes. Check the notebook and review the selection again.",
            ));
        }
        let page = &folder.pages[folder.current];
        let plan = Plan::new(&page.item, state.route, &self.materials.book);
        let entries = div()
            .id("vault-page-list")
            .max_h(px(220.))
            .overflow_y_scroll()
            .children(folder.pages.iter().enumerate().map(|(i, p)| {
                let mut title = format!("{}  ·  {}", p.action.label(), folder.index.notes[p.index]);
                let preview = p.preview;
                let fields = match (p.action, preview) {
                    (Decision::Update(_, take), _) => Some(take),
                    (Decision::Skip, status) => {
                        title.push_str("  ·  ");
                        title.push_str(status.label());
                        if let Preview::Changes(fields) = status {
                            Some(fields)
                        } else {
                            None
                        }
                    }
                    _ => None,
                };
                if let Some(take) = fields {
                    for (selected, field) in take.into_iter().zip([tr("Title"), tr("Text")]) {
                        if selected {
                            title.push_str(" · ");
                            title.push_str(field);
                        }
                    }
                }
                if p.action == Decision::Copy {
                    let mut destinations: Vec<_> = folder
                        .pages
                        .iter()
                        .filter(|other| p.links.contains(&other.index) && other.target().is_some())
                        .map(|other| folder.index.notes[other.index].as_str())
                        .collect();
                    if let Some((image, _)) = &p.cover
                        && let Some(name) = folder.index.image_name(*image)
                    {
                        destinations.push(name);
                    }
                    if !destinations.is_empty() {
                        title.push_str("  →  ");
                        title.push_str(&destinations.join(", "));
                    }
                }
                menu_item(("vault-note", i), title)
                    .when(i == folder.current, |d| {
                        d.bg(color(SELECTED)).text_color(color(ACCENT))
                    })
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let state = &mut app.materials.transfer;
                        state.pending = None;
                        if let Some(folder) = &mut state.folder
                            && i < folder.pages.len()
                        {
                            folder.current = i;
                        }
                        cx.notify();
                    }))
            }));
        let mut choices = vec![Decision::Skip, Decision::Copy];
        let mut current = transfer_panel()
            .child(label(folder.index.notes[page.index].clone()))
            .child(transfer_heading(page.item.title.clone()))
            .child(
                div()
                    .id(("vault-body", page.index))
                    .max_h(px(280.))
                    .overflow_y_scroll()
                    .child(page.item.transfer_body().into_owned()),
            );
        if let Some(previous) = plan.previous {
            if state.route.from == Obsidian {
                choices.push(Decision::Link(previous.id));
                current = current.child(tr(
                    "Link existing lets new notes point to the saved copy without changing it.",
                ));
            }
            if page.preview == Preview::Conflict {
                current =
                    current.child(tr("Finish the current notebook or knowledge draft first."));
            } else if plan.changed() {
                let take = match page.action {
                    Decision::Update(id, take) if id == previous.id => take,
                    _ => [false; 2],
                };
                choices.push(Decision::Update(previous.id, take));
            } else {
                current = current.child(tr("Already copied with the same title and body."));
            }
        } else if page.preview == Preview::Conflict {
            current = current.child(tr("Possible duplicates. Only a new copy is available."));
        }
        current = current.child(row().children(choices.into_iter().enumerate().map(
            |(i, decision)| {
                let id = page.item.id;
                choice(
                    ("vault-choice", i),
                    decision.label(),
                    page.action == decision,
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    if let Decision::Update(target, take) = decision {
                        app.review_transfer_update((false, id), target, take, cx);
                        return;
                    }
                    let state = &mut app.materials.transfer;
                    state.pending = None;
                    if let Some(folder) = &mut state.folder
                        && let Some(page) = folder
                            .pages
                            .get_mut(folder.current)
                            .filter(|p| p.item.id == id)
                    {
                        page.action = decision;
                        if decision != Decision::Copy {
                            page.cover = None;
                        }
                    }
                    cx.notify();
                }))
            },
        )));
        if page.action == Decision::Copy && page.mentions > 0 {
            let links = folder.links(page);
            let names: Vec<_> = folder
                .pages
                .iter()
                .filter(|p| p.target().is_some_and(|id| links.contains(&id)))
                .map(|p| folder.index.notes[p.index].as_str())
                .collect();
            current = current
                .child(label(format!(
                    "{}  {}/{}",
                    tr("Mapped links and embeds"),
                    links.len() + usize::from(page.cover.is_some()),
                    page.mentions
                )))
                .child(names.join("  ·  "));
            if !page.images.is_empty() {
                current =
                    current
                        .child(tr("Choose one optional PNG cover."))
                        .child(row().children(page.images.iter().filter_map(|&image| {
                            let name = folder.index.image_name(image)?.to_owned();
                            let active = page.cover.as_ref().is_some_and(|(i, _)| *i == image);
                            Some(choice(("vault-cover", image), name, active).on_click(
                                cx.listener(move |app, _, _, cx| {
                                    if active {
                                        let state = &mut app.materials.transfer;
                                        state.pending = None;
                                        if let Some(folder) = &mut state.folder {
                                            folder.pages[folder.current].cover = None;
                                        }
                                    } else {
                                        app.load_cover(image, cx);
                                    }
                                    cx.notify();
                                }),
                            ))
                        })));
                if let Some((_, image)) = &page.cover {
                    current = current.child(
                        gpui::img(Arc::clone(image))
                            .object_fit(gpui::ObjectFit::Contain)
                            .h(px(150.))
                            .w_full(),
                    );
                }
            }
        }
        let count = folder.pages.iter().filter(|p| p.action.writes()).count();
        let save = row()
            .child(label(format!(
                "{}  {count} / {}",
                tr("Changes"),
                folder.pages.len()
            )))
            .when(count > 0 && state.pending.is_none(), |d| {
                d.child(
                    transfer_button("vault-save", "chevron-right.svg", tr("Save changes"), true)
                        .on_click(cx.listener(|app, _, _, cx| app.save_selection(cx))),
                )
            });
        stack()
            .child(if state.route.from == Obsidian {
                tr("Review each note. New copies are unverified. Skipped notes are never linked.")
            } else {
                tr("Review each file. Only the title and body are imported. New copies are unverified.")
            })
            .child(label(Preview::summary(&folder.pages)))
            .child(entries)
            .child(current)
            .child(save)
    }
}
