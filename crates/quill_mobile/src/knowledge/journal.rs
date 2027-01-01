//! Campaign journal and Notebook in a single phone-sized reading column.
use super::*;

fn ownership(e: &Entry) -> &'static str {
    if e.shared {
        tr("Server copy")
    } else {
        tr("Private on this device")
    }
}

pub(super) fn metadata(e: &Entry) -> Div {
    let state = ownership(e);
    let day = if e.date.is_empty() {
        &e.created
    } else {
        &e.date
    };
    row()
        .child(
            label(if e.shared && e.handout_copy {
                tr("Handout").to_owned()
            } else {
                e.category.clone()
            })
            .text_color(rgb(e.tint())),
        )
        .when_some(e.audience_label.filter(|_| e.shared), |v, name| {
            v.child(label(tr(name)))
        })
        .child(label(format!("· {state}")))
        .when(e.shared && e.unread > 0, |v| {
            v.child(
                label(format!("{} · {}", tr("Unread"), e.unread)).text_color(rgb(colours().accent)),
            )
        })
        .when(!day.is_empty(), |v| v.child(label(format!("· {day}"))))
        .when(e.category != "Notebook", |v| {
            v.child(
                label(e.status.clone()).text_color(rgb(if e.status == STATUSES[4] {
                    colours().encounter
                } else {
                    colours().secondary
                })),
            )
        })
}

fn filtered_label(index: Option<usize>, options: &[&str], fallback: &'static str) -> String {
    index
        .and_then(|i| options.get(i))
        .copied()
        .unwrap_or(fallback)
        .into()
}

fn clear_selection(r: &mut Reader) {
    r.knowledge.mentions = None;
    r.knowledge.secret_confirmation = None;
    r.knowledge.selected = None;
    r.knowledge.deleting = false;
    r.knowledge.sharing = false;
}

impl Reader {
    pub(super) fn journal(&self, cx: &Context<Self>) -> Div {
        if self.knowledge.update.is_some() && !self.visible_campaign() {
            return stack()
                .child(label("Reconnect to review this server copy."))
                .child(action(
                    "discard-update",
                    tr("Discard draft"),
                    false,
                    cx,
                    |r| {
                        r.knowledge.update = None;
                        r.knowledge.input = None;
                        clear_selection(r);
                    },
                ));
        }
        if let Some(entry) = self.selected_entry() {
            if self.knowledge.sharing {
                return self.share_panel(entry, cx);
            }
            if let Some(jump) = &self.knowledge.alert {
                return self.read_alert(entry, jump, cx);
            }
            return self.journal_detail(entry, cx);
        }
        let k = &self.knowledge;
        let mut entries = self.filtered();
        if k.notebook {
            entries.retain(|e| {
                e.category == "Notebook" && (!k.handouts_only || (e.shared && e.handout_copy))
            });
        }
        let server_only =
            k.server_entries_only && self.remote && self.state.status == Status::Connected;
        if server_only {
            entries.retain(|e| e.shared);
        }
        let unread = entries
            .iter()
            .filter(|e| e.shared)
            .fold(0u64, |n, e| n.saturating_add(e.unread));
        if k.unread_only && self.visible_campaign() {
            entries.retain(|e| e.shared && e.unread > 0);
        }
        let collection = k.collection.and_then(|i| CATEGORIES.get(i));
        let status = k.status.and_then(|i| STATUSES.get(i));
        let counts = CATEGORIES.map(|name| entries.iter().filter(|e| e.category == name).count());
        let all = entries.len();
        entries.retain(|e| {
            collection.is_none_or(|c| e.category == *c) && status.is_none_or(|s| e.status == *s)
        });
        let mut body = stack().child(
            row()
                .when(k.notebook, |v| {
                    v.children([(false, "All"), (true, "Handouts")].into_iter().map(
                        |(handouts, name)| {
                            action(
                                ("notebook-filter", usize::from(handouts)),
                                tr(name),
                                k.handouts_only == handouts,
                                cx,
                                move |r| {
                                    r.knowledge.handouts_only = handouts;
                                    r.knowledge.offset = 0;
                                },
                            )
                        },
                    ))
                })
                .when(!k.notebook, |v| {
                    v.child(action(
                        "journal-filters",
                        if k.filters {
                            "Hide filters"
                        } else {
                            "Collections"
                        },
                        k.filters,
                        cx,
                        |r| r.knowledge.filters = !r.knowledge.filters,
                    ))
                })
                .when(
                    self.visible_campaign() && (k.unread_only || unread > 0),
                    |v| {
                        v.child(
                            action(
                                "only-unread",
                                format!("{} · {unread}", tr("Unread")),
                                k.unread_only,
                                cx,
                                |r| {
                                    r.knowledge.unread_only = !r.knowledge.unread_only;
                                    r.knowledge.offset = 0;
                                },
                            )
                            .aria_selected(k.unread_only),
                        )
                    },
                ),
        );
        if server_only {
            body = body.child(row().child(label("Server entries")).child(action(
                "show-all-entries",
                "Show all",
                false,
                cx,
                |r| {
                    r.knowledge.server_entries_only = false;
                    r.knowledge.offset = 0;
                },
            )));
        }
        if k.filters {
            let category = |idx: Option<usize>, count| {
                let name = filtered_label(idx, &CATEGORIES, "All entries");
                action(
                    ("journal-collection", idx.unwrap_or(CATEGORIES.len())),
                    format!("{name}  {count}"),
                    k.collection == idx,
                    cx,
                    move |r| {
                        r.knowledge.collection = idx;
                        r.knowledge.offset = 0;
                    },
                )
            };
            let state = |idx: Option<usize>| {
                action(
                    ("journal-status", idx.unwrap_or(STATUSES.len())),
                    filtered_label(idx, &STATUSES, "All"),
                    k.status == idx,
                    cx,
                    move |r| {
                        r.knowledge.status = idx;
                        r.knowledge.offset = 0;
                    },
                )
            };
            body = body
                .child(
                    row().child(category(None, all)).children(
                        counts
                            .into_iter()
                            .enumerate()
                            .map(|(i, n)| category(Some(i), n)),
                    ),
                )
                .child(label("Status"))
                .child(
                    row()
                        .child(state(None))
                        .children((0..STATUSES.len()).map(|i| state(Some(i)))),
                );
        }
        let summary = format!(
            "{}  ·  {}  ·  {}",
            filtered_label(k.collection, &CATEGORIES, "All entries"),
            filtered_label(k.status, &STATUSES, "All statuses"),
            entries.len()
        );
        if !k.notebook {
            body = body.child(label(summary));
        }
        if entries.is_empty() {
            return body.child(
                card()
                    .when(self.show_first_note(), |v| {
                        v.child(action("first-note", "+ Note", true, cx, |r| {
                            r.new_entry("Notebook", STATUSES[0])
                        }))
                    })
                    .child(if k.notebook && k.handouts_only {
                        "No matching handouts."
                    } else if k.notebook {
                        "No matching notes."
                    } else if k.entries.is_empty() {
                        "Start a journal entry or note. A transcript is optional."
                    } else {
                        "No matching entries. Try clearing the search or filters."
                    })
                    .when(k.collection.is_some() || k.status.is_some(), |v| {
                        v.child(action(
                            "clear-collection",
                            "Clear filters",
                            false,
                            cx,
                            |r| {
                                r.knowledge.collection = None;
                                r.knowledge.status = None;
                                r.knowledge.offset = 0;
                            },
                        ))
                    }),
            );
        }
        const SIZE: usize = 12;
        let page = (k.offset / SIZE).min((entries.len() - 1) / SIZE);
        body.children(page_controls(
            page,
            entries.len().div_ceil(SIZE),
            cx,
            |k, i| k.offset = i * SIZE,
        ))
        .children(
            entries
                .iter()
                .skip(page * SIZE)
                .take(SIZE)
                .enumerate()
                .map(|(i, e)| {
                    let id = e.id.clone();
                    card()
                        .id(("journal-reader", i))
                        .role(Role::Button)
                        .aria_label(if e.shared && e.unread > 0 {
                            format!(
                                "{} · {} · {} {}",
                                e.title,
                                ownership(e),
                                tr("Unread"),
                                e.unread
                            )
                        } else {
                            format!("{} · {}", e.title, ownership(e))
                        })
                        .children(self.cover(e, 94.))
                        .child(metadata(e))
                        .child(title(e.title.clone()).text_size(px(19.)).line_clamp(2))
                        .child(label(e.preview()).line_clamp(3))
                        .on_click(cx.listener(move |r, _, _, cx| {
                            r.read_entry(id.clone());
                            cx.notify();
                        }))
                }),
        )
    }

    fn journal_detail(&self, entry: &Entry, cx: &Context<Self>) -> Div {
        let k = &self.knowledge;
        let server = &self.state.shared;
        let same_campaign = self.remote && self.campaign.as_ref() == Some(&server.campaign);
        let mut toolbar = row()
            .child(action(
                "journal-close",
                "‹ Entries",
                false,
                cx,
                clear_selection,
            ))
            .when(!entry.shared, |v| {
                let id = entry.id.clone();
                v.child(action("journal-edit", tr("Edit"), false, cx, |r| {
                    r.knowledge.deleting = false;
                    r.knowledge.source_query.clear();
                    r.knowledge.source_offset = 0;
                    r.knowledge.suggestions = None;
                    r.knowledge.draft = r.selected_entry().filter(|e| !e.shared).cloned();
                }))
                .child(action(
                    "template",
                    tr("Use as template"),
                    false,
                    cx,
                    move |r| r.template_from(&id),
                ))
            })
            .when(self.can_copy(entry), |v| {
                v.child(action("journal-copy", "Copy", false, cx, |r| {
                    r.set_tab(Tab::Transfer)
                }))
            });
        if entry.shared
            && self.visible_campaign()
            && !server.busy
            && let Some(id) = entry.id.strip_prefix("shared:")
            && server.can_update(id, entry.version)
        {
            let id = id.to_owned();
            let version = entry.version;
            toolbar = toolbar.child(action(
                "update-publication",
                tr("Edit entry"),
                true,
                cx,
                move |r| r.begin_update(&id, version),
            ));
        }
        toolbar = toolbar.children(self.peer_button(entry, cx));
        if !entry.shared && self.visible_campaign() && server.writable && !server.busy {
            let id = entry.id.clone();
            let text = if entry.binding.is_some() {
                "Review private copy"
            } else {
                "Link private copy"
            };
            toolbar = toolbar.child(action("journal-link-private", text, false, cx, move |r| {
                r.start_private_review(&id);
            }));
        }
        if !entry.shared && same_campaign && server.writable {
            toolbar = toolbar.child(action("journal-share", "Share", true, cx, |r| {
                // Stage edits to a private note only on a separate outbound copy.
                r.knowledge.update = r
                    .selected_entry()
                    .filter(|e| !e.shared && e.category == "Notebook")
                    .map(|e| quill_sync::SharedMaterial {
                        id: e.id.clone(),
                        kind: "note".into(),
                        title: e.title.clone(),
                        text: e.text.clone(),
                        ..Default::default()
                    });
                r.knowledge.citation = None;
                r.knowledge.sharing = true;
                r.knowledge.include_cover = false;
                r.knowledge.handout = false;
                r.knowledge.deleting = false;
                r.knowledge.audience = 0;
                r.knowledge.recipients.clear();
            }));
        }
        let links = k
            .entries
            .iter()
            .filter(|e| entry.shared == e.shared && e.id != entry.id && entry.links.contains(&e.id))
            .collect::<Vec<_>>();
        let mut body =
            stack()
                .child(toolbar)
                .child(metadata(entry))
                .when(!entry.server_tags.is_empty(), |d| {
                    d.child(row().children(
                        entry.server_tags.iter().map(|tag| {
                            label(format!("#{tag}")).text_color(rgb(colours().secondary))
                        }),
                    ))
                })
                .child(
                    title(entry.title.clone())
                        .id("entry-heading")
                        .role(Role::Heading)
                        .aria_level(1)
                        .aria_label(format!(
                            "{} · {} · {}",
                            entry.title,
                            ownership(entry),
                            entry.category
                        ))
                        .text_size(px(25.)),
                )
                .children(self.alert_links(entry, cx))
                .children(self.cover(entry, 150.))
                .child(self.render_body(&entry.text, Some((entry, &links)), cx));
        if entry.shared
            && self.visible_campaign()
            && let Some(id) = entry.id.strip_prefix("shared:")
            && let Some(material) = server
                .items
                .iter()
                .find(|m| m.id == id && m.version == entry.version)
        {
            if material.has_image && material.image.is_none() && !server.busy {
                let id = id.to_owned();
                let version = material.version;
                body = body.child(action(
                    "view-server-image",
                    tr("View image"),
                    false,
                    cx,
                    move |r| {
                        if r.visible_campaign()
                            && r.selected_entry().is_some_and(|e| {
                                e.id.strip_prefix("shared:") == Some(&id) && e.version == version
                            })
                            && let Some(c) = &r.client
                        {
                            c.material_image(&id, version);
                        }
                    },
                ));
            }
            // Never add server secrets to Entry, its searchable text, citations,
            // transfer snapshots, Markdown, or the private journal cache.
            for (i, block) in material.secrets.iter().enumerate() {
                if !block.revealed && server.role != "owner" {
                    continue;
                }
                let status = if block.revealed {
                    "Visible to readers"
                } else {
                    "Hidden from players"
                };
                let verb = tr(if block.revealed { "Hide" } else { "Reveal" });
                let mut section = card()
                    .border_l_2()
                    .border_color(rgb(0xba91ff))
                    .child(label(tr("Secret block")).text_color(rgb(colours().text)))
                    .child(label(tr(status)))
                    .child(
                        div()
                            .id(("visible-secret", i))
                            .role(Role::Label)
                            .aria_label(format!(
                                "{} · {} · {}",
                                tr("Secret block"),
                                tr(status),
                                block.text
                            ))
                            .child(block.text.clone()),
                    );
                if let Some(change) =
                    self.state
                        .secret_change(id, entry.version, block.id, !block.revealed)
                {
                    if k.secret_confirmation.as_ref() == Some(&change) {
                        let selected = entry.id.clone();
                        section = section.child(
                            row()
                                .child(action(
                                    ("confirm-secret", i),
                                    format!("{} · {verb}", tr("Confirm")),
                                    true,
                                    cx,
                                    move |r| {
                                        if r.knowledge.secret_confirmation.take().as_ref()
                                            == Some(&change)
                                            && r.visible_campaign()
                                            && !r.state.shared.busy
                                            && r.knowledge.selected.as_ref() == Some(&selected)
                                            && let Some(client) = &r.client
                                        {
                                            client.apply_secret_change(change.clone());
                                        }
                                    },
                                ))
                                .child(action(
                                    ("cancel-secret", i),
                                    tr("Cancel"),
                                    false,
                                    cx,
                                    |r| r.knowledge.secret_confirmation = None,
                                )),
                        );
                    } else {
                        let icon = if block.revealed {
                            Glyph::Eye
                        } else {
                            Glyph::EyeClosed
                        };
                        section = section.child(
                            action_base(
                                ("toggle-secret", i),
                                format!("{} · {verb}", tr(status)),
                                false,
                                cx,
                                move |r| r.knowledge.secret_confirmation = Some(change.clone()),
                            )
                            .child(Controls::new(colours(), 1.).glyph(
                                icon.path(),
                                24.,
                                colours().text,
                            )),
                        );
                    }
                }
                body = body.child(section);
            }
        }
        {
            let incoming = k
                .entries
                .iter()
                .filter(|e| {
                    e.shared == entry.shared && e.id != entry.id && e.links.contains(&entry.id)
                })
                .collect::<Vec<_>>();
            body = body.child(
                row()
                    .child(title("Connections").text_size(px(18.)).flex_1())
                    .child(action("journal-graph", "Graph", false, cx, |r| {
                        r.set_tab(Tab::Graph)
                    })),
            );
            if !entry.shared && links.is_empty() && incoming.is_empty() && entry.sources.is_empty()
            {
                body = body.child(label("Edit this entry to link a source."));
            }
            for (caption, items) in [("Links to", links), ("Linked from", incoming)] {
                if !items.is_empty() {
                    body = body.child(label(caption)).child(row().children(
                        items.into_iter().enumerate().map(|(i, other)| {
                            let key = other.id.clone();
                            action((caption, i), other.title.clone(), false, cx, move |r| {
                                r.read_entry(key.clone())
                            })
                        }),
                    ));
                }
            }
        }
        if !entry.sources.is_empty() {
            body = body.child(label("Sources"));
            for (i, source) in entry.sources.iter().enumerate() {
                if source.session.is_empty() && !source.key.starts_with("ref:") {
                    body = body.child(label(source.label.clone()));
                    continue;
                }
                let s = source.clone();
                body = body.child(action(
                    ("journal-source", i),
                    source.label.clone(),
                    false,
                    cx,
                    move |r| r.follow_source(s.clone()),
                ));
            }
        }
        body = body
            .children(self.unlinked_mentions(entry, cx))
            .child(self.discussion(entry, cx));
        if entry.shared {
            return body;
        }
        if k.deleting {
            let key = entry.id.clone();
            let cancel = action("journal-cancel", "Cancel", false, cx, |r| {
                r.knowledge.deleting = false
            });
            let remove = action("journal-remove", "Delete entry", true, cx, move |r| {
                if r.knowledge.deleting
                    && r.selected_entry().is_some_and(|e| !e.shared && e.id == key)
                    && r.save_entries(without_entry(&r.knowledge.entries, &key))
                {
                    clear_selection(r);
                    r.knowledge.pages = Pages::default();
                }
            });
            body.child(card()
                .child("Delete this private entry, its discussion and links to it? Server copies will remain.")
                .child(row().child(cancel).child(remove)))
        } else {
            body.child(action("journal-delete", "Delete…", false, cx, |r| {
                r.knowledge.deleting = true
            }))
        }
    }
}

// A private deletion cannot withdraw server content, even if an ID matches.
fn without_entry(entries: &[Entry], id: &str) -> Vec<Entry> {
    entries
        .iter()
        .filter(|e| e.shared || e.id != id)
        .cloned()
        .map(|mut e| {
            if !e.shared {
                e.links.retain(|key| key != id);
            }
            e
        })
        .collect()
}

pub(super) fn page_controls(
    page: usize,
    count: usize,
    cx: &Context<Reader>,
    go: fn(&mut Knowledge, usize),
) -> Option<Div> {
    (count > 1).then(|| {
        row()
            .justify_center()
            .when(page > 0, |v| {
                v.child(action("journal-prev", "Previous", false, cx, move |r| {
                    go(&mut r.knowledge, page - 1)
                }))
            })
            .child(label(format!("{} / {}", page + 1, count)))
            .when(page + 1 < count, |v| {
                v.child(action("journal-next", "Next", false, cx, move |r| {
                    go(&mut r.knowledge, page + 1)
                }))
            })
    })
}

// Bound each render even for a large import consisting of a single paragraph.
// Break between lines when practical and always at a UTF-8 boundary.
pub(super) fn sections(mut text: &str) -> Vec<&str> {
    const LIMIT: usize = 10_000;
    let mut pages = Vec::new();
    while !text.is_empty() {
        let prefix = &text[..text.floor_char_boundary(LIMIT)];
        let end = prefix
            .match_indices('\n')
            .nth(59)
            .map(|(i, _)| i + 1)
            .or_else(|| {
                (prefix.len() < text.len())
                    .then(|| prefix.rfind('\n'))
                    .flatten()
                    .map(|n| n + 1)
            })
            .unwrap_or(prefix.len());
        pages.push(&text[..end]);
        text = &text[end..];
    }
    pages
}

impl Reader {
    /// A draft has no authorised navigation context. Show the same formatting
    /// as a saved entry without resolving links or fetching illustrations.
    pub(super) fn draft_text(&self, text: &str, cx: &Context<Self>) -> Div {
        self.render_body(text, None, cx)
    }

    fn render_body(
        &self,
        text: &str,
        reading: Option<(&Entry, &[&Entry])>,
        cx: &Context<Self>,
    ) -> Div {
        let pages = sections(text);
        let links = reading.map_or(&[][..], |(_, links)| links);
        let page = self.knowledge.body_page.min(pages.len().saturating_sub(1));
        let mut targets = links
            .iter()
            .map(|e| (e.title.as_str(), e.id.as_str()))
            .collect::<Vec<_>>();
        targets.sort_by_key(|e| std::cmp::Reverse(e.0.len()));
        let mut body = stack()
            .text_size(px(self.prefs.text_size()))
            .line_height(px(self.prefs.text_size() * 1.48))
            .children(page_controls(page, pages.len(), cx, |k, index| {
                k.body_page = index
            }));
        let Some(section) = pages.get(page) else {
            return body;
        };
        let pictures = if let Some((entry, _)) = reading
            && entry.shared
            && self.visible_campaign()
        {
            self.state
                .shared
                .items
                .iter()
                .find(|m| {
                    entry.id.strip_prefix("shared:") == Some(&m.id) && m.version == entry.version
                })
                .map(|m| m.images.as_slice())
                .unwrap_or_default()
        } else {
            &[]
        };
        let mut layout = illustrations::Layout::new(pictures, &pages[..page]);
        for (index, line) in section.lines().enumerate() {
            if let Some((slot, picture)) = layout.take(line) {
                if let (Some((entry, _)), Some(picture)) = (reading, picture) {
                    body = body.child(self.illustration(entry, slot, picture, cx));
                }
                continue;
            }
            if line.trim().is_empty() {
                continue;
            }
            let (element, content) = if let Some(t) = line
                .strip_prefix("# ")
                .or_else(|| line.strip_prefix("## "))
                .or_else(|| line.strip_prefix("### "))
            {
                let size = self.prefs.text_size()
                    + if line.starts_with("# ") {
                        7.
                    } else if line.starts_with("## ") {
                        4.
                    } else {
                        2.
                    };
                (
                    div()
                        .font_family("Noto Serif")
                        .font_weight(FontWeight::BOLD)
                        .text_size(px(size))
                        .line_height(px(size + 7.))
                        .mt_2(),
                    t,
                )
            } else if let Some(q) = line.strip_prefix("> ") {
                (
                    div()
                        .bg(rgb(colours().panel))
                        .border_l_2()
                        .border_color(rgb(colours().accent))
                        .italic()
                        .p_2(),
                    q,
                )
            } else if let Some((box_mark, task)) = quill_design::composer::task_preview(line) {
                // The Android reader font lacks ballot boxes. Use the
                // shared tick and expose the state without a fake control.
                let done = box_mark == "☑";
                let size = self.prefs.text_size();
                let mark = div()
                    .id(("journal-task", index))
                    .role(Role::Label)
                    .aria_label(format!(
                        "{} · {}",
                        tr("Task"),
                        tr(if done { "Completed" } else { "Pending" })
                    ))
                    .flex_none()
                    .mt(px(size * 0.23))
                    .size(px(size))
                    .rounded_sm()
                    .border_1()
                    .border_color(rgb(colours().accent))
                    .when(done, |view| {
                        view.child(Controls::new(colours(), 1.).glyph(
                            Glyph::Check.path(),
                            size - 2.,
                            colours().accent,
                        ))
                    });
                (div().flex().gap_2().pl_2().child(mark), task)
            } else if let Some(bullet) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* "))
            {
                (div().flex().pl_2().child("• "), bullet)
            } else {
                (div(), line)
            };
            let (text, mut spans) = rules::inline_links(content, &targets);
            let (plain, emphasis) = rules::emphasis(&text, &mut spans);
            if spans.is_empty() && emphasis.is_empty() {
                body = body.child(element.child(gpui::text!(id = ("journal-body", index), plain)));
                continue;
            }
            // StyledText has no accessibility ID. The containing element speaks
            // the rendered text, including the human-readable wiki aliases.
            let element = element
                .id(("journal-body", index))
                .role(Role::Label)
                .aria_label(plain.clone());
            let styles = emphasis.into_iter().map(|(range, bold)| {
                (
                    range,
                    gpui::HighlightStyle {
                        font_weight: bold.then_some(FontWeight::BOLD),
                        font_style: (!bold).then_some(gpui::FontStyle::Italic),
                        ..Default::default()
                    },
                )
            });
            let styled = gpui::StyledText::new(plain).with_highlights(gpui::combine_highlights(
                styles,
                spans.iter().map(|(range, _)| {
                    (
                        range.clone(),
                        gpui::HighlightStyle {
                            color: Some(rgb(colours().accent).into()),
                            underline: Some(gpui::UnderlineStyle {
                                thickness: px(1.),
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                    )
                }),
            ));
            let Some((entry, _)) = reading.filter(|_| !spans.is_empty()) else {
                body = body.child(element.child(styled));
                continue;
            };
            let ranges = spans.iter().map(|(range, _)| range.clone()).collect();
            let ids: Vec<_> = spans.into_iter().map(|(_, id)| id.to_owned()).collect();
            let source = entry.id.clone();
            let version = entry.version;
            let interactive = gpui::InteractiveText::new(("journal-text", index), styled).on_click(
                ranges,
                cx.processor(move |r, i: usize, _, cx| {
                    if let Some(id) = ids.get(i)
                        && r.page == Page::Knowledge
                        && r.knowledge.tab == Tab::Journal
                        && r.selected_entry().is_some_and(|source_entry| {
                            source_entry.id == source
                                && source_entry.version == version
                                && source_entry.links.contains(id)
                                && r.knowledge
                                    .entries
                                    .iter()
                                    .any(|e| &e.id == id && e.shared == source_entry.shared)
                        })
                    {
                        r.read_entry(id.clone());
                        cx.notify();
                    }
                }),
            );
            body = body.child(element.child(interactive));
        }
        if page + 1 == pages.len()
            && let Some((entry, _)) = reading
        {
            for (slot, picture) in layout.remaining() {
                body = body.child(self.illustration(entry, slot, picture, cx));
            }
        }
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_secrets_never_enter_phone_journal_fields_or_transfers() {
        let mut item = quill_sync::SharedMaterial {
            title: "Demo".into(),
            text: "Public".into(),
            kind: "note".into(),
            secrets: vec![quill_sync::material_protocol::SecretBlock {
                id: Uuid::new_v4(),
                text: "Confidential".into(),
                revealed: false,
            }],
            ..Default::default()
        };
        for revealed in [false, true] {
            item.secrets[0].revealed = revealed;
            let entry = Entry::server(&item, "demo");
            assert_eq!(entry.text, "Public");
            assert!(
                !serde_json::to_string(&entry)
                    .expect("phone entry")
                    .contains("Confidential")
            );
            assert!(!format!("{item:?}").contains("Confidential"));
        }
    }

    #[test]
    fn private_removal_cleans_only_private_backlinks() {
        let target = Entry {
            id: "one".into(),
            ..Default::default()
        };
        let other = Entry {
            id: "two".into(),
            links: vec!["one".into(), "third".into()],
            ..Default::default()
        };
        let shared = Entry {
            shared: true,
            ..other.clone()
        };
        let after = without_entry(&[target, other, shared], "one");
        assert_eq!(after.len(), 2);
        assert_eq!(after[0].links, ["third"]);
        assert_eq!(after[1].links, ["one", "third"]);
    }

    #[test]
    fn journal_sections_preserve_long_multibyte_lines() {
        let long = format!("{}{}", "Map\r\n".repeat(64), "🌍日".repeat(13000));
        let parts = sections(&long);
        assert_eq!(parts.concat(), long);
        assert!(
            parts
                .iter()
                .all(|p| p.len() <= 10_000 && p.lines().count() <= 60)
        );
    }

    #[test]
    fn emphasis_keeps_the_visible_unicode_link_clickable() {
        let (source, mut links) =
            rules::inline_links("**[[Signal|灯]]** at *dusk* by Signal", &[("Signal", 1)]);
        let (plain, styles) = rules::emphasis(&source, &mut links);
        assert_eq!(plain, "灯 at dusk by Signal");
        assert_eq!(&plain[styles[0].0.clone()], "灯");
        assert!(styles[0].1);
        assert_eq!(&plain[styles[1].0.clone()], "dusk");
        assert!(!styles[1].1);
        assert_eq!(&plain[links[0].0.clone()], "灯");
        assert_eq!(&plain[links[1].0.clone()], "Signal");
    }

    #[test]
    fn wiki_links_preserve_unicode_aliases_and_reject_ambiguous_names() {
        use rules::inline_links;
        let island = ("Île", "island");
        let other = ("Île", "other");
        let (text, links) = inline_links("See [[Île|島]] and Île, [[missing]]", &[island]);
        assert_eq!(text, "See 島 and Île, [[missing]]");
        let visible: Vec<_> = links
            .iter()
            .map(|(r, id)| (&text[r.clone()], *id))
            .collect();
        assert_eq!(visible, [("島", "island"), ("Île", "island")]);
        assert!(inline_links("Île [[Île]]", &[island, other]).1.is_empty());
        assert!(inline_links("Îles", &[island]).1.is_empty());
    }
}
