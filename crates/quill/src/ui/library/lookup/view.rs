use super::super::view::{row, stack};
use super::*;

impl Desktop {
    pub(in crate::ui) fn searching_campaign(&self) -> bool {
        self.campaign_search
            .as_ref()
            .is_some_and(|s| s.open && Some(s.campaign) == self.active)
    }

    pub(in crate::ui) fn hide_campaign_search(&mut self) {
        if let Some(s) = &mut self.campaign_search {
            s.open = false;
        }
    }

    pub(in crate::ui) fn campaign_search_button(&self, cx: &Context<Self>) -> Stateful<Div> {
        let back = self
            .campaign_search
            .as_ref()
            .is_some_and(|s| !s.open && !s.applied.is_empty());
        let caption = if back {
            tr("Back to results")
        } else {
            tr("Search campaign")
        };
        let view = cx.weak_entity();
        icon_button(
            "campaign-search",
            if back { "back.svg" } else { "search.svg" },
            caption,
        )
        .tooltip(move |_, cx| {
            let hint = view.upgrade().map_or_else(
                || caption.to_owned(),
                |v| shortcuts::workspace_hint(&v.read(cx).settings, None, caption),
            );
            cx.new(|_| ReferenceTooltip(hint)).into()
        })
        .on_click(cx.listener(|app, _, window, cx| app.toggle_campaign_search(window, cx)))
    }

    pub(in crate::ui) fn toggle_campaign_search(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.searching_campaign() {
            self.hide_campaign_search();
            window.focus(&self.focus, cx);
        } else {
            let (Some(campaign), Some(library)) = (self.active, self.library()) else {
                return;
            };
            if !self.prepare_local_book(cx) {
                self.error = Some(tr("Open a writable campaign notebook first.").into());
                cx.notify();
                return;
            }
            if self
                .campaign_search
                .as_ref()
                .is_none_or(|s| s.campaign != campaign || s.folder != library.folder)
            {
                let initial = self.search.read(cx).as_str().to_owned();
                self.campaign_search = Some(CampaignSearch {
                    campaign,
                    open: true,
                    field: field(initial, cx),
                    scroll: gpui::ScrollHandle::new(),
                    request: None,
                    results: Results::default(),
                    saved: Vec::new(),
                    options: None,
                    applied: String::new(),
                    typed: String::new(),
                    cursor: None,
                    generation: 0,
                    server: None,
                    workspace: None,
                    folder: library.folder.clone(),
                });
            }
            if let Some(s) = &mut self.campaign_search {
                s.open = true;
                s.saved = search::saved(&library.folder).unwrap_or_default();
                window.focus(&s.field.focus_handle(cx), cx);
            }
            self.menu = None;
        }
        cx.notify();
    }

    pub(in crate::ui) fn campaign_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.keystroke.modifiers.modified() {
            return false;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.toggle_campaign_search(window, cx),
            "up" | "down" | "enter" => {
                let Some(state) = self
                    .campaign_search
                    .as_ref()
                    .filter(|s| s.field.focus_handle(cx).is_focused(window))
                else {
                    return false;
                };
                let current = state.request.is_none()
                    && state.options.is_none()
                    && state.field.read(cx).as_str().trim() == state.typed;
                if event.keystroke.key == "enter" {
                    if current && let Some(hit) = state.cursor {
                        self.open_result(hit, window, cx);
                    } else {
                        self.run_campaign_search(cx);
                    }
                } else if current
                    && let Some((hit, position)) = state.results.step(
                        state.cursor,
                        event.keystroke.key == "down",
                        state.workspace,
                        |record| self.visible_result(state, record),
                    )
                    && let Some(state) = &mut self.campaign_search
                {
                    state.cursor = Some(hit);
                    state.scroll.scroll_to_item(position);
                    cx.notify();
                } else {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }

    fn campaign_options(&self, panel: OptionsPanel, cx: &Context<Self>) -> Stateful<Div> {
        let active = self
            .campaign_search
            .as_ref()
            .is_some_and(|s| s.options == Some(panel));
        let (id, caption) = match panel {
            OptionsPanel::Saved => ("campaign-saved", tr("Saved searches")),
            OptionsPanel::Concepts => ("campaign-concepts", tr("Concepts")),
        };
        button(id, caption)
            .aria_toggled(active.into())
            .when(active, |d| d.bg(color(SELECTED)).text_color(color(ACCENT)))
            .on_click(cx.listener(move |app, _, _, cx| {
                if let Some(s) = &mut app.campaign_search {
                    s.options = (s.options != Some(panel)).then_some(panel);
                }
                cx.notify();
            }))
    }

    fn concept_list(&self, cx: &Context<Self>) -> Div {
        stack()
            .min_h_0()
            .child(label(tr(
                "Choose an English concept to add these words and phrases to your search.",
            )))
            .child(
                div()
                    .id("campaign-concept-list")
                    .min_h_0()
                    .max_h(px(210.))
                    .overflow_y_scroll()
                    .children(search::CONCEPTS.iter().enumerate().map(|(index, terms)| {
                        let name = terms[0];
                        menu_item(("campaign-concept", index), format!("concept:{name}"))
                            .py_2()
                            .text_color(color(ACCENT))
                            .child(label(terms[1..].join(" · ")).whitespace_normal())
                            .on_click(cx.listener(move |app, _, window, cx| {
                                let Some(s) = &mut app.campaign_search else {
                                    return;
                                };
                                let Some(value) = search::with_concept(
                                    &app.highlight_view
                                        .categories
                                        .resolve(s.field.read(cx).as_str()),
                                    name,
                                ) else {
                                    app.error = Some(tr("Check search syntax").into());
                                    cx.notify();
                                    return;
                                };
                                s.field.update(cx, |field, cx| field.emplace(&value, cx));
                                s.options = None;
                                s.cursor = None;
                                window.focus(&s.field.focus_handle(cx), cx);
                                cx.notify();
                            }))
                    })),
            )
    }

    fn save_campaign_query(&mut self, cx: &mut Context<Self>) {
        let (Some(s), Some(library)) = (&self.campaign_search, self.library()) else {
            return;
        };
        let save = !s.saved.contains(&s.applied);
        if self
            .result(search::set_saved(&library.folder, &s.applied, save), cx)
            .is_some()
        {
            if let Some(s) = &mut self.campaign_search {
                s.saved = search::saved(&library.folder).unwrap_or_default();
            }
            self.inform(
                if save {
                    tr("Search saved")
                } else {
                    tr("Search removed")
                },
                cx,
            );
        }
    }

    pub(in crate::ui) fn campaign_results(&self, cx: &Context<Self>) -> AnyElement {
        let Some(s) = &self.campaign_search else {
            return div().into_any_element();
        };
        let description = tr(
            "Search all sessions, notes, knowledge, active references and loaded discussions and Foundry documents.",
        );
        let mut view =
            stack()
                .flex_1()
                .min_h_0()
                .p_4()
                .child(
                    row()
                        .child(heading(tr("Search campaign")))
                        .child(div().flex_1())
                        .child(self.campaign_options(OptionsPanel::Concepts,cx))
                        .child(self.campaign_options(OptionsPanel::Saved,cx))
                        .child(button("campaign-close", tr("Close")).on_click(
                            cx.listener(|app, _, w, cx| app.toggle_campaign_search(w, cx)),
                        )),
                )
                .child(
                    row()
                        .flex_nowrap()
                        .child(div().flex_1().min_w_0().child(input(
                            "campaign-input",
                            &s.field,
                            tr("Search campaign"),
                        )))
                        .child(
                            button("campaign-run", tr("Find"))
                                .on_click(cx.listener(|app, _, _, cx| app.run_campaign_search(cx))),
                        ),
                )
                .child(self.campaign_links(cx))
                .child(label(description))
                .child(label(
                    "workspace:(notebook knowledge)  ·  title:\"Harbour\"  ·  topic:location  ·  concept:travel",
                ));
        if s.options == Some(OptionsPanel::Concepts) {
            view = view.child(self.concept_list(cx));
        }
        if s.options == Some(OptionsPanel::Saved) {
            view = view.child(
                div()
                    .id("campaign-saved-results")
                    .max_h(px(155.))
                    .overflow_y_scroll()
                    .when(s.saved.is_empty(), |d| {
                        d.child(label(tr("No matching materials.")))
                    })
                    .children(s.saved.iter().enumerate().map(|(i, query)| {
                        let value = query.clone();
                        menu_item(("campaign-saved-entry", i), value.clone()).on_click(cx.listener(
                            move |app, _, _, cx| {
                                if let Some(s) = &app.campaign_search {
                                    s.field.update(cx, |f, cx| f.emplace(&value, cx));
                                }
                                app.run_campaign_search(cx);
                            },
                        ))
                    })),
            );
        }
        if s.request.is_some() {
            return view.child(tr("Searching…")).into_any_element();
        }
        if s.applied.is_empty() {
            return view.into_any_element();
        }
        let mut visible = s
            .results
            .hits
            .iter()
            .enumerate()
            .filter(|(_, r)| self.visible_result(s, r))
            .collect::<Vec<_>>();
        // Derive badges solely from records that are still authorised, not
        // the original snapshot. A revoked result must not leave a count.
        let mut counts = BTreeMap::new();
        for (_, hit) in &visible {
            let (_, count) = counts
                .entry(hit.workspace)
                .or_insert_with(|| (hit.label(), 0_usize));
            *count += 1;
        }
        let limited = counts.iter().any(|(workspace, (_, count))| {
            *count == LIMIT
                && s.results.limited.contains(workspace)
                && s.workspace.is_none_or(|filter| filter == *workspace)
        });
        let request = s.results.request;
        let offset = s.results.page.offset;
        let unchanged = s.field.read(cx).as_str().trim() == s.typed;
        let group = s.workspace.or_else(|| {
            if counts.len() == 1 {
                counts.keys().next().copied()
            } else {
                None
            }
        });
        if let Some(workspace) = s.results.page.workspace {
            view = view.child(
                row()
                    .child(
                        button("campaign-page-reset", tr("All")).on_click(cx.listener(
                            move |app, _, _, cx| {
                                app.change_search_page(request, SearchPage::default(), cx);
                            },
                        )),
                    )
                    .child(label(Record::workspace_label(workspace))),
            );
        } else if counts.len() > 1 || s.workspace.is_some() {
            let choices = std::iter::once((None, tr("All"), visible.len())).chain(
                counts
                    .into_iter()
                    .map(|(workspace, (label, count))| (Some(workspace), label, count)),
            );
            view = view.child(row().children(choices.enumerate().map(
                |(i, (workspace, title, count))| {
                    let active = s.workspace == workspace;
                    choice(("result-group", i), format!("{title} · {count}"), active)
                        .aria_toggled(active.into())
                        .on_click(cx.listener(move |app, _, _, cx| {
                            if let Some(state) = &mut app.campaign_search
                                && state.workspace != workspace
                            {
                                state.workspace = workspace;
                                state.cursor = None;
                                state.scroll = gpui::ScrollHandle::new();
                                cx.notify();
                            }
                        }))
                },
            )));
        }
        if let Some(filter) = s.workspace {
            visible.retain(|(_, hit)| hit.workspace == filter);
        }
        let save = if s.saved.contains(&s.applied) {
            tr("Remove saved search")
        } else {
            tr("Save current search")
        };
        let mut summary = row()
            .child(heading(format!("{}  ·  {}", visible.len(), s.applied)))
            .child(
                button("campaign-save-query", save)
                    .on_click(cx.listener(|app, _, _, cx| app.save_campaign_query(cx))),
            );
        if let Some(workspace) = group
            && unchanged
            && (limited || offset != 0)
        {
            if !visible.is_empty() {
                summary =
                    summary.child(label(format!("{}–{}", offset + 1, offset + visible.len())));
            }
            for (next, icon, tip) in [
                (false, "previous.svg", "Previous page"),
                (true, "next.svg", "Next page"),
            ] {
                if (next && limited) || (!next && offset > 0) {
                    let page = SearchPage {
                        workspace: Some(workspace),
                        offset: if next { offset + LIMIT } else { offset - LIMIT },
                    };
                    summary = summary.child(
                        tool_button(("campaign-page", usize::from(next)), icon, tr(tip)).on_click(
                            cx.listener(move |app, _, _, cx| {
                                app.change_search_page(request, page, cx)
                            }),
                        ),
                    );
                }
            }
        }
        let cursor = s
            .cursor
            .filter(|_| s.options.is_none() && s.field.read(cx).as_str().trim() == s.typed);
        view.child(summary)
            .when(limited && group.is_none() && unchanged, |d| {
                d.child(label(tr(
                    "Choose a workspace to see more than 50 matches.",
                )))
            })
            .when(s.results.transcript_error, |d| {
                d.child(label(tr("Transcript results unavailable. Try again.")))
            })
            .child(
                div()
                    .id("campaign-hits")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&s.scroll)
                    .when(visible.is_empty(), |d| {
                        d.child(label(tr("No matching materials.")))
                    })
                    .children(visible.into_iter().map(|(i, record)| {
                        let hit = s.results.key(i);
                        let selected = cursor == Some(hit);
                        let shared =
                            matches!(record.source, Source::Material { key: (true, _), .. });
                        let badge = if shared {
                            format!("{} · {}", record.label(), tr("PWQ Server"))
                        } else {
                            record.label().to_owned()
                        };
                        let badge = if let Some(reason) = &record.concept {
                            format!("{badge} · {reason}")
                        } else {
                            badge
                        };
                        let linkable = matches!(
                            record.source,
                            Source::Line { .. }
                                | Source::Material {
                                    key: (false, _),
                                    ..
                                }
                        ) || matches!(&record.source, Source::Reference(citation) if self.reference_linkable(citation));
                        let result = menu_item(("campaign-hit", i), badge)
                            .aria_toggled(selected.into())
                            .when(selected, |d| d.bg(color(SELECTED)).border_l_2().border_color(color(ACCENT)))
                            .py_2()
                            .text_color(color(ACCENT))
                            .child(
                                div()
                                    .text_color(color(TEXT))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .truncate()
                                    .child(record.title.clone()),
                            )
                            .child(
                                label(format!(
                                    "{}{}{}",
                                    if record.offset == 0 { "" } else { "…" },
                                    record.body.split_whitespace().collect::<Vec<_>>().join(" "),
                                    if record.offset + record.body.len() == record.length {
                                        ""
                                    } else {
                                        "…"
                                    },
                                ))
                                .line_clamp(2),
                            )
                            .on_click(cx.listener(move |app, _, window, cx| {
                                app.open_result(hit, window, cx)
                            }));
                        row()
                            .flex_nowrap()
                            .child(div().flex_1().min_w_0().child(result))
                            .when(linkable, |d| {
                                d.child(
                                    named_tool(("hit-link", i), quill_design::tools::Tool::CopyLink)
                                        .on_click(cx.listener(move |app, _, _, cx| {
                                            app.copy_result_link(hit, cx)
                                        })),
                                )
                            })
                    })),
            )
            .into_any_element()
    }
}
