//! Explicit native edits use a single callback scoped to the current journal.
use super::*;

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Options {
    Collection,
    Status,
}

impl Options {
    fn values(self) -> &'static [&'static str] {
        match self {
            Self::Collection => &CATEGORIES,
            Self::Status => &STATUSES,
        }
    }

    fn current(self, entry: &Entry) -> &str {
        match self {
            Self::Collection => &entry.category,
            Self::Status => &entry.status,
        }
    }

    fn visible(self, entry: &Entry) -> bool {
        self == Self::Collection || entry.category != "Notebook"
    }

    fn label(self) -> &'static str {
        match self {
            Self::Collection => tr("Collection"),
            Self::Status => tr("Status"),
        }
    }
}

pub(super) enum Input {
    Search,
    Suggest(bool),
    Title,
    ServerTitle,
    ServerBody,
    ServerCover,
    Secret(secrets::Edit),
    Illustration,
    Description(String),
    Placement(String),
    Body,
    Date,
    Cover,
    Markdown,
    Export(String, String),
    Comment(String, u64, Option<String>),
    Notify(String, u64, Option<String>, String),
    Relay,
    Owlbear,
    Token,
    SourceQuery,
    RecipientQuery,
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
        k.body_page = 0;
        k.suggestions = None;
        k.notice.clear();
        k.picking = false;
        k.source_query.clear();
        k.source_offset = 0;
    }

    pub(super) fn template_from(&mut self, id: &str) {
        if self.page != Page::Knowledge
            || self.knowledge.tab != Tab::Journal
            || self.knowledge.scope != self.scope()
            || self.knowledge.failed
            || self.knowledge.sharing
            || self.knowledge_dirty()
        {
            return;
        }
        let Some(entry) = self.selected_entry().filter(|e| !e.shared && e.id == id) else {
            return;
        };
        // An explicit allowlist prevents private metadata or collaboration
        // fields from being inherited as the note format evolves.
        let category = entry.category.clone();
        let text = entry.text.clone();
        self.new_entry(&category, STATUSES[0]);
        if let Some(draft) = &mut self.knowledge.draft {
            draft.text = text;
        }
        self.knowledge.deleting = false;
    }

    fn insert_outline(&mut self, id: &str, category: &str) {
        if !self.knowledge_dirty() || self.knowledge.input.is_some() {
            return;
        }
        if let Some(draft) = &mut self.knowledge.draft
            && !draft.shared
            && draft.id == id
            && draft.category == category
            && draft.text.is_empty()
        {
            draft.text = rules::outline(category)
                .iter()
                .map(|heading| format!("## {}\n\n", tr(heading)))
                .collect();
            self.knowledge.suggestions = None;
        }
    }

    pub(super) fn search_book(&mut self, q: String) {
        let k = &mut self.knowledge;
        k.query = q;
        k.alert = None;
        k.unread_only = false;
        k.collection = None;
        k.status = None;
        k.offset = 0;
        k.pages = Default::default();
        k.selected = None;
        k.sharing = false;
        k.deleting = false;
    }

    pub(super) fn prompt(&mut self, op: Input) {
        let op = self.with_recipient(op);
        let k = &mut self.knowledge;
        k.notice.clear();
        let token = Uuid::new_v4().as_u128() as u64;
        let d = k.draft.as_ref();
        let success = match &op {
            Input::Suggest(title) => {
                k.review
                    .as_ref()
                    .and_then(|p| p.draft())
                    .is_some_and(|[heading, body]| {
                        if *title {
                            native::edit(token, tr("Title"), heading, false)
                        } else {
                            native::markdown(token, body)
                        }
                    })
            }
            Input::Search => native::edit(token, tr("Search campaign"), &k.query, false),
            Input::RecipientQuery => {
                native::edit(token, tr("Campaign members"), &k.recipient_query, false)
            }
            Input::SourceQuery => native::edit(token, tr("Search sources"), &k.source_query, false),
            Input::ServerTitle => k
                .update
                .as_ref()
                .is_some_and(|v| native::edit(token, tr("Title"), &v.title, false)),
            Input::Secret(key) => self
                .secret_value(key)
                .is_some_and(|body| native::edit(token, tr("Secret block"), body, true)),
            Input::ServerBody => k
                .update
                .as_ref()
                .is_some_and(|v| native::markdown(token, &v.text)),
            Input::Title => d.is_some_and(|v| native::edit(token, tr("Title"), &v.title, false)),
            Input::Body => d.is_some_and(|v| native::markdown(token, &v.text)),
            Input::Date => d.is_some_and(|v| {
                native::edit(token, tr("Event date · YYYY-MM-DD"), &v.date, false)
            }),
            Input::Cover | Input::ServerCover | Input::Illustration => native::pick_cover(token),
            Input::Description(_) | Input::Placement(_) => self
                .illustration_prompt(&op)
                .is_some_and(|(name, content)| native::edit(token, name, &content, false)),
            Input::Markdown => native::import_markdown(token),
            Input::Export(name, body) => native::export_markdown(token, name, body),
            Input::Owlbear => {
                k.world.owlbear(&self.state)
                    && self.state.shared.role == "owner"
                    && native::edit(token, "Paste Owlbear selection", "", true)
            }
            Input::Relay => native::edit(token, "HTTPS relay URL", &k.world.url, false),
            Input::Token => native::token(token, "Foundry player token"),
            Input::Notify(_, _, reply, member) => self.mention_name(member).is_some_and(|name| {
                native::edit(
                    token,
                    &format!(
                        "{} · @{name}",
                        tr(if reply.is_some() { "Reply" } else { "Comment" })
                    ),
                    "",
                    true,
                )
            }),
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
        let k = &mut self.knowledge;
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
            Input::Suggest(title) => self.edit_suggestion(title, value),
            Input::Search => self.search_book(clean.to_owned()),
            Input::RecipientQuery => {
                if k.sharing && k.audience == 2 {
                    k.recipient_query = clean.to_string();
                    k.recipient_page = 0;
                }
            }
            Input::SourceQuery => {
                k.source_query = clean.into();
                k.source_offset = 0;
            }
            Input::Secret(key) => self.stage_secret(&key, Some(value)),
            Input::ServerTitle | Input::ServerBody => {
                if let Some(item) = &mut k.update
                    && k.sharing
                    && self.state.shared.can_update(&item.id, item.version)
                {
                    if matches!(op, Input::ServerTitle) {
                        item.title = clean.into();
                    } else {
                        item.text = value;
                        k.body_page = 0;
                    }
                }
            }
            Input::Title => {
                k.suggestions = None;
                if let Some(e) = &mut k.draft {
                    e.title = clean.into()
                }
            }
            Input::Body => {
                k.suggestions = None;
                if let Some(e) = &mut k.draft {
                    e.text = value;
                    k.body_page = 0;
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
            Input::Illustration | Input::Description(_) | Input::Placement(_) => {
                self.stage_illustration(op, clean, bytes)
            }
            Input::ServerCover => {
                if let Some(item) = &mut k.update
                    && k.sharing
                    && (self.state.status == Status::Offline
                        || self.state.shared.can_update(&item.id, item.version))
                    && !bytes.is_empty()
                    && bytes.len() <= 512 * 1024
                {
                    k.covers.borrow_mut().remove("shared:preview");
                    item.replace_png = Some(STANDARD.encode(bytes));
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
            Input::Owlbear => k.world.preview_labels(&value, &self.state),
            Input::Token => k.world.token = clean.into(),
            Input::Notify(id, ver, reply, member) => {
                self.notify_member(&id, ver, reply, &member, clean)
            }
            Input::Comment(id, ver, reply) => self.submit_comment(&id, ver, reply, clean),
        }
    }

    fn discard_private_draft(&mut self, id: &str, confirmed: bool) {
        if !self.knowledge_dirty()
            || self.page != Page::Knowledge
            || self.knowledge.input.is_some()
            || self.knowledge.picking
            || !self
                .knowledge
                .draft
                .as_ref()
                .is_some_and(|entry| entry.id == id)
            || self.knowledge.confirm_discard != confirmed
        {
            return;
        }
        let k = &mut self.knowledge;
        k.confirm_discard = !confirmed;
        if confirmed {
            k.draft_options = None;
            k.draft = None;
            k.notice.clear();
            k.covers.borrow_mut().clear();
            k.suggestions = None;
        }
    }

    // Keep the actions reachable even for very long entries. Keep the source
    // picker separate so a selection cannot accidentally finish a draft.
    pub(super) fn draft_footer(&self, cx: &Context<Self>) -> Div {
        let Some(draft) = &self.knowledge.draft else {
            return row();
        };
        let id = draft.id.clone();
        let actions = row().flex_none().px_3().pb_2();
        let save_id = id.clone();
        actions
            .child(
                action_base("discard", tr("Discard"), false, cx, move |r| {
                    r.discard_private_draft(&id, false)
                })
                .child(Controls::new(colours(), 1.).glyph(
                    Glyph::Bin.path(),
                    22.,
                    colours().text,
                )),
            )
            .child(
                action("finish-entry", tr("Save entry"), true, cx, move |r| {
                    if r.knowledge.draft.as_ref().is_some_and(|d| d.id == save_id)
                        && !r.knowledge.confirm_discard
                        && !r.knowledge.picking
                        && r.knowledge.input.is_none()
                    {
                        r.save_draft();
                    }
                })
                .flex_1(),
            )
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
            self.knowledge.draft_options = None;
            self.knowledge.draft = None;
            self.knowledge.transfer = Default::default();
            self.search_book(String::new());
            self.read_entry(id);
        }
    }
    fn choose_option(&mut self, option: Options, i: usize) {
        let Some(value) = option.values().get(i) else {
            return;
        };
        let k = &mut self.knowledge;
        if k.draft_options == Some(option)
            && let Some(d) = &mut k.draft
            && option.visible(d)
        {
            match option {
                Options::Collection => (*value).clone_into(&mut d.category),
                Options::Status => (*value).clone_into(&mut d.status),
            }
            k.draft_options = None;
        }
    }

    fn draft_options(&self, e: &Entry, cx: &Context<Self>) -> Div {
        let active = self.knowledge.draft_options;
        let mut choices = row();
        for (i, option) in [Options::Collection, Options::Status]
            .into_iter()
            .enumerate()
        {
            if !option.visible(e) {
                continue;
            }
            let current = option.current(e);
            let selected = option
                .values()
                .iter()
                .copied()
                .find(|v| *v == current)
                .map(tr)
                .unwrap_or(current);
            let expanded = active == Some(option);
            let glyph = if expanded {
                Glyph::ChevronDown
            } else {
                Glyph::ChevronRight
            };
            choices =
                choices.child(
                    action_base(
                        ("draft-option", i),
                        format!("{} · {}", option.label(), selected),
                        false,
                        cx,
                        move |r| {
                            r.knowledge.draft_options = (!expanded).then_some(option);
                        },
                    )
                    .aria_expanded(expanded)
                    .max_w_full()
                    .gap_1()
                    .child(selected.to_owned())
                    .child(Controls::new(colours(), 1.).glyph(glyph.path(), 16., colours().text)),
                );
        }
        stack()
            .child(choices)
            .when_some(active.filter(|option| option.visible(e)), |v, option| {
                v.child(label(option.label())).child(row().children(
                    option.values().iter().enumerate().map(|(i, &value)| {
                        let selected = option.current(e) == value;
                        action(("draft-choice", i), tr(value), selected, cx, move |r| {
                            r.choose_option(option, i)
                        })
                        .aria_selected(selected)
                    }),
                ))
            })
    }

    pub(super) fn entry_editor(&self, cx: &Context<Self>) -> Div {
        let Some(e) = &self.knowledge.draft else {
            return stack();
        };
        if self.knowledge.confirm_discard {
            let id = e.id.clone();
            let actions = row()
                .child(
                    action("cancel-discard", tr("Cancel"), true, cx, |r| {
                        r.knowledge.confirm_discard = false;
                    })
                    .flex_1(),
                )
                .child(
                    action(
                        "confirm-discard",
                        tr("Discard draft"),
                        false,
                        cx,
                        move |r| {
                            r.discard_private_draft(&id, true);
                        },
                    )
                    .flex_1(),
                );
            return card()
                .child(title(format!("{}?", tr("Discard draft"))))
                .when(!e.title.trim().is_empty(), |v| {
                    v.child(label(e.title.clone()).line_clamp(2))
                })
                .child(actions);
        }
        if self.knowledge.picking {
            return self.link_editor(e, cx);
        }
        let v = stack()
            .child(label(tr("Private draft")))
            .child(action(
                "edit-title",
                if e.title.is_empty() {
                    tr("Enter title")
                } else {
                    &e.title
                },
                false,
                cx,
                |r| r.prompt(Input::Title),
            ))
            .child(self.draft_options(e, cx));
        v.child(
            row()
                .child(action(
                    "date",
                    if e.date.is_empty() {
                        tr("Set event date")
                    } else {
                        &e.date
                    },
                    false,
                    cx,
                    |r| r.prompt(Input::Date),
                ))
                .child(action("cover", tr("PNG cover"), false, cx, |r| {
                    r.prompt(Input::Cover)
                }))
                .when(!e.png.is_empty(), |p| {
                    p.child(action("remove-cover", tr("Remove cover"), false, cx, |r| {
                        if let Some(d) = &mut r.knowledge.draft {
                            d.png.clear();
                            r.knowledge.covers.borrow_mut().clear()
                        }
                    }))
                }),
        )
        .when_some(self.cover(e, 110.), |p, img| p.child(img))
        .child(
            row()
                .child(action("edit-body", tr("Edit body"), false, cx, |r| {
                    r.prompt(Input::Body)
                }))
                .when(
                    e.text.is_empty() && !rules::outline(&e.category).is_empty(),
                    |controls| {
                        let id = e.id.clone();
                        let category = e.category.clone();
                        controls.child(
                            action(
                                "insert-outline",
                                tr("Insert outline"),
                                false,
                                cx,
                                move |r| r.insert_outline(&id, &category),
                            )
                            .aria_label(format!(
                                "{} · {}",
                                tr("Insert outline"),
                                tr(CATEGORIES[rules::collection_index(&e.category)])
                            )),
                        )
                    },
                ),
        )
        .when(!e.text.is_empty(), |v| {
            v.child(card().child(self.draft_text(&e.text, cx)))
        })
        .child(
            row()
                .child(action(
                    "pick-links",
                    format!(
                        "{} · {}",
                        tr("Link sources"),
                        e.links.len() + e.sources.len()
                    ),
                    false,
                    cx,
                    |r| {
                        r.knowledge.picking = true;
                        r.knowledge.source_query.clear();
                        r.knowledge.source_offset = 0;
                    },
                ))
                .child(action(
                    "scan-links",
                    tr("Find links"),
                    false,
                    cx,
                    Self::find_links,
                )),
        )
        .children(self.link_preview(e, cx))
    }
    // Scan only on demand. Never resolve a private link to a shared server copy,
    // even when a private page with the same title is already open.
    fn find_links(&mut self) {
        if !self.knowledge_dirty() {
            return;
        }
        let k = &mut self.knowledge;
        let Some(draft) = &k.draft else { return };
        let mut titles: Vec<_> = k
            .entries
            .iter()
            .filter(|e| !e.shared && e.id != draft.id)
            .map(|e| (e.title.as_str(), e.id.as_str()))
            .collect();
        titles.push((&draft.title, &draft.id));
        let linked: Vec<_> = draft.links.iter().map(String::as_str).collect();
        k.suggestions = Some(mentions::Links::new(
            rules::mention_excerpts(&draft.text, &titles, &draft.id, &linked)
                .into_iter()
                .map(|(key, passage)| (key.to_owned(), passage))
                .collect(),
        ));
    }

    fn link_editor(&self, d: &Entry, cx: &Context<Self>) -> Div {
        let k = &self.knowledge;
        let q = k.source_query.to_lowercase();
        let mut out=stack().child(row().child(action("finish-links","Done",true,cx,|r|r.knowledge.picking=false))
        .child(action("source-query",if q.is_empty(){tr("Search sources")}else{&q},false,cx,|r|r.prompt(Input::SourceQuery))))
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
                        r.knowledge.suggestions = None;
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
    pub(super) fn markdown(_: u64, _: &str) -> bool {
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
    fn private_template_starts_fresh_and_keeps_only_body_and_collection() {
        let mut r = Reader::new(Preferences::default());
        r.knowledge.scope = r.scope();
        r.page = Page::Knowledge;
        let original = Entry {
            title: "First".into(),
            text: "## Clues".into(),
            category: "Quest".into(),
            status: "Confirmed".into(),
            date: "2026-11-01".into(),
            id: "source".into(),
            links: vec!["item".into()],
            sources: vec![Source::default()],
            server_tags: vec!["hidden".into()],
            comments: vec![Comment::default()],
            reactions: vec!["!".into()],
            png: "cover".into(),
            ..Default::default()
        };
        r.knowledge.entries.push(original);
        r.knowledge.selected = Some("source".into());
        r.template_from("old");
        assert!(r.knowledge.draft.is_none());
        r.knowledge.entries[0].shared = true;
        r.template_from("source");
        assert!(r.knowledge.draft.is_none());
        r.knowledge.entries[0].shared = false;
        r.template_from("source");
        let d = r.knowledge.draft.as_ref().expect("new template");
        assert_ne!(d.id, "source");
        assert_eq!(
            (&*d.category, &*d.text, &*d.status),
            ("Quest", "## Clues", "Unverified")
        );
        assert!(d.title.is_empty() && d.date.is_empty() && d.png.is_empty());
        assert!(d.links.is_empty() && d.sources.is_empty() && d.server_tags.is_empty());
        assert!(d.comments.is_empty() && d.reactions.is_empty() && !d.shared);
        assert_eq!(r.knowledge.entries.len(), 1);
        assert_eq!(r.knowledge.entries[0].status, "Confirmed");
    }

    #[test]
    fn outlines_require_the_same_empty_draft_and_category() {
        let mut r = Reader::new(Preferences::default());
        r.knowledge.scope = r.scope();
        r.page = Page::Knowledge;
        r.new_entry("Quest", "Unverified");
        let id = r.knowledge.draft.as_ref().expect("draft").id.clone();
        r.insert_outline("other", "Quest");
        r.insert_outline(&id, "Location");
        assert!(r.knowledge.draft.as_ref().expect("draft").text.is_empty());
        r.insert_outline(&id, "Quest");
        assert_eq!(
            r.knowledge.draft.as_ref().expect("draft").text,
            "## Objectives\n\n## Progress\n\n## Rewards\n\n"
        );
        r.knowledge.body_page = 3;
        r.accept_input(Input::Body, "My own words".into(), vec![]);
        assert_eq!(r.knowledge.body_page, 0);
        r.insert_outline(&id, "Quest");
        assert_eq!(
            r.knowledge.draft.as_ref().expect("draft").text,
            "My own words"
        );
        assert!(rules::outline("Notebook").is_empty());
    }

    #[test]
    fn suggestions_are_private_individual_and_bound_to_the_reviewed_draft() {
        let mut r = Reader::new(Preferences::default());
        r.knowledge.scope = r.scope();
        let mut entries = Vec::new();
        for (id, title, shared) in [
            ("north", "North Pier", false),
            ("pier", "Pier", false),
            ("bay", "Bay", false),
            ("t1", "Tower", false),
            ("t2", "Tower", false),
            ("world", "World", true),
        ] {
            entries.push(Entry {
                id: id.into(),
                title: title.into(),
                shared,
                ..Default::default()
            });
        }
        r.knowledge.entries = entries;
        r.new_entry("Notebook", "Unverified");
        let body = "North Pier, [[Bay|water]], Tower and World.";
        r.accept_input(Input::Body, body.into(), vec![]);
        let id = r.knowledge.draft.as_ref().expect("draft").id.clone();
        r.find_links();
        assert_eq!(
            r.knowledge.suggestions.as_ref().expect("links").items,
            [
                (
                    "north".to_owned(),
                    "“North Pier”, water, Tower and World.".to_owned()
                ),
                (
                    "bay".to_owned(),
                    "North Pier, “water”, Tower and World.".to_owned()
                )
            ]
        );
        r.toggle_suggestion(&id, "north", false);
        r.toggle_suggestion(&id, "north", false);
        r.toggle_suggestion("stale", "bay", false);
        r.toggle_suggestion(&id, "world", false);
        let d = r.knowledge.draft.as_ref().expect("draft");
        assert_eq!(d.links, ["north"]);
        assert_eq!(d.text, body);
        r.toggle_suggestion(&id, "north", true);
        r.accept_input(Input::Body, "New text".into(), vec![]);
        r.toggle_suggestion(&id, "bay", false);
        assert!(r.knowledge.draft.as_ref().expect("draft").links.is_empty());
    }

    #[test]
    fn draft_options_close_on_choice_or_back_and_skip_notebook_status() {
        let mut r = Reader::new(Preferences::default());
        r.goto(Page::Knowledge);
        r.new_entry("Quest", "Unverified");
        r.knowledge.draft_options = Some(Options::Status);
        r.choose_option(Options::Status, 4);
        assert!(r.knowledge.draft_options.is_none());
        assert_eq!(
            r.knowledge.draft.as_ref().expect("draft").status,
            "Confirmed"
        );
        r.knowledge.draft_options = Some(Options::Collection);
        assert!(r.knowledge_back());
        assert!(r.knowledge.draft_options.is_none());
        r.knowledge.draft_options = Some(Options::Collection);
        r.choose_option(Options::Collection, rules::collection_index("Notebook"));
        assert!(!Options::Status.visible(r.knowledge.draft.as_ref().expect("draft")));
        r.choose_option(Options::Status, 0);
        assert_eq!(
            r.knowledge.draft.as_ref().expect("draft").status,
            "Confirmed"
        );
    }

    #[test]
    fn discard_needs_a_second_action_for_the_same_visible_private_draft() {
        let mut r = Reader::new(Preferences::default());
        r.goto(Page::Knowledge);
        r.new_entry("Quest", "Unverified");
        let id = r.knowledge.draft.as_ref().expect("draft").id.clone();
        r.discard_private_draft(&id, true);
        assert!(r.knowledge.draft.is_some());
        r.discard_private_draft(&id, false);
        assert!(r.knowledge.confirm_discard);
        assert!(r.knowledge_back());
        assert!(!r.knowledge.confirm_discard);
        r.discard_private_draft(&id, false);
        r.discard_private_draft("other-id", true);
        assert!(r.knowledge.draft.is_some());
        r.discard_private_draft(&id, true);
        assert!(!r.knowledge.confirm_discard);
        assert!(r.knowledge.draft.is_none());
    }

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
