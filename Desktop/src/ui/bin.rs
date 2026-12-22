use super::*;
use call_notes_backend::obsidian::NoteAction;

pub(super) struct Confirmation {
    campaign: Uuid,
    folder: PathBuf,
    vault: Option<PathBuf>,
    choices: BTreeMap<Uuid, NoteAction>,
}

impl Desktop {
    pub(super) fn empty_bin(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        if self.emptying_bin {
            return;
        }
        if self.live.is_some()
            || !self.feeds.is_empty()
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
            let title = self
                .bin
                .iter()
                .flat_map(|data| &data.sessions)
                .find(|s| s.id == id)
                .map(|s| s.label())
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
