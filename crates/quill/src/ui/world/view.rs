use super::*;

pub(super) const PAGE: usize = 100;

fn expiry(end: i64) -> String {
    chrono::DateTime::from_timestamp(end, 0)
        .map(|t| {
            t.with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M %Z")
                .to_string()
        })
        .unwrap_or_default()
}

fn row() -> Div {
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
            links = links.child(link(&doc.uuid, section, &doc.name, doc.kind.icon(), cx).w_full());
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
            .child(glyph("link.svg", 18., FOUNDRY))
            .child(heading(tr("Foundry VTT")))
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
                    .text_color(color(FOUNDRY)),
                )
            })
            .child(div().flex_1());
        if self.can_publish_foundry() && w.draft.is_none() {
            bar = bar.child(
                action_button("world-publish", "export.svg", tr("Publish from Notebook"))
                    .on_click(cx.listener(|v, _, _, cx| v.open_notebook(cx))),
            );
        }
        if !busy && w.catalog.is_some() && w.draft.is_none() {
            bar = bar.child(
                icon_button("world-refresh", "refresh.svg", tr("Refresh")).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.world.refresh();
                        cx.notify();
                    },
                )),
            );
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
            .px_4()
            .pb_2()
            .bg(color(SIDEBAR))
            .flex_none()
            .border_b_1()
            .border_color(color(BORDER));
        for kind in Kind::TABS {
            if kind == Kind::Packs && w.catalog.as_ref().is_none_or(|c| !c.has_packs()) {
                continue;
            }
            let active = w.tab == kind;
            tabs = tabs.child(
                control(SharedString::from(format!("world-tab-{}", kind.label())))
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
                    .child(kind.label())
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
                tabs = tabs.child(label(status)).child(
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
        let mut header = div().flex().flex_col().flex_none().child(bar).child(tabs);
        let offline = w.catalog.as_ref().is_some_and(|c| c.offline);
        if offline && let Some(end) = w.catalog.as_ref().and_then(|c| c.expires) {
            header = header.child(
                row()
                    .px_4()
                    .py_1()
                    .child(
                        label(format!(
                            "{} · {}",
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
                        icon_button("world-close-notice", "close.svg", tr("Dismiss")).on_click(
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
                body.child(input("world-search", field, tr("Search…")).flex_none())
            })
            .when(self.world.tab == Kind::Events, |body| {
                body.child(row().child(label(tr("Recorded events")).flex_1()).child(
                    icon_button("update-events", "refresh.svg", tr("Refresh")).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.world.events = Default::default();
                            cx.notify();
                        }),
                    ),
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
                        icon_button("world-prev", "previous.svg", tr("Previous")).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.world.offset = v.world.offset.saturating_sub(PAGE);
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
                    f.child(icon_button("world-next", "next.svg", tr("Next")).on_click(
                        cx.listener(|v, _, _, cx| {
                            v.world.offset += PAGE;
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
                w.tab.label(),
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
                        || d.name.to_lowercase().contains(query)
                        || d.parent.to_lowercase().contains(query)
                        || d.subtype
                            .is_some_and(|k| k.label().to_lowercase().contains(query)))
            })
            .collect();
        let mut last = "";
        for d in docs.iter().skip(w.offset).take(PAGE) {
            let collapsed = query.is_empty() && w.collapsed.contains(&d.parent);
            if !d.parent.is_empty() && last != d.parent {
                let group = d.parent.clone();
                last = &d.parent;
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
                        .child(glyph("folder.svg", 14., MUTED))
                        .child(label(d.parent.clone()).truncate())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if !v.world.collapsed.remove(&group) {
                                v.world.collapsed.insert(group.clone());
                            }
                            cx.notify();
                        })),
                );
            }
            if collapsed {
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
                    .child(div().min_w_0().flex_1().truncate().child(d.name.clone()))
                    .when_some(d.subtype, |row, kind| {
                        row.child(label(kind.label()).text_size(px(11.)).truncate())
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
            .child(self.world_pagination(docs.len(), cx))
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
            strip = strip.child(icon_button("world-back", "back.svg", tr("Back")).on_click(
                cx.listener(|v, _, _, cx| {
                    if v.world.pending.is_none()
                        && let Some(id) = v.world.back.pop()
                    {
                        v.world.open(&id, false, cx);
                    }
                    cx.notify();
                }),
            ));
        }
        strip = strip
            .child(glyph(d.kind.icon(), 15., FOUNDRY))
            .child(
                label(if d.parent.is_empty() {
                    d.kind.label().to_owned()
                } else {
                    d.parent.clone()
                })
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
                .filter(|end| *end > chrono::Utc::now().timestamp())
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
                    .text_size(px(16.))
                    .line_height(px(25.))
                    .child(body),
            );
        }
        article.pb_6().child(self.world_related(catalog, page, cx))
    }

    fn world_title(&self, catalog: &Catalog, page: &Page, cx: &Context<Self>) -> Div {
        let d = &page.doc;
        let mut article = div().child(
            heading_style()
                .id("document-title")
                .role(Role::Heading)
                .aria_level(1)
                .text_size(px(25.))
                .line_height(px(32.))
                .whitespace_normal()
                .child(d.name.clone()),
        );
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
                        d.kind.label().to_owned()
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
                                links.saved.remove(&uuid);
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
            if catalog.gm && d.kind == Kind::Journal && !page.text.trim().is_empty() {
                let uuid = d.uuid.clone();
                explain=explain.child(label(tr("A private copy keeps the page text without secret blocks, even if access changes.")).whitespace_normal());
                actions =
                    actions.child(button("world-save-note", tr("Copy to Notebook")).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.world.read(&uuid, Intent::Copy);
                            cx.notify();
                        }),
                    ));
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
            && matches!(d.kind, Kind::Journal | Kind::Item)
        {
            article = article.child(
                div()
                    .mt_4()
                    .whitespace_normal()
                    .text_size(px(16.))
                    .line_height(px(25.))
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
                                button(
                                    "show-secret",
                                    if self.world.reveal {
                                        tr("Hide")
                                    } else {
                                        tr("Reveal")
                                    },
                                )
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        v.world.reveal = !v.world.reveal;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .when(self.world.reveal, |b| {
                        b.child(div().mt_2().whitespace_normal().child(page.secret.clone()))
                    }),
            );
        }
        if !page.pins.is_empty() {
            let mut map = card().relative().w_full().h(px(225.)).mt_2();
            for (i, pin) in page.pins.iter().enumerate() {
                let Some(target) = catalog.get(&pin.uuid) else {
                    continue;
                };
                let uuid = pin.uuid.clone();
                map = map.child(
                    control(("scene-pin", i))
                        .absolute()
                        .left(gpui::relative(pin.x * 0.90))
                        .top(gpui::relative(pin.y * 0.84))
                        .rounded_lg()
                        .bg(color(ACCENT))
                        .text_color(color(BACKGROUND))
                        .child((i + 1).to_string())
                        .aria_label(target.name.clone())
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.world.open(&uuid, true, cx);
                            cx.notify();
                        })),
                );
            }
            article = article
                .child(label(tr("Scene schematic · Select a map note")).mt_4())
                .child(map);
        }
        let mut related = row().mt_2();
        let mut any = false;
        for (i, id) in d.links.iter().enumerate() {
            if let Some(doc) = catalog.get(id) {
                let mut title = doc.name.clone();
                if let Some(index) = page.pins.iter().position(|pin| &pin.uuid == id) {
                    title = format!("{} · {title}", index + 1);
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
                    } else {
                        tr("Related")
                    })
                    .mt_4(),
                )
                .child(related);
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
        if catalog.valid_audience(&draft.audience) {
            actions = actions.child(
                action_button("world-confirm", "send.svg", tr("Send for GM approval"))
                    .on_click(cx.listener(|v, _, _, cx| v.send_foundry(cx))),
            );
        } else {
            actions = actions.child(label(tr(
                "Choose a new audience. Some players are no longer available.",
            )));
        }
        div().id("world-publish-review").size_full().overflow_y_scroll().p_6()
        .child(heading_style().child(if update {tr("Update Foundry page")}else{tr("Publish to Foundry")}))
        .child(label(tr("Only the title and text are sent. Review and approve in the paired GM’s Foundry window. The Notebook audience stays unchanged.")).mt_2().whitespace_normal())
        .child(div().my_3().child(tr("Who can read the page in Foundry?"))).child(options)
        .child(card().p_4().mt_4().child(heading_style().child(draft.title.clone()))
            .child(div().mt_2().whitespace_normal().child(draft.body.clone())))
        .child(actions).into_any_element()
    }

    pub(in crate::ui) fn world_workspace(&mut self, cx: &mut Context<Self>) -> AnyElement {
        if self.world.search.is_none() {
            let search = field("", cx);
            let sub = cx.subscribe(&search, |v, _, _: &TextChanged, cx| {
                v.world.offset = 0;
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
                .child(row().child(action_button("world-registration","settings.svg",tr("Campaign Settings"))
                    .on_click(cx.listener(|v,_,window,cx|v.campaign_dialog(v.active,window,cx))))
                    .child(button("world-history",tr("Events")).on_click(cx.listener(|v,_,_,cx|{v.world.select_tab(Kind::Events,cx);cx.notify();}))))).into_any_element()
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
