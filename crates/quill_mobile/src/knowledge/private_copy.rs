//! Review only saved text. A link is private journal metadata, never a server
//! document body, a permission to subscribe, or a reason to write in background.
use super::*;
mod compare;
use compare::{Comparison, hashes};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Binding {
    scope: String,
    local: String,
    server: String,
    base: u64,
    baseline: Option<String>,
    sent: String,
    #[serde(default)]
    fields: Option<[String; 2]>,
    #[serde(default)]
    baseline_fields: Option<[String; 2]>,
}

pub(super) struct Review {
    token: Uuid,
    link: Binding,
    author: String,
    role: String,
    comparison: Option<Comparison>,
}

fn fingerprint(title: &str, text: &str) -> String {
    quill_sync::digest(format!("{}:{title}{text}", title.len()).as_bytes())
}

fn embedded_link(title: &str, body: &str) -> bool {
    [title, body].iter().any(|s| {
        let s = s.to_ascii_lowercase();
        ["[[", "pwq://", "content://", "file://"]
            .iter()
            .any(|marker| s.contains(marker))
    })
}

impl Reader {
    fn private_entry(&self, id: &str) -> Result<&Entry, &'static str> {
        let shared = &self.state.shared;
        let changed = "This private copy changed or is unavailable. Check the server entry.";
        let entry = self
            .selected_entry()
            .filter(|e| e.id == id && !e.shared)
            .ok_or(changed)?;
        if self.page != Page::Knowledge
            || self.knowledge.tab != Tab::Journal
            || !self.visible_campaign()
            || !self.state.paired
            || self.state.account_id.is_empty()
            || self.state.campaign_paused(&shared.campaign)
            || shared.busy
            || self.knowledge_dirty()
            || self.knowledge.scope.is_empty()
            || self.knowledge.sharing
            || self
                .state
                .workspace
                .as_ref()
                .is_none_or(|w| w.user_id != shared.user_id)
            || self.knowledge.entries.iter().filter(|e| e.id == id).count() != 1
        {
            return Err(changed);
        }
        if entry.title.trim().is_empty()
            || entry.text.trim().is_empty()
            || entry.text.len() > 1_048_576
            || entry.title.contains('\0')
            || entry.text.contains('\0')
        {
            return Err("Review the title and text before linking.");
        }
        if entry.title.len() > 240 {
            return Err("Shorten the title to 240 bytes before linking.");
        }
        if embedded_link(&entry.title, &entry.text) {
            return Err("Remove embedded links or images from the text before linking.");
        }
        Ok(entry)
    }

    fn private_link(&self, id: &str, target: &str) -> Result<Binding, &'static str> {
        let entry = self.private_entry(id)?;
        let shared = &self.state.shared;
        let changed = "This private copy changed or is unavailable. Check the server entry.";
        let target_item = shared.items.iter().find(|m| m.id == target);
        let baseline = target_item.map(|item| fingerprint(&item.title, &item.text));
        let mut base = 0;
        // The link was reserved before the last send. A lost acknowledgement
        // is resolved only by that exact revision and the reviewed text.
        if let Some(previous) = &entry.binding {
            if previous.scope != self.knowledge.scope
                || previous.local != id
                || previous.server != target
            {
                return Err(changed);
            }
            base = previous.base;
            if let Some(item) = target_item
                && Some(item.version) == base.checked_add(1)
                && baseline.as_ref() == Some(&previous.sent)
            {
                base = item.version;
            } else if baseline != previous.baseline {
                return Err(changed);
            }
        }
        if !shared.private_copy_target(target, base) {
            return Err(changed);
        }
        let sent = fingerprint(&entry.title, &entry.text);
        if baseline.as_ref() == Some(&sent) {
            return Err("Your Only Me copy is up to date.");
        }
        Ok(Binding {
            scope: self.knowledge.scope.clone(),
            local: id.into(),
            server: target.into(),
            base,
            baseline,
            sent,
            fields: Some(hashes(&entry.title, &entry.text)),
            baseline_fields: target_item.map(|m| hashes(&m.title, &m.text)),
        })
    }

    pub(super) fn start_private_review(&mut self, id: &str) {
        let target = self
            .selected_entry()
            .and_then(|e| e.binding.as_ref())
            .map_or_else(|| Uuid::new_v4().to_string(), |link| link.server.clone());
        let proposal = match self.compare_private(id) {
            Ok(Some((link, comparison))) => Ok((link, Some(comparison))),
            Ok(None) => self.private_link(id, &target).map(|link| (link, None)),
            Err(message) => Err(message),
        };
        match proposal {
            Err(message) => self.knowledge.notice = message.into(),
            Ok((link, comparison)) => {
                let k = &mut self.knowledge;
                k.notice.clear();
                k.deleting = false;
                k.input = None;
                k.body_page = 0;
                k.private_review = Some(Review {
                    token: Uuid::new_v4(),
                    link,
                    comparison,
                    author: self.state.shared.user_id.clone(),
                    role: self.state.shared.role.clone(),
                });
            }
        }
    }

    pub(super) fn current_private_review(&self, review: &Review) -> bool {
        review.author == self.state.shared.user_id
            && review.role == self.state.shared.role
            && if let Some(previous) = &review.comparison {
                self.compare_private(&review.link.local).is_ok_and(|next| {
                    next.is_some_and(|(link, compare)| {
                        link == review.link && compare.phone == previous.phone
                    })
                })
            } else {
                self.private_link(&review.link.local, &review.link.server)
                    .as_ref()
                    == Ok(&review.link)
            }
    }

    fn confirm_private_copy(&mut self, token: Uuid) {
        let Some(review) = self.knowledge.private_review.take() else {
            return;
        };
        if review.token != token
            || review.comparison.is_some()
            || !self.current_private_review(&review)
        {
            self.knowledge.notice = "This review expired. Check the current copy.".into();
            return;
        }
        let mut items = self.knowledge.entries.clone();
        let link = review.link;
        let Some(entry) = items.iter_mut().find(|e| e.id == link.local) else {
            return;
        };
        // Reserve the ID durably before any network request. A retry always
        // uses the same ID, including after suspension or process death.
        entry.binding = Some(link.clone());
        if !self.save_entries(items) {
            return;
        }
        if let Some(entry) = self.selected_entry()
            && let Some(client) = &self.client
            && client.link_private_copy(
                &self.state,
                &link.server,
                link.base,
                &entry.title,
                &entry.text,
            )
        {
            return;
        }
        self.knowledge.notice = "Copy not sent. Reconnect and review it again.".into();
    }

    pub(super) fn private_panel(&self, review: &Review, cx: &Context<Self>) -> Div {
        if let Some(comparison) = &review.comparison {
            return self.comparison_panel(review, comparison, cx);
        }
        let cancel = action("cancel-private", "Cancel", false, cx, |r| {
            r.knowledge.private_review = None
        });
        let Some(entry) = self
            .selected_entry()
            .filter(|e| e.id == review.link.local && !e.shared)
        else {
            return stack().child(label("Review expired.")).child(cancel);
        };
        let pages = journal::sections(&entry.text);
        let page = self.knowledge.body_page.min(pages.len().saturating_sub(1));
        let author = Self::profile_name(&self.state)
            .filter(|s| !s.is_empty())
            .unwrap_or("You");
        let destination = self
            .campaign_label()
            .unwrap_or_else(|| self.state.shared.campaign.clone());
        let token = review.token;
        let new = review.link.base == 0;
        let revision = if new {
            "New note · revision 1".into()
        } else {
            format!("Update revision {}", review.link.base)
        };
        let confirm = if new {
            "Create Only Me copy"
        } else {
            "Update Only Me copy"
        };
        stack()
            .child(title("Only Me · Server note"))
            .child(label(format!("{author} · {destination}")))
            .child(label(revision))
            .child(label("Only the title and text below will be sent. Sources, links, images, discussion and other journal details stay on this phone."))
            .child(title(entry.title.clone()))
            .child(div().child(pages.get(page).copied().unwrap_or_default().to_owned()))
            .children(journal::page_controls(page, pages.len(), cx, |k, i| k.body_page = i))
            .child(row().child(cancel).when(page + 1 == pages.len(), |v| {
                v.child(action("confirm-private", confirm, true, cx, move |r| {
                    r.confirm_private_copy(token)
                }))
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quill_sync::{SharedMaterial, SharedMaterials, Workspace};

    pub(super) fn reader() -> (Reader, String) {
        let mut r = Reader::new(Preferences::default());
        let campaign = Uuid::new_v4().to_string();
        let user_id = Uuid::new_v4().to_string();
        r.page = Page::Knowledge;
        r.remote = true;
        r.campaign = Some(campaign.clone());
        r.state = Arc::new(ClientState {
            account_id: "verified".into(),
            paired: true,
            status: Status::Connected,
            workspace: Some(Workspace {
                id: Uuid::new_v4().to_string(),
                name: "Coast".into(),
                username: "robin".into(),
                display_name: None,
                user_id: user_id.clone(),
                role: "player".into(),
            }),
            shared: Arc::new(SharedMaterials {
                campaign,
                user_id,
                role: "player".into(),
                writable: true,
                ..Default::default()
            }),
            ..Default::default()
        });
        r.knowledge.scope = r.scope();
        let mut note = Entry::new("Event", "Theory");
        let id = note.id.clone();
        note.title = "Lantern".into();
        note.text = "At dusk".into();
        note.comments.push(Comment {
            text: "Only on phone".into(),
            ..Default::default()
        });
        note.links.push("hidden".into());
        r.knowledge.entries.push(note);
        r.read_entry(id.clone());
        (r, id)
    }

    #[test]
    fn link_reserves_one_id_before_send_and_tracks_only_the_acknowledged_text() {
        let (mut r, id) = reader();
        let dir = tempfile::tempdir().expect("phone");
        r.journal_store =
            Some(quill_sync::JournalStore::open(dir.path(), &[9; 32]).expect("store"));
        r.start_private_review(&id);
        let review = r.knowledge.private_review.as_ref().expect("review");
        let remote = review.link.server.clone();
        assert_ne!(id, remote);
        assert!(r.knowledge.entries[0].binding.is_none());
        r.confirm_private_copy(review.token);
        // No network client. Reservation must survive restart without sending.
        let saved = r
            .journal_store
            .as_ref()
            .expect("store")
            .load::<Vec<Entry>>(&r.scope())
            .expect("encrypted")
            .expect("entries");
        assert_eq!(saved[0].comments[0].text, "Only on phone");
        assert_eq!(saved[0].links, ["hidden"]);
        r.knowledge.entries = saved;
        r.start_private_review(&id);
        let retry = r.knowledge.private_review.take().expect("retry");
        assert_eq!(retry.link.server, remote);
        assert_eq!(retry.link.base, 0);
        let mut server = SharedMaterial {
            id: remote.clone(),
            title: "Lantern".into(),
            text: "At dusk".into(),
            private_sync: true,
            kind: "note".into(),
            author: r.state.shared.user_id.clone(),
            version: 1,
            visibility: "private".into(),
            ..Default::default()
        };
        let put = |r: &mut Reader, m: &SharedMaterial| {
            Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).items = vec![m.clone()];
        };
        put(&mut r, &server);
        assert!(r.private_link(&id, &remote).is_err());
        r.knowledge.entries[0].text = "At dawn".into();
        let update = r.private_link(&id, &remote).expect("review next revision");
        assert_eq!(update.base, 1);
        r.knowledge.entries[0].binding = Some(update);
        server.text = "Replaced elsewhere".into();
        put(&mut r, &server);
        assert!(r.private_link(&id, &remote).is_err());
        server.version = 2;
        put(&mut r, &server);
        assert!(r.private_link(&id, &remote).is_err());
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared)
            .items
            .clear();
        assert!(r.private_link(&id, &remote).is_err());
    }

    #[test]
    fn review_expires_on_edits_role_changes_or_scope_switches() {
        let (mut r, id) = reader();
        r.start_private_review(&id);
        let review = r.knowledge.private_review.take().expect("review");
        assert!(r.current_private_review(&review));
        let old = Arc::clone(&r.state);
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).role = "owner".into();
        assert!(!r.current_private_review(&review));
        r.state = Arc::clone(&old);
        Arc::make_mut(&mut r.state).account_id = "someone-else".into();
        assert!(!r.current_private_review(&review));
        r.state = Arc::clone(&old);
        r.remote = false;
        assert!(!r.current_private_review(&review));
        r.remote = true;
        r.knowledge.entries[0].text = "Changed".into();
        assert!(!r.current_private_review(&review));
        r.knowledge.entries[0].text = "[[Hidden]]".into();
        r.start_private_review(&id);
        assert!(r.knowledge.private_review.is_none());
        r.knowledge.entries[0].text = "At dusk".into();
        r.start_private_review(&id);
        assert!(r.knowledge_back());
        assert!(r.knowledge.private_review.is_none());
        assert!(r.knowledge.entries[0].binding.is_none());
    }
}
