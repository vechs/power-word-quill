//! Private editorial triage. Lanes describe the existing claims without
//! assuming that evidence, agreement, or a duplicate makes a claim true.
use super::*;

pub(super) fn title(index: usize) -> &'static str {
    tr([
        "Contradictions",
        "Needs evidence",
        "Needs review",
        "Confirmed",
    ][index])
}

fn eligible(item: &Material) -> bool {
    item.kind == Kind::Knowledge && item.author.is_none()
}

pub(super) fn lane(item: &Material) -> Option<usize> {
    eligible(item).then(|| match item.status {
        Status::Contradiction => 0,
        Status::Confirmed => 3,
        _ if item.session.zip(item.line).is_none() && item.sources.is_empty() => 1,
        _ => 2,
    })
}

// Index by collection and subject once rather than scanning every other
// record for each card. Duplicate aliases must not count as another account.
pub(super) struct Accounts<'a>(BTreeMap<(&'a str, String), Vec<&'a Material>>);

impl<'a> Accounts<'a> {
    pub(super) fn new(items: &'a [Material]) -> Self {
        let mut result = Self(BTreeMap::new());
        for item in items.iter().filter(|item| eligible(item)) {
            for name in item.subject_names() {
                result
                    .0
                    .entry((&item.category, name))
                    .or_default()
                    .push(item);
            }
        }
        result
    }
    fn related(&self, item: &Material) -> Option<&'a Material> {
        if !eligible(item) {
            return None;
        }
        item.subject_names().into_iter().find_map(|name| {
            self.0
                .get(&(item.category.as_str(), name))?
                .iter()
                .copied()
                .find(|other| item.id != other.id)
        })
    }
}

impl Desktop {
    pub(super) fn editorial_actions(
        &self,
        item: &Material,
        index: usize,
        accounts: &Accounts<'_>,
        cx: &Context<Self>,
    ) -> Div {
        let key = item.key();
        let campaign = self.materials.campaign;
        let mut panel = row().gap_1().child(label(item.status.label()));
        if let Some(other) = accounts.related(item) {
            let right = other.key();
            panel = panel.child(
                button(("open-comparison", index), item.comparison_label(other)).on_click(
                    cx.listener(move |app, _, _, cx| {
                        let m = &app.materials;
                        if m.campaign == campaign
                            && m.find(key)
                                .zip(m.find(right))
                                .is_some_and(|(a, b)| a.overlaps(b))
                        {
                            app.knowledge_read(key, cx);
                            app.materials.journal.pair = Some((key.1, right.1));
                        }
                    }),
                ),
            );
        }
        if let Some(versions) = self
            .materials
            .book
            .claims
            .get(&key.1)
            .filter(|v| !v.is_empty())
        {
            panel = panel.child(
                button(
                    ("open-claims", index),
                    format!("{} · {}", tr("Claim history"), versions.len()),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    if app.materials.campaign == campaign
                        && let Some(pos) = app
                            .materials
                            .book
                            .claims
                            .get(&key.1)
                            .and_then(|v| v.len().checked_sub(1))
                    {
                        app.knowledge_read(key, cx);
                        app.materials.journal.history = Some((key.1, pos));
                    }
                })),
            );
        }
        panel.child(
            tool_button(("link-evidence", index), "link.svg", tr("Link source")).on_click(
                cx.listener(move |app, _, _, cx| {
                    if app.materials.campaign == campaign && app.materials.edit.is_none() {
                        app.knowledge_link(key, cx);
                        if let Some(edit) = &mut app.materials.edit
                            && edit.item.key() == key
                            && edit.source_page.is_some()
                        {
                            edit.source_tab = sources::Tab::Transcript;
                        }
                    }
                }),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn editorial_review_distinguishes_a_link_from_a_citation_and_keeps_manual_verdicts() {
        let mut record = Material::new(Kind::Knowledge, "Captain".into(), "Ally".into());
        record.links.push(Uuid::new_v4());
        record.status = Status::Theory;
        assert_eq!(lane(&record), Some(1));
        record.session = Some(Uuid::new_v4());
        record.line = Some(Uuid::new_v4());
        assert_eq!(lane(&record), Some(2));
        record.status = Status::Contradiction;
        assert_eq!(lane(&record), Some(0));
        record.status = Status::Confirmed;
        record.session = None;
        record.line = None;
        assert_eq!(lane(&record), Some(3));
        record.author = Some(Uuid::new_v4());
        assert_eq!(lane(&record), None);
        record.author = None;
        record.kind = Kind::Note;
        assert_eq!(lane(&record), None);
    }
    #[test]
    fn editorial_uses_the_same_private_subject_rules_as_journal() {
        let mut record = Material::new(Kind::Knowledge, "Captain".into(), "Ally".into());
        record.profile.aliases = vec!["Sailor".into(), "SAILOR".into()];
        let mut other = Material::new(Kind::Knowledge, "Sailor".into(), "Enemy".into());
        other.category.clone_from(&record.category);
        let mut remote = other.clone();
        remote.author = Some(Uuid::new_v4());
        let mut different = other.clone();
        different.category = "Quest".into();
        assert!(
            Accounts::new(&[record.clone(), remote, different])
                .related(&record)
                .is_none()
        );
        assert_eq!(
            Accounts::new(&[record.clone(), other.clone()])
                .related(&record)
                .map(|x| x.id),
            Some(other.id)
        );
    }
}
