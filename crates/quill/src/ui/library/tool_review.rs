//! Explicit review of in-memory proposals. Saving a draft still goes through
//! the normal generation check, and never changes a published copy.
use super::*;
use quill_core::assistant::{MaterialAction, MaterialProposal};

impl Book {
    fn proposal_pair(&self, p: &MaterialProposal) -> Option<(&Material, &Material)> {
        let entry = |id, revision: &str| {
            let grant = self.tool_access.get(&id)?;
            let allowed = if p.external {
                &grant.mcp
            } else {
                &grant.assistant
            };
            if allowed.as_deref() != Some(revision) {
                return None;
            }
            self.items
                .iter()
                .find(|m| m.id == id && m.author.is_none() && m.visibility == Audience::Private)
        };
        Some((
            entry(p.change.target, &p.target_revision)?,
            entry(p.change.evidence, &p.evidence_revision)?,
        ))
    }

    fn proposal_draft(&self, p: &MaterialProposal) -> Option<Material> {
        let (target, evidence) = self.proposal_pair(p)?;
        if target.tool_revision() != p.target_revision
            || evidence.tool_revision() != p.evidence_revision
        {
            return None;
        }
        Some(reviewed_draft(
            target,
            evidence,
            p.change.action,
            &p.change.reason,
        ))
    }
}

fn reviewed_draft(
    target: &Material,
    evidence: &Material,
    action: MaterialAction,
    reason: &str,
) -> Material {
    if action == MaterialAction::Contradiction {
        let mut item = Material::new(Kind::Knowledge, target.title.clone(), reason.into());
        item.status = Status::Contradiction;
        item.category.clone_from(&target.category);
        item.links = vec![target.id, evidence.id];
        return item;
    }
    let mut draft = target.clone();
    if !draft.links.contains(&evidence.id) {
        draft.links.push(evidence.id);
    }
    if action == MaterialAction::Append {
        draft.text.push_str("\n\n");
        draft.text.push_str(reason);
        if draft.kind == Kind::Knowledge {
            draft.status = Status::Unverified;
        }
    }
    draft
}

impl Desktop {
    pub(in crate::ui) fn review_tool_access(&mut self, cx: &mut Context<Self>) {
        if !self.prepare_local_book(cx) {
            return;
        }
        if self.materials.edit.is_some() || self.materials.share.is_some() {
            self.error = Some(tr("Finish the current notebook or knowledge draft first.").into());
            cx.notify();
            return;
        }
        self.open_knowledge(cx);
        self.knowledge_journal();
        let m = &mut self.materials;
        m.explore.clear_search(cx);
        m.filters[1] = Filter {
            tools: true,
            ..Default::default()
        };
        m.journal.notebook = false;
        m.journal.expanded = true;
        m.selected[1] = None;
        m.confirm = None;
        cx.notify();
    }

    pub(super) fn tool_review(&self, id: Uuid, overview: bool, cx: &Context<Self>) -> Option<Div> {
        let folder = self.materials.path.as_ref()?.parent()?;
        let p = MaterialProposal::first(folder, id)?;
        let request = p.id;
        let mut controls = view::row().child(
            button("reject-material-proposal", tr("Reject")).on_click(cx.listener(
                move |app, _, _, cx| app.review_material_change(id, request, false, overview, cx),
            )),
        );
        let mut card = view::stack().p_2().bg(color(SIDEBAR)).rounded_md();
        if let Some((target, evidence)) = self.materials.book.proposal_pair(&p) {
            let title = match p.change.action {
                MaterialAction::Append => tr("Suggested addition"),
                MaterialAction::Contradiction => tr("Possible contradiction"),
                MaterialAction::Link => tr("Suggested link"),
            };
            card = card
                .child(heading(format!(
                    "{} · {title}",
                    if p.external { "MCP" } else { tr("Assistant") }
                )))
                .child(
                    label(format!("{} · “{}”", target.title, p.change.target_quote))
                        .whitespace_normal(),
                )
                .child(
                    label(format!(
                        "{} · “{}”",
                        evidence.title, p.change.evidence_quote
                    ))
                    .whitespace_normal(),
                )
                .child(div().whitespace_normal().child(p.change.reason));
            if p.change.action == MaterialAction::Append && target.kind == Kind::Knowledge {
                card = card
                    .child(label(tr("The edited claim will be unverified.")).whitespace_normal());
            }
            controls = controls.child(
                button("review-material-proposal", tr("Open as draft")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        app.review_material_change(id, request, true, overview, cx)
                    },
                )),
            );
        } else {
            card = card.child(
                label(tr("These sources changed or access was revoked.")).whitespace_normal(),
            );
        }
        Some(card.child(controls))
    }

    fn review_material_change(
        &mut self,
        id: Uuid,
        request: Uuid,
        open: bool,
        overview: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(folder) = self
            .materials
            .path
            .as_ref()
            .and_then(|p| p.parent())
            .map(std::path::Path::to_path_buf)
        else {
            return;
        };
        if self.materials.campaign != self.active
            || (if overview {
                !self.materials.filters[1].tools
            } else {
                self.materials.tool_access_panel != Some(id)
            })
        {
            return;
        }
        let Some(proposal) = MaterialProposal::first(&folder, id).filter(|p| p.id == request)
        else {
            return;
        };
        if open {
            let Some(item) = self.materials.book.proposal_draft(&proposal) else {
                self.error = Some(tr("These sources changed or access was revoked.").into());
                cx.notify();
                return;
            };
            if !self.new_material(item, cx) {
                return;
            }
        }
        proposal.dismiss(&folder);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suggestions_never_change_either_saved_claim_or_confirm_generated_prose() {
        let mut item = Material::new(Kind::Knowledge, "Light".into(), "One flame".into());
        item.status = Status::Confirmed;
        let other = Material::new(Kind::Note, "Letter".into(), "Two flames".into());
        let disputed = reviewed_draft(
            &item,
            &other,
            MaterialAction::Contradiction,
            "Count differs",
        );
        assert!(disputed.status == Status::Contradiction);
        assert_ne!(disputed.id, item.id);
        assert_eq!(disputed.links, vec![item.id, other.id]);
        let linked = reviewed_draft(&item, &other, MaterialAction::Link, "Reason");
        assert!(linked.status == Status::Confirmed);
        assert_eq!(linked.text, item.text);
        let added = reviewed_draft(&linked, &other, MaterialAction::Append, "New paragraph");
        assert!(added.status == Status::Unverified);
        assert_eq!(added.links, vec![other.id]);
        assert_eq!(added.text, "One flame\n\nNew paragraph");
        assert_eq!(item.text, "One flame");
        assert!(item.links.is_empty());
    }
}
