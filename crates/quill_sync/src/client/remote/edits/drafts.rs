//! Offline drafts contain only speech fields. The encrypted cache holds no
//! live edit grant. A reopened draft never owns the current online Arc, so it
//! must pass through the same explicit comparison as a conflicting edit.
use super::*;

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq)]
struct Pending {
    base: u64,
    speaker: String,
    actor: String,
    text: String,
    tag: String,
}

#[derive(Clone, Serialize, Deserialize, Eq, PartialEq)]
struct Hints {
    version: u64,
    protected: HashSet<String>,
    rows: HashMap<String, Pending>,
}

#[derive(Default, Clone, Serialize, Deserialize, Eq, PartialEq)]
pub(in crate::client::remote) struct Queue(HashMap<String, Hints>);

impl std::fmt::Debug for Queue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Queue").finish_non_exhaustive()
    }
}

impl ClientState {
    fn hints(&self) -> Option<&Hints> {
        if self.account_id.is_empty()
            || self.offline.account != self.account_id
            || self.loading
            || !self.paired
        {
            return None;
        }
        let session = self.session.as_ref()?;
        let entry = self
            .catalog
            .as_ref()?
            .sessions
            .iter()
            .find(|s| s.id == *session && !s.live)?;
        let hints = self.offline.queue.0.get(session)?;
        (entry.revision.parse::<u64>().ok()? == hints.version).then_some(hints)
    }

    /// Number of saved private speech drafts in a particular server session.
    pub fn draft_count(&self, session: &str) -> usize {
        if self.account_id.is_empty() || self.offline.account != self.account_id {
            return 0;
        }
        self.offline
            .queue
            .0
            .get(session)
            .map_or(0, |h| h.rows.len())
    }

    /// Can private speech edits start without contacting a server?
    pub fn offline_speech(&self) -> bool {
        self.status == Status::Offline && self.hints().is_some()
    }

    /// First queued row in transcript order, after checking its current grant.
    pub fn next_speech_draft(&self) -> Option<(usize, Correction)> {
        let hints = self.hints()?;
        let index = self
            .lines
            .iter()
            .position(|line| hints.rows.contains_key(&line.id))?;
        self.speech_draft(index).map(|draft| (index, draft))
    }

    /// A row has a pending private draft, separate from the published text.
    pub fn has_draft(&self, id: &str) -> bool {
        self.hints().is_some_and(|h| h.rows.contains_key(id))
    }

    /// Cached hints permit private editing only. Only a fresh online grant
    /// can provide an edit that passes the submission checks.
    pub fn can_draft_speech(&self, id: &str) -> bool {
        if self.status == Status::Connected {
            return self.edits.as_ref().is_some_and(|e| e.editable(id));
        }
        self.status == Status::Offline
            && uuid(id)
            && self.hints().is_some_and(|h| !h.protected.contains(id))
    }

    /// Reopen a queued draft, or start editing a completed speech row.
    pub fn speech_draft(&self, index: usize) -> Option<Correction> {
        let line = self.lines.get(index)?;
        if !self.can_draft_speech(&line.id) {
            return None;
        }
        if self.status == Status::Connected && !self.has_draft(&line.id) {
            return self.correction(index);
        }
        let hints = self.hints()?;
        let session = self.session.as_ref()?;
        let old = hints.rows.get(&line.id);
        if self.status == Status::Connected {
            self.correction(index)?;
        }
        Some(Correction {
            snapshot: Arc::new(TranscriptEdits {
                account: self.account_id.clone(),
                session: session.clone(),
                version: old.map_or(hints.version, |q| q.base),
                protected: HashSet::new(),
                notes: HashMap::new(),
            }),
            id: line.id.clone(),
            highlight: None,
            speaker: old.map_or(&line.speaker, |q| &q.speaker).clone(),
            actor: old.map_or_else(
                || line.actor.clone().unwrap_or_default(),
                |q| q.actor.clone(),
            ),
            tag: old.map_or(&line.tag, |q| &q.tag).clone(),
            text: old.map_or(&line.text, |q| &q.text).clone(),
        })
    }
}

impl Correction {
    /// Is this speech draft bound to an encrypted queued item?
    pub fn queued(&self, ui: &ClientState) -> bool {
        self.highlight.is_none()
            && ui.account_id == self.snapshot.account
            && ui.session.as_ref() == Some(&self.snapshot.session)
            && ui.has_draft(&self.id)
    }

    /// True when dismissing the editor would lose no local changes.
    pub fn saved_locally(&self, ui: &ClientState) -> bool {
        self.queued(ui)
            && ui
                .hints()
                .and_then(|h| h.rows.get(&self.id))
                .is_some_and(|row| {
                    row.speaker == self.speaker
                        && row.actor == self.actor
                        && row.tag == self.tag
                        && row.text == self.text
                })
    }

    /// Save a private edit only for an eligible, locally cached row.
    pub fn can_queue(&self, ui: &ClientState) -> bool {
        self.highlight.is_none()
            && self.valid()
            && self.changed(ui)
            && ui.account_id == self.snapshot.account
            && ui.session.as_ref() == Some(&self.snapshot.session)
            && ui.can_draft_speech(&self.id)
            && ui.hints().is_some_and(|h| {
                h.version == self.snapshot.version
                    || h.rows
                        .get(&self.id)
                        .is_some_and(|q| q.base == self.snapshot.version)
            })
            && self.speaker.len() + self.actor.len() + self.text.len() <= (64 << 10)
    }
}

impl Client {
    /// Explicitly save or discard one private draft. This action never uses the network.
    pub fn store_draft(
        &self,
        draft: Correction,
        discard: bool,
    ) -> mpsc::Receiver<CorrectionOutcome> {
        let (reply, rx) = mpsc::channel();
        let _ = self
            .actions
            .send(Action::Draft(Box::new(Request { draft, reply }), discard));
        rx
    }
}

impl Remote {
    fn update_queue(&mut self, apply: impl FnOnce(&mut HashMap<String, Hints>)) -> io::Result<()> {
        let mut next = self.reader.ui.offline.clone();
        if next.account != self.reader.ui.account_id {
            next = Default::default();
            next.account = self.reader.ui.account_id.clone();
        }
        apply(&mut next.queue.0);
        if next != self.reader.ui.offline {
            self.reader
                .cache
                .write("offline", &next)
                .inspect_err(|_| self.reader.ui.status = Status::StorageError)?;
            self.reader.ui.offline = next;
        }
        Ok(())
    }

    pub(in crate::client::remote) fn prune_drafts(
        &mut self,
        catalog: &ServerCatalog,
    ) -> io::Result<()> {
        let account = self.account.as_ref().ok_or_else(invalid)?;
        if catalog.id != account.workspace.id {
            return Err(invalid());
        }
        let allowed: HashSet<_> = self
            .reader
            .ui
            .offline
            .queue
            .0
            .keys()
            .filter(|s| catalog.writable(account, Some(s)))
            .cloned()
            .collect();
        if self.reader.ui.offline.queue.0.len() == allowed.len() {
            return Ok(());
        }
        self.update_queue(|queue| queue.retain(|id, _| allowed.contains(id)))
    }

    pub(in crate::client::remote) fn cache_hints(
        &mut self,
        edit: &TranscriptEdits,
    ) -> io::Result<()> {
        let rows = Arc::clone(&self.reader.ui.lines);
        self.update_queue(|queue| {
            let mut old = queue
                .remove(&edit.session)
                .map_or_else(HashMap::new, |h| h.rows);
            if !old.is_empty() {
                let visible: HashSet<_> = rows
                    .iter()
                    .filter(|l| edit.editable(&l.id))
                    .map(|l| l.id.as_str())
                    .collect();
                old.retain(|id, _| visible.contains(id.as_str()));
            }
            queue.insert(
                edit.session.clone(),
                Hints {
                    version: edit.version,
                    protected: edit.protected.clone(),
                    rows: old,
                },
            );
        })
    }

    pub(super) fn forget_draft(&mut self, draft: &Correction) -> io::Result<()> {
        if draft.queued(&self.reader.ui) {
            self.update_queue(|queue| {
                if let Some(session) = queue.get_mut(&draft.snapshot.session) {
                    session.rows.remove(&draft.id);
                }
            })?;
        }
        Ok(())
    }

    pub(in crate::client::remote) fn draft_action(
        &mut self,
        request: &Request,
        discard: bool,
    ) -> io::Result<()> {
        let d = &request.draft;
        let outcome = if discard && d.queued(&self.reader.ui) {
            self.forget_draft(d)?;
            CorrectionOutcome::Saved
        } else if !discard
            && d.can_queue(&self.reader.ui)
            && self
                .reader
                .ui
                .hints()
                .is_some_and(|h| h.version.to_string() == self.reader.saved.revision)
            && (d.queued(&self.reader.ui)
                || self
                    .reader
                    .ui
                    .offline
                    .queue
                    .0
                    .values()
                    .map(|h| h.rows.len())
                    .sum::<usize>()
                    < 256)
        {
            self.update_queue(|queue| {
                if let Some(hints) = queue.get_mut(&d.snapshot.session) {
                    hints.rows.insert(
                        d.id.clone(),
                        Pending {
                            base: d.snapshot.version,
                            speaker: d.speaker.clone(),
                            actor: d.actor.clone(),
                            tag: d.tag.clone(),
                            text: d.text.clone(),
                        },
                    );
                }
            })?;
            CorrectionOutcome::Saved
        } else {
            CorrectionOutcome::Unavailable
        };
        let _ = request.reply.send(outcome);
        Ok(())
    }
}
