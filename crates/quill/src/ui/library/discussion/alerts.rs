//! Account-specific notification metadata stays in the remote snapshot.
//! A jump uses the message UUID and sequence, never its text or author.
use super::*;
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, Deserialize)]
pub(in crate::ui::library) struct Alert {
    id: Uuid,
    seq: usize,
    mention: bool,
}

pub(super) struct Jump {
    key: Key,
    version: u64,
    alert: Alert,
    scroll: gpui::ScrollHandle,
    pending: Rc<Cell<bool>>,
}

impl Jump {
    fn matches(&self, key: Key, version: u64, c: &Comment) -> bool {
        self.key == key
            && self.version == version
            && self.alert.id == c.id
            && self.alert.seq == c.seq
    }
}

impl Panel {
    pub(in crate::ui::library) fn jump_handle(
        &self,
        visible: Option<Key>,
    ) -> Option<&gpui::ScrollHandle> {
        let jump = self.jump.as_ref()?;
        (self.active == Some(jump.key) && self.active == visible).then_some(&jump.scroll)
    }
    pub(super) fn anchor(&self, key: Key, version: u64, c: &Comment, row: Div) -> AnyElement {
        let Some(jump) = self.jump.as_ref().filter(|j| j.matches(key, version, c)) else {
            return row.into_any_element();
        };
        if !jump.pending.get() {
            return row.into_any_element();
        }
        let anchor = gpui::ScrollAnchor::for_handle(jump.scroll.clone());
        let pending = Rc::clone(&jump.pending);
        let attached = anchor.clone();
        row.on_children_prepainted(move |_, window, cx| {
            if pending.replace(false) {
                anchor.scroll_to(window, cx);
            }
        })
        .id(("alert-comment", c.seq))
        .anchor_scroll(Some(attached))
        .into_any_element()
    }
}

impl Material {
    pub(in crate::ui::library) fn unread_label(&self) -> Option<Div> {
        (self.author.is_some() && self.unread > 0)
            .then(|| label(format!("{} · {}", tr("Unread"), self.unread)).text_color(color(ACCENT)))
    }
}

impl Desktop {
    pub(in crate::ui::library) fn unread_toggle(
        &self,
        slot: usize,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        let total: usize = self
            .materials
            .server()?
            .items
            .iter()
            .filter(|v| slot == 1 || v.kind != Kind::Knowledge)
            .fold(0usize, |n, v| n.saturating_add(v.unread));
        let active = self.materials.filters[slot].unread;
        (total > 0 || active).then(|| {
            choice(
                ("toggle-unread", slot),
                format!("{} · {total}", tr("Unread")),
                active,
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                app.materials.filters[slot].unread = !active;
                app.materials.confirm = None;
                if slot == 1 && !active {
                    app.materials.journal.expanded = true;
                }
                cx.notify();
            }))
        })
    }

    pub(super) fn alert_buttons(&self, item: &Material, cx: &Context<Self>) -> Option<Div> {
        let key = item.key();
        let version = item.version;
        if !key.0 || item.alerts.is_empty() {
            return None;
        }
        Some(
            row().children(item.unread_label()).children(
                item.alerts
                    .iter()
                    .copied()
                    .filter(|a| a.seq > 0)
                    .take(12)
                    .map(|alert| {
                        let name = if alert.mention {
                            tr("@You")
                        } else {
                            tr("Comment")
                        };
                        button(("jump-alert", alert.seq), format!("{name} #{}", alert.seq))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if app.materials.busy()
                                    || !app
                                        .materials
                                        .find(key)
                                        .is_some_and(|m| m.version == version)
                                {
                                    return;
                                }
                                app.show_discussion(key, page_start(alert.seq - 1), cx);
                                let p = &mut app.materials.discussion;
                                p.highlight = Some(alert.id);
                                p.jump = Some(Jump {
                                    key,
                                    version,
                                    alert,
                                    scroll: gpui::ScrollHandle::new(),
                                    pending: Rc::new(Cell::new(true)),
                                });
                            }))
                    }),
            ),
        )
    }

    pub(super) fn follow_controls(
        &self,
        key: Key,
        version: u64,
        thread: &Thread,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let following = thread.following?;
        let mut buttons = row().child(
            choice(
                "follow-thread",
                if following {
                    tr("Unfollow")
                } else {
                    tr("Follow discussion")
                },
                following,
            )
            .on_click(cx.listener(move |app, _, _, cx| {
                app.write_discussion(key, version, Change::Follow(!following), cx)
            })),
        );
        if let Some(last) = thread
            .comments
            .last()
            .filter(|_| thread.comments.iter().any(|v| v.unread))
        {
            let id = last.id;
            buttons = buttons.child(
                button(
                    "read-thread",
                    format!("{} #{}", tr("Mark read through"), last.seq),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.write_discussion(key, version, Change::ReadThrough(id), cx)
                })),
            );
        }
        Some(buttons)
    }

    pub(super) fn mention_controls(
        &self,
        key: Key,
        draft: &Composer,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let snapshot = self.materials.server()?;
        let mut controls = row();
        let picking = self.materials.discussion.mention_picker;
        controls = controls.child(choice("mention-member", tr("Mention"), picking).on_click(
            cx.listener(move |app, _, _, cx| {
                app.materials.discussion.mention_picker = !picking;
                cx.notify();
            }),
        ));
        if let Some(id) = draft.mention {
            controls = controls.child(
                button("clear-mention", format!("@{} ×", snapshot.name(id))).on_click(cx.listener(
                    move |app, _, _, cx| {
                        if let Some(d) = app.materials.discussion.drafts.get_mut(&key) {
                            d.mention = None;
                        }
                        cx.notify();
                    },
                )),
            );
        }
        if picking {
            for (i, member) in snapshot
                .members
                .iter()
                .enumerate()
                .filter(|(_, m)| m.user_id != snapshot.user)
            {
                let id = member.user_id;
                controls = controls.child(
                    choice(
                        ("mention", i),
                        member.name.clone(),
                        draft.mention == Some(id),
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let panel = &mut app.materials.discussion;
                        if let Some(d) = panel.drafts.get_mut(&key) {
                            d.mention = Some(id);
                        }
                        panel.mention_picker = false;
                        cx.notify();
                    })),
                );
            }
        }
        Some(controls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jumps_require_the_same_thread_revision_id_and_sequence() -> StorageResult<()> {
        let key = (true, Uuid::new_v4());
        let id = Uuid::new_v4();
        let mut thread: Thread = serde_json::from_value(json!({
            "following":true,"total":101,"reactions":[],
            "comments":[{"id":id,"seq":101,"author":Uuid::new_v4(),"text":"Here","created_at":"2026-01-01T00:00:00Z","unread":true,"mentioned":true}]
        }))?;
        assert_eq!(thread.following, Some(true));
        let jump = Jump {
            key,
            version: 7,
            alert: Alert {
                id,
                seq: 101,
                mention: true,
            },
            pending: Rc::new(Cell::new(true)),
            scroll: gpui::ScrollHandle::new(),
        };
        assert_eq!(page_start(jump.alert.seq - 1), 100);
        let c = &mut thread.comments[0];
        assert!(c.mentioned && c.unread);
        assert!(jump.matches(key, 7, c));
        assert!(!jump.matches(key, 8, c));
        assert!(!jump.matches((false, key.1), 7, c));
        c.seq = 100;
        assert!(!jump.matches(key, 7, c));
        c.seq = 101;
        c.id = Uuid::new_v4();
        assert!(!jump.matches(key, 7, c));
        Ok(())
    }
    #[test]
    fn alerts_are_not_serialized_or_copied_to_a_private_material() -> StorageResult<()> {
        let id = Uuid::new_v4();
        let entry: Material = serde_json::from_value(json!({
            "id":Uuid::new_v4(),"version":7,"author":Uuid::new_v4(),"visibility":"campaign","recipients":[],
            "kind":"note","title":"A","text":"B","unread":1,"alerts":[{"id":id,"seq":1,"mention":true}]
        }))?;
        assert_eq!(entry.alerts[0].id, id);
        let serialized = serde_json::to_value(&entry)?;
        assert!(serialized.get("alerts").is_none() && serialized.get("unread").is_none());
        let copy = entry.into_private();
        assert!(copy.alerts.is_empty() && copy.unread == 0);
        Ok(())
    }
    #[test]
    fn changing_a_mention_creates_a_new_operation() {
        let retry = Retry {
            id: Uuid::new_v4(),
            text: "Hello".into(),
            reply_to: None,
            mention: Some(Uuid::new_v4()),
        };
        assert!(retry.matches("Hello", None, retry.mention));
        assert!(!retry.matches("Hello", None, None));
        assert!(!retry.matches("Hello", None, Some(Uuid::new_v4())));
    }
}
