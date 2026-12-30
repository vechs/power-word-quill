//! Resolve a later server revision without a background pull. Keep only
//! hashes in the link and read server text from the authorised foreground view.
use super::*;
use quill_sync::replication::{Decision, compare};
use std::sync::mpsc::{Receiver, TryRecvError};

pub(super) fn hashes(title: &str, body: &str) -> [String; 2] {
    [
        quill_sync::digest(title.as_bytes()),
        quill_sync::digest(body.as_bytes()),
    ]
}

pub(super) struct Comparison {
    pub(super) phone: [String; 2],
    changes: [Decision; 2],
    take: [bool; 2],
    waiting: Option<Receiver<()>>,
}

impl Reader {
    pub(super) fn compare_private(
        &self,
        id: &str,
    ) -> Result<Option<(Binding, Comparison)>, &'static str> {
        let entry = self.private_entry(id)?;
        let Some(link) = &entry.binding else {
            return Ok(None);
        };
        let shared = &self.state.shared;
        let Some(item) = shared.items.iter().find(|m| m.id == link.server) else {
            return Ok(None);
        };
        if link.scope != self.knowledge.scope
            || link.local != id
            || item.version <= link.base
            || !shared.private_copy_target(&link.server, item.version)
        {
            return Ok(None);
        }
        let server = fingerprint(&item.title, &item.text);
        let next = link.base.checked_add(1) == Some(item.version);
        if next && (link.sent == server || link.base == 0) {
            // A create collision at revision one never establishes a link.
            return Ok(None);
        }
        if !item.private_pull {
            return Err("Server note changed. Check its copy permission and your campaign access.");
        }
        if item.title.trim().is_empty()
            || item.title.len() > 240
            || item.text.trim().is_empty()
            || item.text.len() > 1_048_576
            || embedded_link(&item.title, &item.text)
        {
            return Err("Review this note on the server. Only plain text can be copied.");
        }
        let phone = hashes(&entry.title, &entry.text);
        let remote = hashes(&item.title, &item.text);
        let ancestor = if next || link.sent.is_empty() {
            link.baseline_fields.as_ref()
        } else {
            link.fields.as_ref()
        };
        let changes =
            std::array::from_fn(|i| compare(ancestor.map(|a| &a[i]), &phone[i], &remote[i]));
        let accepted = Binding {
            base: item.version,
            baseline: Some(server),
            baseline_fields: Some(remote),
            sent: String::new(),
            fields: None,
            ..link.clone()
        };
        Ok(Some((
            accepted,
            Comparison {
                phone,
                changes,
                take: [false; 2],
                waiting: None,
            },
        )))
    }

    fn request_private_save(&mut self, token: Uuid) {
        let Some(review) = self.knowledge.private_review.as_ref().filter(|v| {
            v.token == token
                && self.current_private_review(v)
                && v.comparison.as_ref().is_some_and(|c| c.waiting.is_none())
        }) else {
            return;
        };
        let grant = self.client.as_ref().and_then(|c| {
            c.verify_private_copy(&self.state, &review.link.server, review.link.base)
        });
        if let Some(grant) = grant
            && let Some(compare) = self
                .knowledge
                .private_review
                .as_mut()
                .and_then(|r| r.comparison.as_mut())
        {
            compare.waiting = Some(grant);
        } else {
            self.knowledge.private_review = None;
            self.knowledge.notice = "Could not verify this note. Reopen the comparison.".into();
        }
    }

    pub(in crate::knowledge) fn poll_private_copy(&mut self) -> bool {
        let Some(rx) = self
            .knowledge
            .private_review
            .as_ref()
            .and_then(|r| r.comparison.as_ref())
            .and_then(|c| c.waiting.as_ref())
        else {
            return false;
        };
        let response = rx.try_recv();
        if matches!(response, Err(TryRecvError::Empty)) {
            return false;
        }
        let Some(review) = self.knowledge.private_review.take() else {
            return false;
        };
        let current = self.client.as_ref().is_some_and(|c| {
            let live = c.state();
            live.account_id == self.state.account_id
                && live.status == Status::Connected
                && !live.campaign_paused(&live.shared.campaign)
                && live.shared == self.state.shared
        });
        if response.is_err() || !current || !self.accept_private_review(&review) {
            self.knowledge.notice =
                "The copy could not be verified or saved. Review both entries again.".into();
        }
        true
    }

    fn accept_private_review(&mut self, review: &Review) -> bool {
        if !self.current_private_review(review) {
            return false;
        }
        let Some(compare) = &review.comparison else {
            return false;
        };
        let Some(remote) = self
            .state
            .shared
            .items
            .iter()
            .find(|i| i.id == review.link.server)
        else {
            return false;
        };
        let mut entries = self.knowledge.entries.clone();
        let Some(local) = entries
            .iter_mut()
            .find(|e| !e.shared && e.id == review.link.local)
        else {
            return false;
        };
        if compare.take[0] {
            local.title.clone_from(&remote.title);
        }
        if compare.take[1] {
            local.text.clone_from(&remote.text);
        }
        local.binding = Some(review.link.clone());
        if !self.save_entries(entries) {
            return false;
        }
        self.knowledge.body_page = 0;
        self.knowledge.notice = "Review saved on this phone. The server note is unchanged.".into();
        true
    }

    pub(super) fn comparison_panel(
        &self,
        review: &Review,
        comparison: &Comparison,
        cx: &Context<Self>,
    ) -> Div {
        let cancel = action("cancel-private", "Cancel", false, cx, |r| {
            r.knowledge.private_review = None
        });
        if comparison.waiting.is_some() {
            return stack()
                .child(label("Checking copy permission…"))
                .child(cancel);
        }
        let Some(entry) = self
            .selected_entry()
            .filter(|e| e.id == review.link.local && !e.shared)
        else {
            return stack().child(cancel);
        };
        let Some(item) = self.state.shared.items.iter().find(|i| {
            i.id == review.link.server && i.private_pull && i.version == review.link.base
        }) else {
            return stack().child(cancel);
        };
        let local = journal::sections(&entry.text);
        let server = journal::sections(&item.text);
        let count = if comparison.changes[1] == Decision::Equal {
            1
        } else {
            local.len().max(server.len())
        };
        let page = self.knowledge.body_page.min(count.saturating_sub(1));
        let token = review.token;
        let name = Self::profile_name(&self.state)
            .filter(|n| !n.is_empty())
            .unwrap_or("You");
        let mut panel = stack()
            .child(title("Compare private copy"))
            .child(label(format!(
                "{name} · Only Me · Server revision {}",
                item.version
            )))
            .child(label(
                "Keep phone edits or choose fields to replace. Saving affects only this phone.",
            ));
        for (index, (field, left, right)) in [
            ("Title", entry.title.as_str(), item.title.as_str()),
            (
                "Body",
                local.get(page).copied().unwrap_or_default(),
                server.get(page).copied().unwrap_or_default(),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let change = match comparison.changes[index] {
                Decision::Equal => "Same",
                Decision::Publish => "Phone changed",
                Decision::Receive => "Server changed",
                Decision::Conflict => "Conflict · review both",
            };
            let mut section = card().child(label(format!("{field} · {change}")));
            let take = comparison.take[index];
            if comparison.changes[index] != Decision::Equal {
                for (remote, choice, value) in
                    [(false, "Keep phone", left), (true, "Use server", right)]
                {
                    section = section
                        .child(
                            action(
                                (if remote { "pick-server" } else { "pick-phone" }, index),
                                format!("{choice} {field}"),
                                take == remote,
                                cx,
                                move |r| {
                                    if let Some(active) = r
                                        .knowledge
                                        .private_review
                                        .as_mut()
                                        .filter(|v| v.token == token)
                                        && let Some(c) = &mut active.comparison
                                        && c.waiting.is_none()
                                    {
                                        c.take[index] = remote;
                                    }
                                },
                            )
                            .aria_selected(take == remote),
                        )
                        .child(value.to_owned());
                }
            }
            panel = panel.child(section);
        }
        panel
            .children(journal::page_controls(page, count, cx, |k, i| {
                k.body_page = i
            }))
            .child(row().child(cancel).when(page + 1 == count, |v| {
                v.child(action(
                    "save-comparison",
                    "Save on phone",
                    true,
                    cx,
                    move |r| r.request_private_save(token),
                ))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quill_sync::SharedMaterial;

    fn linked() -> (Reader, String) {
        let (mut r, id) = super::super::tests::reader();
        let target = Uuid::new_v4().to_string();
        let link = r.private_link(&id, &target).expect("first review");
        r.knowledge.entries[0].binding = Some(link);
        r.knowledge.entries[0].text = "Phone edits".into();
        let shared = Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared);
        shared.items.push(SharedMaterial {
            id: target,
            author: shared.user_id.clone(),
            version: 3,
            title: "New title".into(),
            text: "Server edits".into(),
            visibility: "private".into(),
            kind: "note".into(),
            private_sync: true,
            private_pull: true,
            ..Default::default()
        });
        (r, id)
    }

    #[test]
    fn explicit_title_choice_preserves_phone_conflict_links_and_discussion() {
        let (mut r, id) = linked();
        let dir = tempfile::tempdir().expect("phone");
        r.journal_store =
            Some(quill_sync::JournalStore::open(dir.path(), &[9; 32]).expect("store"));
        r.start_private_review(&id);
        let mut review = r.knowledge.private_review.take().expect("comparison");
        let c = review.comparison.as_mut().expect("choices");
        assert_eq!(c.changes, [Decision::Receive, Decision::Conflict]);
        assert_eq!(c.take, [false; 2]);
        c.take[0] = true;
        assert!(r.accept_private_review(&review));
        let entry = r.selected_entry().expect("phone");
        assert_eq!(entry.title, "New title");
        assert_eq!(entry.text, "Phone edits");
        assert_eq!(entry.links, ["hidden"]);
        assert_eq!(entry.comments[0].text, "Only on phone");
        assert_eq!(r.state.shared.items[0].text, "Server edits");
        assert_eq!(
            r.private_link(&id, &review.link.server)
                .expect("separate push")
                .base,
            3
        );
        let shared = Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared);
        shared.items[0].version = 4;
        shared.items[0].title = "Later".into();
        let (_, c) = r
            .compare_private(&id)
            .expect("read")
            .expect("next comparison");
        assert_eq!(c.changes, [Decision::Receive, Decision::Publish]);
    }

    #[test]
    fn revoked_permission_or_stale_review_never_imports() {
        let (mut r, id) = linked();
        r.start_private_review(&id);
        let review = r.knowledge.private_review.take().expect("comparison");
        let old = Arc::clone(&r.state);
        let changes: [fn(&mut SharedMaterial); 5] = [
            |m| m.version += 1,
            |m| m.text = "Unexpected".into(),
            |m| m.tags.push("rich".into()),
            |m| m.private_pull = false,
            |m| m.visibility = "campaign".into(),
        ];
        for change in changes {
            r.state = Arc::clone(&old);
            change(&mut Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).items[0]);
            assert!(!r.current_private_review(&review));
        }
        r.state = Arc::clone(&old);
        Arc::make_mut(&mut r.state).account_id = "other".into();
        assert!(!r.current_private_review(&review));
        r.state = old;
        r.knowledge.entries[0].text = "Updated on phone".into();
        assert!(!r.current_private_review(&review));
        r.start_private_review(&id);
        assert!(r.knowledge_back());
        assert_eq!(r.knowledge.entries[0].text, "Updated on phone");
    }
}
