use super::*;

fn publish(
    writer: &mut store::LiveWriter,
    library: &Library,
    line: &Line,
    dominant: Option<&str>,
) -> StorageResult<()> {
    let session = line.session;
    let _edit = archive::session_edit(&library.folder, session)?;
    if library
        .recording(session, false)?
        .is_none_or(|(_, start)| (line.session_start - start).abs() > 0.0001)
    {
        return Err(io::Error::other(tr("Entry changed while Rewhisper was running.")).into());
    }
    writer.update(library, session, |feed| {
        feed.resume_speech(line, dominant)?;
        feed.publish_due(store::now())
    })?;
    media::deferred::acknowledge(library, session, line.id)
}

impl Desktop {
    pub(super) fn resume_deferred(&mut self, cx: &mut Context<Self>) {
        let (Some(library), Some(campaign)) = (self.library(), self.current_campaign().cloned())
        else {
            return;
        };
        let active = campaign.id;
        let token = Uuid::new_v4();
        self.rewhispering = Some(token);
        self.status = tr("Deferred").into();
        self.menu = None;
        self.error = None;
        let settings = self.audio_settings().clone();
        let source = library.clone();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let job = self.runtime.spawn_blocking(move || {
            media::deferred::resume(&source, &campaign, &settings, &tx).map_err(|e| e.to_string())
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut writer = store::LiveWriter::default();
            let mut started = false;
            let mut changed = BTreeSet::new();
            while let Some(event) = rx.recv().await {
                let more = this.update(cx, |view, cx| {
                    if view.rewhispering != Some(token)
                        || view.active != Some(active)
                        || view.library().is_none_or(|l| l.folder != library.folder)
                    {
                        return false;
                    }
                    match event {
                        media::Event::Deferred(done, total) => {
                            started = true;
                            view.status = format!("{} · {done}/{total}", tr("Deferred"));
                        }
                        media::Event::Text { line, dominant, .. } => {
                            let session = line.session;
                            if view
                                .result(
                                    publish(&mut writer, &library, &line, dominant.as_deref()),
                                    cx,
                                )
                                .is_none()
                            {
                                return false;
                            }
                            changed.insert(session);
                        }
                        media::Event::Warning(message) => view.error = Some(message),
                        media::Event::Incident(_) => {
                            view.error = Some(tr("Whisper could not decode a segment").into())
                        }
                        _ => {}
                    }
                    cx.notify();
                    true
                });
                if !matches!(more, Ok(true)) {
                    break;
                }
            }
            drop(rx);
            drop(writer);
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                if view.rewhispering != Some(token) {
                    return;
                }
                view.rewhispering = None;
                view.status = "Ready".into();
                cx.notify();
                if view.active != Some(active)
                    || view.library().is_none_or(|l| l.folder != library.folder)
                {
                    return;
                }
                if !changed.is_empty() {
                    view.refresh_sessions(changed, cx);
                }
                match result {
                    Err(error) => view.error = Some(error),
                    Ok(()) if !started => view.inform(tr("No pending work found."), cx),
                    Ok(()) => {}
                }
            });
        })
        .detach();
    }
}
