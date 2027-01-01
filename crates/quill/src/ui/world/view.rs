use super::*;
mod copies;

pub(super) const PAGE: usize = 100;

fn expiry(end: i64) -> String {
    jiff::Timestamp::from_second(end)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%Y-%m-%d %H:%M %Z")
                .to_string()
        })
        .unwrap_or_default()
}

fn coverage_summary(coverage: SyncCoverage) -> String {
    let mut details = vec![
        format!("{} {}", tr("Copy limit"), coverage.limit),
        format!("{} {}", tr("Stale or expiring"), coverage.stale),
        format!("{} {}", tr("Failures"), coverage.failures),
    ];
    if let Some(end) = coverage.expires {
        details.push(format!("{} {}", tr("First expiry"), expiry(end)));
    }
    if coverage.truncated {
        details.push(tr("Incomplete directory").to_owned());
    }
    if coverage.limited {
        details.push(tr("Relay busy or full").to_owned());
    }
    details.join(" · ")
}

fn item_origin(d: &catalog::Document) -> Option<String> {
    if d.tab() != Kind::Item {
        return None;
    }
    if d.item_owner().is_some() {
        Some(format!("{} · {}", tr("Inventory"), d.parent))
    } else {
        Some(tr("World item").to_owned())
    }
}

pub(super) fn row() -> Div {
    div().flex().items_center().gap_2().flex_wrap()
}

fn link(
    id: &str,
    key: &str,
    title: &str,
    icon: &'static str,
    cx: &Context<Desktop>,
) -> Stateful<Div> {
    let id = id.to_owned();
    control(SharedString::from(format!("foundry-{key}-{id}")))
        .flex()
        .items_center()
        .gap_2()
        .child(glyph(icon, 14., FOUNDRY))
        .child(div().min_w_0().truncate().child(title.to_owned()))
        .on_click(cx.listener(move |v, _, _, cx| {
            if v.world.pending.is_some() {
                return;
            }
            v.open_world(cx);
            v.world.open(&id, true, cx);
            cx.notify();
        }))
}

impl World {
    fn group_closed(&self, doc: &catalog::Document, searching: bool) -> bool {
        if searching {
            self.search_collapsed.contains(doc.group_key())
        } else if doc.tab() == Kind::Journal {
            !self.expanded_books.contains(doc.group_key())
        } else {
            self.collapsed.contains(doc.group_key())
        }
    }

    fn toggle_books(&mut self, searching: bool, collapse: bool) {
        self.offset = 0;
        let groups = if searching {
            &mut self.search_collapsed
        } else {
            &mut self.expanded_books
        };
        groups.clear();
        if searching == collapse
            && let Some(catalog) = &self.catalog
        {
            groups.extend(
                catalog
                    .docs
                    .iter()
                    .filter(|d| d.tab() == Kind::Journal)
                    .map(|d| d.group_key().to_owned()),
            );
        }
    }

    // Paginate visible rows, not the underlying pages. A collapsed
    // 300-page journal should occupy one row on one screen.
    fn directory_rows<'a>(
        &self,
        docs: &[&'a catalog::Document],
        searching: bool,
    ) -> Vec<(&'a catalog::Document, usize)> {
        let mut rows = Vec::new();
        for group in docs.chunk_by(|a, b| a.group_key() == b.group_key()) {
            let doc = group[0];
            if !doc.parent.is_empty() {
                rows.push((doc, group.len()));
                if self.group_closed(doc, searching) {
                    continue;
                }
            }
            rows.extend(group.iter().map(|&d| (d, 0)));
        }
        rows
    }
}

impl Desktop {
    pub(in crate::ui) fn world_links(&self, section: &str, cx: &Context<Self>) -> AnyElement {
        let mut links = div().flex().flex_col().gap_1().min_w_0();
        let (Some(data), Some(file)) = (&self.world.catalog, &self.world.links) else {
            return div().into_any_element();
        };
        let mut found = false;
        for doc in data.docs.iter().filter(|doc| {
            doc.kind.destination() == Some(section) && file.links.saved.contains(&doc.uuid)
        }) {
            if !found {
                links = links.child(label(tr("My Foundry links")).text_color(color(FOUNDRY)));
                found = true;
            }
            let title = item_origin(doc).map(|origin| format!("{} · {origin}", doc.name));
            if let Some(actor) = file.cast_name(doc) {
                let caption = format!("{} → {actor}", doc.name);
                let actor = actor.to_owned();
                links = links.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(
                            link(&doc.uuid, section, &caption, doc.kind.icon(), cx)
                                .min_w_0()
                                .flex_1(),
                        )
                        .child(
                            tool_button(
                                SharedString::from(format!("foundry-search-{}", doc.uuid)),
                                "search.svg",
                                tr("Search transcripts for this actor"),
                            )
                            .on_click(cx.listener(
                                move |app, _, window, cx| app.search_actor(&actor, window, cx),
                            )),
                        ),
                );
            } else {
                links = links.child(
                    link(
                        &doc.uuid,
                        section,
                        title.as_deref().unwrap_or(&doc.name),
                        doc.kind.icon(),
                        cx,
                    )
                    .w_full(),
                );
            }
        }
        if found {
            links.mt_3().into_any_element()
        } else {
            div().into_any_element()
        }
    }

    fn world_header(&self, cx: &Context<Self>) -> Div {
        let w = &self.world;
        let busy = w.pending.is_some();
        let mut bar = row()
            .px_4()
            .py_2()
            .bg(color(SIDEBAR))
            .flex_none()
            .child(glyph(Workspace::Foundry.icon().path(), 18., FOUNDRY))
            .child(heading(tr(Workspace::Foundry.title())))
            .when_some(w.catalog.as_ref(), |bar, c| {
                bar.child(
                    label(format!(
                        "{} · {} · {}",
                        c.world,
                        c.name,
                        if c.offline {
                            tr("Offline · Read only")
                        } else if c.gm {
                            tr("Game Master")
                        } else {
                            tr("Player")
                        }
                    ))
                    .text_color(color(FOUNDRY))
                    .min_w_0()
                    .truncate(),
                )
            })
            .child(div().flex_1());
        if self.wizard_available() && w.tab != Kind::Events {
            let saved = format!("{} · {}", tr("Campaign Library"), tr("Saved"));
            bar = bar.child(
                button("world-saved-library", saved.clone())
                    .aria_label(saved)
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_2()
                    .child(glyph(quill_design::Glyph::Folder.path(), 16., ACCENT))
                    .on_click(cx.listener(|app, _, _, cx| app.open_saved_creations(cx))),
            );
        }
        if self.can_publish_foundry() && w.draft.is_none() {
            bar = bar.child(
                action_button("world-publish", "export.svg", tr("Publish from Notebook"))
                    .on_click(cx.listener(|v, _, _, cx| v.open_notebook(cx))),
            );
        }
        if !busy && w.catalog.is_some() && w.draft.is_none() {
            bar = bar.child(refresh_button("world-refresh").on_click(cx.listener(
                |v, _, _, cx| {
                    v.world.refresh();
                    cx.notify();
                },
            )));
        }
        if w.client.is_some() {
            bar = bar.child(
                button("world-disconnect", tr("Disconnect")).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.world.disconnect(None);
                        cx.notify();
                    },
                )),
            );
        } else if w.registered {
            if w.tab == Kind::Events {
                bar = bar.child(
                    button("world-offline", tr("Open offline copies"))
                        .on_click(cx.listener(|v, _, _, cx| v.connect_world(true, cx))),
                );
            }
            bar = bar.child(
                action_button("world-connect", "link.svg", tr("Connect"))
                    .on_click(cx.listener(|v, _, _, cx| v.connect_world(false, cx))),
            );
        }
        let mut tabs = row()
            .id("world-sections")
            .role(Role::TabList)
            .aria_label(tr("Foundry"))
            .px_4()
            .pb_2()
            .bg(color(SIDEBAR))
            .flex_none()
            .border_b_1()
            .border_color(color(BORDER));
        for kind in Kind::TABS {
            if kind == Kind::Events {
                tabs = tabs.child(div().h(ui_px(18.)).w(px(1.)).mx_1().bg(color(BORDER)));
            }
            if kind == Kind::Packs && w.catalog.as_ref().is_none_or(|c| !c.has_packs()) {
                continue;
            }
            let active = w.tab == kind;
            tabs = tabs.child(
                control(SharedString::from(format!(
                    "world-tab-{}",
                    tr(kind.label_key())
                )))
                .role(Role::Tab)
                .aria_label(tr(kind.label_key()))
                .aria_selected(active)
                .flex()
                .items_center()
                .gap_1()
                .bg(color(SIDEBAR))
                .when(active, |b| {
                    b.bg(color(SELECTED))
                        .text_color(color(ACCENT))
                        .border_b_2()
                        .border_color(color(ACCENT))
                })
                .child(glyph(kind.icon(), 14., if active { ACCENT } else { MUTED }))
                .child(tr(kind.label_key()))
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.world.select_tab(kind, cx);
                    cx.notify();
                })),
            );
        }
        if w.catalog.as_ref().is_some_and(|c| c.auto_sync) && w.links.is_some() && w.draft.is_none()
        {
            tabs = tabs.child(div().flex_1());
            if w.sync_preference().is_some() {
                let status = match w.sync_status {
                    AutoSyncStatus::Syncing { saved, total } => {
                        format!("{} {saved}/{total}", tr("Syncing…"))
                    }
                    AutoSyncStatus::Ready { saved } => format!("{} · {saved}", tr("Synced")),
                    AutoSyncStatus::Partial { saved, total } => {
                        format!("{} · {saved}/{total}", tr("Partial sync"))
                    }
                    AutoSyncStatus::Unavailable => tr("Sync unavailable").to_owned(),
                    AutoSyncStatus::Off => tr("Syncing…").to_owned(),
                };
                tabs = tabs
                    .child(
                        control("show-library-coverage")
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(status)
                            .child(glyph(
                                if w.show_coverage {
                                    "chevron-down.svg"
                                } else {
                                    "chevron-right.svg"
                                },
                                12.,
                                MUTED,
                            ))
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.world.show_coverage = !v.world.show_coverage;
                                cx.notify();
                            })),
                    )
                    .child(
                        button("stop-library-sync", tr("Stop sync")).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.world.change_sync(None);
                                cx.notify();
                            },
                        )),
                    );
            } else if !busy && w.confirming.is_none() {
                tabs = tabs.child(button("start-library-sync", tr("Sync offline")).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.world.confirming = Some(Confirmation::EnableSync);
                        cx.notify();
                    }),
                ));
            }
        }
        if w.draft.is_none() {
            tabs = tabs.child(
                button("world-access", "Access")
                    .when(w.diagnostics, |b| b.text_color(color(ACCENT)))
                    .on_click(cx.listener(|app, _, _, cx| {
                        app.world.diagnostics = !app.world.diagnostics;
                        cx.notify();
                    })),
            );
        }
        let mut header = div().flex().flex_col().flex_none().child(bar).child(tabs);
        if w.diagnostics && w.draft.is_none() {
            let role = self
                .active
                .and_then(|cid| {
                    let (_, space, _) = self.server.material_link(
                        &self.settings.root,
                        cid,
                        self.materials.selection,
                    )?;
                    Some(
                        space
                            .campaign_roles
                            .get(&cid)
                            .unwrap_or(&space.role)
                            .as_str(),
                    )
                })
                .unwrap_or("local");
            let mut facts = vec![format!("PWQ · {role}")];
            if let Some(c) = &w.catalog {
                let mode = if c.offline {
                    "Offline copies"
                } else if c.gm {
                    "GM library"
                } else {
                    "Player library"
                };
                facts.push(mode.into());
                facts.push(format!("{} visible records", c.docs.len()));
                facts.push(format!("{} packs", c.packs.len()));
                if c.truncated || !c.cursor.is_empty() {
                    facts.push("Partial directory".into());
                }
                if c.auto_sync {
                    facts.push("Offline sync available".into());
                }
                if let Some(stamp) = w.refreshed {
                    facts.push(format!(
                        "Refreshed {}",
                        stamp
                            .to_zoned_datetime(jiff::tz::TimeZone::system())
                            .strftime("%H:%M:%S")
                    ));
                }
            } else {
                facts.push(
                    if w.registered {
                        "Registered · connect to check access"
                    } else {
                        "No local library registration"
                    }
                    .into(),
                );
            }
            header=header.child(div().px_4().py_2().bg(color(PANEL)).child(label(facts.join("   ·   ")).whitespace_normal())
              .child(label("Missing a book? Check journal visibility in the Foundry module for the paired user. PWQ and Foundry roles are separate.").whitespace_normal()));
        }
        if w.show_coverage && w.sync_preference().is_some() && w.draft.is_none() {
            header = header.child(
                row()
                    .px_4()
                    .py_1()
                    .bg(color(SIDEBAR))
                    .child(
                        label(w.coverage.map(coverage_summary).unwrap_or_else(
                            || match w.sync_status {
                                AutoSyncStatus::Unavailable => tr("Sync unavailable").to_owned(),
                                _ => tr("Syncing…").to_owned(),
                            },
                        ))
                        .flex_1()
                        .whitespace_normal(),
                    )
                    .when(!busy && w.confirming.is_none(), |r| {
                        r.child(
                            action_button("retry-library-sync", "refresh.svg", tr("Resync"))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.world.refresh();
                                    cx.notify();
                                })),
                        )
                    }),
            );
        }
        if let Some(catalog) = w.catalog.as_ref().filter(|c| c.offline)
            && let Some(end) = catalog.expires
        {
            header = header.child(
                row()
                    .px_4()
                    .py_1()
                    .child(
                        label(format!(
                            "{} {} · {} · {}",
                            tr("Saved copies"),
                            catalog.docs.len(),
                            tr("Saved copies may be outdated. Access ends"),
                            expiry(end)
                        ))
                        .flex_1()
                        .whitespace_normal(),
                    )
                    .when(!busy && w.confirming.is_none(), |r| {
                        r.child(
                            button("clear-offline", tr("Clear offline copies")).on_click(
                                cx.listener(|v, _, _, cx| {
                                    v.world.confirming = Some(Confirmation::Clear);
                                    cx.notify();
                                }),
                            ),
                        )
                    }),
            );
        }
        if let Some(confirmation) = w.confirming
            && !busy
        {
            header = header.child(
                row()
                    .px_4()
                    .py_2()
                    .bg(color(SELECTED))
                    .child(
                        label(match confirmation {
                            Confirmation::Clear => tr("Remove all your saved copies for this world from the relay?"),
                            Confirmation::Save => tr("Save this document on the relay for temporary offline reading?"),
                            Confirmation::EnableSync => tr("Automatically save accessible journals, actors and items on the relay whenever you connect? Choose compendiums separately. Copies may remain readable until expiry."),
                        })
                        .flex_1()
                        .whitespace_normal(),
                    )
                    .child(
                        button("snapshot-cancel", tr("Cancel")).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.world.confirming = None;
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        button("snapshot-confirm", tr("Confirm")).on_click(cx.listener(
                            move |v, _, _, cx| {
                                match v.world.confirming.take() {
                                    Some(Confirmation::Clear) => v.world.request(Pending::Clear, json!({"op":"clear"})),
                                    Some(Confirmation::EnableSync) => v.world.change_sync(Some(BTreeSet::new())),
                                    Some(Confirmation::Save) => {
                                        if let Some(page) = &v.world.page {
                                            let id = page.doc.uuid.clone();
                                            v.world.request(
                                                Pending::Snapshot(id.clone()),
                                                json!({"op":"snapshot","uuid":id}),
                                            );
                                        }
                                    }
                                    None => {}
                                }
                                cx.notify();
                            },
                        )),
                    ),
            );
        }
        if let Some(pending) = &w.pending
            && !matches!(pending, Pending::Sync)
        {
            header = header.child(
                label(match pending {
                    Pending::Publish(_) => tr("Waiting for GM approval in Foundry…"),
                    Pending::Read(_, _) => tr("Checking document access…"),
                    Pending::List
                    | Pending::Sync
                    | Pending::Pack(_)
                    | Pending::Clear
                    | Pending::Snapshot(_) => tr("Loading world library…"),
                })
                .px_4()
                .py_1(),
            );
        }
        if let Some(notice) = w.notice {
            header = header.child(
                row()
                    .bg(color(SELECTED))
                    .px_4()
                    .py_1()
                    .child(label(notice).flex_1().whitespace_normal())
                    .child(
                        tool_button("world-close-notice", "close.svg", tr("Dismiss")).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.world.notice = None;
                                cx.notify();
                            }),
                        ),
                    ),
            );
        }
        header
    }

    pub(super) fn world_index(&self, cx: &Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .w(px(270.))
            .max_w(gpui::relative(0.42))
            .h_full()
            .min_w_0()
            .bg(color(SIDEBAR))
            .border_r_1()
            .border_color(color(BORDER))
            .p_3()
            .gap_2()
            .when_some(self.world.search.as_ref(), |body, (field, _)| {
                let search = input("world-search", field, tr("Search…"));
                if self.world.tab != Kind::Journal {
                    return body.child(search.flex_none());
                }
                let filtering = !field.read(cx).as_str().trim().is_empty();
                let expanded = self.world.catalog.as_ref().is_some_and(|c| {
                    c.docs.iter().any(|d| {
                        d.tab() == Kind::Journal
                            && !d.parent.is_empty()
                            && !self.world.group_closed(d, filtering)
                    })
                });
                body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .flex_none()
                        .child(div().flex_1().min_w_0().child(search))
                        .child(collapse_button("journal-collapse", !expanded).on_click(
                            cx.listener(move |v, _, _, cx| {
                                v.world.toggle_books(filtering, expanded);
                                cx.notify();
                            }),
                        )),
                )
            })
            .when(self.world.tab == Kind::Events, |body| {
                body.child(row().child(label(tr("Recorded events")).flex_1()).child(
                    refresh_button("update-events").on_click(cx.listener(|v, _, _, cx| {
                        v.world.events.invalidate();
                        cx.notify();
                    })),
                ))
            })
    }

    pub(super) fn world_pagination(&self, count: usize, cx: &Context<Self>) -> Div {
        let start = self.world.offset;
        let mut footer = row().flex_none();
        if count > PAGE || start > 0 {
            footer = footer
                .when(start > 0, |f| {
                    f.child(
                        tool_button("world-prev", "previous.svg", tr("Previous")).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.world.offset = v.world.offset.saturating_sub(PAGE);
                                if v.world.tab == Kind::Events {
                                    v.world.events.start_page();
                                }
                                cx.notify();
                            }),
                        ),
                    )
                })
                .child(label(format!(
                    "{}–{} / {count}",
                    (start + 1).min(count),
                    (start + PAGE).min(count)
                )))
                .when(start + PAGE < count, |f| {
                    f.child(tool_button("world-next", "next.svg", tr("Next")).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.world.offset += PAGE;
                            if v.world.tab == Kind::Events {
                                v.world.events.start_page();
                            }
                            cx.notify();
                        }),
                    ))
                });
        }
        footer
    }

    fn world_directory(&self, catalog: &Catalog, query: &str, cx: &Context<Self>) -> Div {
        let w = &self.world;
        let mut list = div()
            .id(SharedString::from(format!(
                "world-list-{}-{}",
                tr(w.tab.label_key()),
                w.offset
            )))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        let pack = w.tab == Kind::Packs;
        if pack && !catalog.offline && catalog.index.is_none() {
            let packs: Vec<_> = catalog
                .packs
                .iter()
                .filter(|p| {
                    p.name.to_lowercase().contains(query) || p.id.to_lowercase().contains(query)
                })
                .collect();
            for p in packs.iter().skip(w.offset).take(PAGE) {
                let id = p.id.clone();
                list = list.child(
                    control(SharedString::from(format!("world-pack-{id}")))
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_2()
                        .py_2()
                        .bg(color(SIDEBAR))
                        .child(glyph(p.kind.icon(), 14., FOUNDRY))
                        .child(div().flex_1().min_w_0().truncate().child(p.name.clone()))
                        .child(glyph("chevron-right.svg", 12., MUTED))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.world
                                .request(Pending::Pack(id.clone()), json!({"op":"pack","pack":id}));
                            cx.notify();
                        })),
                );
            }
            return self
                .world_index(cx)
                .child(list)
                .child(self.world_pagination(packs.len(), cx));
        }
        let index = catalog.index.as_ref().filter(|_| pack);
        let docs: Vec<_> = index
            .map_or(&catalog.docs, |i| &i.docs)
            .iter()
            .filter(|d| {
                d.tab() == w.tab
                    && (query.is_empty()
                        || d.category.to_lowercase().contains(query)
                        || d.name.to_lowercase().contains(query)
                        || d.parent.to_lowercase().contains(query)
                        || d.subtype
                            .is_some_and(|k| k.label().to_lowercase().contains(query)))
            })
            .collect();
        let searching = !query.is_empty();
        let rows = w.directory_rows(&docs, searching);
        for &(d, count) in rows.iter().skip(w.offset).take(PAGE) {
            if count > 0 {
                let group = d.group_key().to_owned();
                let collapsed = w.group_closed(d, searching);
                list = list.child(
                    control(SharedString::from(format!("world-folder-{}", d.uuid)))
                        .w_full()
                        .my_1()
                        .flex()
                        .items_center()
                        .gap_1()
                        .bg(color(SIDEBAR))
                        .child(glyph(
                            if collapsed {
                                "chevron-right.svg"
                            } else {
                                "chevron-down.svg"
                            },
                            12.,
                            MUTED,
                        ))
                        .child(glyph(
                            if w.tab == Kind::Journal {
                                Kind::Journal.icon()
                            } else {
                                "folder.svg"
                            },
                            14.,
                            FOUNDRY,
                        ))
                        .child(label(d.parent.clone()).min_w_0().flex_1().truncate())
                        .child(label(count.to_string()).text_size(ui_px(11.)))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            let groups = if searching {
                                &mut v.world.search_collapsed
                            } else if v.world.tab == Kind::Journal {
                                &mut v.world.expanded_books
                            } else {
                                &mut v.world.collapsed
                            };
                            if !groups.remove(&group) {
                                groups.insert(group.clone());
                            }
                            cx.notify();
                        })),
                );
                continue;
            }
            let uuid = d.uuid.clone();
            let active = w.selected.get(&w.tab) == Some(&d.uuid);
            list = list.child(
                control(SharedString::from(format!("world-doc-{uuid}")))
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_2()
                    .py_2()
                    .bg(color(SIDEBAR))
                    .when(!d.parent.is_empty(), |r| r.pl_5())
                    .when(active, |r| {
                        r.bg(color(SELECTED))
                            .border_l_2()
                            .border_color(color(ACCENT))
                    })
                    .child(glyph(
                        d.kind.icon(),
                        14.,
                        if active { ACCENT } else { FOUNDRY },
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .when(!d.category.is_empty(), |box_| {
                                box_.child(
                                    label(d.category.clone())
                                        .text_color(color(MUTED))
                                        .truncate(),
                                )
                            })
                            .child(div().truncate().child(d.name.clone())),
                    )
                    .when(d.tab() == Kind::Item && d.item_owner().is_none(), |row| {
                        row.child(label(tr("World item")).text_size(ui_px(11.)).truncate())
                    })
                    .when_some(d.subtype, |row, kind| {
                        row.child(label(kind.label()).text_size(ui_px(11.)).truncate())
                    })
                    .when(
                        w.links
                            .as_ref()
                            .is_some_and(|f| f.links.saved.contains(&d.uuid)),
                        |r| r.child(glyph("link.svg", 12., FOUNDRY)),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.world.open(&uuid, false, cx);
                        cx.notify();
                    })),
            );
        }
        self.world_index(cx)
            .when(index.is_some(), |body| {
                body.child(
                    action_button("pack-back", "back.svg", tr("Compendiums")).on_click(
                        cx.listener(|v, _, _, cx| {
                            if v.world.pending.is_none() {
                                if let Some(catalog) = &mut v.world.catalog {
                                    catalog.index = None;
                                }
                                v.world.selected.remove(&Kind::Packs);
                                v.world.select_tab(Kind::Packs, cx);
                                cx.notify();
                            }
                        }),
                    ),
                )
            })
            .when_some(index.zip(w.sync_preference()), |body, (index, prefs)| {
                let selected = prefs.packs.contains(&index.pack);
                body.child(
                    button(
                        "sync-pack",
                        if selected {
                            tr("Stop syncing this pack")
                        } else {
                            tr("Sync this pack offline")
                        },
                    )
                    .when(selected, |b| b.text_color(color(ACCENT)))
                    .on_click(cx.listener(|v, _, _, cx| {
                        v.world.toggle_pack_sync();
                        cx.notify();
                    })),
                )
            })
            .child(list.when(docs.is_empty(), |list| {
                list.child(label(tr("No accessible documents.")))
            }))
            .child(self.world_pagination(rows.len(), cx))
            .when(!index.map_or(&catalog.next, |i| &i.next).is_empty(), |d| {
                d.child(
                    button("directory-next", "Next directory batch")
                        .on_click(cx.listener(move |app, _, _, cx| app.world.more(pack, cx))),
                )
            })
            .when(index.map_or(catalog.truncated, |i| i.truncated), |d| {
                d.child(label(tr("The world list is incomplete.")).whitespace_normal())
            })
    }

    fn world_detail(&self, page: &Page, cx: &Context<Self>) -> AnyElement {
        let d = &page.doc;
        let mut strip = row()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(color(BORDER))
            .flex_none();
        if !self.world.back.is_empty() {
            strip = strip.child(tool_button("world-back", "back.svg", tr("Back")).on_click(
                cx.listener(|v, _, _, cx| {
                    if v.world.go_back(cx) {
                        cx.notify();
                    }
                }),
            ));
        }
        strip = strip
            .child(glyph(d.kind.icon(), 15., FOUNDRY))
            .child(
                label(item_origin(d).unwrap_or_else(|| {
                    if d.parent.is_empty() {
                        tr(d.kind.label_key()).to_owned()
                    } else {
                        d.parent.clone()
                    }
                }))
                .flex_1()
                .truncate(),
            )
            .when_some(d.subtype, |row, kind| {
                row.child(
                    label(match kind {
                        catalog::JournalType::JournalEntry => kind.label().to_owned(),
                        _ => format!("{} · {}", tr("Enhanced journal"), kind.label()),
                    })
                    .text_color(color(ACCENT)),
                )
            })
            .child(
                label(match d.access {
                    Access::Owner => tr("Owner"),
                    Access::Observer => tr("Observer"),
                })
                .text_color(color(FOUNDRY)),
            );
        let local = !d.uuid.starts_with("Compendium.");
        if d.kind == Kind::Journal
            && let Some(catalog) = &self.world.catalog
        {
            let book = catalog.book_page(&d.uuid);
            let count =
                book.map_or_else(|| page.page_count.unwrap_or(page.pages.len()), |b| b.count);
            if let Some(title) = &page.page_name {
                strip = strip.child(label(title.clone()).truncate().max_w(px(220.)));
            }
            if count > 1 {
                let position = if let Some(book) = book {
                    book.number - 1
                } else if let Some(n) = page.page {
                    n.saturating_sub(1)
                } else {
                    let top = page.reader.scroll.logical_scroll_top().item_ix;
                    page.pages
                        .partition_point(|&row| row <= top)
                        .saturating_sub(1)
                };
                for (id, icon, title, index) in [
                    (
                        "journal-prev",
                        "previous.svg",
                        tr("Previous"),
                        position.checked_sub(1),
                    ),
                    (
                        "journal-next",
                        "next.svg",
                        tr("Next"),
                        (position + 1 < count).then_some(position + 1),
                    ),
                ] {
                    if id == "journal-next" {
                        strip = strip.child(label(format!("{} / {count}", position + 1)));
                    }
                    if let Some(i) = index {
                        let target = book
                            .and_then(|b| if i < position { b.previous } else { b.next })
                            .and_then(|row| catalog.docs.get(row))
                            .map(|doc| doc.uuid.clone());
                        let row = page.pages.get(i).copied();
                        let slice = page.page.map(|_| d.uuid.clone());
                        strip = strip.child(tool_button(id, icon, title).on_click(cx.listener(
                            move |v, _, _, cx| {
                                if let Some(uuid) = &target {
                                    v.world.open(uuid, false, cx);
                                } else if let Some(id) = &slice {
                                    v.world.read(id, Intent::Book(i + 1));
                                } else if let Some(row) = row
                                    && let Some(page) = &v.world.page
                                {
                                    page.reader.scroll.scroll_to(gpui::ListOffset {
                                        item_ix: row,
                                        offset_in_item: px(0.),
                                    });
                                }
                                cx.notify();
                            },
                        )));
                    }
                }
            }
        }
        if page.levels.len() > 1
            && let Some(position) = page
                .levels
                .iter()
                .position(|l| Some(&l.id) == page.level.as_ref())
        {
            for (key, icon, title, index) in [
                (
                    "level-prev",
                    "previous.svg",
                    tr("Previous"),
                    position.checked_sub(1),
                ),
                ("level-next", "next.svg", tr("Next"), Some(position + 1)),
            ] {
                if key == "level-next" {
                    strip = strip.child(
                        label(format!(
                            "{} · {} / {}",
                            page.levels[position].name,
                            position + 1,
                            page.levels.len()
                        ))
                        .max_w(px(250.))
                        .truncate(),
                    );
                }
                if let Some(level) = index.and_then(|i| page.levels.get(i)) {
                    let uuid = d.uuid.clone();
                    let target = level.id.clone();
                    strip = strip.child(tool_button(key, icon, title).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.world.read(
                                &uuid,
                                Intent::Scene {
                                    level: Some(target.clone()),
                                    copy: None,
                                },
                            );
                            cx.notify();
                        },
                    )));
                }
            }
        }
        if d.kind == Kind::Scene && page.image.is_some() && self.can_import_foundry() {
            for (key, name, destination) in [
                (
                    "copy-scene",
                    tr("Copy to Notebook"),
                    SceneDestination::Notebook,
                ),
                (
                    "copy-location",
                    tr("Copy to Knowledge"),
                    SceneDestination::Knowledge,
                ),
            ] {
                let uuid = d.uuid.clone();
                let level = page.level.clone();
                let revision = d.revision.clone();
                strip = strip.child(action_button(key, "import.svg", name).on_click(cx.listener(
                    move |v, _, _, cx| {
                        if v.can_import_foundry() {
                            v.world.read(
                                &uuid,
                                Intent::Scene {
                                    level: level.clone(),
                                    copy: Some(SceneCopy {
                                        destination,
                                        revision: revision.clone(),
                                    }),
                                },
                            );
                        }
                        cx.notify();
                    },
                )));
            }
        }
        if local
            && d.kind != Kind::Scene
            && self
                .world
                .catalog
                .as_ref()
                .is_some_and(|c| c.snapshots && !c.offline)
        {
            if let Some(end) = self
                .world
                .saved_until
                .filter(|end| *end > jiff::Timestamp::now().as_second())
            {
                strip = strip.child(label(format!("{} {}", tr("Saved until"), expiry(end))));
            } else if self.world.confirming.is_none() && self.world.pending.is_none() {
                strip = strip.child(button("save-offline", tr("Save offline")).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.world.confirming = Some(Confirmation::Save);
                        cx.notify();
                    }),
                ));
            }
        }
        if local && let (Some(_), Some(file)) = (d.kind.destination(), self.world.links.as_ref()) {
            let linked = file.links.saved.contains(&d.uuid);
            strip = strip.child(
                action_button(
                    "world-import",
                    if linked { "check.svg" } else { "import.svg" },
                    if linked {
                        tr("Linked in PWQ")
                    } else {
                        tr("Import to PWQ")
                    },
                )
                .on_click(cx.listener(|v, _, _, cx| {
                    v.world.importing = !v.world.importing;
                    if let Some(page) = &v.world.page {
                        page.reader.scroll.splice(0..1, 1);
                        page.reader.scroll.scroll_to_reveal_item(0);
                    }
                    cx.notify();
                })),
            );
        }
        let article = div()
            .id(SharedString::from(format!("world-body-{}", d.uuid)))
            .flex_1()
            .min_h_0()
            .child(
                gpui::list(
                    page.reader.scroll.clone(),
                    cx.processor(|view, index, _, cx| {
                        view.world_page_row(index, cx).into_any_element()
                    }),
                )
                .size_full(),
            );
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(strip)
            .child(article)
            .into_any_element()
    }

    fn world_page_row(&self, index: usize, cx: &Context<Self>) -> Div {
        let (Some(catalog), Some(page)) = (&self.world.catalog, &self.world.page) else {
            return div();
        };
        let article = div().px_6().w_full().min_w_0();
        if index == 0 {
            return article.pt_6().child(self.world_title(catalog, page, cx));
        }
        if let Some(body) = page.reader.render(index - 1, &page.blocks, cx) {
            return article.child(
                div()
                    .id(("world-line", index))
                    .whitespace_normal()
                    .text_size(ui_px(16.))
                    .line_height(ui_px(25.))
                    .child(body),
            );
        }
        article.pb_6().child(self.world_related(catalog, page, cx))
    }

    fn world_title(&self, catalog: &Catalog, page: &Page, cx: &Context<Self>) -> Div {
        let d = &page.doc;
        let mut article = div()
            .when(!d.category.is_empty(), |dview| {
                dview.child(label(d.category.clone()).text_color(color(FOUNDRY)).mb_2())
            })
            .child(
                heading_style()
                    .id("document-title")
                    .role(Role::Heading)
                    .aria_level(1)
                    .text_size(ui_px(25.))
                    .line_height(ui_px(32.))
                    .whitespace_normal()
                    .child(d.name.clone()),
            );
        if self.can_import_foundry()
            && let Some(file) = &self.world.links
            && file.links.copied.values().any(|uuid| *uuid == d.uuid)
        {
            article = article.child(self.private_copies(page, cx));
        }
        if !page.details.is_empty() {
            article = article.child(rich::details(&page.details));
        } else if d.kind == Kind::Actor {
            article = article.child(
                row()
                    .mt_3()
                    .child(
                        card()
                            .rounded_full()
                            .p_3()
                            .child(glyph(d.kind.icon(), 24., FOUNDRY)),
                    )
                    .child(label(if d.parent.is_empty() {
                        tr(d.kind.label_key()).to_owned()
                    } else {
                        d.parent.clone()
                    })),
            );
        } else if d.kind == Kind::Item && page.blocks.is_empty() && page.text.trim().is_empty() {
            article = article.child(
                label(tr("No item details available. Check the connector version and your Foundry permissions."))
                    .mt_3()
                    .whitespace_normal(),
            );
        }
        if self.world.importing
            && let (Some(destination), Some(file)) =
                (d.kind.destination(), self.world.links.as_ref())
        {
            let linked = file.links.saved.contains(&d.uuid);
            let uuid = d.uuid.clone();
            let mut actions = row();
            if linked {
                actions = actions.child(button("world-unlink", tr("Remove link")).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if !v.world.links.as_mut().is_some_and(|file| {
                            file.change(|links| {
                                links.unlink(&uuid);
                            })
                            .is_ok()
                        }) {
                            v.error = Some(tr("Could not remove the private link.").into());
                        }
                        v.world.importing = false;
                        cx.notify();
                    }),
                ));
            } else {
                actions = actions.child(
                    action_button("world-save-link", "link.svg", tr("Save private link")).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.world.read(&uuid, Intent::Link);
                            cx.notify();
                        }),
                    ),
                );
            }
            let mut explain=card().p_3().mt_3().flex().flex_col().gap_2()
                    .child(div().child(format!("{} · {}",tr(destination),tr("Private link"))))
                    .child(label(tr("Links reopen the original while connected. Removing a link leaves Foundry unchanged.")).whitespace_normal());
            if d.tab() == Kind::Actor
                && !catalog.offline
                && self
                    .cast
                    .as_ref()
                    .is_some_and(|cast| !cast.actors.is_empty())
            {
                let caption = match file.cast_name(d) {
                    Some(name) => format!("{} · {name} ▾", tr("Actor in campaign")),
                    None => format!("{} ▾", tr("Link to campaign actor")),
                };
                actions = actions.child(self.picker(
                    Menu::FoundryCast,
                    button("foundry-cast", caption).truncate(),
                    cx,
                ));
            }
            if let Some(copy) = self.foundry_copy_button(page, None, cx) {
                explain=explain.child(label(tr(if d.tab()==Kind::Item {
                    "Keep a private item record with the current carrier and quantity when available."
                } else {
                    "A private copy keeps the page text without secret blocks, even if access changes."
                })).whitespace_normal());
                actions = actions.child(copy);
            }
            article = article.child(explain.child(actions.child(
                button("world-done", tr("Done")).on_click(cx.listener(|v, _, _, cx| {
                    v.world.importing = false;
                    cx.notify();
                })),
            )));
        }
        if page.blocks.is_empty()
            && !page.text.is_empty()
            && (matches!(d.kind, Kind::Journal | Kind::Item)
                || d.kind == Kind::Actor && d.links.is_empty())
        {
            article = article.child(
                div()
                    .mt_4()
                    .whitespace_normal()
                    .text_size(ui_px(16.))
                    .line_height(ui_px(25.))
                    .child(page.text.clone()),
            );
        }
        article
    }

    fn world_related(&self, catalog: &Catalog, page: &Page, cx: &Context<Self>) -> Div {
        let d = &page.doc;
        let mut article = div();
        if catalog.gm && !page.secret.is_empty() {
            article = article.child(
                card()
                    .border_l_2()
                    .border_color(color(ENCOUNTER))
                    .mt_4()
                    .p_3()
                    .child(
                        row()
                            .child(
                                label(tr("GM only · Secret block"))
                                    .text_color(color(ENCOUNTER))
                                    .flex_1(),
                            )
                            .child(
                                visibility_button("show-secret", self.world.reveal).on_click(
                                    cx.listener(|v, _, _, cx| {
                                        v.world.reveal = !v.world.reveal;
                                        cx.notify();
                                    }),
                                ),
                            ),
                    )
                    .when(self.world.reveal, |b| {
                        b.child(div().mt_2().whitespace_normal().child(page.secret.clone()))
                    }),
            );
        }
        if page.doc.kind == Kind::Scene && page.image.is_some() {
            article=article.child(label("GM map preview · Review unexplored areas before sharing a copy. Only matching private journal pins can follow the map.").whitespace_normal().mt_3());
        }
        if page.image.is_some() || !page.pins.is_empty() {
            let mut map = card().relative().w_full().mt_2().overflow_hidden();
            if let Some((png, ratio)) = &page.image {
                article = article
                    .child(label(tr("GM only · Map preview may reveal unexplored areas.")).mt_4());
                map = map.aspect_ratio(*ratio).child(
                    gpui::img(std::sync::Arc::clone(png))
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(gpui::ObjectFit::Fill),
                );
            } else {
                article = article.child(label(tr("Scene schematic · Select a map note")).mt_4());
                map = map.h(px(225.));
            }
            for (i, pin) in page.pins.iter().enumerate() {
                let Some(target) = catalog.get(&pin.uuid) else {
                    continue;
                };
                let uuid = pin.uuid.clone();
                let title = format!("{} · {} · {}", i + 1, target.parent, target.name);
                map = map.child(
                    control(("scene-pin", i))
                        .absolute()
                        .left(gpui::relative(pin.x.clamp(0.04, 0.96)))
                        .top(gpui::relative(pin.y.clamp(0.08, 0.92)))
                        .ml(px(-12.))
                        .mt(px(-12.))
                        .min_w(px(24.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_lg()
                        .bg(color(ACCENT))
                        .text_color(color(BACKGROUND))
                        .child((i + 1).to_string())
                        .aria_label(title.clone())
                        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.clone())).into())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.world.open(&uuid, true, cx);
                            cx.notify();
                        })),
                );
            }
            article = article.child(map);
        } else if d.kind == Kind::Scene {
            article = article.child(
                label(tr(
                    "No visible map notes. Only the active GM can preview the full map.",
                ))
                .mt_4()
                .whitespace_normal(),
            );
        }
        let mut related = row().mt_2();
        let mut any = false;
        let mut pin_numbers: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for (i, pin) in page.pins.iter().enumerate() {
            pin_numbers
                .entry(&pin.uuid)
                .or_default()
                .push((i + 1).to_string());
        }
        for (i, id) in d.links.iter().enumerate() {
            if page.level.is_some() && !pin_numbers.contains_key(id.as_str()) {
                continue;
            }
            if let Some(doc) = catalog.get(id) {
                // Newer directories list the owner on the item as well as
                // the item on its actor. Display that relationship only once.
                if d.kind == Kind::Item && doc.kind == Kind::Actor && doc.links.contains(&d.uuid) {
                    continue;
                }
                let mut title = doc.name.clone();
                if let Some(numbers) = pin_numbers.get(id.as_str()) {
                    title = format!("{} · {} · {title}", numbers.join(", "), doc.parent);
                }
                related = related.child(link(
                    id,
                    &format!("related-{i}"),
                    &title,
                    doc.kind.icon(),
                    cx,
                ));
                any = true;
            }
        }
        if any {
            article = article
                .child(
                    label(if d.kind == Kind::Scene {
                        tr("Map notes")
                    } else if d.kind == Kind::Actor {
                        tr("Inventory")
                    } else {
                        tr("Related")
                    })
                    .mt_4(),
                )
                .child(related);
        }
        let sources = catalog.backlinks(&d.uuid);
        let count = sources.len();
        if count > 0 {
            const LIMIT: usize = 24;
            let start = page.backlink_offset.min((count - 1) / LIMIT * LIMIT);
            let mut heading = row().mt_4().child(label(if d.item_owner().is_some() {
                tr("Carried by").to_owned()
            } else {
                format!("{} · {count}", tr("Linked from"))
            }));
            for (show, offset, icon, title) in [
                (
                    start > 0,
                    start.saturating_sub(LIMIT),
                    "previous.svg",
                    tr("Previous"),
                ),
                (start + LIMIT < count, start + LIMIT, "next.svg", tr("Next")),
            ] {
                if show {
                    let uuid = d.uuid.clone();
                    heading = heading.child(
                        tool_button(("world-backlinks", offset), icon, title).on_click(
                            cx.listener(move |v, _, _, cx| {
                                if let Some(page) = &mut v.world.page
                                    && page.doc.uuid == uuid
                                {
                                    page.backlink_offset = offset;
                                    cx.notify();
                                }
                            }),
                        ),
                    );
                }
            }
            article = article.child(heading).child(row().mt_2().children(
                sources.skip(start).take(LIMIT).map(|source| {
                    link(
                        &source.uuid,
                        "backlink",
                        &source.name,
                        source.kind.icon(),
                        cx,
                    )
                }),
            ));
        }
        article
    }

    fn world_publish_review(
        &self,
        catalog: &Catalog,
        draft: &Draft,
        cx: &Context<Self>,
    ) -> AnyElement {
        let update = !draft.previous.uuid.is_empty();
        let mut options = row()
            .child(
                button("world-gm-only", tr("GM only"))
                    .when(draft.audience.is_empty(), |b| {
                        b.bg(color(SELECTED)).text_color(color(ACCENT))
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(d) = &mut v.world.draft {
                            d.audience.clear();
                        }
                        cx.notify();
                    })),
            )
            .child(
                button("world-everyone", tr("All players"))
                    .when(draft.audience.contains("*"), |b| {
                        b.bg(color(SELECTED)).text_color(color(ACCENT))
                    })
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(d) = &mut v.world.draft {
                            d.audience = BTreeSet::from(["*".into()]);
                        }
                        cx.notify();
                    })),
            );
        for player in &catalog.players {
            let id = player.id.clone();
            let active = draft.audience.contains(&id);
            options = options.child(
                button(
                    SharedString::from(format!("world-reader-{id}")),
                    format!("{} {}", if active { "☑" } else { "☐" }, player.name),
                )
                .when(active, |b| b.text_color(color(FOUNDRY)))
                .on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(d) = &mut v.world.draft {
                        d.audience.remove("*");
                        if !d.audience.remove(&id) {
                            d.audience.insert(id.clone());
                        }
                    }
                    cx.notify();
                })),
            );
        }
        let mut actions = row()
            .mt_4()
            .child(
                button("world-cancel", tr("Cancel")).on_click(cx.listener(|v, _, _, cx| {
                    v.world.draft = None;
                    v.open_notebook(cx);
                })),
            );
        if draft.checking.is_some() {
            actions = actions.child(label(tr("Checking the saved entry…")));
        } else if draft.ready(catalog) {
            actions = actions.child(
                action_button("world-confirm", "send.svg", tr("Send for GM approval"))
                    .on_click(cx.listener(|v, _, _, cx| v.send_foundry(cx))),
            );
        } else if update && draft.current.is_none() {
            actions = actions.child(label(tr("Checking the current Foundry page…")));
        } else {
            actions = actions.child(label(tr(
                "Choose a new audience. Some players are no longer available.",
            )));
        }
        let panel = |heading: &'static str,
                     title: &str,
                     text: gpui::StyledText,
                     readers: &BTreeSet<String>| {
            let who = if readers.contains("*") {
                tr("All players").to_owned()
            } else if readers.is_empty() {
                tr("GM only").to_owned()
            } else {
                catalog
                    .players
                    .iter()
                    .filter(|p| readers.contains(&p.id))
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            card()
                .p_4()
                .flex_1()
                .min_w(px(240.))
                .child(label(heading).text_color(color(ACCENT)))
                .child(
                    heading_style()
                        .mt_2()
                        .whitespace_normal()
                        .child(title.to_owned()),
                )
                .child(label(who).whitespace_normal())
                .child(div().mt_3().whitespace_normal().child(text))
        };
        let mut comparison = row().items_start().mt_4();
        let mut review = div().id("world-publish-review").size_full().overflow_y_scroll().p_6()
            .child(heading_style().child(if update {tr("Update Foundry page")} else {tr("Publish to Foundry")}))
            .child(label(format!("{} · {} · v{}",tr("Source"), draft.source.origin(),draft.source.version)).mt_2())
            .child(label(tr(quill_design::vtt::journal_destination(update))).mt_2().whitespace_normal())
            .child(label(tr("Only the title and text are sent. Review and approve in the paired GM’s Foundry window. The Notebook audience stays unchanged.")).mt_2().whitespace_normal())
            .child(div().my_3().child(tr("Who can read the page in Foundry?"))).child(options);
        if let Some(doc) = draft.target(catalog)
            && let Some(diff) = &draft.current
        {
            let readers = doc.audience.iter().cloned().collect();
            let mut changes = Vec::new();
            if doc.name != draft.source.title {
                changes.push(tr("Title"));
            }
            if diff.changed() {
                changes.push(tr("Text"));
            }
            if draft.audience != readers {
                changes.push(tr("Visible to readers"));
                review = review.child(
                    label(tr("Visibility will change. Check both audiences."))
                        .text_color(color(ACCENT))
                        .mt_3()
                        .whitespace_normal(),
                );
            }
            if !changes.is_empty() {
                review = review.child(
                    label(format!("{} · {}", tr("Changes"), changes.join(" · ")))
                        .mt_3()
                        .whitespace_normal(),
                );
            }
            comparison = comparison.child(panel(
                tr("Current Foundry page"),
                &doc.name,
                diff.text(None),
                &readers,
            ));
        }
        comparison = comparison.child(panel(
            tr("Proposed handout"),
            &draft.source.title,
            draft.current.as_ref().map_or_else(
                || gpui::StyledText::new(draft.source.body.clone()),
                |diff| diff.text(Some(&draft.source.body)),
            ),
            &draft.audience,
        ));
        review.child(comparison).child(actions).into_any_element()
    }

    pub(in crate::ui) fn world_workspace(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self
            .world
            .draft
            .as_ref()
            .is_some_and(|d| !d.source.present(self))
        {
            self.cancel_stale_handout(cx);
        }
        if self.world.search.is_none() {
            let search = field("", cx);
            let sub = cx.subscribe(&search, |v, field, _: &TextChanged, cx| {
                v.world.search_collapsed.clear();
                v.world.offset = 0;
                if v.world.tab == Kind::Events {
                    // Clearing search can be the deferred notification from
                    // jumping from a transcript into an archived event page.
                    if field.read(cx).as_str().trim().is_empty()
                        && let Some(data) = &v.transcript
                        && let Some(offset) = v.world.events.reveal_selected("", &data.binned)
                    {
                        v.world.offset = offset;
                    } else {
                        v.world.events.start_page();
                    }
                }
                cx.notify();
            });
            self.world.search = Some((search, sub));
        }
        if self.world.tab == Kind::Events {
            self.load_world_events(cx);
        }
        let w = &self.world;
        let query = w
            .search
            .as_ref()
            .map(|(s, _)| s.read(cx).as_str().trim().to_lowercase())
            .unwrap_or_default();
        let body = if let (Some(c), Some(d)) = (&w.catalog, &w.draft) {
            self.world_publish_review(c, d, cx)
        } else if w.tab == Kind::Events {
            self.world_events(&query, cx)
        } else if let Some(catalog) = &w.catalog {
            let detail = if let Some(page) = &w.page {
                self.world_detail(page, cx)
            } else {
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(label(tr("Choose a document to check access and read it.")))
                    .into_any_element()
            };
            div()
                .flex()
                .size_full()
                .child(self.world_directory(catalog, &query, cx))
                .child(detail)
                .into_any_element()
        } else if w.client.is_some() {
            div().into_any_element()
        } else {
            div().size_full().flex().items_center().justify_center().child(card().p_5().max_w(px(450.)).flex().flex_col().gap_3()
                .child(heading_style().child(tr("World disconnected")))
                .child(label(tr("Connect your paired Foundry account to browse accessible documents and refresh private links. Recorded events stay available offline.")).whitespace_normal())
                .when(w.registered,|card| card.child(button("world-offline",tr("Open offline copies")).on_click(cx.listener(|v,_,_,cx|v.connect_world(true,cx)))))
                .child(row().child(action_button("world-registration","anvil.svg",tr("Virtual tabletop"))
                    .on_click(cx.listener(|v,_,window,cx|{v.campaign_dialog(v.active,window,cx);v.campaign_section(campaign_settings::Section::Tabletop);} ))))).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .min_w_0()
            .bg(color(BACKGROUND))
            .child(self.world_header(cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .overflow_hidden()
                    .child(body),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identical_actor_names_have_separate_inventories_and_world_items() -> StorageResult<()> {
        let item = |uuid: &str, name: &str| {
            json!({
                "uuid":uuid, "name":name, "kind":"item", "access":"observer",
                "parent":if uuid.starts_with("Actor.") { "Guard" } else { "" },
                "managed":false,"links":[],"revision":"a".repeat(64)
            })
        };
        let mut c: Catalog = serde_json::from_value(json!({
            "world":"port","user":"reader","name":"Robin","gm":false,"players":[],
            "docs":[item("Actor.a.Item.z","Shield"),item("Actor.b.Item.b","Map"),
                item("Actor.a.Item.a","Axe"),item("Actor.b.Item.a","Axe"),item("Item.a","Axe")],
            "truncated":false
        }))?;
        assert!(c.validate());
        let mut world = World::default();
        let docs = c.docs.iter().collect::<Vec<_>>();
        let groups = |w: &World| {
            w.directory_rows(&docs, false)
                .into_iter()
                .map(|(d, n)| (d.uuid.as_str(), n))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            groups(&world),
            [
                ("Item.a", 0),
                ("Actor.a.Item.a", 2),
                ("Actor.a.Item.a", 0),
                ("Actor.a.Item.z", 0),
                ("Actor.b.Item.a", 2),
                ("Actor.b.Item.a", 0),
                ("Actor.b.Item.b", 0)
            ]
        );
        world.collapsed.insert("Actor.a".into());
        assert_eq!(groups(&world).len(), 5);
        assert_eq!(groups(&world)[4], ("Actor.b.Item.b", 0));
        Ok(())
    }

    #[test]
    fn duplicate_journal_names_keep_separate_books_and_page_order() -> StorageResult<()> {
        let page = |book: &str, name: &str| {
            json!({
                "uuid":format!("JournalEntry.{book}.JournalEntryPage.{name}"),
                "parent":"Guide","kind":"journal","name":name,"access":"observer",
                "managed":false,"links":[],"revision":"a".repeat(64)
            })
        };
        let mut catalog: Catalog = serde_json::from_value(json!({
            "world":"port","user":"reader","name":"Robin","gm":false,"players":[],
            "docs":[page("A","Z"),page("B","X"),page("A","A")],"truncated":false
        }))?;
        assert!(catalog.validate());
        let first = catalog
            .book_page("JournalEntry.A.JournalEntryPage.Z")
            .expect("first");
        assert_eq!(first.count, 2);
        assert_eq!(catalog.docs[first.next.expect("sibling")].name, "A");
        assert!(
            catalog
                .book_page("JournalEntry.B.JournalEntryPage.X")
                .is_none()
        );
        catalog.seq = Some(1);
        let mut rename = page("A", "Z");
        rename["name"] = json!("Renamed");
        let delta =
            serde_json::from_value(json!({"base":1,"seq":2,"remove":[],"upsert":[rename]}))?;
        catalog.apply(delta).expect("rename");
        assert_eq!(
            catalog.book_page("JournalEntry.A.JournalEntryPage.Z"),
            Some(first)
        );
        let mut world = World {
            catalog: Some(catalog),
            ..World::default()
        };
        let visible = |world: &World, search| {
            let docs = world
                .catalog
                .as_ref()
                .expect("catalog")
                .docs
                .iter()
                .collect::<Vec<_>>();
            world
                .directory_rows(&docs, search)
                .into_iter()
                .map(|(doc, count)| {
                    if count == 0 {
                        doc.name.clone()
                    } else {
                        count.to_string()
                    }
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(visible(&world, false), ["2", "1"]);
        assert_eq!(visible(&world, true), ["2", "Renamed", "A", "1", "X"]);
        world.toggle_books(false, false);
        assert_eq!(visible(&world, false), ["2", "Renamed", "A", "1", "X"]);
        world.toggle_books(false, true);
        assert_eq!(visible(&world, false), ["2", "1"]);
        world.document_unavailable(false);
        assert!(world.catalog.is_some() && world.notice.is_some());
        Ok(())
    }
}
