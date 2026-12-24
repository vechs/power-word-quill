use super::*;

impl Desktop {
    /// Keep edits synchronous with the next action (e.g. jump to a new split),
    /// but replay only the sessions touched by the journal writes.
    pub(super) fn refresh_sessions(
        &mut self,
        sessions: impl IntoIterator<Item = Uuid>,
        cx: &mut Context<Self>,
    ) {
        let (Some(library), Some(data), None) =
            (self.library(), self.transcript.as_mut(), &self.archive_load)
        else {
            return self.reload(cx);
        };
        self.confidence = Default::default();
        let sessions: BTreeSet<_> = sessions.into_iter().collect();
        for &session in &sessions {
            let Ok(fresh) = (if data.pages.is_some() {
                library.window(Some(session), |_| {})
            } else {
                library.load_session_view(session)
            }) else {
                return self.reload(cx);
            };
            if !data.replace_session(session, fresh) {
                return self.reload(cx);
            }
        }
        if data.pages.is_none()
            && data.count() > store::pages::PAGE_SIZE
            && !data.revisions.is_empty()
        {
            return self.reload(cx);
        }
        self.insert_hover = None;
        self.tag_hover = None;
        self.timeline.invalidate();
        if self
            .playback
            .as_ref()
            .is_some_and(|p| sessions.contains(&p.session))
        {
            self.refresh_segments();
        }
        cx.notify();
    }

    pub(super) fn feeds_idle(&self) -> bool {
        self.feeds.is_empty() && self.feed_scans.is_empty()
    }

    /// Discovery is read-only. Re-open pending journals on the usual serialized
    /// writer path so edits and recording can continue while discovery runs.
    pub(super) fn recover_feeds(&mut self, cx: &Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        if !self.feed_scans.insert(library.folder.clone()) {
            return;
        }
        let reader = library.clone();
        let job = self
            .runtime
            .spawn_blocking(move || reader.recover_feeds().map_err(|e| e.to_string()));
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                view.feed_scans.remove(&library.folder);
                match result {
                    Ok(ids) => {
                        for id in ids {
                            if archive::package(&library.folder, id)
                                .join("feed-journal.jsonl")
                                .is_file()
                            {
                                view.feeds.entry(id).or_insert_with(|| library.clone());
                            }
                        }
                    }
                    Err(error) => view.error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
