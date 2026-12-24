use super::*;
use quill_core::obsidian::NoteAction;

#[derive(Default)]
pub(super) enum State {
    #[default]
    Idle,
    Loading(Uuid),
    Ready(Rows),
    Failed,
}

pub(super) struct Rows {
    sessions: Vec<store::Session>,
    entries: Vec<Entry>,
}

#[derive(serde::Deserialize)]
struct Entry {
    id: Uuid,
    session: Uuid,
    text: String,
}

impl Rows {
    fn load(library: &Library, binned: &BTreeSet<Uuid>) -> StorageResult<Self> {
        // Whole deleted sessions have no campaign index. Retain only their
        // labels and IDs once the worker has replayed the legacy packages.
        let sessions = library.load(true)?.sessions;
        let entries = if binned.is_empty() {
            Vec::new()
        } else {
            let indexed = quill_core::storage::Index::open(&library.folder)
                .and_then(|index| index.binned_entries())
                .and_then(|rows| Ok(serde_json::from_value(serde_json::Value::Array(rows))?));
            match indexed {
                Ok(entries) => entries,
                Err(_) => {
                    let mut entries = Vec::new();
                    for row in archive::load(&library.folder)? {
                        let entry: Entry = serde_json::from_value(row)?;
                        if binned.contains(&entry.id) {
                            entries.push(entry);
                        }
                    }
                    entries
                }
            }
        };
        Ok(Self { sessions, entries })
    }
}

pub(super) struct Confirmation {
    campaign: Uuid,
    folder: PathBuf,
    vault: Option<PathBuf>,
    choices: BTreeMap<Uuid, NoteAction>,
}

impl Desktop {
    // Keyboard navigation, jumps and capture can all leave the Bin. Tie the
    // worker and retained data to the visible page, regardless of how it changed.
    pub(super) fn sync_bin(&mut self, cx: &Context<Self>) {
        if self.page != Page::Bin {
            self.bin = State::Idle;
            return;
        }
        if !matches!(self.bin, State::Idle) || self.archive_load.is_some() {
            return;
        }
        let (Some(campaign), Some(library)) = (self.active, self.library()) else {
            return;
        };
        let request = Uuid::new_v4();
        self.bin = State::Loading(request);
        let folder = library.folder.clone();
        let binned = self
            .transcript
            .as_ref()
            .map(|data| data.binned.clone())
            .unwrap_or_default();
        let task = self
            .runtime
            .spawn_blocking(move || Rows::load(&library, &binned).map_err(|err| err.to_string()));
        cx.spawn(async move |this, cx| {
            let result = task.await.map_err(|err| err.to_string()).and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                if !matches!(view.bin, State::Loading(id) if id == request)
                    || view.page != Page::Bin
                    || view.active != Some(campaign)
                    || view
                        .library()
                        .is_none_or(|current| current.folder != folder)
                {
                    return;
                }
                view.bin = match result {
                    Ok(data) => State::Ready(data),
                    Err(err) => {
                        view.error = Some(err);
                        State::Failed
                    }
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn restore_entry(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let (State::Ready(data), Some(library)) = (&self.bin, self.library()) else {
            return;
        };
        let Some(entry) = data.entries.iter().find(|entry| entry.id == id) else {
            return;
        };
        let session = entry.session;
        if self
            .result(library.set_bin(session, [id], false), cx)
            .is_some()
        {
            if let State::Ready(data) = &mut self.bin {
                data.entries.retain(|entry| entry.id != id);
            }
            self.refresh_sessions([session], cx);
        }
    }

    pub(super) fn bin_panel(&self, cx: &Context<Self>) -> Div {
        let data = match &self.bin {
            State::Ready(data) => data,
            State::Failed => {
                return div().child(button("reload-bin", tr("Refresh")).on_click(cx.listener(
                    |v, _, _, cx| {
                        v.bin = State::Idle;
                        cx.notify();
                    },
                )));
            }
            State::Idle if self.active.is_none() => {
                return div().child(label(tr("Create or choose a campaign first.")));
            }
            State::Idle | State::Loading(_) => return div().child(label(tr("Loading sessions…"))),
        };
        let session_rows = data.sessions.iter().map(|session| {
            let id = session.id;
            card()
                .flex()
                .items_center()
                .justify_between()
                .p_3()
                .child(session.label())
                .child(
                    button(SharedString::from(id.to_string()), tr("Restore session")).on_click(
                        cx.listener(move |view, _, _, cx| view.bin_session(id, false, cx)),
                    ),
                )
        });
        let entries = data.entries.iter().map(|line| {
            let id = line.id;
            card()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .p_3()
                .child(line.text.clone())
                .child(
                    button(SharedString::from(id.to_string()), tr("Restore entry"))
                        .on_click(cx.listener(move |view, _, _, cx| view.restore_entry(id, cx))),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(self.section_title(tr("Bin")))
                    .child(
                        button("empty-bin", tr("Empty"))
                            .text_color(color(DANGER))
                            .on_click(cx.listener(|v, _, _, cx| v.empty_bin(false, cx))),
                    ),
            )
            .children(session_rows)
            .children(entries)
    }

    pub(super) fn empty_bin(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        if self.emptying_bin {
            return;
        }
        if self.live.is_some()
            || !self.feeds_idle()
            || self.merging
            || self.importing_zip
            || self.rewhispering.is_some()
            || self.assistant.busy
            || self.chapters.busy()
        {
            self.error = Some(tr("Wait for recording and pending changes to finish first.").into());
            cx.notify();
            return;
        }
        let (Some(campaign), Some(library)) = (self.active, self.library()) else {
            return;
        };
        let vault = self.settings.whisper_vaults.get(&campaign).cloned();
        self.error = None;
        if !confirmed {
            let Some(ids) = self.result(archive::binned_sessions(&library.folder), cx) else {
                return;
            };
            self.dialog = Some(Dialog::EmptyBin(Confirmation {
                campaign,
                folder: library.folder,
                vault,
                choices: ids.into_iter().map(|id| (id, NoteAction::Keep)).collect(),
            }));
            return;
        }
        let Some(Dialog::EmptyBin(plan)) = &self.dialog else {
            return;
        };
        if plan.campaign != campaign || plan.folder != library.folder || plan.vault != vault {
            self.dialog = None;
            self.error = Some(tr("The campaign or vault changed. Review the Bin again.").into());
            cx.notify();
            return;
        }
        let choices = plan.choices.clone();
        let requested = choices.values().any(|c| *c != NoteAction::Keep);
        self.pause_playback();
        self.playback = None;
        self.emptying_bin = true;
        cx.notify();
        let job = self.runtime.spawn_blocking(move || {
            archive::empty_bin_with_notes(&library.folder, vault.as_deref(), &choices)
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                view.emptying_bin = false;
                if view.active != Some(campaign) {
                    view.dialog = None;
                    cx.notify();
                    return;
                }
                match result {
                    Ok(count) => {
                        view.dialog = None;
                        view.invalidate_passages();
                        view.assistant.refresh();
                        view.poll_suggestions(cx);
                        if requested {
                            view.inform(
                                match count {
                                    0 => tr("Bin emptied. No matching Obsidian notes were found.")
                                        .into(),
                                    1 => tr("Bin emptied. Updated one Obsidian note.").into(),
                                    n => crate::i18n::tr_format!(
                                        "Bin emptied. Updated {n} Obsidian notes.",
                                        [n]
                                    ),
                                },
                                cx,
                            );
                        }
                    }
                    Err(error) => view.error = Some(error),
                }
                view.reload(cx);
                view.select_recording(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn bin_form(&self, plan: &Confirmation, cx: &Context<Self>) -> Div {
        let mut form = div().flex().flex_col().gap_2().whitespace_normal().child(
            tr("This permanently removes binned sessions, their JSONL files and unshared recordings. Individually binned entries are removed from the app. Retained sessions keep their published history and shared audio. This cannot be undone.")
        );
        if plan.vault.is_none() || plan.choices.is_empty() {
            return form;
        }
        form = form
            .child(div().mt_1().font_weight(gpui::FontWeight::SEMIBOLD).child(tr("Obsidian session notes")))
            .child(label(tr("Each choice applies to the generated note and the player note. Keep leaves them in place. Archive moves them to Archived/ in the vault.")).whitespace_normal());
        for (&id, &selected) in &plan.choices {
            let title = match &self.bin {
                State::Ready(data) => data
                    .sessions
                    .iter()
                    .find(|s| s.id == id)
                    .map(store::Session::label),
                _ => None,
            }
            .unwrap_or_else(|| id.to_string());
            let mut row = div()
                .flex()
                .flex_none()
                .gap_1()
                .items_center()
                .child(div().min_w_0().flex_1().child(title));
            for (choice, name) in [
                (NoteAction::Keep, tr("Keep")),
                (NoteAction::Archive, tr("Archive")),
                (NoteAction::Delete, tr("Delete")),
            ] {
                row = row.child(
                    button(SharedString::from(format!("vault-{id}-{name}")), name)
                        .flex_none()
                        .aria_toggled((selected == choice).into())
                        .bg(color(BACKGROUND))
                        .when(selected == choice, |b| {
                            b.bg(color(if choice == NoteAction::Delete {
                                DANGER
                            } else {
                                ACCENT
                            }))
                            .text_color(color(BACKGROUND))
                        })
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(Dialog::EmptyBin(plan)) = &mut view.dialog
                                && let Some(action) = plan.choices.get_mut(&id)
                            {
                                *action = choice;
                                view.error = None;
                                cx.notify();
                            }
                        })),
                );
            }
            form = form.child(row);
        }
        form.when(plan.choices.values().any(|a| *a == NoteAction::Delete), |panel| {
            panel.child(
                label(tr("Delete permanently removes both notes, including anything you wrote in Player Notes."))
                    .whitespace_normal().text_color(color(DANGER))
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bin_lists_deleted_sessions_and_entries_without_resident_lines() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let deleted = Uuid::new_v4();
        let hidden = Uuid::new_v4();
        for (session, id, text) in [
            (session, Uuid::new_v4(), "Kept"),
            (session, hidden, "Removed"),
            (deleted, Uuid::new_v4(), "Whole session"),
        ] {
            library.package(session)?;
            archive::append_line(
                &library.folder,
                session,
                &json!({
                    "id": id, "session": session, "sessionStart": 1., "time": 2.,
                    "speaker":"Taylor", "source":"Discord", "text": text
                }),
            )?;
        }
        archive::rename_session(&library.folder, deleted, "Ferry crossing")?;
        archive::move_session(&library.folder, deleted, true)?;
        library.set_bin(session, [hidden], true)?;

        // First use the normal index, then force direct replay in the fixture.
        for replay in [false, true] {
            if replay {
                let cache = library.folder.join("campaign.sqlite3");
                std::fs::rename(&cache, library.folder.join("saved.sqlite3"))?;
                std::fs::create_dir(cache)?;
            }
            let rows = Rows::load(&library, &BTreeSet::from([hidden]))?;
            assert_eq!(rows.sessions.len(), 1);
            assert_eq!(rows.sessions[0].label(), "Ferry crossing");
            assert_eq!(rows.entries.len(), 1);
            assert_eq!(
                (rows.entries[0].id, rows.entries[0].session),
                (hidden, session)
            );
            assert_eq!(rows.entries[0].text, "Removed");
        }
        library.set_bin(session, [hidden], false)?;
        archive::move_session(&library.folder, deleted, false)?;
        let rows = Rows::load(&library, &BTreeSet::new())?;
        assert!(rows.sessions.is_empty() && rows.entries.is_empty());
        Ok(())
    }
}
