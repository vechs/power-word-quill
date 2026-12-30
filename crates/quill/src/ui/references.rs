use super::*;
use quill_core::references::Document;

#[derive(Default)]
pub(super) struct Reader {
    article: Option<(Citation, String, Field)>,
    overview: gpui::ScrollHandle,
    comparison: Option<(Citation, Field)>,
}

impl Reader {
    // A vault refresh may have removed or reordered the sections.
    pub fn refresh(&mut self, library: &ReferenceLibrary, cx: &mut Context<Desktop>) {
        self.comparison = None;
        let Some((citation, heading, body)) = &self.article else {
            return;
        };
        if let Some((_, section)) = library.get(citation).filter(|(_, s)| &s.heading == heading) {
            body.update(cx, |f, cx| f.emplace(&section.body, cx));
        } else {
            self.article = None;
        }
    }
}

impl Desktop {
    pub(super) fn open_reference(
        &mut self,
        citation: &Citation,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.show_reference(citation, cx) {
            window.focus(&self.focus, cx);
        }
    }

    // A pasted campaign link may complete after the destination archive
    // loads, without a synchronous window event to focus.
    pub(super) fn show_reference(&mut self, citation: &Citation, cx: &mut Context<Self>) -> bool {
        let Some((document, section)) = self.references.get(citation) else {
            return false;
        };
        self.expanded_references.insert(document.id);
        if !self.knowledge_tool(Page::Reference) {
            self.nav.tools = true;
            self.inspector = Page::Reference;
            self.assistant.open = false;
        }
        self.reference_reader.comparison = None;
        self.reference_reader.article = Some((
            citation.clone(),
            section.heading.clone(),
            field(&section.body, cx),
        ));
        cx.notify();
        true
    }

    pub(super) fn back_from_reference(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let in_sidebar = self.workspace == Workspace::Sessions
            && self.review_queue.is_none()
            && self.nav.tools
            && !self.assistant.open
            && self.inspector == Page::Reference;
        if self.dialog.is_some()
            || !(in_sidebar || self.knowledge_tool(Page::Reference))
            || self.search.focus_handle(cx).is_focused(window)
            || self.reference_query_focused(window, cx)
            || self.reference_reader.article.take().is_none()
        {
            return false;
        }
        self.reference_reader.comparison = None;
        window.focus(&self.focus, cx);
        cx.notify();
        true
    }

    fn activity_button(&self, document: &Document, cx: &Context<Self>) -> Stateful<Div> {
        let id = document.id;
        if document.archived() {
            return control(SharedString::from(format!("archive-{id}")))
                .tab_stop(false)
                .cursor_default()
                .text_color(color(MUTED))
                .text_size(ui_px(11.))
                .child(glyph("history.svg", 14., MUTED))
                .aria_label(tr("Previous edition"))
                .tooltip(|_, cx| {
                    cx.new(|_| ReferenceTooltip(tr("Previous edition").into()))
                        .into()
                });
        }
        button(
            SharedString::from(format!("active-{id}")),
            if document.active {
                tr("ACTIVE")
            } else {
                tr("INACTIVE")
            },
        )
        .flex_none()
        .bg(color(BACKGROUND))
        .text_size(ui_px(11.))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(color(if document.active { ACCENT } else { MUTED }))
        .aria_toggled(document.active.into())
        .aria_label(crate::i18n::tr_format!(
            "Include {} in suggestions",
            [],
            document.title
        ))
        .on_click(cx.listener(move |v, _, _, cx| {
            if v.importing_references {
                return;
            }
            let Some(library) = v.library() else { return };
            if let Some(references) = v.result(ReferenceLibrary::toggle(&library.folder, id), cx) {
                v.invalidate_passages();
                v.references = references;
            }
        }))
    }

    pub(super) fn reference_page(&self, cx: &Context<Self>) -> Div {
        let selected = self
            .reference_reader
            .article
            .as_ref()
            .and_then(|(citation, _, body)| {
                self.references
                    .get(citation)
                    .map(|(doc, section)| (doc, section, body, citation))
            });
        let panel = div().flex().flex_col().flex_1().min_h_0().gap_3().child(
            div()
                .flex()
                .flex_none()
                .gap_2()
                .items_center()
                .when(selected.is_some(), |bar| {
                    bar.child(
                        tool_button(
                            "back-references",
                            "back.svg",
                            tr("Back to references (Backspace)"),
                        )
                        .on_click(cx.listener(|v, _, window, cx| {
                            v.reference_reader.article = None;
                            v.reference_reader.comparison = None;
                            window.focus(&v.focus, cx);
                            cx.notify()
                        })),
                    )
                })
                .child(self.section_title(tr("References")).min_w_0().flex_1())
                .when(selected.is_none(), |bar| {
                    bar.child(
                        collapse_button(
                            "collapse-references",
                            self.expanded_references.is_empty()
                                && !self.references.documents.is_empty(),
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            if v.expanded_references.is_empty() {
                                v.expanded_references
                                    .extend(v.references.documents.iter().map(|d| d.id));
                            } else {
                                v.expanded_references.clear();
                            }
                            cx.notify();
                        })),
                    )
                })
                .child(
                    tool_button("import-reference", "import.svg", tr("Import documents"))
                        .on_click(cx.listener(|v, _, _, cx| v.import_references(None, cx))),
                ),
        );
        if let Some((doc, section, body, citation)) = selected {
            return panel.child(
                div()
                    .id("reference-article")
                    .min_h_0()
                    .flex_1()
                    .overflow_y_scroll()
                    .child(
                        card()
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        label(doc.edition().map_or_else(
                                            || doc.title.clone(),
                                            |n| format!("{} · v{n}", doc.title),
                                        ))
                                        .flex_1()
                                        .min_w_0()
                                        .whitespace_normal(),
                                    )
                                    .when(self.reference_linkable(citation), |bar| {
                                        let target = citation.clone();
                                        let campaign = self.active;
                                        bar.child(
                                            tool_button(
                                                "copy-reference-link",
                                                "link.svg",
                                                tr("Copy link"),
                                            )
                                            .on_click(
                                                cx.listener(move |app, _, _, cx| {
                                                    if app.active == campaign
                                                        && app
                                                            .reference_reader
                                                            .article
                                                            .as_ref()
                                                            .is_some_and(|(citation, _, _)| {
                                                                citation == &target
                                                            })
                                                    {
                                                        app.copy_reference_link(&target, cx);
                                                    }
                                                }),
                                            ),
                                        )
                                    })
                                    .child(self.activity_button(doc, cx)),
                            )
                            .when(doc.edition().is_some(), |card| {
                                card.child(self.edition_comparison(citation, cx))
                            })
                            .child(heading(section.heading.clone()).whitespace_normal())
                            .when(!section.body.is_empty(), |card| {
                                card.child(
                                    div()
                                        .text_size(ui_px(14.))
                                        .line_height(ui_px(21.))
                                        .child(field_view(body, "", true, true)),
                                )
                            })
                            .when_some(section.page, |card, p| {
                                card.child(label(crate::i18n::tr_format!("PDF page {p}", [p])))
                            }),
                    ),
            );
        }
        if self.references.documents.is_empty() {
            return panel.child(label(tr("Import a PDF, DOCX or Markdown document.")));
        }
        let query = if self.knowledge_tool(Page::Reference) {
            self.knowledge_reference_query(cx)
        } else {
            self.find.applied.to_lowercase()
        };
        let first = self
            .references
            .documents
            .iter()
            .find(|d| d.replaceable())
            .map(|d| d.id);
        panel.child(
            div()
                .id("reference-overview")
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(&self.reference_reader.overview)
                .children(
                    self.references
                        .documents
                        .iter()
                        .filter_map(|doc| self.document_card(doc, &query, first, cx)),
                ),
        )
    }

    fn edition_comparison(&self, source: &Citation, cx: &Context<Self>) -> Div {
        let mut controls = div().flex().flex_wrap().gap_2().items_center();
        for newer in [false, true] {
            let Some((other, index)) = self.references.adjacent_edition(source, newer) else {
                continue;
            };
            let Some(version) = other.edition() else {
                continue;
            };
            let Some(index) = index else {
                controls = controls.child(label(format!(
                    "v{version} · {}",
                    tr("No unique section match")
                )));
                continue;
            };
            let target = Citation {
                document: other.id,
                section: index,
            };
            let selected = self
                .reference_reader
                .comparison
                .as_ref()
                .is_some_and(|(id, _)| *id == target);
            let source = source.clone();
            controls = controls.child(
                button(
                    SharedString::from(format!("compare-edition-{version}")),
                    format!(
                        "{} v{version}",
                        if selected { tr("Hide") } else { tr("Compare") }
                    ),
                )
                .aria_toggled(selected.into())
                .on_click(cx.listener(move |app, _, _, cx| {
                    if app
                        .reference_reader
                        .article
                        .as_ref()
                        .is_none_or(|(id, _, _)| *id != source)
                    {
                        return;
                    }
                    app.reference_reader.comparison = None;
                    if !selected && let Some((_, section)) = app.references.get(&target) {
                        app.reference_reader.comparison =
                            Some((target.clone(), field(&section.body, cx)));
                    }
                    cx.notify();
                })),
            );
        }
        let mut panel = div().flex().flex_col().gap_2().child(controls);
        if let Some((citation, body)) = &self.reference_reader.comparison
            && let Some((document, section)) = self.references.get(citation)
            && let Some(version) = document.edition()
            && let Some((_, original)) = self.references.get(source)
        {
            let change = if section.body == original.body && section.heading == original.heading {
                tr("Same heading and text")
            } else {
                tr("Heading or text changed")
            };
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .bg(color(BACKGROUND))
                    .p_2()
                    .rounded_md()
                    .child(
                        label(format!("{} · v{version} · {change}", document.title))
                            .whitespace_normal(),
                    )
                    .child(heading(section.heading.clone()).whitespace_normal())
                    .when_some(section.page, |card, p| {
                        card.child(label(crate::i18n::tr_format!("PDF page {p}", [p])))
                    })
                    .when(!section.body.is_empty(), |card| {
                        card.child(
                            div()
                                .text_size(ui_px(14.))
                                .line_height(ui_px(21.))
                                .child(field_view(body, "", true, true)),
                        )
                    }),
            );
        }
        panel
    }

    fn pin_reference(&mut self, id: Uuid, cx: &mut Context<Self>) {
        if self.importing_references {
            return;
        }
        let Some(library) = self.library() else {
            return;
        };
        let campaign = self.active;
        let folder = library.folder;
        let target = folder.clone();
        self.importing_references = true;
        let task = self.runtime.spawn_blocking(move || {
            ReferenceLibrary::pin_first(&target, id).map_err(|error| error.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task
                .await
                .map_err(|error| error.to_string())
                .and_then(|inner| inner);
            let _ = this.update(cx, |v, cx| {
                v.importing_references = false;
                if v.active == campaign && v.library().is_some_and(|l| l.folder == folder) {
                    match result {
                        Ok(references) => {
                            v.invalidate_passages();
                            v.references = references;
                            v.reference_reader.overview.scroll_to_item(0);
                            v.error = None;
                        }
                        Err(error) => v.error = Some(error),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn document_card(
        &self,
        doc: &Document,
        query: &str,
        first: Option<Uuid>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let id = doc.id;
        let expanded = self.expanded_references.contains(&id);
        let all = query.is_empty() || doc.title.to_lowercase().contains(query);
        let mut sections = doc
            .sections
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                all || s.heading.to_lowercase().contains(query)
                    || s.body.to_lowercase().contains(query)
            })
            .peekable();
        if !all && sections.peek().is_none() {
            return None;
        }
        let title = doc.title.clone();
        Some(
            card()
                .p_2()
                .mb_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            tool_button(
                                SharedString::from(format!("reference-expand-{id}")),
                                if expanded {
                                    "chevron-down.svg"
                                } else {
                                    "chevron-right.svg"
                                },
                                if expanded {
                                    tr("Collapse document")
                                } else {
                                    tr("Expand document")
                                },
                            )
                            .aria_expanded(expanded)
                            .on_click(cx.listener(
                                move |v, _, _, cx| {
                                    if !v.expanded_references.remove(&id) {
                                        v.expanded_references.insert(id);
                                    }
                                    cx.notify()
                                },
                            )),
                        )
                        .when(doc.archived(), |bar| {
                            bar.child(
                                label(format!("{} · v{}", doc.title, doc.edition().unwrap_or(1)))
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_normal(),
                            )
                        })
                        .when(!doc.archived(), |bar| {
                            bar.child(
                                button(
                                    SharedString::from(id.to_string()),
                                    doc.edition().map_or_else(
                                        || title.clone(),
                                        |n| format!("{title} · v{n}"),
                                    ),
                                )
                                .flex_1()
                                .min_w_0()
                                .px_1()
                                .whitespace_normal()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .aria_label(crate::i18n::tr_format!("Rename {title}", [title]))
                                .on_click(cx.listener(
                                    move |v, event: &ClickEvent, window, cx| {
                                        if (event.click_count() == 2 || event.is_keyboard())
                                            && !v.importing_references
                                        {
                                            let title = field(title.clone(), cx);
                                            window.focus(&title.focus_handle(cx), cx);
                                            v.error = None;
                                            v.dialog = Some(Dialog::RenameReference {
                                                document: id,
                                                title,
                                            });
                                            cx.notify();
                                        }
                                    },
                                )),
                            )
                        })
                        .when(doc.replaceable(), |bar| {
                            let campaign = self.active;
                            bar.when(first != Some(id), |bar| {
                                bar.child(
                                    tool_button(
                                        SharedString::from(format!("pin-reference-{id}")),
                                        "pin.svg",
                                        tr("Pin as first reference"),
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            if v.active == campaign {
                                                v.pin_reference(id, cx);
                                            }
                                        },
                                    )),
                                )
                            })
                            .child(
                                tool_button(
                                    SharedString::from(format!("edition-{id}")),
                                    "refresh.svg",
                                    tr("Import a new edition"),
                                )
                                .on_click(
                                    cx.listener(move |v, _, _, cx| {
                                        v.import_references(Some(id), cx)
                                    }),
                                ),
                            )
                        })
                        .child(self.activity_button(doc, cx)),
                )
                .when(expanded, |panel| {
                    panel.children(sections.map(|(index, section)| {
                        let citation = Citation {
                            document: id,
                            section: index,
                        };
                        let preview = section.preview();
                        menu_item(
                            SharedString::from(format!("{id}-{index}")),
                            section.heading.clone(),
                        )
                        .pl(px(8. + (section.depth.min(4) * 10) as f32))
                        .py_1()
                        .whitespace_normal()
                        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(preview.clone())).into())
                        .on_click(cx.listener(move |v, _, window, cx| {
                            v.open_reference(&citation, window, cx)
                        }))
                    }))
                }),
        )
    }
}
