//! A local thread is independent of any server copy with the same material ID.
//! Remote threads stay in memory and are only requested while expanded.
use super::view::{choice, row, stack};
use super::*;
use crate::server::Api;
use serde::{Deserialize, Serialize};

use quill_sync::material_protocol::{COMMENT_PAGE as PAGE, REACTIONS, valid_comment};

#[derive(Deserialize, Serialize)]
struct Comment {
    id: Uuid,
    seq: usize,
    author: Uuid,
    text: String,
    reply_to: Option<Uuid>,
    reply_to_seq: Option<usize>,
    created_at: String,
}

#[derive(Deserialize, Serialize)]
struct Reaction {
    emoji: String,
    count: usize,
    mine: bool,
}

#[derive(Default, Deserialize, Serialize)]
pub(super) struct Thread {
    comments: Vec<Comment>,
    pub(super) total: usize,
    reactions: Vec<Reaction>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Cursor {
    pub id: Uuid,
    base: u64,
    after: usize,
}

impl Cursor {
    pub fn read(self, api: &Api, path: &str, latest: bool) -> StorageResult<(Self, Thread)> {
        let page = |after: usize| -> StorageResult<Thread> {
            api.get(&format!(
                "{path}/{}/discussion?base={}&after={after}",
                self.id, self.base
            ))
        };
        let data = page(self.after)?;
        let last = page_start(data.total.saturating_sub(1));
        if (latest || self.after > last) && self.after != last {
            return Ok((
                Self {
                    after: last,
                    ..self
                },
                page(last)?,
            ));
        }
        Ok((self, data))
    }

    pub fn valid_for(self, items: &[Material]) -> bool {
        items
            .iter()
            .any(|x| x.id == self.id && x.version == self.base)
    }
}

impl Materials {
    pub(super) fn visible_comments(&self, key: Key) -> impl Iterator<Item = (Uuid, usize, &str)> {
        let panel = &self.discussion;
        let local = !key.0;
        let thread = if local {
            self.book.discussions.get(&key.1)
        } else {
            panel.page.as_ref().filter(|_| panel.active == Some(key))
        };
        thread
            .into_iter()
            .flat_map(|thread| thread.comments.iter().enumerate())
            .map(move |(index, c)| {
                (
                    c.id,
                    if local {
                        page_start(index)
                    } else {
                        panel.after
                    },
                    c.text.as_str(),
                )
            })
    }
}

fn page_start(index: usize) -> usize {
    index / PAGE * PAGE
}

pub(super) enum Change {
    React(&'static str, bool),
    Comment {
        id: Uuid,
        text: String,
        reply_to: Option<Uuid>,
    },
}

impl Change {
    pub fn writes_comment(&self) -> bool {
        matches!(self, Self::Comment { .. })
    }

    pub fn write(&self, api: &Api, path: &str, cursor: Cursor) -> StorageResult<()> {
        let path = format!("{path}/{}/discussion", cursor.id);
        let base = cursor.base;
        match self {
            Self::React(emoji, active) => {
                api.put(
                    &format!("{path}/reactions"),
                    &json!({"base":base,"emoji":emoji,"active":active}),
                )?;
            }
            Self::Comment { id, text, reply_to } => {
                api.put(
                    &format!("{path}/comments/{id}"),
                    &json!({"base":base,"text":text,"reply_to":reply_to}),
                )?;
            }
        }
        Ok(())
    }
}

impl Thread {
    fn apply(&mut self, change: &Change) {
        match change {
            Change::React(emoji, active) => {
                self.reactions.retain(|r| r.emoji != *emoji);
                if *active {
                    self.reactions.push(Reaction {
                        emoji: (*emoji).into(),
                        count: 1,
                        mine: true,
                    });
                }
            }
            Change::Comment { id, text, reply_to } => {
                if self.comments.iter().any(|c| c.id == *id) {
                    return;
                }
                let reply_to_seq =
                    reply_to.and_then(|p| self.comments.iter().find(|c| c.id == p).map(|c| c.seq));
                self.comments.push(Comment {
                    id: *id,
                    seq: self.comments.len() + 1,
                    author: Uuid::nil(),
                    text: text.clone(),
                    reply_to: *reply_to,
                    reply_to_seq,
                    created_at: chrono::Utc::now().to_rfc3339(),
                });
                self.total = self.comments.len();
            }
        }
    }
}

struct Composer {
    base: u64,
    field: Field,
    parent: Option<(Uuid, usize)>,
    // A lost acknowledgement can be retried with the same id. A changed
    // comment or reply target is a new operation.
    retry: Option<(Uuid, String, Option<Uuid>)>,
}

#[derive(Default)]
pub(super) struct Panel {
    active: Option<Key>,
    pub(super) highlight: Option<Uuid>,
    picker: bool,
    drafts: BTreeMap<Key, Composer>,
    after: usize,
    page: Option<Thread>,
}

impl Panel {
    pub fn forget(&mut self, key: Key) {
        if self.active == Some(key) {
            self.active = None;
            self.page = None;
        }
        self.drafts.remove(&key);
    }

    pub fn disconnect(&mut self) {
        self.drafts.retain(|key, _| !key.0);
        if self.active.is_some_and(|key| key.0) {
            self.active = None;
            self.page = None;
        }
    }

    pub fn cursor(&self, data: Option<&Snapshot>) -> Option<Cursor> {
        let (true, id) = self.active? else {
            return None;
        };
        let base = data?.items.iter().find(|x| x.id == id)?.version;
        Some(Cursor {
            id,
            base,
            after: self.after,
        })
    }

    pub fn receive(&mut self, data: Option<&Snapshot>, page: Option<(Cursor, Thread)>) {
        if let Some(data) = data {
            self.drafts
                .retain(|key, _| !key.0 || data.items.iter().any(|i| i.id == key.1));
        }
        let Some((true, id)) = self.active else {
            return;
        };
        self.page = None;
        let Some(data) = data else { return };
        if !data.items.iter().any(|x| x.id == id) {
            self.forget((true, id));
        } else if let Some((cursor, thread)) = page
            && cursor.id == id
            && cursor.valid_for(&data.items)
        {
            self.after = cursor.after;
            self.page = Some(thread);
        }
    }

    pub fn acknowledge(&mut self, key: Key, change: &Change, cx: &mut Context<Desktop>) {
        if let Change::Comment { text, reply_to, .. } = change
            && let Some(draft) = self.drafts.get_mut(&key)
            && draft.field.read(cx).as_str().trim() == text
            && draft.parent.map(|p| p.0) == *reply_to
        {
            draft.field.update(cx, |v, cx| v.emplace("", cx));
            draft.retry = None;
            draft.parent = None;
        }
    }
}

impl Desktop {
    pub(super) fn discussion_key(&self, key: Key) -> Option<Key> {
        let m = &self.materials;
        if key.0 || (m.remote.is_none() && !self.server.signed_in()) {
            return Some(key);
        }
        let data = m.server()?;
        let local = m.find(key)?;
        data.items
            .iter()
            .find(|i| i.id == key.1 && i.author == Some(data.user) && i.kind == local.kind)
            .map(Material::key)
    }

    pub(super) fn prepare_journal_discussion(&mut self, key: Key, cx: &mut Context<Self>) {
        if let Some(key) = self.discussion_key(key)
            && self.materials.discussion.active != Some(key)
        {
            self.show_discussion(key, 0, cx);
        }
    }

    pub(super) fn preview_discussion(
        &self,
        item: &Material,
        data: &Snapshot,
        cx: &Context<Self>,
    ) -> Div {
        let panel = &self.materials.discussion;
        let mut view = stack().child(heading(tr("Discussion")));
        if self.materials.busy() {
            return view.child(label(tr("Loading…")));
        }
        let Some(thread) = panel
            .page
            .as_ref()
            .filter(|_| panel.active == Some(item.key()))
        else {
            return view.child(label(tr("Could not load the discussion.")));
        };
        for comment in &thread.comments {
            view = view
                .child(label(data.name(comment.author).to_owned()))
                .child(div().child(comment.text.clone()).whitespace_normal());
        }
        let mut footer = row().child(label(thread.total.to_string()));
        for reaction in &thread.reactions {
            footer = footer.child(label(format!("{} {}", reaction.emoji, reaction.count)));
        }
        let key = item.key();
        for (id, offset, title) in [
            (
                "earlier-preview",
                panel.after.checked_sub(PAGE),
                tr("Previous"),
            ),
            (
                "later-preview",
                (panel.after + PAGE < thread.total).then_some(panel.after + PAGE),
                tr("Next"),
            ),
        ] {
            if let Some(after) = offset {
                footer = footer.child(button(id, title).on_click(
                    cx.listener(move |app, _, _, cx| app.show_discussion(key, after, cx)),
                ));
            }
        }
        view.child(footer)
    }

    pub(super) fn show_discussion(&mut self, key: Key, after: usize, cx: &mut Context<Self>) {
        let Some(base) = self.materials.find(key).map(|v| v.version) else {
            return;
        };
        if key.0 && self.materials.busy() {
            return;
        }
        let panel = &mut self.materials.discussion;
        panel
            .drafts
            .retain(|_, d| d.parent.is_some() || !d.field.read(cx).as_str().trim().is_empty());
        panel.active = Some(key);
        panel.highlight = None;
        panel.picker = false;
        panel.after = after;
        panel.page = None;
        panel.drafts.entry(key).or_insert_with(|| Composer {
            base,
            field: field("", cx),
            parent: None,
            retry: None,
        });
        if key.0 {
            self.request_materials(Action::Load, cx);
        }
        cx.notify();
    }

    fn post_comment(&mut self, key: Key, version: u64, cx: &mut Context<Self>) {
        let Some(draft) = self.materials.discussion.drafts.get_mut(&key) else {
            return;
        };
        let text = draft.field.read(cx).as_str().trim().to_owned();
        if text.is_empty() {
            return;
        }
        if !valid_comment(&text) {
            self.error = Some(tr("Comments are limited to 4096 bytes.").into());
            cx.notify();
            return;
        }
        let reply_to = draft.parent.map(|p| p.0);
        let id = draft
            .retry
            .as_ref()
            .filter(|(_, previous, reply)| previous == &text && reply == &reply_to)
            .map_or_else(Uuid::new_v4, |(id, _, _)| *id);
        draft.retry = Some((id, text.clone(), reply_to));
        self.write_discussion(key, version, Change::Comment { id, text, reply_to }, cx);
    }

    fn write_discussion(&mut self, key: Key, version: u64, change: Change, cx: &mut Context<Self>) {
        if self.discussion_key(key) != Some(key) {
            return;
        }
        let m = &mut self.materials;
        if m.discussion.active != Some(key) || m.find(key).is_none() {
            return;
        }
        if key.0 {
            if m.server().is_some_and(Snapshot::may_discuss)
                && let Some(cursor) = m.discussion.cursor(m.server())
                && cursor.base == version
            {
                self.request_materials(Action::Discuss(cursor, change), cx);
            }
        } else if let Some(path) = m.path.as_deref() {
            if m.book
                .change(path, |book| {
                    book.discussions.entry(key.1).or_default().apply(&change)
                })
                .is_err()
            {
                self.error = Some(tr("Could not update the discussion. Check access and refresh before retrying.").into());
            } else {
                m.discussion.acknowledge(key, &change, cx);
                if change.writes_comment() {
                    m.discussion.after =
                        page_start(m.book.discussions[&key.1].total.saturating_sub(1));
                }
            }
        }
        cx.notify();
    }

    pub(super) fn discussion_panel(
        &self,
        item: &Material,
        index: usize,
        cx: &Context<Self>,
    ) -> Div {
        let Some(key) = self.discussion_key(item.key()) else {
            return stack().child(
                label(tr("Open or share the server copy to discuss this entry."))
                    .whitespace_normal(),
            );
        };
        let Some(item) = self.materials.find(key) else {
            return stack();
        };
        let version = item.version;
        let m = &self.materials;
        let panel = &m.discussion;
        let open = panel.active == Some(key);
        let busy = key.0 && m.busy();
        let write = !key.0 || m.server().is_some_and(Snapshot::may_discuss);
        let journal = self.workspace == Workspace::Knowledge;
        let mut head = row().child(
            choice(("discussion", index), tr("Discussion"), open).on_click(cx.listener(
                move |app, _, _, cx| {
                    if open {
                        app.materials.discussion.active = None;
                        app.materials.discussion.page = None;
                        cx.notify();
                    } else {
                        app.show_discussion(key, 0, cx);
                    }
                },
            )),
        );
        let body = if journal {
            stack().gap_5()
        } else {
            stack().pt_3().border_t_1().border_color(color(BORDER))
        };
        if !open {
            return body.child(head);
        }
        let empty = Thread::default();
        let (thread, comments) = if key.0 {
            let Some(data) = panel.page.as_ref() else {
                return body.child(head).child(label(if busy {
                    tr("Connecting…")
                } else {
                    tr("Could not load the discussion.")
                }));
            };
            (data, data.comments.as_slice())
        } else {
            let data = m.book.discussions.get(&key.1).unwrap_or(&empty);
            (data, &data.comments[panel.after.min(data.comments.len())..])
        };
        head = if journal {
            row()
        } else {
            head.child(label(thread.total.to_string()))
                .child(div().flex_1())
        };
        if key.0
            && let Some(data) = m.server()
        {
            head = head.child(label(format!(
                "{} · {}",
                tr("PWQ Server"),
                data.audience(item)
            )));
        }
        for (i, emoji) in REACTIONS.into_iter().enumerate() {
            let reaction = thread.reactions.iter().find(|x| x.emoji == emoji);
            let mine = reaction.is_some_and(|r| r.mine);
            let count = reaction.map_or(0, |r| r.count);
            if journal && !panel.picker && count == 0 && !matches!(emoji, "👍" | "❤️" | "👀")
            {
                continue;
            }
            if write && !busy {
                let caption = if count > 0 {
                    format!("{emoji} {count}")
                } else {
                    emoji.to_owned()
                };
                head = head.child(choice(("react", i), caption, mine).py(px(6.)).on_click(
                    cx.listener(move |app, _, _, cx| {
                        app.write_discussion(key, version, Change::React(emoji, !mine), cx)
                    }),
                ));
            } else if count > 0 {
                head = head.child(label(format!("{emoji} {count}")));
            }
        }
        if journal && write && !busy {
            head = head.child(
                tool_button(
                    "reaction-picker",
                    if panel.picker { "close.svg" } else { "add.svg" },
                    tr("Discussion"),
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    let panel = &mut app.materials.discussion;
                    panel.picker = !panel.picker;
                    cx.notify();
                })),
            );
        }
        let mut body = body.child(head).when(journal, |b| {
            b.child(
                row()
                    .pt_5()
                    .border_t_1()
                    .border_color(color(BORDER))
                    .child(heading(tr("Discussion")))
                    .child(label(thread.total.to_string())),
            )
        });
        let mut composer = stack();
        if !key.0 {
            composer = composer.child(label(tr("Reactions and comments stay on this device.")));
        }
        if write && let Some(draft) = panel.drafts.get(&key) {
            if let Some((_, seq)) = draft.parent {
                composer = composer.child(
                    row()
                        .child(label(format!("{} #{seq}", tr("Replying to"))))
                        .child(button("cancel-reply", tr("Cancel")).on_click(cx.listener(
                            move |app, _, _, cx| {
                                if let Some(d) = app.materials.discussion.drafts.get_mut(&key) {
                                    d.parent = None;
                                }
                                cx.notify();
                            },
                        ))),
                );
            }
            let stale = key.0 && draft.base != version;
            if stale {
                composer =
                    composer.child(
                        row()
                            .child(label(tr(
                                "The server copy changed. Review the audience before posting.",
                            )))
                            .child(button("review-discussion", tr("Confirm")).on_click(
                                cx.listener(move |app, _, _, cx| {
                                    if let Some(d) = app.materials.discussion.drafts.get_mut(&key) {
                                        d.base = version;
                                        d.parent = None;
                                    }
                                    cx.notify();
                                }),
                            )),
                    );
            }
            composer = composer.child(
                card()
                    .p_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(div().flex_1().min_w_0().child(field_view(
                        &draft.field,
                        tr("Add a comment…"),
                        true,
                        false,
                    )))
                    .when(!busy && !stale, |b| {
                        b.child(
                            control("post-comment")
                                .aria_label(tr("Post comment"))
                                .bg(color(ACCENT))
                                .px_2()
                                .py_1()
                                .child(glyph("chevron-right.svg", 16., BACKGROUND))
                                .on_click(cx.listener(move |app, _, _, cx| {
                                    app.post_comment(key, version, cx)
                                })),
                        )
                    }),
            );
        }
        if thread.total > PAGE && !busy {
            let mut pages = row();
            for (i, (caption, offset)) in [
                (tr("Previous"), panel.after.saturating_sub(PAGE)),
                (tr("Next"), panel.after.saturating_add(PAGE)),
                (tr("Latest"), page_start(thread.total - 1)),
            ]
            .into_iter()
            .enumerate()
            {
                if offset != panel.after && offset < thread.total {
                    pages = pages.child(button(("discussion-page", i), caption).on_click(
                        cx.listener(move |app, _, _, cx| app.show_discussion(key, offset, cx)),
                    ));
                }
            }
            body = body.child(pages);
        }
        for c in comments.iter().take(PAGE) {
            let author = if key.0 {
                m.server()
                    .map_or_else(|| tr("Former member"), |s| s.name(c.author))
            } else {
                tr("You")
            };
            let date = chrono::DateTime::parse_from_rfc3339(&c.created_at)
                .map(|d| {
                    d.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                })
                .unwrap_or_default();
            let mut meta = row().child(label(format!("#{} · {author} · {date}", c.seq)));
            if let Some(parent) = c.reply_to_seq {
                let caption = format!("{} #{parent}", tr("Replying to"));
                let offset = page_start(parent.saturating_sub(1));
                if offset != panel.after && !busy {
                    meta = meta.child(button(("reply-parent", c.seq), caption).on_click(
                        cx.listener(move |app, _, _, cx| app.show_discussion(key, offset, cx)),
                    ));
                } else {
                    meta = meta.child(label(caption));
                }
            }
            let mut text = stack()
                .when(panel.highlight == Some(c.id), |d| {
                    d.bg(color(SELECTED))
                        .border_l_2()
                        .border_color(color(ACCENT))
                        .pl_2()
                })
                .gap_1()
                .flex_1()
                .child(meta)
                .child(div().whitespace_normal().child(c.text.clone()));
            if write && !busy {
                let parent = (c.id, c.seq);
                text = text.child(
                    row().child(
                        button(("reply", c.seq), tr("Reply"))
                            .bg(color(SIDEBAR))
                            .text_color(color(MUTED))
                            .on_click(cx.listener(move |app, _, window, cx| {
                                if let Some(draft) = app.materials.discussion.drafts.get_mut(&key) {
                                    draft.parent = Some(parent);
                                    window.focus(&draft.field.focus_handle(cx), cx);
                                }
                                cx.notify();
                            })),
                    ),
                );
            }
            let initials: String = author
                .split_whitespace()
                .filter_map(|w| w.chars().next())
                .take(2)
                .flat_map(char::to_uppercase)
                .collect();
            body = body.child(
                div()
                    .flex()
                    .gap_2()
                    .when(c.reply_to.is_some(), |s| s.pl_5())
                    .when(journal, |r| {
                        r.child(
                            div()
                                .flex()
                                .flex_none()
                                .items_center()
                                .justify_center()
                                .size(px(28.))
                                .rounded_full()
                                .bg(color(SECONDARY).alpha(0.2))
                                .text_color(color(SECONDARY))
                                .text_size(px(11.))
                                .font_weight(gpui::FontWeight::BOLD)
                                .child(initials),
                        )
                    })
                    .child(text),
            );
        }
        body.child(composer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_threads_follow_local_ids_and_never_the_shared_material() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("Notebook.json");
        let mut book = Book::default();
        let mut item = Material::new(Kind::Note, "Harbour".into(), "A ferry".into());
        let key = item.id;
        book.save(&file, item.clone(), 0)?;
        let first = Uuid::new_v4();
        book.change(&file, |book| {
            let thread = book.discussions.entry(key).or_default();
            let post = Change::Comment {
                id: first,
                text: "Private detail".into(),
                reply_to: None,
            };
            thread.apply(&post);
            thread.apply(&post);
            thread.apply(&Change::Comment {
                id: Uuid::new_v4(),
                text: "Another thought".into(),
                reply_to: Some(first),
            });
            thread.apply(&Change::React("🎉", true));
            thread.apply(&Change::React("🎉", true));
        })?;
        item.title = "Revised".into();
        book.save(&file, item, 0)?;
        let mut restored = Book::read(&file)?;
        let thread = restored.discussions.get_mut(&key).expect("private thread");
        assert_eq!(thread.comments.len(), 2);
        assert_eq!(thread.total, 2);
        assert_eq!(thread.comments[1].reply_to_seq, Some(1));
        assert_eq!(thread.reactions.len(), 1);
        thread.apply(&Change::React("🎉", false));
        assert!(thread.reactions.is_empty());
        assert!(!serde_json::to_string(&restored.items)?.contains("Private detail"));
        Ok(())
    }

    #[test]
    fn comment_hits_keep_original_page_and_authority() {
        let mut m = Materials::default();
        let local = Uuid::new_v4();
        let mut t = Thread::default();
        for i in 0..=PAGE {
            t.comments.push(Comment {
                id: Uuid::from_u128(i as u128),
                seq: i + 1,
                author: Uuid::nil(),
                text: "Ferry".into(),
                reply_to: None,
                reply_to_seq: None,
                created_at: String::new(),
            });
        }
        m.book.discussions.insert(local, t);
        assert_eq!(
            m.visible_comments((false, local)).last(),
            Some((Uuid::from_u128(PAGE as u128), PAGE, "Ferry"))
        );
        assert!(m.visible_comments((true, local)).next().is_none());
    }

    #[test]
    fn cursor_checks_identity_version_and_page_boundaries() -> StorageResult<()> {
        let mut item = Material::new(Kind::Knowledge, "Piers".into(), "Two".into());
        item.author = Some(Uuid::new_v4());
        item.version = 5;
        let cursor = Cursor {
            id: item.id,
            base: 5,
            after: 0,
        };
        assert!(cursor.valid_for(std::slice::from_ref(&item)));
        item.version += 1;
        assert!(!cursor.valid_for(std::slice::from_ref(&item)));
        item.id = Uuid::new_v4();
        item.version = 5;
        assert!(!cursor.valid_for(std::slice::from_ref(&item)));
        let page: Thread = serde_json::from_value(json!({
            "comments":[{"id":Uuid::new_v4(),"seq":51,"text":"Reply","reply_to":Uuid::new_v4(),
                "reply_to_seq":50,"author":item.author,"created_at":"2026-01-25T13:45:30+00:00"}],
            "reactions":[{"emoji":"🔥","mine":true,"count":3}],"more":false,"total":51
        }))?;
        assert_eq!(page_start(page.total - 1), 50);
        assert_eq!(
            page_start(page.comments[0].reply_to_seq.expect("parent") - 1),
            0
        );
        assert!(page.reactions[0].mine);
        Ok(())
    }
}
