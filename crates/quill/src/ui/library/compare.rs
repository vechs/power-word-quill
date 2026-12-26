//! Surface overlapping private accounts without changing either original.
use super::*;
use view::{row, stack};

impl Material {
    pub(super) fn subject_names(&self) -> BTreeSet<String> {
        self.names()
            .map(|name| name.trim().to_lowercase())
            .collect()
    }
    pub(super) fn overlaps(&self, other: &Self) -> bool {
        let names = self.subject_names();
        self.author.is_none()
            && other.author.is_none()
            && self.kind == Kind::Knowledge
            && other.kind == Kind::Knowledge
            && self.id != other.id
            && self.category == other.category
            && other
                .names()
                .any(|s| names.contains(&s.trim().to_lowercase()))
    }

    pub(super) fn comparison_label(&self, other: &Self) -> &'static str {
        let left = facts(self);
        let right = facts(other);
        if left
            .iter()
            .any(|(name, values)| right.get(name).is_some_and(|v| v != values))
        {
            tr("Different details")
        } else if self
            .text
            .split_whitespace()
            .eq(other.text.split_whitespace())
            && left == right
        {
            tr("Possible duplicate")
        } else {
            tr("Compare")
        }
    }

    fn passage(&self) -> Option<Source> {
        Some(Source {
            label: self.time.clone().unwrap_or_else(|| self.title.clone()),
            target: SourceTarget::Passage {
                session: self.session?,
                line: self.line?,
                digest: self.digest.clone(),
            },
        })
    }

    fn combine(&self, other: &Self) -> Option<Self> {
        if !self.overlaps(other) {
            return None;
        }
        let mut draft = Self::new(Kind::Knowledge, self.title.clone(), self.text.clone());
        if !self
            .text
            .split_whitespace()
            .eq(other.text.split_whitespace())
        {
            draft.text.push_str("\n\n");
            draft.text.push_str(&other.text);
        }
        draft.category.clone_from(&self.category);
        for original in [self, other] {
            draft.links.push(original.id);
            for source in original
                .passage()
                .into_iter()
                .chain(original.sources.iter().cloned())
            {
                if !draft.sources.contains(&source) {
                    draft.sources.push(source);
                }
            }
        }
        Some(draft)
    }
}

fn facts(item: &Material) -> BTreeMap<String, BTreeSet<String>> {
    let mut map = BTreeMap::<_, BTreeSet<_>>::new();
    for (name, value) in item.profile.pairs() {
        map.entry(name.to_lowercase())
            .or_default()
            .insert(value.to_lowercase());
    }
    map
}

impl Desktop {
    pub(super) fn compare_accounts(
        &self,
        item: &Material,
        other: &Material,
        editable: bool,
        cx: &Context<Self>,
    ) -> Div {
        let ids = (item.id, other.id);
        let open = self.materials.journal.pair == Some(ids);
        let mut pane = stack().child(
            choice(
                SharedString::from(format!("compare-{}", other.id)),
                item.comparison_label(other),
                open,
            )
            .self_start()
            .on_click(cx.listener(move |app, _, _, cx| {
                app.materials.journal.pair = (!open).then_some(ids);
                cx.notify();
            })),
        );
        if !open {
            return pane;
        }
        let mut columns = div().flex().gap_2().flex_wrap().min_w_0();
        for (index, entry) in [item, other].into_iter().enumerate() {
            columns = columns.child(
                stack()
                    .min_w(px(195.))
                    .flex_1()
                    .bg(color(SIDEBAR))
                    .rounded_lg()
                    .p_3()
                    .child(heading(entry.title.clone()))
                    .child(label(entry.status.label()).text_color(color(ACCENT)))
                    .children(entry.event_date.clone())
                    .child(entry.text.clone())
                    .children(entry.record_details())
                    .children(self.material_source(entry, 2 + index, cx))
                    .children(self.material_links(entry, 2 + index, false, cx)),
            );
        }
        pane = pane.child(columns);
        if editable {
            let campaign = self.materials.campaign;
            pane = pane.child(
                row()
                    .child(
                        button("combine-claims", tr("Combine in new draft")).on_click(cx.listener(
                            move |app, _, _, cx| {
                                let m = &app.materials;
                                if m.campaign == campaign
                                    && m.journal.pair == Some(ids)
                                    && let Some(left) = m.find((false, ids.0))
                                    && let Some(right) = m.find((false, ids.1))
                                    && let Some(draft) = left.combine(right)
                                {
                                    app.new_material(draft, cx);
                                }
                            },
                        )),
                    )
                    .child(
                        label(tr("Keeps both originals and their evidence.")).whitespace_normal(),
                    ),
            );
        }
        pane
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_aliases_and_field_sets_without_claiming_a_contradiction() {
        let mut left = Material::new(Kind::Knowledge, "Tower".into(), "Unlit".into());
        let mut right = Material::new(Kind::Knowledge, "Beacon".into(), "Unlit  ".into());
        assert!(!left.overlaps(&right));
        left.profile.aliases.push("BEACON".into());
        assert!(left.overlaps(&right));
        left.profile.fields = "Owner: A\nOwner: B".into();
        right.profile.fields = "owner: b\nOWNER: A".into();
        assert_eq!(left.comparison_label(&right), tr("Possible duplicate"));
        right.profile.fields = "Owner: C".into();
        assert_eq!(left.comparison_label(&right), tr("Different details"));
        right.category = "Quest".into();
        assert!(left.combine(&right).is_none());
        right.category = left.category.clone();
        right.author = Some(Uuid::new_v4());
        assert!(left.combine(&right).is_none());
    }
    #[test]
    fn combining_is_unverified_and_preserves_distinct_source_versions() {
        let mut first = Material::new(Kind::Knowledge, "Tower".into(), "Lit".into());
        first.session = Some(Uuid::new_v4());
        first.line = Some(Uuid::new_v4());
        first.status = Status::Confirmed;
        first.time = Some("17:02".into());
        first.digest = Some("original".into());
        let mut later = first.clone();
        later.id = Uuid::new_v4();
        later.digest = Some("corrected".into());
        later.text = "Dark".into();
        later.status = Status::Theory;
        let draft = first.combine(&later).expect("matching subject");
        assert!(draft.status == Status::Unverified && draft.valid());
        assert_eq!(draft.links, [first.id, later.id]);
        assert_eq!(draft.sources.len(), 2);
        assert_eq!(draft.text, "Lit\n\nDark");
        assert!(first.status == Status::Confirmed && later.status == Status::Theory);
        assert!(draft.author.is_none() && draft.visibility == Audience::Private);
    }
}
