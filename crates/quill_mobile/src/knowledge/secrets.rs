//! GM-only edits live in the transient server draft, never in `Entry`.
//! Publishing cannot reveal a block. Visibility has a separate confirmation.
use super::*;
use quill_sync::{SharedMaterial, material_protocol::SecretBlock};

#[derive(Clone)]
pub(super) struct Edit {
    scope: String,
    id: String,
    version: u64,
    block: Option<Uuid>,
}

impl Reader {
    fn secret_draft(&self, key: &Edit) -> Option<(&[SecretBlock], &[SecretBlock])> {
        let k = &self.knowledge;
        let item = k.update.as_ref()?;
        let entry = self.selected_entry()?;
        if !k.sharing
            || self.page != Page::Knowledge
            || !self.visible_campaign()
            || k.scope != key.scope
            || item.id != key.id
            || item.version != key.version
            || (item.version > 0) != entry.shared
            || (entry.shared
                && (entry.version != key.version || entry.id.strip_prefix("shared:")? != key.id))
            || (!entry.shared && entry.id != key.id)
        {
            return None;
        }
        let baseline = self.state.shared.secret_baseline(item)?;
        let draft = if item.replace_secrets {
            item.secrets.as_slice()
        } else {
            baseline
        };
        Some((baseline, draft))
    }

    pub(super) fn secret_value(&self, key: &Edit) -> Option<&str> {
        let (_, draft) = self.secret_draft(key)?;
        match key.block {
            Some(id) => draft.iter().find(|b| b.id == id).map(|b| b.text.as_str()),
            None => (draft.len() < 32).then_some(""),
        }
    }

    pub(super) fn stage_secret(&mut self, key: &Edit, text: Option<String>) {
        let Some((baseline, draft)) = self.secret_draft(key) else {
            return;
        };
        let mut blocks = draft.to_vec();
        if let Some(text) = text {
            if text.trim().is_empty() {
                return;
            }
            if text.len() > 16_384 || text.contains('\0') {
                self.knowledge.notice = tr("Text is too long.").into();
                return;
            }
            if let Some(id) = key.block {
                let Some(b) = blocks.iter_mut().find(|b| b.id == id) else {
                    return;
                };
                b.revealed = baseline.iter().any(|original| {
                    original.id == id && original.text == text && original.revealed
                });
                b.text = text;
            } else if blocks.len() < 32 {
                blocks.push(SecretBlock {
                    id: Uuid::new_v4(),
                    text,
                    revealed: false,
                });
            } else {
                return;
            }
        } else if let Some(id) = key.block {
            blocks.retain(|b| b.id != id);
        } else {
            blocks = baseline.to_vec();
        }
        let changed = blocks != baseline;
        if let Some(item) = &mut self.knowledge.update {
            item.replace_secrets = changed;
            item.secrets = if changed { blocks } else { vec![] };
            self.knowledge.confirming_audience = false;
        }
    }

    pub(super) fn secret_editor(&self, item: &SharedMaterial, cx: &Context<Self>) -> Option<Div> {
        let key = Edit {
            scope: self.knowledge.scope.clone(),
            id: item.id.clone(),
            version: item.version,
            block: None,
        };
        let (_, draft) = self.secret_draft(&key)?;
        let mut panel = stack();
        for (i, block) in draft.iter().enumerate() {
            let status = if block.revealed {
                tr("Visible to readers")
            } else {
                tr("Hidden from players")
            };
            let label_text = format!("{} {} · {status}", tr("Secret block"), i + 1);
            let edit = Edit {
                block: Some(block.id),
                ..key.clone()
            };
            let remove = edit.clone();
            panel = panel.child(
                card()
                    .border_l_2()
                    .border_color(rgb(0xba91ff))
                    .child(label(label_text.clone()).text_color(rgb(colours().text)))
                    .child(
                        div()
                            .id(("edit-secret-text", i))
                            .role(Role::Label)
                            .aria_label(format!("{label_text} · {}", block.text))
                            .child(block.text.clone()),
                    )
                    .child(
                        row()
                            .child(
                                action(("edit-secret", i), tr("Edit"), false, cx, move |r| {
                                    r.prompt(Input::Secret(edit.clone()))
                                })
                                .aria_label(format!("{} · {label_text}", tr("Edit"))),
                            )
                            .child(
                                action(("remove-secret", i), tr("Remove"), false, cx, move |r| {
                                    r.stage_secret(&remove, None)
                                })
                                .aria_label(format!("{} · {label_text}", tr("Remove"))),
                            ),
                    ),
            );
        }
        let mut controls = row();
        if draft.len() < 32 {
            let add = key.clone();
            controls = controls.child(action(
                "add-secret",
                tr("Add secret block"),
                false,
                cx,
                move |r| r.prompt(Input::Secret(add.clone())),
            ));
        }
        if item.replace_secrets {
            controls = controls.child(
                action("undo-secrets", tr("Undo"), false, cx, move |r| {
                    r.stage_secret(&key, None)
                })
                .aria_label(format!("{} · {}", tr("Undo"), tr("Secret block"))),
            );
        }
        Some(
            panel
                .child(controls)
                .child(label(tr("New or edited secrets start hidden."))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draft_preserves_siblings_but_only_the_original_can_stay_revealed() {
        let (mut r, id) = discussion::tests::editing_note();
        let first = Uuid::new_v4();
        let key = Edit {
            scope: r.scope(),
            id,
            version: 2,
            block: Some(first),
        };
        assert!(r.secret_value(&key).is_none());
        let state = Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared);
        state.role = "owner".into();
        state.items[0].secrets = vec![
            SecretBlock {
                id: first,
                text: "Harbour".into(),
                revealed: true,
            },
            SecretBlock {
                id: Uuid::new_v4(),
                text: "Pier".into(),
                revealed: true,
            },
        ];
        assert_eq!(r.secret_value(&key), Some("Harbour"));
        r.accept_input(Input::Secret(key.clone()), "Tower".into(), vec![]);
        let (original, draft) = r.secret_draft(&key).expect("valid");
        assert_eq!(original[0].text, "Harbour");
        assert!(!draft[0].revealed && draft[1].revealed);
        assert_eq!(draft[0].text, "Tower");
        assert!(!r.selected_entry().expect("entry").text.contains("Tower"));
        let add = Edit {
            block: None,
            ..key.clone()
        };
        r.stage_secret(&add, Some("海".repeat(5500)));
        assert_eq!(r.secret_draft(&key).expect("draft").1.len(), 2);
        r.stage_secret(&add, Some("Clue".into()));
        let (_, draft) = r.secret_draft(&key).expect("draft");
        assert_eq!(draft.len(), 3);
        assert!(!draft[2].revealed);
        r.stage_secret(&key, None);
        assert_eq!(r.secret_draft(&key).expect("draft").1.len(), 2);
        assert_eq!(r.secret_value(&key), None);
        r.stage_secret(&add, None);
        assert_eq!(r.secret_value(&key), Some("Harbour"));
        assert!(!r.knowledge.update.as_ref().expect("draft").replace_secrets);
    }

    #[test]
    fn a_late_secret_callback_cannot_cross_account_revision_or_role_boundaries() {
        let (mut r, id) = discussion::tests::editing_note();
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).role = "owner".into();
        let key = Edit {
            scope: r.scope(),
            id,
            version: 2,
            block: None,
        };
        for wrong in [
            Edit {
                version: 1,
                ..key.clone()
            },
            Edit {
                scope: "elsewhere".into(),
                ..key.clone()
            },
        ] {
            r.accept_input(Input::Secret(wrong), "Stale".into(), vec![]);
        }
        assert_eq!(r.secret_draft(&key).expect("draft").1.len(), 0);
        r.stage_secret(&key, Some("Signal".into()));
        assert_eq!(r.secret_draft(&key).expect("draft").1.len(), 1);
        let before = Arc::clone(&r.state);
        Arc::make_mut(&mut Arc::make_mut(&mut r.state).shared).role = "player".into();
        r.update_knowledge(&before);
        r.accept_input(Input::Secret(key), "Stale".into(), vec![]);
        assert!(r.knowledge.update.is_none() && !r.knowledge.sharing);
    }
}
