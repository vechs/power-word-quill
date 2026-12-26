//! In-memory review decisions are bound to a session and one destination.
//! Knowledge entries stay private. Only explicit Obsidian exports touch a vault.
use super::*;
use quill_core::{
    assistant::is_local,
    obsidian::{self, Proposal, Review, SECTIONS},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Decision {
    Pending,
    Approved,
    Rejected,
}

impl Decision {
    fn next(self, approve: bool, conflict: bool) -> Self {
        match (approve, self) {
            (true, _) if conflict => self,
            (true, Self::Approved) | (false, Self::Rejected) => Self::Pending,
            (true, _) => Self::Approved,
            (false, _) => Self::Rejected,
        }
    }
}

pub(super) struct Stage {
    campaign: Uuid,
    vault: Option<PathBuf>,
    review: Review,
    rejected: BTreeMap<String, BTreeSet<String>>,
}

impl Stage {
    fn label(&self) -> &'static str {
        if self.vault.is_some() {
            tr("Obsidian Export")
        } else {
            tr("Knowledge")
        }
    }

    fn hint(&self) -> &'static str {
        if self.vault.is_some() {
            tr("Review changes here. Only Confirm writes approved files to Obsidian.")
        } else {
            tr("Confirm saves approved entries to your private journal as Unverified.")
        }
    }

    fn rejected(&self, file: &Proposal) -> bool {
        self.rejected
            .get(&file.section)
            .is_some_and(|titles| titles.contains(&file.title))
    }

    fn choose(&mut self, index: usize, approve: bool) {
        let Some(file) = self.review.files.get_mut(index) else {
            return;
        };
        let decision = if file.approved {
            Decision::Approved
        } else if self
            .rejected
            .get(&file.section)
            .is_some_and(|titles| titles.contains(&file.title))
        {
            Decision::Rejected
        } else {
            Decision::Pending
        };
        let next = decision.next(approve, file.conflict);
        file.approved = next == Decision::Approved;
        if next == Decision::Rejected {
            self.rejected
                .entry(file.section.clone())
                .or_default()
                .insert(file.title.clone());
        } else if let Some(titles) = self.rejected.get_mut(&file.section) {
            titles.remove(&file.title);
        }
    }

    fn edit(&mut self, index: usize, text: &str) {
        if let Some(file) = self.review.files.get_mut(index)
            && file.text != text
            && !text.trim().is_empty()
        {
            file.text = text.to_owned();
            // An approval is for exactly the Markdown that was reviewed.
            file.approved = false;
            if let Some(titles) = self.rejected.get_mut(&file.section) {
                titles.remove(&file.title);
            }
        }
    }

    fn approved(&self) -> usize {
        self.review
            .files
            .iter()
            .filter(|file| file.approved)
            .count()
    }
}

pub(in crate::ui) struct Popup {
    scope: Scope,
    section: Option<&'static str>,
    collapsed: BTreeSet<usize>,
    editor: Option<(usize, Field)>,
}

impl Desktop {
    fn current_export(
        &self,
        scope: &Scope,
        campaign: Uuid,
        vault: Option<&std::path::Path>,
    ) -> bool {
        self.active == Some(campaign)
            && self.library().is_some_and(|lib| lib.folder == scope.0)
            && vault.is_none_or(|vault| {
                self.settings
                    .whisper_vaults
                    .get(&campaign)
                    .is_some_and(|p| p == vault)
            })
            && self
                .transcript
                .as_ref()
                .is_some_and(|data| data.sessions.iter().any(|s| s.id == scope.1))
    }

    fn stage(&self, scope: &Scope) -> Option<&Stage> {
        self.chapters.drafts.get(scope).filter(|draft| {
            self.session == Some(scope.1)
                && self.current_export(scope, draft.campaign, draft.vault.as_deref())
        })
    }

    fn review_session_notes(&mut self, cx: &mut Context<Self>) {
        let (Some(campaign), Some(library), Some(id)) = (self.active, self.library(), self.session)
        else {
            return;
        };
        let Some((vault, mut input)) = self.curate_input(id, None) else {
            return;
        };
        let scope = (library.folder, id);
        if self.live.as_ref().is_some_and(|live| live.id == id)
            || self.assistant.busy
            || self.chapters.jobs.contains_key(&scope)
            || self.stage(&scope).is_some()
        {
            return;
        }
        let provider = &self.settings.assistant_provider;
        input["folder"] = json!(scope.0);
        input["session"] = json!(id);
        input["provider"] = json!(provider);
        input["model"] = json!(self.settings.assistant_model);
        input["localPort"] = json!(self.settings.local_ports.get(provider));
        input["references"] = json!(self.settings.assistant_references);
        input["language"] = json!(self.settings.language);
        let key =
            (!is_local(provider)).then(|| cx.read_credentials(&assistant::credential_id(provider)));
        self.assistant.busy = true;
        self.assistant.refresh();
        self.error = None;
        self.chapters.jobs.insert(
            scope.clone(),
            Pending {
                message: tr("Reviewing session…"),
                reviewing: true,
                finish_after: false,
            },
        );
        cx.notify();
        let runtime = self.runtime.clone();
        cx.spawn(async move |this, cx| {
            let result = async {
                if let Some(key) = key {
                    match key.await {
                        Ok(Some((_, secret))) => {
                            input["key"] = json!(String::from_utf8_lossy(&secret))
                        }
                        Ok(None) => {
                            return Err(
                                tr("Save an API key for this provider in Settings.").to_owned()
                            );
                        }
                        Err(_) => {
                            return Err(tr("Unlock your desktop keyring and try again.").to_owned());
                        }
                    }
                }
                // A keyring prompt may have delayed this request. Do not send
                // the transcript after the user has changed the active scope.
                if !this
                    .update(cx, |v, _| {
                        !v.closing
                            && v.session == Some(scope.1)
                            && v.current_export(&scope, campaign, vault.as_deref())
                            && input["provider"] == v.settings.assistant_provider
                            && input["model"] == v.settings.assistant_model
                            && input["references"] == v.settings.assistant_references
                            && input["localPort"]
                                == json!(v.settings.local_ports.get(&v.settings.assistant_provider))
                    })
                    .unwrap_or(false)
                {
                    return Err(
                        tr("The campaign or session changed. Choose the session again.").to_owned(),
                    );
                }
                runtime
                    .spawn_blocking(move || obsidian::review(&input).map_err(|e| e.to_string()))
                    .await
                    .map_err(|e| e.to_string())?
            }
            .await;
            let _ = this.update(cx, |v, cx| {
                v.finish_activity();
                v.chapters.jobs.remove(&scope);
                if v.current_export(&scope, campaign, vault.as_deref()) {
                    match result {
                        Ok(review) if review.files.is_empty() => {
                            v.inform(tr("Nothing to review in this section.").to_owned(), cx);
                        }
                        Ok(review) => {
                            v.chapters.drafts.insert(
                                scope.clone(),
                                Stage {
                                    campaign,
                                    vault,
                                    review,
                                    rejected: Default::default(),
                                },
                            );
                        }
                        Err(error) => v.error = Some(i18n::diagnostic(&error)),
                    }
                    v.reload_missing_markers(&scope, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn reload_missing_markers(&mut self, scope: &Scope, cx: &mut Context<Self>) {
        if self.session == Some(scope.1)
            && self.inspector == Page::Curate
            && self
                .chapters
                .snapshot
                .as_ref()
                .is_none_or(|(key, _)| key != scope)
        {
            self.load_chapters(cx);
        }
    }

    fn confirm_review(&mut self, scope: Scope, cx: &mut Context<Self>) {
        let Some(stage) = self.stage(&scope) else {
            return;
        };
        if stage.approved() == 0 || self.chapters.jobs.contains_key(&scope) {
            return;
        }
        let review = stage.review.clone();
        let campaign = stage.campaign;
        let vault = stage.vault.clone();
        self.error = None;
        self.chapters.jobs.insert(
            scope.clone(),
            Pending {
                message: if vault.is_some() {
                    tr("Writing to Obsidian…")
                } else {
                    tr("Saving…")
                },
                reviewing: false,
                finish_after: false,
            },
        );
        cx.notify();
        let session = scope.1;
        let to_vault = vault.is_some();
        enum Prepared {
            Vault(usize),
            Journal(library::KnowledgeBatch),
        }
        let task = self.runtime.spawn_blocking(move || {
            if to_vault {
                obsidian::confirm(&review).map(Prepared::Vault)
            } else {
                library::KnowledgeBatch::prepare(session, &review).map(Prepared::Journal)
            }
            .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = task.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |v, cx| {
                v.chapters.jobs.remove(&scope);
                if v.current_export(&scope, campaign, vault.as_deref()) {
                    let result = result.and_then(|prepared| match prepared {
                        Prepared::Vault(count) => Ok(count),
                        Prepared::Journal(batch) => {
                            if v.session != Some(session) || !v.chapters.drafts.contains_key(&scope)
                            {
                                return Err(tr(
                                    "The campaign or session changed. Choose the session again.",
                                )
                                .to_owned());
                            }
                            v.save_knowledge_batch(batch, cx)
                        }
                    });
                    match result {
                        Ok(count) => {
                            if let Some(stage) = v.chapters.drafts.get_mut(&scope) {
                                stage.review.files.retain(|f| !f.approved);
                                if stage.review.files.is_empty() {
                                    v.chapters.drafts.remove(&scope);
                                }
                            }
                            v.inform(
                                if to_vault {
                                    crate::i18n::tr_format!(
                                        "Saved {} files to Obsidian.",
                                        [],
                                        count
                                    )
                                } else {
                                    crate::i18n::tr_format!(
                                        "New private Knowledge entries: {}",
                                        [],
                                        count
                                    )
                                },
                                cx,
                            );
                        }
                        Err(error) => v.error = Some(i18n::diagnostic(&error)),
                    }
                    v.reload_missing_markers(&scope, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn curate_review(&self, scope: &Scope, campaign: Uuid, cx: &Context<Self>) -> Div {
        let panel = div().flex().flex_col().gap_2().flex_none();
        let stage = self.stage(scope);
        let busy = self.chapters.jobs.contains_key(scope);
        let to_obsidian = stage.map_or(self.chapters.to_obsidian, |s| s.vault.is_some());
        let panel = panel.child(
            div().flex().gap_1().children(
                [
                    ("curate-knowledge", tr("Knowledge"), false),
                    ("curate-vault", tr("Obsidian Export"), true),
                ]
                .into_iter()
                .map(|(id, title, vault)| {
                    let selected = vault == to_obsidian;
                    let locked = stage.is_some() || busy;
                    library::choice(id, title, selected)
                        .flex_1()
                        .text_center()
                        .whitespace_normal()
                        .aria_toggled(selected.into())
                        .when(locked, |b| {
                            b.cursor_default()
                                .tab_stop(false)
                                .when(!selected, |b| b.opacity(0.45))
                        })
                        .when(!locked, |b| {
                            b.on_click(cx.listener(move |v, _, _, cx| {
                                v.chapters.to_obsidian = vault;
                                cx.notify();
                            }))
                        })
                }),
            ),
        );
        if to_obsidian && !self.settings.whisper_vaults.contains_key(&campaign) {
            return panel.child(
                button("choose-vault", tr("Choose vault in Campaign Settings")).on_click(
                    cx.listener(move |v, _, window, cx| {
                        v.campaign_dialog(Some(campaign), window, cx)
                    }),
                ),
            );
        }
        if self.live.as_ref().is_some_and(|live| live.id == scope.1) {
            return panel.child(
                label(tr("Finish recording this session before reviewing it.")).whitespace_normal(),
            );
        }
        let Some(stage) = stage else {
            let provider = &self.settings.assistant_provider;
            let cost = if is_local(provider) {
                tr("This runs locally and may use significant resources.")
            } else {
                tr("This can use multiple paid requests.")
            };
            let references = if self.settings.assistant_references {
                tr(", matching active references")
            } else {
                ""
            };
            let disclosure = crate::i18n::tr_format!(
                "Share this session’s transcript, chapters, roster and current actors{references} with {} · {}. {cost}",
                [references, cost],
                provider,
                self.settings.assistant_model
            );
            let enabled = !busy && !self.assistant.busy;
            return panel.child(label(disclosure).whitespace_normal()).child(
                button("review-obsidian", tr("Use Assistant to Review"))
                    .text_center()
                    .text_color(color(ACCENT))
                    .when(!enabled, |b| {
                        b.opacity(0.45).tab_stop(false).cursor_default()
                    })
                    .when(enabled, |b| {
                        b.on_click(cx.listener(|v, _, _, cx| v.review_session_notes(cx)))
                    }),
            );
        };
        let approved = stage.approved();
        let scope = scope.clone();
        let open = |section| {
            let scope = scope.clone();
            cx.listener(move |v, _, _, cx| {
                if !v.chapters.jobs.contains_key(&scope) && v.stage(&scope).is_some() {
                    v.dialog = Some(Dialog::Obsidian(Popup {
                        scope: scope.clone(),
                        section,
                        collapsed: Default::default(),
                        editor: None,
                    }));
                    cx.notify();
                }
            })
        };
        let mut panel = panel.child(label(stage.hint()).whitespace_normal());
        for chunk in SECTIONS.chunks(3) {
            panel = panel.child(div().flex().gap_1().children(chunk.iter().copied().map(
                |section| {
                    let files = stage
                        .review
                        .files
                        .iter()
                        .filter(|file| file.section == section);
                    let total = files.clone().count();
                    let done = files.filter(|f| f.approved).count();
                    let status = format!("{done}/{total}");
                    control(section)
                        .flex_1()
                        .min_w_0()
                        .px_1()
                        .text_center()
                        .text_size(ui_px(12.))
                        .aria_label(format!("{} · {} {status}", tr(section), tr("Approved")))
                        .child(div().whitespace_normal().child(tr(section)))
                        .child(label(status).when(done > 0, |l| l.text_color(color(ACCENT))))
                        .when(busy, |b| b.opacity(0.45).tab_stop(false).cursor_default())
                        .when(!busy, |b| b.on_click(open(Some(section))))
                },
            )));
        }
        let enabled = approved > 0 && !busy;
        let confirm_scope = scope.clone();
        panel.child(
            div()
                .flex()
                .gap_2()
                .items_center()
                .child(
                    button(
                        "confirm-obsidian",
                        format!("{} · {approved}", tr("Confirm")),
                    )
                    .flex_1()
                    .text_center()
                    .bg(color(DIE))
                    .text_color(color(BACKGROUND))
                    .when(!enabled, |b| {
                        b.opacity(0.45).tab_stop(false).cursor_default()
                    })
                    .when(enabled, |b| {
                        b.on_click(cx.listener(move |v, _, _, cx| {
                            v.confirm_review(confirm_scope.clone(), cx)
                        }))
                    }),
                )
                .child(
                    tool_button("discard-obsidian", "bin.svg", tr("Discard review"))
                        .when(busy, |b| b.opacity(0.45).tab_stop(false).cursor_default())
                        .when(!busy, |b| b.on_click(open(None))),
                ),
        )
    }
}

impl Desktop {
    pub(in crate::ui) fn obsidian_dialog(
        &self,
        popup: &Popup,
        cx: &Context<Self>,
    ) -> (String, Div, Option<Stateful<Div>>) {
        let mut panel = div().flex().flex_col().gap_2();
        let Some(stage) = self.stage(&popup.scope) else {
            return (
                tr("Curate").into(),
                panel.child(label(tr(
                    "The campaign or session changed. Choose the session again.",
                ))),
                None,
            );
        };
        let Some(section) = popup.section else {
            let scope = popup.scope.clone();
            return (
                tr("Discard review").into(),
                panel.child(
                    label(tr("Discard this review and all staged edits?")).whitespace_normal(),
                ),
                Some(
                    button("discard-review", tr("Discard review")).on_click(cx.listener(
                        move |v, _, _, cx| {
                            v.chapters.drafts.remove(&scope);
                            v.dialog = None;
                            cx.notify();
                        },
                    )),
                ),
            );
        };
        let files = stage
            .review
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| file.section == section);
        let ids: BTreeSet<_> = files.clone().map(|(i, _)| i).collect();
        let collapsed = popup.collapsed == ids;
        if ids.is_empty() {
            panel = panel.child(label(tr("Nothing to review in this section.")));
        } else {
            let fold = collapse_button("fold-obsidian", collapsed).on_click(cx.listener(
                move |v, _, _, cx| {
                    if let Some(Dialog::Obsidian(popup)) = &mut v.dialog {
                        if collapsed {
                            popup.collapsed.clear();
                        } else {
                            popup.collapsed.clone_from(&ids);
                        }
                        cx.notify();
                    }
                },
            ));
            let hint = label(stage.hint()).whitespace_normal().flex_1();
            panel = panel
                .child(div().flex().items_center().gap_2().child(fold).child(hint))
                .children(files.map(|(index, file)| {
                    Self::obsidian_file_card(index, file, stage.rejected(file), popup, cx)
                }));
        }
        (format!("{} · {}", stage.label(), tr(section)), panel, None)
    }

    fn obsidian_file_card(
        index: usize,
        file: &Proposal,
        rejected: bool,
        popup: &Popup,
        cx: &Context<Self>,
    ) -> Div {
        let collapsed = popup.collapsed.contains(&index);
        let editing = popup.editor.as_ref().filter(|(i, _)| *i == index);
        let choice = |approve: bool| {
            let (icon, title, selected, tint) = if approve {
                ("check.svg", tr("Approve"), file.approved, ACCENT)
            } else {
                ("close.svg", tr("Reject"), rejected, DANGER)
            };
            let enabled = editing.is_none() && !(approve && file.conflict);
            tool_button(
                (
                    if approve {
                        "approve-file"
                    } else {
                        "reject-file"
                    },
                    index,
                ),
                icon,
                title,
            )
            .aria_label(format!("{title} · {}", file.title))
            .aria_toggled(selected.into())
            .when(selected, |b| b.bg(color(tint).alpha(0.25)))
            .when(!enabled, |b| {
                b.opacity(0.4).cursor_default().tab_stop(false)
            })
            .when(enabled, |b| {
                b.on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(Dialog::Obsidian(popup)) = &v.dialog
                        && let Some(stage) = v.chapters.drafts.get_mut(&popup.scope)
                    {
                        stage.choose(index, approve);
                        cx.notify();
                    }
                }))
            })
        };
        let edit =
            move |v: &mut Desktop, _: &ClickEvent, w: &mut Window, cx: &mut Context<Desktop>| {
                if let Some(Dialog::Obsidian(popup)) = &mut v.dialog
                    && popup.editor.is_none()
                    && let Some(stage) = v.chapters.drafts.get(&popup.scope)
                    && let Some(proposal) = stage.review.files.get(index)
                {
                    let editor = field(proposal.text.clone(), cx);
                    w.focus(&editor.focus_handle(cx), cx);
                    popup.editor = Some((index, editor));
                    popup.collapsed.remove(&index);
                    cx.notify();
                }
            };
        let status = if file.approved {
            tr("Approved")
        } else if rejected {
            tr("Rejected")
        } else {
            tr("Pending")
        };
        let mut card = card().flex().flex_col().flex_none().gap_2().p_2().child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    control(("expand-file", index))
                        .flex()
                        .items_center()
                        .min_w_0()
                        .flex_1()
                        .gap_1()
                        .aria_expanded(!collapsed)
                        .child(glyph(
                            if collapsed {
                                "chevron-right.svg"
                            } else {
                                "chevron-down.svg"
                            },
                            14.,
                            MUTED,
                        ))
                        .child(
                            div()
                                .min_w_0()
                                .whitespace_normal()
                                .child(file.title.clone()),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(Dialog::Obsidian(popup)) = &mut v.dialog {
                                if !popup.collapsed.remove(&index) {
                                    popup.collapsed.insert(index);
                                }
                                cx.notify();
                            }
                        })),
                )
                .child(
                    label(status)
                        .when(file.approved, |l| l.text_color(color(ACCENT)))
                        .when(rejected, |l| l.text_color(color(DANGER))),
                )
                .child(
                    tool_button(("edit-file", index), "edit.svg", tr("Edit suggestion"))
                        .when(popup.editor.is_some(), |b| {
                            b.opacity(0.4).tab_stop(false).cursor_default()
                        })
                        .when(popup.editor.is_none(), |b| b.on_click(cx.listener(edit))),
                )
                .child(choice(true))
                .child(choice(false)),
        );
        if collapsed {
            return card;
        }
        card = card
            .when(!file.path.is_empty(), |card| {
                card.child(
                    label(format!(
                        "{} · {}",
                        if file.existing {
                            tr("Update file")
                        } else {
                            tr("New file")
                        },
                        file.path
                    ))
                    .whitespace_normal(),
                )
            })
            .when(file.conflict, |c| {
                c.child(
                    label(tr(
                        "File edited outside Power Word Quill. Move it aside and review again.",
                    ))
                    .text_color(color(DANGER))
                    .whitespace_normal(),
                )
            });
        if let Some((_, text)) = editing {
            card = card
                .child(
                    div()
                        .id(("obsidian-text", index))
                        .bg(color(BACKGROUND))
                        .rounded_md()
                        .p_2()
                        .child(field_view(text, tr("Edit suggestion"), true, false)),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            button("cancel-edit-file", tr("Cancel")).on_click(cx.listener(
                                |v, _, _, cx| {
                                    if let Some(Dialog::Obsidian(p)) = &mut v.dialog {
                                        p.editor = None;
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            button("save-edit-file", tr("Save suggestion"))
                                .text_color(color(ACCENT))
                                .on_click(cx.listener(|v, _, _, cx| {
                                    if let Some(Dialog::Obsidian(p)) = &mut v.dialog
                                        && let Some((i, text)) = &p.editor
                                        && let Some(stage) = v.chapters.drafts.get_mut(&p.scope)
                                    {
                                        let value = text.read(cx).as_str();
                                        if !value.trim().is_empty() {
                                            stage.edit(*i, value);
                                            p.editor = None;
                                        }
                                        cx.notify();
                                    }
                                })),
                        ),
                );
        } else {
            let help = tr("Double-click to edit this suggestion");
            card = card.child(
                div()
                    .id(("obsidian-proposal", index))
                    .whitespace_normal()
                    .child(file.text.clone())
                    .when(popup.editor.is_none(), |text| {
                        text.role(Role::Button)
                            .focusable()
                            .tab_stop(true)
                            .aria_label(format!("{} · {}", tr("Edit suggestion"), file.title))
                            .cursor_pointer()
                            .hover(|s| s.bg(color(BORDER)))
                            .focus_visible(|s| s.bg(color(BORDER)))
                            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(help.into())).into())
                            .on_click(cx.listener(move |v, event: &ClickEvent, w, cx| {
                                if event.click_count() == 2 || event.is_keyboard() {
                                    edit(v, event, w, cx);
                                }
                            }))
                    }),
            );
        }
        if !file.path.is_empty() && !rejected && popup.editor.is_none() {
            card = card.child(
                button(("copy-claim", index), tr("Copy to Knowledge")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        let Some(Dialog::Obsidian(p)) = &app.dialog else {
                            return;
                        };
                        let session = p.scope.1;
                        let Some(file) = app
                            .stage(&p.scope)
                            .and_then(|stage| stage.review.files.get(index))
                            .cloned()
                        else {
                            return;
                        };
                        if app.import_knowledge_proposal(session, &file, cx) {
                            app.dialog = None;
                        }
                    },
                )),
            );
        }
        if file.sources.is_empty() {
            return card;
        }
        let session = popup.scope.1;
        let mut sources = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .pt_2()
            .border_t_1()
            .border_color(color(BORDER))
            .child(label(tr("Sources")));
        for (n, (&id, title)) in file.sources.iter().zip(&file.source_labels).enumerate() {
            let button = control(format!("curate-cite-{index}-{n}"))
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .py_1()
                .bg(color(ACCENT).alpha(0.08))
                .rounded_md()
                .text_color(color(ACCENT))
                .child(glyph("link.svg", 14., ACCENT))
                .child(div().whitespace_normal().child(title.clone()))
                .aria_label(format!("{} · {title}", tr("Jump to transcript entry")))
                .when(popup.editor.is_some(), |b| {
                    b.tab_stop(false).cursor_default().opacity(0.5)
                })
                .when(popup.editor.is_none(), |b| {
                    b.on_click(cx.listener(move |app, _, window, cx| {
                        let Some(Dialog::Obsidian(active)) = &app.dialog else {
                            return;
                        };
                        if active.editor.is_some() || active.scope.1 != session {
                            return;
                        }
                        let current = app
                            .stage(&active.scope)
                            .and_then(|stage| stage.review.files.get(index))
                            .is_some_and(|f| {
                                active.section == Some(&f.section) && f.sources.get(n) == Some(&id)
                            });
                        if !current || app.answer_entry(session, id).is_none() {
                            app.error = Some(tr("Source unavailable").into());
                            cx.notify();
                            return;
                        }
                        app.dialog = None;
                        app.jump_to_entry(id, cx);
                        window.focus(&app.focus, cx);
                    }))
                });
            sources = sources.child(button);
        }
        card.child(sources)
    }
}

#[cfg(test)]
mod tests {
    use super::Decision::*;

    #[test]
    fn file_decisions_toggle_and_are_mutually_exclusive() {
        assert_eq!(Pending.next(true, false), Approved);
        assert_eq!(Approved.next(true, false), Pending);
        assert_eq!(Pending.next(false, false), Rejected);
        assert_eq!(Rejected.next(false, false), Pending);
        assert_eq!(Approved.next(false, false), Rejected);
        assert_eq!(Rejected.next(true, false), Approved);
    }

    #[test]
    fn externally_modified_notes_cannot_be_approved() {
        assert_eq!(Pending.next(true, true), Pending);
        assert_eq!(Pending.next(false, true), Rejected);
        assert_eq!(Rejected.next(true, true), Rejected);
    }
}
