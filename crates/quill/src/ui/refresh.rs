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
        !self.publishing_feeds && self.feeds.is_empty() && self.feed_scans.is_empty()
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
                                view.feeds.insert((library.folder.clone(), id));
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

    pub(super) fn publish_feeds(&mut self, cx: &mut Context<Self>) {
        let now = store::now();
        self.deferred_feeds.retain(|key, deadline| {
            if self.feeds.contains(key) {
                return false; // a new edit or scan supersedes this schedule
            }
            if *deadline > now {
                return true;
            }
            if self
                .campaigns
                .iter()
                .any(|c| self.settings.root.join(&c.name).join(".callnotes") == key.0)
            {
                self.feeds.insert(key.clone());
            }
            false
        });
        // Never queue live captions behind a large interrupted archive.
        if let Some(live) = &self.live {
            let key = (live.library.folder.clone(), live.id);
            if self.feeds.remove(&key) {
                match self.writer.update(&live.library, live.id, |feed| {
                    feed.publish_due(store::now())?;
                    Ok(feed.pending())
                }) {
                    Ok(true) => {
                        self.feeds.insert(key);
                    }
                    Ok(false) => {}
                    Err(error) => {
                        self.error = Some(error.to_string());
                        cx.notify();
                    }
                }
            }
        }
        if self.publishing_feeds || self.feeds.is_empty() {
            return;
        }
        let waiting = std::mem::take(&mut self.feeds);
        self.publishing_feeds = true;
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            for (folder, id) in waiting {
                let library = Library { folder };
                let reader = library.clone();
                let prepared = runtime
                    .spawn_blocking(move || {
                        store::Publication::prepare(&reader, id, store::now())
                            .map_err(|e| e.to_string())
                    })
                    .await
                    .map_err(|e| e.to_string())
                    .and_then(|r| r);
                if this
                    .update(cx, |view, cx| {
                        if !archive::package(&library.folder, id)
                            .join("feed-journal.jsonl")
                            .is_file()
                        {
                            return;
                        }
                        let key = (library.folder.clone(), id);
                        if view.feeds.contains(&key)
                            || view.live.as_ref().is_some_and(|live| {
                                live.id == id && live.library.folder == library.folder
                            })
                        {
                            view.feeds.insert(key);
                            return;
                        }
                        match prepared.and_then(|plan| match plan {
                            Some(plan) => plan.publish(&library, id).map_err(|e| e.to_string()),
                            None => Ok(store::PublicationStatus::Complete),
                        }) {
                            Ok(store::PublicationStatus::Retry) => {
                                view.feeds.insert(key);
                            }
                            Ok(store::PublicationStatus::Deferred(deadline)) => {
                                view.deferred_feeds.insert(key, deadline);
                            }
                            Ok(store::PublicationStatus::Complete) => {}
                            Err(error) => {
                                view.error = Some(error);
                                cx.notify();
                            }
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let _ = this.update(cx, |view, _| view.publishing_feeds = false);
        })
        .detach();
    }
}
