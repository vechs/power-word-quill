//! Comparison is private and read-only. Re-import uses a new GM-authorised read.
use super::*;

impl Desktop {
    // Both the normal import menu and a local comparison require the same
    // exact, fresh read. No private identifiers enter the relay request.
    pub(super) fn foundry_copy_button(
        &self,
        page: &Page,
        review: Option<(Uuid, u64)>,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        if !self.can_import_foundry() {
            return None;
        }
        let catalog = self.world.catalog.as_ref()?;
        let file = self.world.links.as_ref()?;
        let (key, caption, intent) = if let Some(target) = file.item_target(page, catalog) {
            (
                "world-record-item",
                tr("Record item"),
                Intent::ObserveItem(Rc::new(target)),
            )
        } else {
            let target = file.journal_target(page, catalog)?;
            (
                "world-save-note",
                tr("Copy to Notebook"),
                Intent::Copy(Rc::new(target)),
            )
        };
        let uuid = page.doc.uuid.clone();
        Some(
            action_button(key, "import.svg", caption).on_click(cx.listener(
                move |app, _, _, cx| {
                    let Some(page) = &app.world.page else { return };
                    if !app.can_import_foundry() || page.doc.uuid != uuid {
                        return;
                    }
                    if let Some((id, generation)) = review {
                        if app.answer_book_generation() != Some(generation)
                            || app.foundry_copy_source(id) != Some(&uuid)
                            || !page
                                .private_copies
                                .as_ref()
                                .and_then(|c| c.review.as_ref())
                                .is_some_and(|r| r.material == id)
                        {
                            return;
                        }
                    } else if !app.world.importing {
                        return;
                    }
                    let next = match &intent {
                        Intent::ObserveItem(target) => Intent::ObserveItem(Rc::clone(target)),
                        Intent::Copy(target) => Intent::Copy(Rc::clone(target)),
                        _ => return,
                    };
                    app.world.read(&uuid, next);
                    cx.notify();
                },
            )),
        )
    }

    pub(super) fn private_copies(&self, page: &Page, cx: &Context<Self>) -> Div {
        let uuid = page.doc.uuid.clone();
        let mut header = row().mt_2().child(
            button("private-copies", tr("Private copies"))
                .aria_expanded(page.private_copies.is_some())
                .on_click(cx.listener(move |app, _, _, cx| {
                    if !app.can_import_foundry()
                        || app.world.pending.is_some()
                        || !app.world.page.as_ref().is_some_and(|p| p.doc.uuid == uuid)
                    {
                        return;
                    }
                    let copies = if app
                        .world
                        .page
                        .as_ref()
                        .is_some_and(|p| p.private_copies.is_some())
                    {
                        None
                    } else if let Some(file) = &app.world.links {
                        let ids = file
                            .links
                            .copied
                            .iter()
                            .filter_map(|(id, source)| (source == &uuid).then_some(*id))
                            .collect();
                        app.load_foundry_copies(&ids, cx)
                    } else {
                        None
                    };
                    if let Some(page) = &mut app.world.page {
                        page.private_copies = copies;
                        page.reader.scroll.splice(0..1, 1);
                    }
                    cx.notify();
                })),
        );
        let Some(copies) = &page.private_copies else {
            return header;
        };
        if copies.rows.is_empty() {
            return header.child(label(tr("No saved private copies.")));
        }
        const LIMIT: usize = 6;
        let start = copies.offset;
        let end = copies.rows.len().min(start + LIMIT);
        header = header.child(label(format!(
            "{}–{} / {}",
            start + 1,
            end,
            copies.rows.len()
        )));
        for (visible, offset, icon, label) in [
            (
                start > 0,
                start.saturating_sub(LIMIT),
                "previous.svg",
                tr("Previous"),
            ),
            (end < copies.rows.len(), end, "next.svg", tr("Next")),
        ] {
            if visible {
                let uuid = page.doc.uuid.clone();
                header = header.child(tool_button(("world-copies", offset), icon, label).on_click(
                    cx.listener(move |app, _, _, cx| {
                        if let Some(page) = &mut app.world.page
                            && page.doc.uuid == uuid
                            && let Some(copies) = &mut page.private_copies
                            && offset < copies.rows.len()
                        {
                            copies.offset = offset;
                            copies.review = None;
                            page.reader.scroll.splice(0..1, 1);
                            cx.notify();
                        }
                    }),
                ));
            }
        }
        let generation = copies.generation;
        if self.answer_book_generation() != Some(generation) {
            return header.child(label(tr("Source unavailable")));
        }
        let mut body = div().child(header);
        for (id, name) in &copies.rows[start..end] {
            let id = *id;
            let uuid = page.doc.uuid.clone();
            let changed = self.foundry_copy_changed(id);
            let open = button(SharedString::from(format!("world-copy-{id}")), name.clone())
                .min_w_0()
                .flex_1()
                .truncate()
                .on_click(cx.listener(move |app, _, _, cx| {
                    if app.can_import_foundry()
                        && app.world.page.as_ref().is_some_and(|p| p.doc.uuid == uuid)
                        && app.foundry_copy_source(id) == Some(uuid.as_str())
                    {
                        app.visit_foundry_copy(id, generation, cx);
                    }
                }));
            let mut line = row().mt_1().child(open).when(changed, |d| {
                d.child(label(tr("Changes")).text_color(color(ACCENT)))
            });
            let selected = copies
                .review
                .as_ref()
                .filter(|review| review.material == id);
            if matches!(page.doc.tab(), Kind::Journal | Kind::Item) {
                line = line.child(
                    button(
                        SharedString::from(format!("world-compare-{id}")),
                        if selected.is_some() {
                            tr("Hide")
                        } else {
                            tr("Compare")
                        },
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        app.toggle_foundry_comparison(id, generation, cx)
                    })),
                );
            }
            body = body.child(line);
            if let Some(review) = selected {
                let panel = |name: &'static str, text: gpui::StyledText| {
                    card()
                        .p_3()
                        .flex_1()
                        .min_w(px(220.))
                        .child(label(name).text_color(color(ACCENT)))
                        .child(div().mt_2().whitespace_normal().child(text))
                };
                body = body.child(
                    row()
                        .mt_2()
                        .child(panel(tr("Private on this device"), review.diff.text(None)))
                        .child(panel(
                            tr("Foundry VTT"),
                            review.diff.text(Some(&review.latest)),
                        )),
                );
                if !self.world.importing
                    && let Some(copy) = self.foundry_copy_button(page, Some((id, generation)), cx)
                {
                    body = body.child(copy.mt_2());
                }
            }
        }
        body
    }

    fn toggle_foundry_comparison(&mut self, id: Uuid, generation: u64, cx: &mut Context<Self>) {
        if !self.can_import_foundry() || self.answer_book_generation() != Some(generation) {
            return;
        }
        let (Some(page), Some(file), Some(catalog)) =
            (&self.world.page, &self.world.links, &self.world.catalog)
        else {
            return;
        };
        let Some(copies) = page.private_copies.as_ref() else {
            return;
        };
        if copies.generation != generation
            || self.foundry_copy_source(id) != Some(page.doc.uuid.as_str())
        {
            return;
        }
        let review = if copies
            .review
            .as_ref()
            .is_some_and(|review| review.material == id)
        {
            None
        } else {
            let latest = if page.doc.tab() == Kind::Item {
                file.item_target(page, catalog)
                    .map(|target| target.observation.fields())
            } else {
                file.journal_target(page, catalog)
                    .map(|_| page.text.clone())
            };
            let Some(review) = latest.and_then(|body| {
                self.compare_foundry_copy(
                    copies,
                    id,
                    page.doc.tab() == Kind::Item,
                    format!("{}\n\n{body}", page.doc.name),
                )
            }) else {
                self.inform(tr("Source unavailable"), cx);
                return;
            };
            Some(review)
        };
        if let Some(page) = &mut self.world.page
            && let Some(copies) = &mut page.private_copies
        {
            copies.review = review.map(Box::new);
            page.reader.scroll.splice(0..1, 1);
            cx.notify();
        }
    }
}
