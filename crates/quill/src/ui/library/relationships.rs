//! Directional relationships between private entries. Only prerequisites
//! reject cycles. A character may otherwise link back to a faction or note.
use super::*;
use serde::{Deserialize, Serialize};
use view::row;

#[derive(Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Relation {
    MemberOf,
    Leads,
    Owns,
    AppearsIn,
    Investigates,
    DependsOn,
    #[default]
    #[serde(other)]
    Link,
}
impl Relation {
    pub(super) const ALL: [Self; 7] = [
        Self::Link,
        Self::MemberOf,
        Self::Leads,
        Self::Owns,
        Self::AppearsIn,
        Self::Investigates,
        Self::DependsOn,
    ];

    pub(super) fn label(self) -> &'static str {
        tr(match self {
            Self::Link => "Link",
            Self::MemberOf => "Member of",
            Self::Leads => "Leads",
            Self::Owns => "Owns",
            Self::AppearsIn => "Appears in",
            Self::Investigates => "Investigates",
            Self::DependsOn => "Depends on",
        })
    }
}

impl Material {
    pub(super) fn relation(&self, id: Uuid) -> Relation {
        self.relations.get(&id).copied().unwrap_or_default()
    }
    pub(super) fn unlink(&mut self, id: Uuid) {
        self.links.retain(|v| *v != id);
        self.relations.remove(&id);
        self.pins.remove(&id);
    }
    pub(super) fn dependencies(&self) -> impl Iterator<Item = Uuid> + Clone + '_ {
        self.links
            .iter()
            .copied()
            .filter(|&id| self.relation(id) == Relation::DependsOn)
    }

    pub(super) fn circular(&self, items: &[Material]) -> bool {
        if self.author.is_some() {
            return false;
        }
        let mut queue: Vec<_> = self.dependencies().collect();
        if queue.is_empty() {
            return false;
        }
        let records: BTreeMap<_, _> = items
            .iter()
            .filter(|m| m.author.is_none())
            .map(|m| (m.id, m))
            .collect();
        let mut seen = BTreeSet::new();
        while let Some(id) = queue.pop() {
            if id == self.id {
                return true;
            }
            if seen.insert(id)
                && let Some(item) = records.get(&id)
            {
                queue.extend(item.dependencies());
            }
        }
        false
    }
}

impl Desktop {
    pub(super) fn private_relation_picker(
        &self,
        item: &Material,
        id: Uuid,
        cx: &Context<Self>,
    ) -> Div {
        let active = self.materials.edit.as_ref().and_then(|edit| edit.relation) == Some(id);
        let selected = item.relation(id);
        let picker = choice(
            SharedString::from(format!("label-link-{id}")),
            format!("{} ▾", selected.label()),
            active,
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            if let Some(edit) = &mut app.materials.edit {
                edit.relation = (!active).then_some(id);
                cx.notify();
            }
        }));
        row().child(picker).when(active, |r| {
            let can_depend = self
                .materials
                .find((false, id))
                .is_some_and(|item| item.kind == Kind::Knowledge);
            r.children(
                Relation::ALL
                    .into_iter()
                    .filter(|&kind| kind != Relation::DependsOn || can_depend)
                    .enumerate()
                    .map(|(i, kind)| {
                        choice(("choose-relation", i), kind.label(), kind == selected).on_click(
                            cx.listener(move |app, _, _, cx| {
                                if let Some(edit) = &mut app.materials.edit
                                    && edit.item.links.contains(&id)
                                {
                                    edit.relation = None;
                                    if kind == Relation::Link {
                                        edit.item.relations.remove(&id);
                                    } else {
                                        edit.item.relations.insert(id, kind);
                                    }
                                    app.material_changed(cx);
                                }
                            }),
                        )
                    }),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn regular_cycles_are_valid_and_prerequisite_cycles_are_refused() {
        let mut a = Material::new(Kind::Knowledge, "A".into(), "a".into());
        let mut b = Material::new(Kind::Knowledge, "B".into(), "b".into());
        let mut c = Material::new(Kind::Knowledge, "C".into(), "c".into());
        a.links.push(b.id);
        b.links.push(c.id);
        c.links.push(a.id);
        a.relations.insert(b.id, Relation::DependsOn);
        b.relations.insert(c.id, Relation::DependsOn);
        let mut items = vec![a, b];
        assert!(!c.circular(&items));
        let first = items[0].id;
        c.relations.insert(first, Relation::DependsOn);
        assert!(c.circular(&items));
        items[1].author = Some(Uuid::new_v4());
        assert!(!c.circular(&items));
        c.unlink(first);
        assert!(c.dependencies().next().is_none() && c.relations.is_empty());
    }
}
