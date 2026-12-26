//! Private work progress is separate from the reliability of any claim.
use super::*;
use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, Eq, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(in crate::ui::library) enum Progress {
    #[default]
    Ready,
    Active,
    Done,
}

impl Progress {
    pub(in crate::ui::library) fn label(self) -> &'static str {
        tr(match self {
            Self::Ready => "To do",
            Self::Active => "In progress",
            Self::Done => "Completed",
        })
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
pub(super) enum Group {
    #[default]
    Status,
    Collection,
    Editorial,
    Quests,
    Investigations,
}

impl Group {
    pub(super) fn label(self) -> &'static str {
        tr(match self {
            Self::Status => "Group by status",
            Self::Collection => "Group by collection",
            Self::Editorial => "Editorial",
            Self::Quests => "Quests",
            Self::Investigations => "Investigations",
        })
    }

    pub(super) fn tracks(self) -> bool {
        matches!(self, Self::Quests | Self::Investigations)
    }

    pub(in crate::ui::library) fn task(self, lane: usize) -> Option<Material> {
        if !self.tracks() {
            return None;
        }
        let mut draft = Material::new(Kind::Knowledge, String::new(), String::new());
        if self == Self::Quests {
            draft.category = "Quest".into();
        }
        draft.progress = Some(match lane {
            1 => Progress::Active,
            3 => Progress::Done,
            _ => Progress::Ready,
        });
        Some(draft)
    }
}

impl Material {
    pub(in crate::ui::library) fn tracked(&self) -> Option<Progress> {
        (self.author.is_none() && self.kind == Kind::Knowledge)
            .then(|| {
                self.progress
                    .or_else(|| (self.category == "Quest").then_some(Progress::Ready))
            })
            .flatten()
    }

    fn complete(&self) -> bool {
        self.tracked().map_or(
            self.kind == Kind::Knowledge && self.status == Status::Confirmed,
            |progress| progress == Progress::Done,
        )
    }
}

pub(super) struct Tasks<'a> {
    entries: BTreeMap<Uuid, &'a Material>,
    unlocks: BTreeMap<Uuid, usize>,
}
impl<'a> Tasks<'a> {
    pub(super) fn new(items: &'a [Material]) -> Self {
        let mut entries = BTreeMap::new();
        let mut unlocks = BTreeMap::new();
        for m in items.iter().filter(|m| m.author.is_none()) {
            entries.insert(m.id, m);
            for id in m.dependencies() {
                *unlocks.entry(id).or_default() += 1;
            }
        }
        Self { entries, unlocks }
    }

    pub(super) fn lane(&self, group: Group, item: &Material) -> Option<usize> {
        match group {
            Group::Status => Some(item.status.lane()),
            Group::Editorial => editorial::lane(item),
            Group::Collection => Some(collection_index(item)),
            Group::Quests | Group::Investigations => {
                let progress = item.tracked()?;
                if (group == Group::Quests) != (item.category == "Quest") {
                    return None;
                }
                if progress == Progress::Done {
                    return Some(3);
                }
                if item
                    .dependencies()
                    .any(|id| self.entries.get(&id).is_none_or(|m| !m.complete()))
                {
                    return Some(2);
                }
                Some(usize::from(progress == Progress::Active))
            }
        }
    }
}

impl Editor {
    pub(in crate::ui::library) fn task_controls(&self, cx: &Context<Desktop>) -> Div {
        let active = self.item.tracked();
        let mut controls = row();
        if self.item.category != "Quest" {
            controls = controls.child(
                choice(
                    "track-investigation",
                    tr("Track investigation"),
                    active.is_some(),
                )
                .on_click(cx.listener(|app, _, _, cx| {
                    if let Some(edit) = &mut app.materials.edit {
                        edit.item.progress =
                            edit.item.progress.is_none().then_some(Progress::Ready);
                        app.material_changed(cx);
                    }
                })),
            );
        }
        if let Some(current) = active {
            controls = controls.children(
                [Progress::Ready, Progress::Active, Progress::Done]
                    .into_iter()
                    .enumerate()
                    .map(|(i, progress)| {
                        choice(("task-progress", i), progress.label(), progress == current)
                            .on_click(cx.listener(move |app, _, _, cx| {
                                if let Some(edit) = &mut app.materials.edit {
                                    edit.item.progress = Some(progress);
                                    app.material_changed(cx);
                                }
                            }))
                    }),
            );
        }
        controls
    }
}

impl Desktop {
    pub(super) fn task_actions(
        &self,
        item: &Material,
        index: usize,
        blocked: bool,
        tasks: &Tasks<'_>,
        cx: &Context<Self>,
    ) -> Div {
        let key = item.key();
        let progress = item.tracked().unwrap_or_default();
        let next = match progress {
            Progress::Ready => Progress::Active,
            Progress::Active => Progress::Done,
            Progress::Done => Progress::Ready,
        };
        let mut controls = row();
        if !blocked {
            controls = controls.child(
                button(("board-progress", index), format!("→ {}", next.label())).on_click(
                    cx.listener(move |app, _, _, cx| {
                        if app.materials.edit.is_some()
                            || app.materials.share.is_some()
                            || app.materials.book.drafts[1].is_some()
                        {
                            app.error = Some(
                                tr("Finish the current notebook or knowledge draft first.").into(),
                            );
                            cx.notify();
                        } else if let Some(mut draft) = app
                            .materials
                            .find(key)
                            .filter(|item| item.tracked() == Some(progress))
                            .cloned()
                        {
                            draft.progress = Some(next);
                            app.edit_material(draft, cx);
                            app.knowledge_journal();
                            app.material_changed(cx);
                        }
                    }),
                ),
            );
        }
        let total = item.dependencies().count();
        let pending = item
            .dependencies()
            .map(|id| tasks.entries.get(&id).copied())
            .filter(|m| m.is_none_or(|v| !v.complete()));
        let missing = pending.clone().count();
        if total > 0 {
            controls = controls.child(
                button(
                    ("view-dependencies", index),
                    format!("{} · {}/{total}", tr("Prerequisites"), total - missing),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.knowledge_graph_focus(key.1);
                    app.materials.explore.prerequisites();
                    cx.notify();
                })),
            );
        }
        if let Some(count) = tasks.unlocks.get(&item.id) {
            controls = controls.child(
                button(
                    ("work-unlocks", index),
                    format!("{} · {count}", tr("Required by")),
                )
                .on_click(cx.listener(move |app, _, _, cx| {
                    app.knowledge_graph_focus(key.1);
                    app.materials.explore.dependents();
                    cx.notify();
                })),
            );
        }
        let mut details = stack().gap_1().child(controls);
        if blocked {
            for (i, source) in pending.take(3).enumerate() {
                if let Some(source) = source {
                    let other = source.key();
                    details = details.child(
                        button(("blocked-by", index * 3 + i), format!("↳ {}", source.title))
                            .truncate()
                            .aria_label(format!("{} · {}", tr("Depends on"), source.title))
                            .on_click(
                                cx.listener(move |app, _, _, cx| app.knowledge_read(other, cx)),
                            ),
                    );
                } else {
                    details = details.child(label(tr("Source unavailable")));
                }
            }
            if missing > 3 {
                details = details.child(label(format!("+ {}", missing - 3)));
            }
        }
        details
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blockers_depend_on_private_progress_or_confirmed_claims() {
        let mut quest = Group::Quests.task(1).expect("quest draft");
        let mut case = Group::Investigations.task(0).expect("case draft");
        let mut clue = Material::new(Kind::Knowledge, "Clue".into(), "Lighthouse".into());
        quest.links = vec![case.id, clue.id];
        quest.relations.insert(case.id, Relation::DependsOn);
        quest.relations.insert(clue.id, Relation::DependsOn);
        let lane = |q: &Material, c: &Material, v: &Material| {
            Tasks::new(&[c.clone(), v.clone()]).lane(Group::Quests, q)
        };
        assert_eq!(lane(&quest, &case, &clue), Some(2));
        let mut remote = quest.clone();
        remote.author = Some(Uuid::new_v4());
        let entries = [quest.clone(), case.clone(), clue.clone(), remote];
        let tasks = Tasks::new(&entries);
        assert_eq!(tasks.unlocks.get(&clue.id), Some(&1));
        assert_eq!(tasks.unlocks.get(&case.id), Some(&1));
        assert!(!tasks.unlocks.contains_key(&quest.id));
        case.status = Status::Confirmed;
        clue.status = Status::Confirmed;
        assert_eq!(lane(&quest, &case, &clue), Some(2));
        case.progress = Some(Progress::Done);
        assert_eq!(lane(&quest, &case, &clue), Some(1));
        clue.author = Some(Uuid::new_v4());
        assert_eq!(lane(&quest, &case, &clue), Some(2));
        assert_eq!(lane(&case, &case, &clue), None);
        assert!(quest.status == Status::Unverified);
        quest.author = Some(Uuid::new_v4());
        assert_eq!(lane(&quest, &case, &clue), None);
    }
}
