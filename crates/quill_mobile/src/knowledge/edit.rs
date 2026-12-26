//! Explicit native edits use a single callback scoped to the current journal.
use super::*;

pub(super) enum Input {
    Search,
    Title,
    Body,
    Date,
    Cover,
    Markdown,
    Export(String, String),
    Comment(String, u64, Option<String>),
    Relay,
    Token,
    SourceQuery,
}

fn valid_date(value: &str) -> bool {
    value.is_empty() || rules::valid_date(value)
}

impl Reader {
    fn options(&self) -> Vec<(Source, String)> {
        let mut list = vec![];
        if let Some(session) = self.session() {
            for line in self.state.lines.iter() {
                let src = Source {
                    key: format!("{}/{}", session.id, line.id),
                    label: format!("{} · {} · {}", session.name, line.time, line.speaker),
                    session: session.id.clone(),
                    line: line.id.clone(),
                    date: line
                        .time
                        .get(..10)
                        .filter(|d| valid_date(d))
                        .unwrap_or_default()
                        .into(),
                };
                for h in &line.notes {
                    list.push((
                        Source {
                            key: format!("{}/highlight/{}", session.id, h.id),
                            label: format!("Highlight · {}", src.label),
                            ..src.clone()
                        },
                        h.text.clone(),
                    ));
                }
                list.push((src, line.text.clone()));
            }
        }
        if let Some(c) = &self.state.catalog {
            for book in c
                .references
                .iter()
                .filter(|b| Some(&b.campaign_id) == self.campaign.as_ref())
            {
                for section in std::iter::once("").chain(book.articles.iter().map(String::as_str)) {
                    let label = if section.is_empty() {
                        book.name.clone()
                    } else {
                        format!("{} · {}", book.name, section)
                    };
                    list.push((
                        Source {
                            key: format!("ref:{:?}/{section:?}", book.name),
                            label: format!("Reference · {label}"),
                            ..Default::default()
                        },
                        label,
                    ));
                }
            }
        }
        list
    }
    pub(super) fn follow_source(&mut self, src: Source) {
        if src.session.is_empty() {
            if let Some(i) = self
                .state
                .catalog
                .iter()
                .flat_map(|c| &c.references)
                .filter(|r| Some(&r.campaign_id) == self.campaign.as_ref())
                .position(|b| src.key.starts_with(&format!("ref:{:?}/", b.name)))
            {
                self.reference = Some(i);
                self.goto(Page::References);
            } else {
                self.knowledge.notice = "This reference is unavailable.".into();
            }
        } else if self.session().is_some_and(|s| s.id == src.session) {
            if let Some(i) = self.state.lines.iter().position(|l| l.id == src.line) {
                self.reveal(i)
            } else {
                self.knowledge.notice = "This line is no longer available.".into();
            }
        } else if let Some(c) = &self.client
            && self.state.catalog.as_ref().is_some_and(|v| {
                v.sessions
                    .iter()
                    .any(|s| Some(&s.campaign_id) == self.campaign.as_ref() && s.id == src.session)
            })
            && (self.state.status == Status::Connected || self.state.cached.contains(&src.session))
        {
            c.open(&src.session);
            self.knowledge.pending_line = Some((src.session, src.line));
        } else {
            self.knowledge.notice = "Connect to open this source.".into();
        }
    }

    pub(super) fn new_entry(&mut self, category: &str, status: &str) {
        let k = &mut self.knowledge;
        k.draft = Some(Entry::new(category, status));
        k.notice.clear();
        k.picking = false;
        k.source_query.clear();
        k.source_offset = 0;
    }

    pub(super) fn search_book(&mut self, q: String) {
        let k = &mut self.knowledge;
        k.query = q;
        k.collection = None;
        k.status = None;
        k.offset = 0;
        k.pages = Default::default();
        k.selected = None;
        k.sharing = false;
        k.deleting = false;
    }

    pub(super) fn prompt(&mut self, op: Input) {
        let k = &mut self.knowledge;
        k.notice.clear();
        let token = Uuid::new_v4().as_u128() as u64;
        let d = k.draft.as_ref();
        let success = match &op {
            Input::Search => native::edit(token, "Search campaign", &k.query, false),
            Input::SourceQuery => native::edit(token, "Search sources", &k.source_query, false),
            Input::Title => d.is_some_and(|v| native::edit(token, "Title", &v.title, false)),
            Input::Body => d.is_some_and(|v| native::edit(token, "Body · Markdown", &v.text, true)),
            Input::Date => {
                d.is_some_and(|v| native::edit(token, "Event date · YYYY-MM-DD", &v.date, false))
            }
            Input::Cover => native::pick_cover(token),
            Input::Markdown => native::import_markdown(token),
            Input::Export(name, body) => native::export_markdown(token, name, body),
            Input::Relay => native::edit(token, "HTTPS relay URL", &k.world.url, false),
            Input::Token => native::token(token, "Foundry player token"),
            Input::Comment(_, _, reply) => native::edit(
                token,
                if reply.is_some() {
                    "Reply"
                } else {
                    "Add a comment"
                },
                "",
                true,
            ),
        };
        if success {
            k.input = Some((token, op));
        } else {
            k.notice = "Could not open the Android editor.".into()
        }
    }

    pub(super) fn accept_input(&mut self, op: Input, value: String, bytes: Vec<u8>) {
        let clean = value.trim();
        let k = &mut self.knowledge;
        match op {
            Input::Search => self.search_book(clean.to_owned()),
            Input::SourceQuery => {
                k.source_query = clean.into();
                k.source_offset = 0;
            }
            Input::Title => {
                if let Some(e) = &mut k.draft {
                    e.title = clean.into()
                }
            }
            Input::Body => {
                if let Some(e) = &mut k.draft {
                    e.text = value
                }
            }
            Input::Date => {
                if valid_date(clean) {
                    if let Some(e) = &mut k.draft {
                        e.date = clean.into()
                    }
                } else {
                    k.notice = "Enter a valid date as YYYY-MM-DD.".into()
                }
            }
            Input::Cover => {
                if let Some(e) = &mut k.draft {
                    k.covers.borrow_mut().remove(&e.id);
                    e.png = STANDARD.encode(bytes);
                }
            }
            Input::Markdown => {
                if let Ok(text) = String::from_utf8(bytes)
                    && !text.trim().is_empty()
                    && text.len() <= 1024 * 1024
                {
                    let name = std::path::Path::new(clean)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("Imported");
                    let mut entry = Entry::new("Lore", "Unverified");
                    entry.title = name.into();
                    entry.text = text;
                    k.transfer.imported = Some(entry);
                } else {
                    k.notice = "Choose a non-empty UTF-8 Markdown file up to 1 MiB.".into()
                }
            }
            Input::Export(..) => k.notice = "Saved a new Markdown file.".into(),
            Input::Relay => {
                if clean != k.world.url {
                    k.world = world::World::default();
                    k.world.url = clean.into()
                }
            }
            Input::Token => k.world.token = clean.into(),
            Input::Comment(id, ver, reply) => {
                if !quill_sync::material_protocol::valid_comment(clean) {
                    k.notice = format!(
                        "Comments must be between 1 and {} bytes.",
                        quill_sync::material_protocol::COMMENT_BYTES
                    );
                    return;
                }
                if k.selected.as_ref() != Some(&id) {
                    return;
                }
                let Some(entry) = k.entries.iter().find(|e| e.id == id && e.version == ver) else {
                    k.notice = "Entry changed. Reopen it before commenting.".into();
                    return;
                };
                if entry.shared {
                    if let Some(c) = &self.client
                        && self.remote
                        && self.state.shared.writable
                    {
                        c.comment(id.trim_start_matches("shared:"), ver, clean.into(), reply);
                    }
                } else {
                    let mut items = k.entries.clone();
                    if let Some(e) = items.iter_mut().find(|e| e.id == id) {
                        k.comment_after = 0;
                        e.comments.push(Comment {
                            text: clean.into(),
                            reply: reply.and_then(|s| s.parse().ok()),
                            date: today(),
                        });
                        self.save_entries(items);
                    }
                }
            }
        }
    }

    fn save_draft(&mut self) {
        let Some(e) = &self.knowledge.draft else {
            return;
        };
        if e.title.trim().is_empty()
            || e.text.trim().is_empty()
            || e.text.len() > 1024 * 1024
            || e.title.len() > 1024
            || !valid_date(&e.date)
        {
            self.knowledge.notice =
                "Enter a title (up to 1024 bytes) and body (up to 1 MiB).".into();
            return;
        }
        let id = e.id.clone();
        let mut items = self.knowledge.entries.clone();
        if let Some(old) = items.iter_mut().find(|v| v.id == id) {
            *old = e.clone()
        } else {
            items.insert(0, e.clone())
        }
        if self.save_entries(items) {
            self.knowledge.draft = None;
            self.knowledge.transfer = Default::default();
            self.search_book(String::new());
            self.read_entry(id);
        }
    }
    pub(super) fn entry_editor(&self, cx: &Context<Self>) -> Div {
        let Some(e) = &self.knowledge.draft else {
            return stack();
        };
        if self.knowledge.picking {
            return self.link_editor(e, cx);
        }
        let mut v = stack()
            .child(label("PRIVATE DRAFT"))
            .child(
                row()
                    .child(action("save", "Save", true, cx, Self::save_draft))
                    .child(action("discard", "Discard", false, cx, |r| {
                        r.knowledge.draft = None;
                        r.knowledge.notice.clear();
                        r.knowledge.covers.borrow_mut().clear()
                    })),
            )
            .child(action(
                "edit-title",
                if e.title.is_empty() {
                    "Enter title"
                } else {
                    &e.title
                },
                false,
                cx,
                |r| r.prompt(Input::Title),
            ))
            .child(label("Collection"))
            .child(row().children(CATEGORIES.iter().enumerate().map(|(i, &c)| {
                action(("cat", i), c, e.category == c, cx, move |r| {
                    if let Some(d) = &mut r.knowledge.draft {
                        d.category = c.into()
                    }
                })
            })));
        if e.category != "Notebook" {
            v = v
                .child(label("Status"))
                .child(row().children(STATUSES.iter().enumerate().map(|(i, &s)| {
                    action(("status", i), s, s == e.status, cx, move |r| {
                        if let Some(d) = &mut r.knowledge.draft {
                            d.status = s.into()
                        }
                    })
                })));
        }
        v.child(
            row()
                .child(action(
                    "date",
                    if e.date.is_empty() {
                        "Set event date"
                    } else {
                        &e.date
                    },
                    false,
                    cx,
                    |r| r.prompt(Input::Date),
                ))
                .child(action("cover", "PNG cover", false, cx, |r| {
                    r.prompt(Input::Cover)
                }))
                .when(!e.png.is_empty(), |p| {
                    p.child(action("remove-cover", "Remove cover", false, cx, |r| {
                        if let Some(d) = &mut r.knowledge.draft {
                            d.png.clear();
                            r.knowledge.covers.borrow_mut().clear()
                        }
                    }))
                }),
        )
        .when_some(self.cover(e, 110.), |p, img| p.child(img))
        .child(action("edit-body", "Edit body", true, cx, |r| {
            r.prompt(Input::Body)
        }))
        .child(card().child(div().line_clamp(8).child(e.text.clone())))
        .child(action(
            "pick-links",
            format!("Link sources · {}", e.links.len() + e.sources.len()),
            false,
            cx,
            |r| {
                r.knowledge.picking = true;
                r.knowledge.source_query.clear();
                r.knowledge.source_offset = 0;
            },
        ))
        .child(action(
            "finish-entry",
            "Save entry",
            true,
            cx,
            Self::save_draft,
        ))
    }
    fn link_editor(&self, d: &Entry, cx: &Context<Self>) -> Div {
        let k = &self.knowledge;
        let q = k.source_query.to_lowercase();
        let mut out=stack().child(row().child(action("finish-links","Done",true,cx,|r|r.knowledge.picking=false))
        .child(action("source-query",if q.is_empty(){"Search sources"}else{&q},false,cx,|r|r.prompt(Input::SourceQuery))))
        .child(label("Select to link or unlink. Insert copies the excerpt into your draft. Open a session for its transcript and highlights."));
        let linked = k
            .entries
            .iter()
            .filter(|e| !e.shared && e.id != d.id)
            .map(|e| {
                (
                    Some(e.id.clone()),
                    Source {
                        key: e.id.clone(),
                        label: e.title.clone(),
                        ..Default::default()
                    },
                    e.text.clone(),
                )
            });
        let mut sources: Vec<_> = linked
            .chain(self.options().into_iter().map(|(s, t)| (None, s, t)))
            .filter(|(_, s, t)| {
                q.is_empty() || s.label.to_lowercase().contains(&q) || t.to_lowercase().contains(&q)
            })
            .collect();
        for source in &d.sources {
            if !sources.iter().any(|(_, s, _)| s.key == source.key) && q.is_empty() {
                sources.insert(0, (None, source.clone(), String::new()))
            }
        }
        let start = k
            .source_offset
            .min(sources.len().saturating_sub(1) / 15 * 15);
        out = out.child(
            row()
                .when(start > 0, |p| {
                    p.child(action("prev-src", "Previous", false, cx, move |r| {
                        r.knowledge.source_offset = start.saturating_sub(15)
                    }))
                })
                .child(label(format!("{} matches", sources.len())))
                .when(start + 15 < sources.len(), |p| {
                    p.child(action("next-src", "Next", false, cx, move |r| {
                        r.knowledge.source_offset = start + 15
                    }))
                }),
        );
        for (i, (id, s, t)) in sources.into_iter().skip(start).take(15).enumerate() {
            let active = id.as_ref().map_or_else(
                || d.sources.iter().any(|v| v.key == s.key),
                |id| d.links.contains(id),
            );
            let caption = s.label.clone();
            let excerpt = t.chars().take(180).collect::<String>();
            let can_insert = !t.is_empty();
            let toggle = move |r: &mut Reader, insert: bool| {
                if let Some(d) = &mut r.knowledge.draft {
                    if let Some(id) = &id {
                        d.links.retain(|v| v != id);
                        if !active || insert {
                            d.links.push(id.clone())
                        }
                    } else {
                        d.sources.retain(|v| v.key != s.key);
                        if !active || insert {
                            d.sources.push(s.clone())
                        }
                    }
                    if insert {
                        if !d.text.is_empty() {
                            d.text.push_str("\n\n")
                        }
                        d.text.push_str(&t)
                    }
                }
            };
            let add = toggle.clone();
            out = out.child(
                card().child(caption).child(label(excerpt)).child(
                    row()
                        .child(action(
                            ("toggle", i),
                            if active { "Unlink" } else { "Link" },
                            active,
                            cx,
                            move |r| toggle(r, false),
                        ))
                        .when(can_insert, |p| {
                            p.child(action(
                                ("insert", i),
                                "Insert excerpt",
                                false,
                                cx,
                                move |r| add(r, true),
                            ))
                        }),
                ),
            );
        }
        out
    }
}

#[cfg(target_os = "android")]
use crate::android as native;
#[cfg(not(target_os = "android"))]
mod native {
    pub(super) fn edit(_: u64, _: &str, _: &str, _: bool) -> bool {
        false
    }
    pub(super) fn import_markdown(_: u64) -> bool {
        false
    }
    pub(super) fn export_markdown(_: u64, _: &str, _: &str) -> bool {
        false
    }
    pub(super) fn pick_cover(_: u64) -> bool {
        false
    }
    pub(super) fn token(_: u64, _: &str) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_private_entries_reopen_without_server_copies_or_cross_account_data() {
        let dir = tempfile::tempdir().expect("test journal");
        let mut reader = Reader::new(Preferences::default());
        reader.journal_store =
            Some(quill_sync::JournalStore::open(dir.path(), &[7; 32]).expect("store"));
        reader.goto(Page::Knowledge);
        reader.new_entry("Location", "Confirmed");
        reader.accept_input(Input::Title, "Harbour".into(), vec![]);
        reader.accept_input(Input::Body, "A hidden passage.".into(), vec![]);
        reader.accept_input(Input::Date, "2027-02-29".into(), vec![]);
        assert!(!reader.knowledge.notice.is_empty());
        reader.accept_input(Input::Date, "2028-02-29".into(), vec![]);
        reader.goto(Page::Settings);
        assert_eq!(reader.page, Page::Knowledge);
        reader.knowledge.entries.push(Entry {
            shared: true,
            title: "Temporary server card".into(),
            ..Default::default()
        });
        reader.save_draft();
        let id = reader.knowledge.selected.clone().expect("saved");
        reader.accept_input(
            Input::Comment(id.clone(), 0, None),
            "At dawn?".into(),
            vec![],
        );
        reader.accept_input(Input::Comment(id.clone(), 1, None), "Stale".into(), vec![]);
        reader.accept_input(
            Input::Comment(id, 0, Some("1".into())),
            "At dusk.".into(),
            vec![],
        );
        reader.knowledge = Default::default();
        reader.goto(Page::Knowledge);
        assert_eq!(reader.knowledge.entries.len(), 1);
        let saved = &reader.knowledge.entries[0];
        assert_eq!(saved.date, "2028-02-29");
        assert_eq!(saved.comments.len(), 2);
        assert_eq!(saved.comments[1].reply, Some(1));
        reader.search_book("PASSAGE".into());
        for tab in [
            Tab::Board,
            Tab::Graph,
            Tab::Timeline,
            Tab::Transfer,
            Tab::Journal,
        ] {
            reader.set_tab(tab);
            assert_eq!(reader.filtered().len(), 1);
        }
        reader.remote = true;
        reader.campaign = Some("one".into());
        reader.state = Arc::new(ClientState {
            paired: true,
            account_id: "first".into(),
            ..Default::default()
        });
        reader.goto(Page::Knowledge);
        assert!(reader.knowledge.entries.is_empty());
        assert!(reader.save_entries(vec![Entry::new("Notebook", "Unverified")]));
        Arc::make_mut(&mut reader.state).account_id = "second".into();
        assert!(!reader.save_entries(vec![]));
        reader.goto(Page::Knowledge);
        assert!(reader.knowledge.entries.is_empty());
        Arc::make_mut(&mut reader.state).account_id = "first".into();
        reader.goto(Page::Knowledge);
        assert_eq!(reader.knowledge.entries[0].category, "Notebook");
    }

    #[test]
    fn a_document_picker_result_is_only_a_preview_and_expires_on_exit() {
        let mut reader = Reader::new(Preferences::default());
        reader.knowledge.scope = "personal".into();
        reader.goto(Page::Knowledge);
        reader.set_tab(Tab::Transfer);
        reader.accept_input(Input::Markdown, "Cove.md".into(), vec![0xff]);
        assert!(reader.knowledge.transfer.imported.is_none());
        reader.accept_input(Input::Markdown, "Cove.md".into(), b"# Cove".to_vec());
        assert_eq!(
            reader
                .knowledge
                .transfer
                .imported
                .as_ref()
                .expect("preview")
                .title,
            "Cove"
        );
        assert!(reader.knowledge.entries.is_empty());
        reader.goto(Page::Settings);
        assert!(reader.knowledge.transfer.imported.is_none());
    }
}
