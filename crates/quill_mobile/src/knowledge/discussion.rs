//! Private discussions stay in the phone journal. Only an explicit share or a
//! reply on an already visible publication can send anything to the server.
use super::*;
use quill_sync::{REACTIONS, SharedMaterial, SharedMaterials, material_protocol::COMMENT_PAGE};

const AUDIENCES: [(&str, &str); 4] = [
    ("Only me", "private"),
    ("Campaign members", "campaign"),
    ("Selected members", "selected"),
    ("GMs", "gm"),
];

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
            .text_color(rgb(QUILL)),
        )
        .when_some(reply, |card, parent| {
            card.child(label(format!("In reply to #{parent}")))
        })
        .child(text.to_owned())
}

impl Reader {
    fn visible_campaign(&self) -> bool {
        self.remote
            && self.state.status == Status::Connected
            && self.campaign.as_ref() == Some(&self.state.shared.campaign)
            && self.knowledge.scope == self.scope()
    }

    fn toggle_reaction(&mut self, id: &str, version: u64, emoji: &str) {
        if self.knowledge.selected.as_deref() != Some(id) {
            return;
        }
        if let Some(key) = id.strip_prefix("shared:") {
            let shared = &self.state.shared;
            if self.visible_campaign()
                && shared.writable
                && !shared.busy
                && let Some(thread) = shared
                    .discussion
                    .as_ref()
                    .filter(|t| t.id == key && t.version == version)
                && let Some(c) = &self.client
            {
                let mine = thread.reactions.iter().any(|v| v.emoji == emoji && v.mine);
                c.react(key, version, emoji, !mine);
            }
        } else {
            let mut items = self.knowledge.entries.clone();
            if let Some(entry) = items.iter_mut().find(|v| !v.shared && v.id == id) {
                toggle(&mut entry.reactions, emoji);
                self.save_entries(items);
            }
        }
    }

    pub(super) fn discussion(&self, e: &Entry, cx: &Context<Self>) -> Div {
        let shared = &self.state.shared;
        let key = e.id.strip_prefix("shared:").unwrap_or_default();
        let version = e.version;
        let page = shared
            .discussion
            .as_ref()
            .filter(|t| self.visible_campaign() && e.shared && t.id == key && t.version == version);
        let interactive = !e.shared || (shared.writable && !shared.busy);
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
                    .bg(rgb(if mine { GOLD } else { RULE }))
                    .text_color(rgb(if mine { PAGE } else { INK }));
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
        let count = page.map_or(e.comments.len() as u64, |v| v.total);
        let id = e.id.clone();
        body = body.child(
            row()
                .child(label(format!("Comments ({count})")).flex_1())
                .when(interactive, |r| {
                    r.child(action("comment", "+ Comment", true, cx, move |r| {
                        r.prompt(Input::Comment(id.clone(), version, None))
                    }))
                }),
        );
        if let Some(p) = page {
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
                    .child(action(
                        ("local-reply", i),
                        "Reply",
                        false,
                        cx,
                        move |r| {
                            r.prompt(Input::Comment(
                                id.clone(),
                                version,
                                Some((i + 1).to_string()),
                            ));
                        },
                    )),
                );
            }
        }
        body
    }

    pub(super) fn share_panel(&self, e: &Entry, cx: &Context<Self>) -> Div {
        let k = &self.knowledge;
        let shared = &self.state.shared;
        let cancel = action("cancel-sharing", "Cancel", false, cx, |r| {
            r.knowledge.sharing = false;
            r.knowledge.audience = 0;
            r.knowledge.recipients.clear();
        });
        let mut panel = stack().child(title("Review server copy"));
        if e.shared || !self.visible_campaign() || !shared.writable || shared.busy {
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
            .child(label(format!("{workspace}  →  {campaign}")).text_color(rgb(GOLD)))
            .child(label("Share with"))
            .child(
                row().children(
                    AUDIENCES
                        .iter()
                        .enumerate()
                        .filter(|(_, (_, v))| *v != "gm" || shared.role == "gm")
                        .map(|(i, (name, _))| {
                            action(("audience", i), *name, k.audience == i, cx, move |r| {
                                r.knowledge.audience = i;
                                r.knowledge.recipients.clear();
                            })
                        }),
                ),
            );
        if k.audience == 2 {
            panel = panel.child(label("Choose one or more members.")).child(
                row().children(
                    shared
                        .members
                        .iter()
                        .enumerate()
                        .filter(|(_, m)| m.user_id != shared.user_id)
                        .map(|(i, m)| {
                            let id = m.user_id.clone();
                            let selected = k.recipients.contains(&m.user_id);
                            action(("recipient", i), m.name.clone(), selected, cx, move |r| {
                                toggle(&mut r.knowledge.recipients, &id)
                            })
                        }),
                ),
            );
        }
        let note = e.category == "Notebook";
        let mut status = STATUSES
            .iter()
            .position(|s| *s == e.status)
            .unwrap_or_default();
        if status == 4 && !matches!(shared.role.as_str(), "owner" | "gm" | "editor") {
            status = 0;
            panel = panel.child(label("Your role can share this claim as Unverified."));
        }
        let kind = if note {
            "Note".into()
        } else {
            format!("{}  ·  {}", e.category, STATUSES[status])
        };
        panel=panel.child(card().child(label(kind).text_color(rgb(e.tint()))).child(title(&e.title)).child(e.text.clone()))
            .child(label("Creates a separate copy. Covers, dates, links, sources, comments and reactions stay on this phone."));
        let valid = match k.audience {
            0 | 1 => true,
            2 => {
                !k.recipients.is_empty()
                    && k.recipients
                        .iter()
                        .all(|id| shared.members.iter().any(|m| &m.user_id == id))
            }
            3 => shared.role == "gm",
            _ => false,
        };
        if !valid {
            return panel.child(cancel);
        }
        let item = SharedMaterial {
            title: e.title.clone(),
            text: e.text.clone(),
            kind: if note { "note" } else { "knowledge" }.into(),
            category: e.category.clone(),
            status: WIRE[status].into(),
            visibility: AUDIENCES[k.audience].1.into(),
            recipients: k.recipients.clone(),
            ..Default::default()
        };
        let scope = k.scope.clone();
        let id = e.id.clone();
        panel.child(row().child(cancel).child(action(
            "publish-entry",
            "Share copy",
            true,
            cx,
            move |r| {
                if r.knowledge.sharing
                    && r.knowledge.scope == scope
                    && r.visible_campaign()
                    && r.state.shared.writable
                    && !r.state.shared.busy
                    && r.knowledge.selected.as_ref() == Some(&id)
                    && let Some(c) = &r.client
                {
                    c.share_material(item.clone());
                    r.knowledge.sharing = false;
                    r.knowledge.audience = 0;
                    r.knowledge.recipients.clear();
                }
            },
        )))
    }
}
