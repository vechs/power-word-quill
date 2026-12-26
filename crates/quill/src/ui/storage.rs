//! On-demand storage report for the active local campaign.
use super::*;
mod maintenance;
mod parts;
use maintenance::Report;

const PAGE: usize = 7;

pub(super) struct View {
    request: Uuid,
    campaign: Uuid,
    library: Library,
    page: usize,
    report: Option<Report>,
    confirming: bool,
    expanded: Option<Uuid>,
}

fn size(bytes: u64) -> String {
    for (threshold, unit) in [(1 << 30, "GiB"), (1 << 20, "MiB"), (1024, "KiB")] {
        if bytes >= threshold {
            return format!("{:.1} {unit}", bytes as f64 / threshold as f64);
        }
    }
    format!("{bytes} B")
}

impl View {
    fn ready_for_changes(&self, app: &Desktop) -> bool {
        app.active == Some(self.campaign)
            && app
                .library()
                .is_some_and(|l| l.folder == self.library.folder)
            && app.live.is_none()
            && app.archive_load.is_none()
            && app.feeds_idle()
            && !app.importing_zip
            && !app.merging
    }

    pub(super) fn render(&self, cx: &Context<Desktop>) -> Div {
        let Some(report) = &self.report else {
            return div().child(tr("Loading…"));
        };
        let total = report.sessions.iter().map(|r| r.size).sum();
        let cache: u64 = report.sessions.iter().map(|r| r.cache).sum();
        let body = div().flex().flex_col().gap_2().text_size(ui_px(13.));
        if self.confirming {
            let selected = report
                .sessions
                .iter()
                .filter(|r| r.cache > 0)
                .map(|r| (r.id, r.cache))
                .collect::<Vec<_>>();
            let notice = tr(
                "Previews regenerate during playback. Recordings, transcripts and the search index stay intact.",
            );
            let clear = button("clear-waveforms", tr("Clear previews")).on_click(cx.listener(
                move |app, _, _, cx| {
                    let selected = selected.clone();
                    app.storage_job(
                        move |library| maintenance::clear(library, &selected),
                        tr("Previews cleared."),
                        cx,
                    );
                },
            ));
            return body
                .child(label(format!(
                    "{} · {}",
                    tr("Clear waveform previews?"),
                    size(cache)
                )))
                .child(div().whitespace_normal().child(notice))
                .child(clear);
        }
        let mut bar = div().flex().gap_2().items_center().flex_wrap();
        for (name, bytes) in [
            (tr("Sessions"), total),
            (tr("Bin"), report.bin),
            (tr("Retained audio"), report.retained),
            (tr("Search index"), report.index),
        ] {
            bar = bar.child(card().p_2().child(format!("{name} · {}", size(bytes))));
        }
        let queued = report.sessions.iter().map(|s| s.parts.queued()).sum();
        if queued > 0 {
            bar = bar.child(card().p_2().child(format!(
                "{} · {}",
                tr("Pending work"),
                size(queued)
            )));
        }
        let privacy = tr(
            "Backups include private history, references and available recordings. Keep the ZIP somewhere private.",
        );
        let mut body = body
            .child(bar)
            .child(div().whitespace_normal().child(privacy));
        let row = || div().flex().items_center().gap_2().py_1();
        let column = |s: String| label(s).w(px(84.)).text_right();
        body = body.child(
            row()
                .child(label(tr("Session")).flex_1())
                .children([tr("Audio"), tr("Total"), tr("Preview")].map(|s| column(s.into())))
                .child(div().w(px(135.))),
        );
        for (index, item) in report
            .sessions
            .iter()
            .enumerate()
            .skip(self.page * PAGE)
            .take(PAGE)
        {
            let id = item.id;
            let pending = item.pending;
            let expanded = self.expanded == Some(id);
            let action = if pending {
                tr("Retry recovery")
            } else {
                tr("Back up ZIP")
            };
            let backup = button(("backup-session", index), action).on_click(cx.listener(
                move |app, _, _, cx| {
                    if pending {
                        app.storage_job(
                            move |library| maintenance::recover(library, id),
                            tr("Recovered interrupted recording"),
                            cx,
                        );
                    } else {
                        app.backup_session(id, cx);
                    }
                },
            ));
            body = body.child(
                row()
                    .border_t_1()
                    .border_color(color(BORDER))
                    .child(
                        control(("storage-details", index))
                            .aria_expanded(expanded)
                            .aria_label(item.label.clone())
                            .flex()
                            .items_center()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .bg(color(BACKGROUND))
                            .child(glyph(
                                if expanded {
                                    "chevron-down.svg"
                                } else {
                                    "chevron-right.svg"
                                },
                                12.,
                                ACCENT,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_normal()
                                    .child(item.label.clone()),
                            )
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(Dialog::Storage(view)) = &mut app.dialog {
                                    view.expanded = (!expanded).then_some(id);
                                    cx.notify();
                                }
                            })),
                    )
                    .children([item.audio, item.size, item.cache].map(|n| column(size(n))))
                    .child(div().w(px(135.)).map(|slot| {
                        if pending || item.has_transcript {
                            slot.child(backup)
                        } else {
                            slot.child(label(tr("Pending work")).whitespace_normal())
                        }
                    })),
            );
            if expanded {
                body = body.child(card().p_2().flex().flex_col().gap_1().children(
                    item.parts.0.iter().map(|(part, (bytes, files))| {
                        let mut name = part.label();
                        if *files > 1 {
                            name.push_str(&format!(" × {files}"));
                        }
                        row()
                            .child(label(name).flex_1().whitespace_normal())
                            .child(column(size(*bytes)))
                    }),
                ));
            }
        }
        let pages = report.sessions.len().div_ceil(PAGE);
        let mut actions = div().flex().items_center().gap_2();
        if pages > 1 {
            actions = actions.child(label(format!("{} / {pages}", self.page + 1)));
            for (next, name) in [
                (self.page.checked_sub(1), tr("Previous")),
                ((self.page + 1 < pages).then_some(self.page + 1), tr("Next")),
            ] {
                if let Some(page) = next {
                    actions = actions.child(button(("storage-page", page), name).on_click(
                        cx.listener(move |app, _, _, cx| {
                            if let Some(Dialog::Storage(view)) = &mut app.dialog {
                                view.page = page;
                                view.expanded = None;
                                cx.notify();
                            }
                        }),
                    ));
                }
            }
        }
        actions = actions.child(div().flex_1());
        if cache > 0 {
            actions = actions.child(
                button(
                    "preview-cleanup",
                    format!("{} · {}", tr("Clear previews"), size(cache)),
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    if let Some(Dialog::Storage(view)) = &mut app.dialog {
                        view.confirming = true;
                        cx.notify();
                    }
                })),
            );
        }
        body.child(
            actions.child(
                button("refresh-usage", tr("Refresh"))
                    .on_click(cx.listener(|app, _, _, cx| app.open_storage(cx))),
            ),
        )
    }
}

impl Desktop {
    pub(super) fn open_storage(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        let (Some(campaign), Some(library), Some(data)) =
            (self.active, self.library(), &self.transcript)
        else {
            return;
        };
        let sessions = data.sessions.iter().map(|s| (s.id, s.label())).collect();
        let request = Uuid::new_v4();
        let reader = library.clone();
        self.dialog = Some(Dialog::Storage(Box::new(View {
            request,
            campaign,
            library,
            page: 0,
            report: None,
            confirming: false,
            expanded: None,
        })));
        let job = self
            .runtime
            .spawn_blocking(move || Report::read(&reader, sessions).map_err(|e| e.to_string()));
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                let folder = app.library().map(|l| l.folder);
                let Some(Dialog::Storage(view)) = &mut app.dialog else {
                    return;
                };
                if view.request != request {
                    return;
                }
                if app.active != Some(campaign) || folder.as_ref() != Some(&view.library.folder) {
                    app.dialog = None;
                } else {
                    match result {
                        Ok(report) => view.report = Some(report),
                        Err(e) => {
                            app.dialog = None;
                            app.error = Some(i18n::diagnostic(&e));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn backup_session(&self, id: Uuid, cx: &Context<Self>) {
        let Some(Dialog::Storage(view)) = &self.dialog else {
            return;
        };
        let request = view.request;
        let prompt = cx.prompt_for_new_path(&self.settings.root, Some(&format!("PWQ-{id}.zip")));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(destination))) = prompt.await else {
                return;
            };
            let _ = this.update(cx, |app, cx| {
                if !matches!(&app.dialog, Some(Dialog::Storage(v)) if v.request == request) {
                    return;
                }
                let Some(campaign) = app.current_campaign().cloned() else {
                    return;
                };
                app.storage_job(
                    move |library| maintenance::backup(library, id, campaign, &destination),
                    tr("Backup verified."),
                    cx,
                );
            });
        })
        .detach();
    }

    fn storage_job(
        &mut self,
        task: impl FnOnce(&Library) -> StorageResult<()> + Send + 'static,
        message: &'static str,
        cx: &mut Context<Self>,
    ) {
        let Some(Dialog::Storage(view)) = &self.dialog else {
            return;
        };
        if view.report.is_none() || !view.ready_for_changes(self) {
            self.inform(tr("Wait for session changes to finish and try again."), cx);
            return;
        }
        let request = view.request;
        let library = view.library.clone();
        let campaign = view.campaign;
        let folder = library.folder.clone();
        if let Some(Dialog::Storage(v)) = &mut self.dialog {
            v.report = None;
        }
        let job = self
            .runtime
            .spawn_blocking(move || task(&library).map_err(|e| e.to_string()));
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |app, cx| {
                if app.active != Some(campaign)
                    || app.library().is_none_or(|lib| lib.folder != folder)
                {
                    return;
                }
                if matches!(&app.dialog, Some(Dialog::Storage(v)) if v.request == request) {
                    app.open_storage(cx);
                }
                match result {
                    Ok(()) => {
                        app.ensure_recording(cx);
                        app.inform(message, cx);
                    }
                    Err(e) => {
                        app.error = Some(i18n::diagnostic(&e));
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }
}
