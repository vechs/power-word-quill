//! While connected, write discussions only to the reviewed server publication.
//! Keep existing local threads private across reconnects.
use super::*;
mod alerts;
mod citation;
mod notification;
pub(super) use alerts::Jump;
pub(super) use notification::Mention;
use quill_design::composer::{Audience, ReaderAccess};
use quill_sync::{REACTIONS, SharedMaterial, SharedMaterials, material_protocol::COMMENT_PAGE};

pub(super) const AUDIENCES: [(&str, &str); 4] = [
    ("Only me", "private"),
    ("Campaign members", "campaign"),
    ("Selected members", "selected"),
    ("GMs", "gm"),
];

fn audience_changed(before: &SharedMaterial, after: &SharedMaterial) -> bool {
    before.visibility != after.visibility
        || (before.visibility == "selected"
            && (before.recipients.len() != after.recipients.len()
                || before
                    .recipients
                    .iter()
                    .any(|id| !after.recipients.contains(id))))
}

fn reader_impact(
    shared: &SharedMaterials,
    before: &SharedMaterial,
    after: &SharedMaterial,
) -> Vec<ReaderAccess<String>> {
    fn eligible(item: &SharedMaterial) -> impl Fn(&str, bool) -> bool + '_ {
        let audience = Audience::ALL
            .into_iter()
            .find(|a| a.key() == item.visibility)
            .unwrap_or_default();
        let selected: std::collections::HashSet<_> =
            item.recipients.iter().map(String::as_str).collect();
        move |id, gm| audience.includes_reader(gm, selected.contains(id))
    }
    let old = eligible(before);
    let proposed = eligible(after);
    shared
        .members
        .iter()
        .filter(|m| m.user_id != shared.user_id)
        .filter_map(|m| {
            let gm = m.is_campaign_gm();
            ReaderAccess::between(
                m.user_id.clone(),
                &m.name,
                old(&m.user_id, gm),
                proposed(&m.user_id, gm),
            )
        })
        .collect()
}

struct Candidate<'a> {
    id: &'a str,
    caption: String,
    selected: bool,
}

fn candidates<'a>(shared: &'a SharedMaterials, selected: &[String]) -> Vec<Candidate<'a>> {
    let mut counts = std::collections::HashMap::new();
    let chosen: std::collections::HashSet<_> = selected.iter().collect();
    let mut members: Vec<_> = shared
        .members
        .iter()
        .filter(|m| m.user_id != shared.user_id)
        .map(|m| {
            let key = m.name.trim().to_lowercase();
            *counts.entry(key.clone()).or_insert(0usize) += 1;
            (key, m)
        })
        .collect();
    members.sort_unstable_by(|(key, a), (other, b)| {
        key.cmp(other).then_with(|| a.user_id.cmp(&b.user_id))
    });
    members
        .into_iter()
        .map(|(key, m)| Candidate {
            id: &m.user_id,
            caption: if counts[&key] > 1 || key.is_empty() {
                // Display the full ID for ambiguous accounts. A short suffix can collide.
                format!("{} · {}", m.name, m.user_id)
            } else {
                m.name.clone()
            },
            selected: chosen.contains(&m.user_id),
        })
        .collect()
}

fn author(shared: &SharedMaterials, id: &str) -> String {
    if id == shared.user_id {
        return "You".into();
    }
    shared
        .members
        .iter()
        .find(|m| m.user_id == id)
        .map_or_else(|| "Former member".into(), |m| m.name.clone())
}

fn toggle(values: &mut Vec<String>, value: &str) {
    if let Some(pos) = values.iter().position(|v| v == value) {
        values.remove(pos);
    } else {
        values.push(value.to_owned())
    }
}

fn comment_card(seq: u64, name: &str, date: &str, reply: Option<u64>, text: &str) -> Div {
    card()
        .child(
            label(format!(
                "#{seq}  ·  {name}  ·  {}",
                date.get(..10).unwrap_or(date)
            ))
            .text_color(rgb(colours().secondary)),
        )
        .when_some(reply, |card, parent| {
            card.child(label(format!("In reply to #{parent}")))
        })
        .child(
            div()
                .id(("comment-body", seq as usize))
                .role(Role::Label)
                .aria_label(format!("#{seq} · {name} · {text}"))
                .child(text.to_owned()),
        )
}

enum WriteTarget<'a> {
    Local,
    Server(&'a quill_sync::Discussion),
    Unavailable,
}

impl Reader {
    pub(super) fn visible_campaign(&self) -> bool {
        self.remote
            && self.state.status == Status::Connected
            && self.campaign.as_ref() == Some(&self.state.shared.campaign)
            && self.knowledge.scope == self.scope()
    }

    // Recheck at submission, including when a native input dialog outlives
    // its connection. Never redirect a pending local edit to a server thread.
    fn write_target(&self, id: &str, version: u64) -> WriteTarget<'_> {
        let Some(entry) = self
            .selected_entry()
            .filter(|e| e.id == id && e.version == version)
        else {
            return WriteTarget::Unavailable;
        };
        if self.knowledge.scope != self.scope() || self.knowledge.scope.is_empty() {
            return WriteTarget::Unavailable;
        }
        if !entry.shared && (!self.remote || self.state.status != Status::Connected) {
            return WriteTarget::Local;
        }
        let shared = &self.state.shared;
        if entry.shared
            && self.visible_campaign()
            && shared.writable
            && !shared.busy
            && let Some(key) = id.strip_prefix("shared:")
            && shared
                .items
                .iter()
                .any(|i| i.id == key && i.version == version)
            && let Some(thread) = shared
                .discussion
                .as_ref()
                .filter(|d| d.id == key && d.version == version)
        {
            return WriteTarget::Server(thread);
        }
        WriteTarget::Unavailable
    }

    fn toggle_reaction(&mut self, id: &str, version: u64, emoji: &str) {
        match (self.write_target(id, version), &self.client) {
            (WriteTarget::Server(thread), Some(client)) => {
                let mine = thread.reactions.iter().any(|v| v.emoji == emoji && v.mine);
                client.react(&thread.id, version, emoji, !mine);
            }
            (WriteTarget::Local, _) => {
                let mut items = self.knowledge.entries.clone();
                if let Some(entry) = items.iter_mut().find(|v| !v.shared && v.id == id) {
                    toggle(&mut entry.reactions, emoji);
                    self.save_entries(items);
                }
            }
            _ => self.knowledge.notice = "Reopen the discussion before reacting.".into(),
        }
    }

    pub(super) fn submit_comment(
        &mut self,
        id: &str,
        version: u64,
        reply: Option<String>,
        text: &str,
    ) {
        if !quill_sync::material_protocol::valid_comment(text) {
            self.knowledge.notice = format!(
                "Comments must be between 1 and {} bytes.",
                quill_sync::material_protocol::COMMENT_BYTES
            );
            return;
        }
        match (self.write_target(id, version), &self.client) {
            (WriteTarget::Server(thread), Some(client)) => {
                client.comment(&thread.id, version, text.into(), reply);
            }
            (WriteTarget::Local, _) => {
                let mut items = self.knowledge.entries.clone();
                if let Some(e) = items.iter_mut().find(|e| !e.shared && e.id == id) {
                    self.knowledge.comment_after = 0;
                    e.comments.push(Comment {
                        text: text.into(),
                        reply: reply.and_then(|s| s.parse().ok()),
                        date: today(),
                    });
                    self.save_entries(items);
                }
            }
            _ => self.knowledge.notice = "Entry changed. Reopen it before commenting.".into(),
        }
    }

    fn browse_server_entries(&mut self) {
        if !self.visible_campaign() {
            return;
        }
        let k = &mut self.knowledge;
        k.selected = None;
        k.deleting = false;
        k.sharing = false;
        k.query.clear();
        k.collection = None;
        k.status = None;
        k.offset = 0;
        k.server_entries_only = true;
    }

    pub(super) fn discussion(&self, e: &Entry, cx: &Context<Self>) -> Div {
        let shared = &self.state.shared;
        let key = e.id.strip_prefix("shared:").unwrap_or_default();
        let version = e.version;
        let page = shared
            .discussion
            .as_ref()
            .filter(|t| self.visible_campaign() && e.shared && t.id == key && t.version == version);
        let interactive = !matches!(self.write_target(&e.id, version), WriteTarget::Unavailable);
        let mut body = stack().pt_3().child(title("Discussion"));
        if e.shared {
            if !self.visible_campaign() {
                return body.child(label("Reconnect to view this discussion."));
            }
            if let Some(item) = shared
                .items
                .iter()
                .find(|item| item.id == key && item.version == version)
            {
                let audience = AUDIENCES
                    .iter()
                    .find(|(_, value)| *value == item.visibility)
                    .map_or("Shared", |(name, _)| *name);
                body = body.child(label(format!(
                    "{}  ·  {}",
                    author(shared, &item.author),
                    audience
                )));
            }
            if shared.busy {
                body = body.child(label("Updating…"))
            }
            if page.is_none() {
                let id = key.to_owned();
                return body.when(!shared.busy, |b| {
                    b.child(action(
                        "get-thread",
                        "Load discussion",
                        false,
                        cx,
                        move |r| {
                            if let Some(c) = &r.client {
                                c.discussion(&id, version, 0);
                            }
                        },
                    ))
                });
            }
            if !shared.writable {
                body = body.child(label("You can read this conversation."))
            }
        } else if self.remote && self.state.status == Status::Connected {
            // Share creates a distinct UUID. Never infer a destination from a
            // matching title or body, which may belong to another audience.
            body = body.child(label(
                "Open the server copy to comment or react. Use Share first if this entry is private.",
            ));
            if self.visible_campaign() && !shared.items.is_empty() {
                body = body.child(action(
                    "discussion-server-entries",
                    "Show server entries",
                    true,
                    cx,
                    |r| {
                        r.browse_server_entries();
                    },
                ));
            }
            if e.comments.is_empty() && e.reactions.is_empty() {
                return body;
            }
            body = body.child(label("Previous phone discussion · Read only"));
        } else {
            body = body.child(label("Comments and reactions stay on this phone."));
        }
        for (i, group) in REACTIONS.chunks(4).enumerate() {
            body = body.child(row().children(group.iter().enumerate().map(|(j, &emoji)| {
                let (count, mine) = if let Some(p) = page {
                    p.reactions
                        .iter()
                        .find(|v| v.emoji == emoji)
                        .map_or((0, false), |v| (v.count, v.mine))
                } else {
                    let mine = e.reactions.iter().any(|v| v == emoji);
                    (u64::from(mine), mine)
                };
                let index = 4 * i + j;
                let name = [
                    "Like", "Love", "Laugh", "Wow", "Sad", "Party", "Eyes", "Fire",
                ][index];
                let id = e.id.clone();
                let mut button = div()
                    .id(("react", index))
                    .flex()
                    .gap_1()
                    .items_center()
                    .justify_center()
                    .h(px(48.))
                    .min_w(px(64.))
                    .px_2()
                    .rounded_lg()
                    .aria_label(format!("{name} {count}"))
                    .aria_selected(mine)
                    .bg(rgb(if mine {
                        colours().accent
                    } else {
                        colours().border
                    }))
                    .text_color(rgb(if mine {
                        colours().paper
                    } else {
                        colours().text
                    }));
                #[cfg(target_os = "android")]
                let icon = android::emoji(index);
                #[cfg(not(target_os = "android"))]
                let icon: Option<Arc<gpui::Image>> = None;
                button = if let Some(img) = icon {
                    button.child(gpui::img(img).size(px(24.)))
                } else {
                    button.child(name)
                };
                button.child(count.to_string()).when(interactive, |v| {
                    v.role(Role::Button)
                        .on_click(cx.listener(move |r, _, _, cx| {
                            r.toggle_reaction(&id, version, emoji);
                            cx.notify()
                        }))
                })
            })));
        }
        if interactive && let Some(thread) = page.filter(|d| d.following.is_some()) {
            body = body.child(self.mention_picker(thread, cx));
        }
        let count = page.map_or(e.comments.len() as u64, |v| v.total);
        let id = e.id.clone();
        body = body.child(
            row()
                .child(label(format!("Comments ({count})")).flex_1())
                .when(interactive, |r| {
                    r.child(action(
                        "comment",
                        format!("+ {}", tr("Comment")),
                        true,
                        cx,
                        move |r| r.prompt(Input::Comment(id.clone(), version, None)),
                    ))
                }),
        );
        if let Some(p) = page {
            body = body.children(self.subscription(p, cx));
            let prev = p.after.saturating_sub(COMMENT_PAGE as u64);
            let next = p.comments.last().map_or(p.after, |c| c.seq);
            let previous_id = key.to_owned();
            let next_id = key.to_owned();
            if p.after > 0 || p.more {
                body = body.child(
                    row()
                        .when(p.after > 0, |v| {
                            v.child(action("thread-prev", "Previous", false, cx, move |r| {
                                if let Some(c) = &r.client {
                                    c.discussion(&previous_id, version, prev);
                                }
                            }))
                        })
                        .when(p.more, |v| {
                            v.child(action("thread-next", "Next", false, cx, move |r| {
                                if let Some(c) = &r.client {
                                    c.discussion(&next_id, version, next);
                                }
                            }))
                        }),
                );
            }
            for (index, c) in p.comments.iter().enumerate() {
                let id = e.id.clone();
                let parent = c.id.clone();
                body = body.child(
                    comment_card(
                        c.seq,
                        &author(shared, &c.author),
                        &c.created_at,
                        c.reply_to_seq,
                        &c.text,
                    )
                    .when(c.unread, |row| {
                        row.child(
                            label(tr(if c.mentioned { "@You" } else { "Unread" }))
                                .text_color(rgb(colours().accent)),
                        )
                    })
                    .when(interactive, |v| {
                        v.child(action(("reply", index), "Reply", false, cx, move |r| {
                            r.prompt(Input::Comment(id.clone(), version, Some(parent.clone())));
                        }))
                    }),
                );
            }
        } else {
            let start = self
                .knowledge
                .comment_after
                .min(e.comments.len().saturating_sub(1));
            if e.comments.len() > COMMENT_PAGE {
                body = body.child(
                    row()
                        .when(start > 0, |v| {
                            v.child(action("local-prev", "Newer", false, cx, move |r| {
                                r.knowledge.comment_after = start.saturating_sub(COMMENT_PAGE)
                            }))
                        })
                        .when(start + COMMENT_PAGE < e.comments.len(), |v| {
                            v.child(action("local-next", "Older", false, cx, move |r| {
                                r.knowledge.comment_after = start + COMMENT_PAGE
                            }))
                        }),
                );
            }
            for (i, c) in e
                .comments
                .iter()
                .enumerate()
                .rev()
                .skip(start)
                .take(COMMENT_PAGE)
            {
                let id = e.id.clone();
                body = body.child(
                    comment_card(
                        i as u64 + 1,
                        "You",
                        &c.date,
                        c.reply.map(|n| n as u64),
                        &c.text,
                    )
                    .when(interactive, |card| {
                        card.child(action(("local-reply", i), "Reply", false, cx, move |r| {
                            r.prompt(Input::Comment(
                                id.clone(),
                                version,
                                Some((i + 1).to_string()),
                            ));
                        }))
                    }),
                );
            }
        }
        body
    }

    pub(super) fn begin_update(&mut self, id: &str, version: u64) {
        let s = &self.state.shared;
        if !self.visible_campaign()
            || s.busy
            || !s.can_update(id, version)
            || self.selected_entry().is_none_or(|e| {
                !e.shared || e.id.strip_prefix("shared:") != Some(id) || e.version != version
            })
        {
            return;
        }
        let Some(item) = s.items.iter().find(|i| i.id == id) else {
            return;
        };
        let Some(index) = AUDIENCES.iter().position(|(_, v)| *v == item.visibility) else {
            return;
        };
        let k = &mut self.knowledge;
        k.secret_confirmation = None;
        k.citation = None;
        k.covers.borrow_mut().remove("shared:preview");
        k.sharing = true;
        k.recipient_page = 0;
        k.recipient_query.clear();
        k.audience = index;
        k.confirming_audience = false;
        k.recipients = item.recipients.clone();
        k.update = Some(SharedMaterial {
            id: id.into(),
            version,
            kind: item.kind.clone(),
            title: item.title.clone(),
            text: item.text.clone(),
            has_image: item.has_image,
            images: item
                .images
                .iter()
                .map(|i| quill_sync::MaterialImage {
                    id: i.id.clone(),
                    alt: i.alt.clone(),
                    ..Default::default()
                })
                .collect(),
            visibility: item.visibility.clone(),
            recipients: item.recipients.clone(),
            ..Default::default()
        });
    }

    fn recipient_picker(&self, cx: &Context<Self>) -> Div {
        const PER_PAGE: usize = 10;
        let k = &self.knowledge;
        let mut all = candidates(&self.state.shared, &k.recipients);
        let query = k.recipient_query.to_lowercase();
        let mut panel = stack().child(label("Choose one or more members."));
        if all.len() > PER_PAGE || !query.is_empty() {
            let search = format!(
                "⌕  {}",
                if query.is_empty() {
                    tr("Campaign members")
                } else {
                    &k.recipient_query
                }
            );
            panel = panel.child(
                row()
                    .child(action("find-recipient", search, false, cx, |r| {
                        r.prompt(Input::RecipientQuery)
                    }))
                    .when(!query.is_empty(), |v| {
                        v.child(action("clear-search", tr("Clear search"), false, cx, |r| {
                            r.knowledge.recipient_query.clear();
                            r.knowledge.recipient_page = 0;
                        }))
                    }),
            );
            all.retain(|m| m.caption.to_lowercase().contains(&query));
        }
        let pages = all.len().div_ceil(PER_PAGE);
        let page = k.recipient_page.min(pages.saturating_sub(1));
        if pages > 1 {
            panel = panel.child(
                row()
                    .when(page > 0, |v| {
                        v.child(action(
                            "recipients-prev",
                            tr("Previous"),
                            false,
                            cx,
                            move |r| r.knowledge.recipient_page = page - 1,
                        ))
                    })
                    .child(label(format!("{} / {pages}", page + 1)))
                    .when(page + 1 < pages, |v| {
                        v.child(action("recipients-next", tr("Next"), false, cx, move |r| {
                            r.knowledge.recipient_page = page + 1
                        }))
                    }),
            );
        }
        if all.is_empty() {
            return panel.child(label(format!("{} · 0", tr("Members"))));
        }
        panel.child(
            row().children(
                all.into_iter()
                    .skip(page * PER_PAGE)
                    .take(PER_PAGE)
                    .enumerate()
                    .map(|(index, m)| {
                        let id = m.id.to_owned();
                        let caption = if m.selected {
                            format!("✓ {}", m.caption)
                        } else {
                            m.caption
                        };
                        action(("recipient", index), caption, m.selected, cx, move |r| {
                            r.knowledge.confirming_audience = false;
                            toggle(&mut r.knowledge.recipients, &id)
                        })
                    }),
            ),
        )
    }

    pub(super) fn share_panel(&self, e: &Entry, cx: &Context<Self>) -> Div {
        let k = &self.knowledge;
        let shared = &self.state.shared;
        let cancel = action("cancel-sharing", "Cancel", false, cx, |r| {
            r.knowledge.sharing = false;
            r.knowledge.citation = None;
            r.knowledge.update = None;
            r.knowledge
                .covers
                .borrow_mut()
                .retain(|key, _| !key.starts_with("shared:preview"));
            r.knowledge.input = None;
            r.knowledge.audience = 0;
            r.knowledge.recipients.clear();
        });
        let mut panel = stack().child(title("Review server copy"));
        if e.shared != k.update.as_ref().is_some_and(|v| v.version > 0)
            || k.update.as_ref().is_some_and(|v| {
                if v.version == 0 {
                    e.id != v.id || e.shared
                } else {
                    e.id.strip_prefix("shared:") != Some(v.id.as_str())
                        || e.version != v.version
                        || !shared.can_update(&v.id, v.version)
                }
            })
            || !self.visible_campaign()
            || !shared.writable
            || shared.busy
        {
            return panel
                .child(label(if shared.busy {
                    "Updating…"
                } else {
                    "A connected server account with permission to post is required."
                }))
                .child(cancel);
        }
        let workspace = self
            .state
            .workspace
            .as_ref()
            .map_or("", |w| w.name.as_str());
        let campaign = self.campaign_name().map_or("", String::as_str);
        panel = panel
            .child(label(format!("{workspace}  →  {campaign}")).text_color(rgb(colours().accent)))
            .child(label("Share with"))
            .child(
                row().children(
                    AUDIENCES
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, v))| *v != "gm" || shared.role == "owner")
                        .map(|(i, (name, _))| {
                            action(("audience", i), tr(name), k.audience == i, cx, move |r| {
                                if r.knowledge.audience != i {
                                    r.knowledge.confirming_audience = false;
                                    r.knowledge.audience = i;
                                    r.knowledge.recipient_page = 0;
                                    r.knowledge.recipient_query.clear();
                                    r.knowledge.recipients.clear();
                                }
                            })
                        }),
                ),
            );
        if k.audience == 2 {
            panel = panel.child(self.recipient_picker(cx));
        }
        if k.audience == 2
            && k.recipients
                .iter()
                .any(|id| !shared.members.iter().any(|m| &m.user_id == id))
        {
            panel = panel
                .child(label(
                    "A recipient is no longer in this campaign. Choose a new list before saving.",
                ))
                .child(action("clear-recipients", tr("Clear"), false, cx, |r| {
                    r.knowledge.confirming_audience = false;
                    r.knowledge.recipients.clear()
                }));
        }
        let note = e.category == "Notebook";
        let mut status = STATUSES
            .iter()
            .position(|s| *s == e.status)
            .unwrap_or_default();
        if status == 4 && !matches!(shared.role.as_str(), "owner" | "editor") {
            status = 0;
            panel = panel.child(label("Your role can share this claim as Unverified."));
        }
        let kind = if note {
            "Note".into()
        } else {
            format!("{}  ·  {}", e.category, STATUSES[status])
        };
        if let Some(item) = k.update.as_ref().filter(|item| item.version > 0) {
            panel = panel
                .child(label(format!("{} · v{}", tr("Server copy"), item.version)))
                .child(action("change-title", tr("Title"), false, cx, |r| {
                    r.prompt(Input::ServerTitle)
                }))
                .child(title(&item.title))
                .child(action("change-body", tr("Text"), false, cx, |r| {
                    r.prompt(Input::ServerBody)
                }))
                .child(self.review_text(item, cx))
                .child(label(
                    "Review who can read the text, images and revealed secrets.",
                ));
            if item.title.trim().is_empty()
                || item.title.len() > 240
                || item.text.trim().is_empty()
                || item.text.len() > 1024 * 1024
            {
                return panel
                    .child(label(
                        "Enter a title (up to 240 bytes) and body (up to 1 MiB).",
                    ))
                    .child(cancel);
            }
        } else {
            let preview = k
                .update
                .as_ref()
                .map_or_else(|| self.draft_text(&e.text, cx), |v| self.review_text(v, cx));
            panel = panel
                .child(
                    card()
                        .child(label(kind).text_color(rgb(e.tint())))
                        .child(title(&e.title))
                        .child(preview),
                )
                .child(label(tr(
                    "This creates a separate server copy. Your original stays private.",
                )))
                .child(label(tr(
                    "Private links, dates and local discussions stay on this device.",
                )))
                .children(self.publication_sources(e, cx));
            if k.citation
                .as_ref()
                .is_some_and(|s| s.current(&self.state).is_none())
            {
                return panel.child(cancel);
            }
        }
        if let Some(item) = k.update.as_ref().filter(|item| item.version > 0) {
            panel = panel.child(action("choose-image", tr("Choose image"), false, cx, |r| {
                r.prompt(Input::ServerCover)
            }));
            if let Some(encoded) = &item.replace_png {
                if encoded.is_empty() {
                    panel = panel.child(label("Image will be removed."));
                } else {
                    panel = panel.children(self.preview_png("shared:preview".into(), encoded));
                }
                panel = panel.child(action("undo-image", tr("Undo"), false, cx, |r| {
                    if let Some(item) = &mut r.knowledge.update {
                        item.replace_png = None;
                    }
                }));
            } else if item.has_image {
                panel = panel
                    .child(label("The existing attachment will stay with this copy."))
                    .child(action("remove-image", tr("Remove image"), false, cx, |r| {
                        if let Some(item) = &mut r.knowledge.update {
                            item.replace_png = Some(String::new());
                        }
                    }));
            }
        } else if note {
            if matches!(shared.role.as_str(), "editor" | "owner") {
                panel = panel.child(action("post-handout", tr("Handout"), k.handout, cx, |r| {
                    r.knowledge.handout = !r.knowledge.handout
                }));
            }
            if !e.png.is_empty() {
                if e.png.len() <= 699_052 {
                    panel = panel.child(action(
                        "include-cover",
                        if k.include_cover {
                            "✓ Include cover"
                        } else {
                            "Include cover"
                        },
                        k.include_cover,
                        cx,
                        |r| r.knowledge.include_cover = !r.knowledge.include_cover,
                    ));
                    if k.include_cover {
                        panel = panel.children(self.cover(e, 150.));
                    }
                } else {
                    panel=panel.child(label("Cover exceeds 512 KiB. Re-select it on the phone to resize before sharing."));
                }
            }
        }
        if let Some(item) = &k.update {
            if let Some(blocks) = self.secret_editor(item, cx) {
                panel = panel.child(blocks);
            }
            panel = panel.child(self.edit_illustrations(item, cx));
            if !illustrations::described(&item.images) {
                return panel
                    .child(
                        label(tr("Describe each image in up to 240 UTF-8 bytes."))
                            .text_color(rgb(colours().accent)),
                    )
                    .child(cancel);
            }
        }
        let valid = match k.audience {
            0 | 1 => true,
            2 => {
                !k.recipients.is_empty()
                    && k.recipients
                        .iter()
                        .all(|id| shared.members.iter().any(|m| &m.user_id == id))
            }
            3 => shared.role == "owner",
            _ => false,
        };
        if !valid {
            return panel.child(cancel);
        }
        if k.audience == 2 {
            let chosen = candidates(shared, &k.recipients)
                .into_iter()
                .filter(|m| m.selected)
                .map(|m| m.caption)
                .collect::<Vec<_>>();
            panel = panel.child(
                card()
                    .child(
                        label(format!("{} · {}", tr("Selected members"), chosen.len()))
                            .text_color(rgb(colours().accent)),
                    )
                    .child(chosen.join(", ")),
            );
        }
        let mut item = k.update.clone().unwrap_or_else(|| SharedMaterial {
            title: e.title.clone(),
            text: e.text.clone(),
            kind: "knowledge".into(),
            category: e.category.clone(),
            status: WIRE[status].into(),
            ..Default::default()
        });
        if note && !e.shared {
            item.kind = if k.handout { "handout" } else { "note" }.into();
            item.replace_png = (k.include_cover && !e.png.is_empty() && e.png.len() <= 699_052)
                .then(|| e.png.clone());
        }
        item.visibility = AUDIENCES[k.audience].1.into();
        item.recipients = k.recipients.clone();
        let scope = k.scope.clone();
        let id = e.id.clone();
        let citation = k.citation.clone();
        let changes_audience = e.shared
            && k.update
                .as_ref()
                .is_some_and(|before| audience_changed(before, &item));
        let reviewed = k
            .update
            .as_ref()
            .filter(|_| changes_audience)
            .map(|before| reader_impact(shared, before, &item));
        if let (Some(before), Some(readers)) = (&k.update, &reviewed) {
            for (heading, names) in ReaderAccess::summary(
                readers,
                before.visibility == "selected",
                item.visibility == "selected",
            ) {
                panel = panel.child(
                    card()
                        .child(label(tr(heading)).text_color(rgb(colours().accent)))
                        .child(names),
                );
            }
            panel = panel.child(
                label(tr(
                    "Changing the audience removes all comments and reactions.",
                ))
                .text_color(rgb(colours().accent)),
            );
        }
        let confirming = changes_audience && k.confirming_audience;
        panel.child(row().child(cancel).child(action(
            "publish-entry",
            if confirming {
                tr("Confirm and clear discussion")
            } else if e.shared {
                tr("Save to server")
            } else {
                tr("Share copy")
            },
            true,
            cx,
            move |r| {
                if r.knowledge.sharing
                    && r.knowledge.citation == citation
                    && r.knowledge.scope == scope
                    && r.visible_campaign()
                    && r.state.shared.writable
                    && !r.state.shared.busy
                    && r.knowledge.selected.as_ref() == Some(&id)
                    && let Some(c) = &r.client
                {
                    if item.replace_secrets
                        && (r.state.shared.secret_baseline(&item).is_none()
                            || r.knowledge.update.is_none())
                        || r.knowledge.update.as_ref().is_some_and(|current| {
                            current.replace_secrets != item.replace_secrets
                                || current.secrets != item.secrets
                        })
                    {
                        return;
                    }
                    if item.version > 0 {
                        if !r.state.shared.can_update(&item.id, item.version)
                            || r.knowledge.update.is_none()
                            || r.knowledge.recipients != item.recipients
                            || AUDIENCES[r.knowledge.audience].1 != item.visibility
                        {
                            return;
                        }
                        if let Some(expected) = &reviewed
                            && !r.knowledge.update.as_ref().is_some_and(|before| {
                                reader_impact(&r.state.shared, before, &item) == *expected
                            })
                        {
                            r.knowledge.confirming_audience = false;
                            r.knowledge.notice =
                                tr("This entry changed. Review the current version.").into();
                            return;
                        }
                        if changes_audience && (!confirming || !r.knowledge.confirming_audience) {
                            r.knowledge.confirming_audience = true;
                            return;
                        }
                        r.knowledge.confirming_audience = false;
                        if !c.update_material(&r.state, item.clone()) {
                            r.knowledge.notice =
                                tr("This entry changed. Review the current version.").into();
                        }
                        // Retain the draft on failure while this exact revision remains authorised.
                        return;
                    } else if !c.share_material(&r.state, item.clone(), citation.clone()) {
                        r.knowledge.notice =
                            tr("This entry changed. Review the current version.").into();
                        return;
                    }
                    r.knowledge.sharing = false;
                    r.knowledge.citation = None;
                    r.knowledge.update = None;
                    r.knowledge.input = None;
                    r.knowledge.audience = 0;
                    r.knowledge.recipients.clear();
                }
            },
        )))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    #[test]
    fn picker_orders_and_disambiguates_members_and_keeps_selection_by_identity() {
        let members = serde_json::from_value(serde_json::json!([
            {"name":"Self","user_id":"self","role":"editor"},
            {"name":"Robin","user_id":"other","role":"player"},
            {"name":"robin","user_id":"selected","role":"player"},
            {"name":"Ash","user_id":"alpha","role":"player"}
        ]))
        .expect("fixture");
        let shared = SharedMaterials {
            members,
            user_id: "self".into(),
            ..Default::default()
        };
        let options = candidates(&shared, &["selected".into()]);
        assert_eq!(options.len(), 3);
        assert_eq!(options[0].caption, "Ash");
        assert_eq!(options[1].caption, "Robin · other");
        assert_eq!(options[2].caption, "robin · selected");
        assert!(options[2].selected);
        assert!(!options[1].selected);
    }

    #[test]
    fn audience_preview_tracks_gm_role_and_excludes_author() {
        let shared = SharedMaterials {
            user_id: "self".into(),
            members: serde_json::from_value(serde_json::json!([
                {"name":"Author","user_id":"self","role":"editor"},
                {"name":"Robin","user_id":"one","role":"owner"},
                {"name":"Sam","user_id":"two","role":"player"}
            ]))
            .expect("roster"),
            ..Default::default()
        };
        let old = SharedMaterial {
            visibility: "campaign".into(),
            ..Default::default()
        };
        let new = SharedMaterial {
            visibility: "gm".into(),
            ..Default::default()
        };
        let impact = reader_impact(&shared, &old, &new);
        assert_eq!(
            ReaderAccess::summary(&impact, false, false),
            [
                ("Lose access", "Sam".to_owned()),
                ("Keep access", "Robin".to_owned())
            ]
        );
    }

    #[test]
    fn audience_warning_only_for_effective_changes() {
        let original = SharedMaterial {
            visibility: "selected".into(),
            recipients: vec!["one".into(), "two".into()],
            ..Default::default()
        };
        let mut draft = original.clone();
        draft.recipients.reverse();
        draft.title = "Updated".into();
        assert!(!audience_changed(&original, &draft));
        draft.recipients[0] = "three".into();
        assert!(audience_changed(&original, &draft));
        draft.recipients.clear();
        draft.visibility = "campaign".into();
        assert!(audience_changed(&original, &draft));
    }

    pub(in crate::knowledge) fn editing_note() -> (Reader, String) {
        let id = Uuid::new_v4().to_string();
        let user = Uuid::new_v4().to_string();
        let recipient = Uuid::new_v4().to_string();
        let item = SharedMaterial {
            id: id.clone(),
            title: "Beacon".into(),
            kind: "note".into(),
            author: user.clone(),
            version: 2,
            visibility: "selected".into(),
            recipients: vec![recipient.clone()],
            ..Default::default()
        };
        let mut r = Reader::new(Preferences::default());
        r.remote = true;
        r.campaign = Some("demo".into());
        r.page = Page::Knowledge;
        r.state = Arc::new(ClientState {
            paired: true,
            status: Status::Connected,
            account_id: "demo".into(),
            shared: Arc::new(SharedMaterials {
                writable: true,
                user_id: user,
                campaign: "demo".into(),
                items: vec![item.clone()],
                ..Default::default()
            }),
            ..Default::default()
        });
        r.knowledge.scope = r.scope();
        r.knowledge.entries.push(Entry::server(&item, "demo"));
        r.read_entry(format!("shared:{id}"));
        r.begin_update(&id, 2);
        assert!(r.knowledge_dirty());
        assert_eq!(r.knowledge.audience, 2);
        assert_eq!(r.knowledge.recipients, [recipient]);
        (r, id)
    }

    #[test]
    fn native_picker_preserves_private_draft_but_reauthorises_before_display() {
        for revoke in [false, true] {
            let (mut r, id) = editing_note();
            let original = Arc::clone(&r.state);
            let paused = Arc::make_mut(&mut r.state);
            paused.status = Status::Offline;
            paused.shared = Arc::default();
            r.update_knowledge(&original);
            assert!(r.selected_entry().is_none());
            assert!(r.knowledge_dirty());
            assert!(!r.visible_campaign());
            r.accept_input(Input::Illustration, "discard-filename.png".into(), vec![1]);
            let paused = std::mem::replace(&mut r.state, original);
            if revoke {
                Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).writable = false;
            }
            r.update_knowledge(&paused);
            if revoke {
                assert!(r.knowledge.update.is_none());
                continue;
            }
            assert_eq!(
                r.selected_entry().expect("restored").id,
                format!("shared:{id}")
            );
            let images = &r.knowledge.update.as_ref().expect("draft").images;
            assert_eq!(images.len(), 1);
            assert!(!illustrations::described(images));
            let key = images[0].id.clone();
            r.accept_input(Input::Description(key), "A lantern".into(), vec![]);
            assert!(illustrations::described(
                &r.knowledge.update.as_ref().expect("draft").images
            ));
            assert!(r.state.shared.items[0].images.is_empty());
        }
    }

    #[test]
    fn editing_published_notes_preserves_the_audience_and_rejects_late_inputs() {
        let (mut r, _) = editing_note();
        r.accept_input(Input::ServerTitle, "Dawn".into(), vec![]);
        assert_eq!(r.knowledge.entries[0].title, "Beacon");
        assert_eq!(r.knowledge.update.as_ref().expect("draft").title, "Dawn");
        let old = Arc::clone(&r.state);
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).items[0].version = 3;
        r.update_knowledge(&old);
        r.accept_input(Input::ServerBody, "Late".into(), vec![]);
        assert!(r.knowledge.update.is_none());
        assert_ne!(r.knowledge.entries[0].text, "Late");
    }

    #[test]
    fn connected_discussions_require_the_reviewed_server_copy_and_revision() {
        let mut reader = Reader::new(Preferences::default());
        reader.remote = true;
        reader.campaign = Some("harbour".into());
        let item = SharedMaterial {
            id: "published".into(),
            title: "At dawn".into(),
            version: 3,
            ..Default::default()
        };
        let server_entry = Entry::server(&item, "harbour");
        reader.state = Arc::new(ClientState {
            paired: true,
            account_id: "author".into(),
            status: Status::Connected,
            shared: Arc::new(SharedMaterials {
                campaign: "harbour".into(),
                writable: true,
                items: vec![item],
                discussion: Some(quill_sync::Discussion {
                    following: None,
                    id: "published".into(),
                    version: 3,
                    after: 0,
                    comments: vec![],
                    reactions: vec![],
                    more: false,
                    total: 0,
                }),
                ..Default::default()
            }),
            ..Default::default()
        });
        reader.knowledge.scope = reader.scope();
        let local = Entry {
            id: "draft".into(),
            title: "At dawn".into(),
            ..Default::default()
        };
        reader.knowledge.entries = vec![local, server_entry];
        reader.read_entry("draft".into());
        assert!(matches!(
            reader.write_target("draft", 0),
            WriteTarget::Unavailable
        ));
        reader.submit_comment("draft", 0, None, "A late callback");
        reader.toggle_reaction("draft", 0, REACTIONS[0]);
        assert!(reader.knowledge.entries[0].comments.is_empty());
        assert!(reader.knowledge.entries[0].reactions.is_empty());
        reader.browse_server_entries();
        assert!(reader.knowledge.server_entries_only);
        assert!(reader.knowledge.selected.is_none());
        let server = "shared:published";
        reader.read_entry(server.into());
        assert!(matches!(
            reader.write_target(server, 3),
            WriteTarget::Server(_)
        ));
        assert!(matches!(
            reader.write_target(server, 2),
            WriteTarget::Unavailable
        ));
        Arc::make_mut(&mut Arc::make_mut(&mut reader.state).shared).writable = false;
        assert!(matches!(
            reader.write_target(server, 3),
            WriteTarget::Unavailable
        ));
        Arc::make_mut(&mut reader.state).status = Status::Offline;
        assert!(matches!(
            reader.write_target(server, 3),
            WriteTarget::Unavailable
        ));
        reader.read_entry("draft".into());
        assert!(matches!(
            reader.write_target("draft", 0),
            WriteTarget::Local
        ));
        Arc::make_mut(&mut reader.state).account_id = "other".into();
        assert!(matches!(
            reader.write_target("draft", 0),
            WriteTarget::Unavailable
        ));
    }
}
