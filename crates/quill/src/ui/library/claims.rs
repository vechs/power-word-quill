//! Earlier claims stay with the private book. Keep evidence identities and
//! review state, without copying images, permissions or hidden blocks.
use super::*;
use serde::{Deserialize, Serialize};
use view::{row, stack};

#[derive(Serialize, Deserialize)]
pub(super) struct Revision {
    replaced: i64,
    claim: Claim,
}

#[derive(Serialize, Deserialize, Eq, PartialEq)]
struct Claim {
    title: String,
    text: String,
    category: String,
    status: Status,
    profile: profile::Profile,
    progress: Option<board::Progress>,
    event_date: Option<String>,
    event_end: Option<String>,
    session: Option<Uuid>,
    line: Option<Uuid>,
    time: Option<String>,
    digest: Option<String>,
    source_version: Option<u64>,
    sources: Vec<Source>,
    links: Vec<Uuid>,
    relations: BTreeMap<Uuid, Relation>,
}

impl Claim {
    fn capture(item: &Material) -> Self {
        Self {
            title: item.title.clone(),
            text: item.text.clone(),
            category: item.category.clone(),
            status: item.status,
            profile: item.profile.clone(),
            progress: item.progress,
            event_date: item.event_date.clone(),
            event_end: item.event_end.clone(),
            session: item.session,
            line: item.line,
            time: item.time.clone(),
            digest: item.digest.clone(),
            source_version: item.source_version,
            sources: item.sources.clone(),
            links: item.links.clone(),
            relations: item.relations.clone(),
        }
    }
    fn draft(&self) -> Material {
        let mut entry = Material::new(Kind::Knowledge, self.title.clone(), self.text.clone());
        entry.category.clone_from(&self.category);
        entry.profile.clone_from(&self.profile);
        entry.progress = self.progress;
        entry.event_date.clone_from(&self.event_date);
        entry.event_end.clone_from(&self.event_end);
        entry.session = self.session;
        entry.line = self.line;
        entry.time.clone_from(&self.time);
        entry.digest.clone_from(&self.digest);
        entry.source_version = self.source_version;
        entry.sources.clone_from(&self.sources);
        entry.links.clone_from(&self.links);
        entry.relations.clone_from(&self.relations);
        entry
    }
}

impl Book {
    pub(super) fn remember_claim(&mut self, item: &Material) {
        if item.kind != Kind::Knowledge || item.author.is_some() {
            return;
        }
        let Some(old) = self
            .items
            .iter()
            .find(|old| old.id == item.id && old.kind == Kind::Knowledge && old.author.is_none())
        else {
            return;
        };
        let claim = Claim::capture(old);
        if claim != Claim::capture(item) {
            self.claims.entry(item.id).or_default().push(Revision {
                replaced: chrono::Utc::now().timestamp(),
                claim,
            });
        }
    }
}

impl Desktop {
    pub(super) fn claim_history(&self, item: &Material, cx: &Context<Self>) -> Option<Div> {
        if item.author.is_some() || item.kind != Kind::Knowledge {
            return None;
        }
        let id = item.id;
        let versions = self.materials.book.claims.get(&id)?;
        let latest = versions.len().checked_sub(1)?;
        let active = self.materials.journal.history.filter(|(key, _)| *key == id);
        let mut panel = stack().gap_2().child(
            choice(
                "claim-history",
                format!("{} · {}", tr("Claim history"), versions.len()),
                active.is_some(),
            )
            .self_start()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.materials.journal.history = active.is_none().then_some((id, latest));
                cx.notify();
            })),
        );
        if let Some((_, pos)) = active {
            let revision = versions.get(pos)?;
            let claim = &revision.claim;
            let past = claim.draft();
            let mut nav = row();
            for (key, title, to) in [
                ("prev-claim", tr("Previous"), pos.checked_sub(1)),
                ("next-claim", tr("Next"), (pos < latest).then_some(pos + 1)),
            ] {
                if let Some(to) = to {
                    nav = nav.child(button(key, title).on_click(cx.listener(
                        move |app, _, _, cx| {
                            app.materials.journal.history = Some((id, to));
                            cx.notify();
                        },
                    )));
                }
            }
            let mut date = format!("{} / {}", pos + 1, versions.len());
            if let Some(t) = chrono::DateTime::from_timestamp(revision.replaced, 0) {
                date.push_str(&format!(
                    " · {} {}",
                    tr("Replaced"),
                    t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M")
                ));
            }
            let campaign = self.materials.campaign;
            nav = nav.child(label(date)).child(
                button("claim-draft", tr("Copy as unverified draft")).on_click(cx.listener(
                    move |app, _, _, cx| {
                        let m = &app.materials;
                        if m.campaign == campaign
                            && m.journal.history == Some((id, pos))
                            && let Some(rev) = m.book.claims.get(&id).and_then(|v| v.get(pos))
                        {
                            let mut draft = rev.claim.draft();
                            if !draft.links.contains(&id) {
                                draft.links.push(id);
                            }
                            app.new_material(draft, cx);
                        }
                    },
                )),
            );
            panel = panel.child(
                stack()
                    .bg(color(SIDEBAR))
                    .rounded_lg()
                    .p_3()
                    .child(nav)
                    .child(heading(claim.title.clone()))
                    .child(
                        row()
                            .child(label(tr(&claim.category)))
                            .child(label(claim.status.label()).text_color(color(ACCENT)))
                            .children(claim.progress.map(|p| label(p.label()))),
                    )
                    .child(claim.text.clone())
                    .children(past.record_details())
                    .children(self.material_source(&past, 4, cx))
                    .children(self.material_links(&past, 4, false, cx)),
            );
        }
        Some(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_retains_evidence_and_claim_changes_without_attachments_or_confirmation_in_copies()
    -> StorageResult<()> {
        let d = tempfile::tempdir()?;
        let path = d.path().join("Notebook.json");
        let mut book = Book::default();
        let mut item = Material::new(Kind::Knowledge, "Pearl".into(), "Recovered".into());
        let id = item.id;
        item.status = Status::Confirmed;
        item.session = Some(Uuid::new_v4());
        item.line = Some(Uuid::new_v4());
        item.profile.fields = "Owner: Mina".into();
        item.png = Some("omit-cover".into());
        item.sources.push(Source {
            label: "Witness".into(),
            target: SourceTarget::Markdown,
        });
        book.save(&path, item.clone(), 1)?;
        item.png = None;
        book.save(&path, item.clone(), 1)?;
        assert!(book.claims.is_empty());
        item.status = Status::Theory;
        book.save(&path, item.clone(), 1)?;
        let old_line = item.line;
        item.sources.clear();
        item.line = None;
        item.profile.fields = "Owner: Sky".into();
        book.save(&path, item, 1)?;
        let current = Book::read(&path)?;
        let history = &current.claims[&id];
        assert_eq!(history.len(), 2);
        assert_eq!(history[0].claim.status, Status::Confirmed);
        assert_eq!(history[1].claim.status, Status::Theory);
        let draft = history[0].claim.draft();
        assert_ne!(draft.id, id);
        assert_eq!(draft.status, Status::Unverified);
        assert_eq!(draft.line, old_line);
        assert_eq!(draft.sources[0].label, "Witness");
        assert_eq!(draft.profile.fields, "Owner: Mina");
        assert!(!serde_json::to_string(&current.claims)?.contains("omit-cover"));
        Ok(())
    }
}
