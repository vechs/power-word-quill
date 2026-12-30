//! Focus on one or two private subjects by identity, not spelling. A shared
//! appearance requires actual links, never a matching title or a common source.
use super::*;
use serde::{Deserialize, Serialize};
use view::{row, stack};

#[derive(Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Subjects {
    first: Option<Uuid>,
    second: Option<Uuid>,
    both: bool,
}

impl Subjects {
    pub(super) fn valid(self) -> bool {
        self.first.is_none_or(|id| !id.is_nil())
            && self
                .second
                .is_none_or(|id| !id.is_nil() && self.first.is_some_and(|other| other != id))
    }

    pub(super) fn active(self) -> bool {
        self.first.is_some()
    }
    fn contains(self, id: Uuid) -> bool {
        self.first == Some(id) || self.second == Some(id)
    }
    fn plus(self, id: Uuid) -> Self {
        if self.contains(id) {
            self
        } else if self.active() && self.second.is_none() {
            Self {
                second: Some(id),
                ..self
            }
        } else {
            Self {
                first: Some(id),
                ..Self::default()
            }
        }
    }
    fn remove(self, id: Uuid) -> Self {
        Self {
            first: if self.first == Some(id) {
                self.second
            } else {
                self.first
            },
            ..Self::default()
        }
    }

    fn references<'a>(
        self,
        links: &Links<'a>,
        item: &Material,
    ) -> Option<[Option<&'a Material>; 2]> {
        if item.author.is_some() || !links.nodes.contains_key(&item.id) {
            return None;
        }
        let mut results = [None, None];
        for (i, id) in [self.first, self.second].into_iter().enumerate() {
            let Some(id) = id else {
                continue;
            };
            let subject = *links.nodes.get(&id)?;
            if item.id == id || item.links.contains(&id) || subject.links.contains(&item.id) {
                results[i] = Some(subject);
            }
        }
        Some(results)
    }

    pub(super) fn includes(self, links: &Links<'_>, item: &Material) -> bool {
        let Some(matches) = self.references(links, item) else {
            return false;
        };
        if self.both && self.second.is_some() {
            matches.iter().all(Option::is_some)
        } else {
            matches.iter().any(Option::is_some)
        }
    }

    pub(super) fn badges(self, links: &Links<'_>, item: &Material) -> Option<Div> {
        self.second?;
        Some(
            row().flex_none().gap_2().children(
                self.references(links, item)?
                    .into_iter()
                    .flatten()
                    .map(|m| {
                        label(m.title.clone())
                            .text_color(rgb(collection_color(m)))
                            .bg(color(PANEL))
                            .px_2()
                            .rounded_md()
                            .max_w(ui_px(195.))
                            .truncate()
                    }),
            ),
        )
    }
}

impl State {
    fn set_subjects(&mut self, subjects: Subjects) {
        self.subjects = subjects;
        self.subject_search = None;
        self.pages[3] = 0;
        self.pages[5] = 0;
        self.moment = None;
        self.calendar.reset();
    }
}

impl Desktop {
    pub(in crate::ui::library) fn focus_timeline_button(
        &self,
        item: &Material,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = item.id;
        let campaign = self.materials.campaign;
        tool_button(
            "focus-timeline",
            "clock.svg",
            tr("Focus timeline on this entry"),
        )
        .on_click(cx.listener(move |app, _, _, cx| {
            let m = &mut app.materials;
            if app.active == campaign && m.campaign == campaign && m.find((false, id)).is_some() {
                let state = &mut m.explore;
                state.tab = Tab::Timeline;
                state.tools = false;
                state.clear_search(cx);
                state.calendar = calendar::Calendar::default();
                state.period_editor = None;
                state.set_subjects(Subjects::default().plus(id));
                cx.notify();
            }
        }))
    }

    fn toggle_subject_picker(&mut self, cx: &mut Context<Self>) {
        let state = &mut self.materials.explore;
        state.pages[5] = 0;
        if state.subject_search.take().is_none() {
            let query = field("", cx);
            let sub = cx.subscribe(&query, |app, _, _: &TextChanged, cx| {
                app.materials.explore.pages[5] = 0;
                cx.notify();
            });
            state.subject_search = Some((query, sub));
        }
        cx.notify();
    }

    pub(super) fn timeline_subjects(&self, links: &Links<'_>, cx: &Context<Self>) -> Div {
        let state = &self.materials.explore;
        let subjects = state.subjects;
        let mut filters = row().flex_none();
        for (i, id) in [subjects.first, subjects.second].into_iter().enumerate() {
            let Some(id) = id else {
                continue;
            };
            let mut chip = row().rounded_md().px_2().bg(color(PANEL));
            if let Some(entry) = links.nodes.get(&id) {
                chip = chip
                    .child(
                        glyph(collection_icon(entry), 16., TEXT)
                            .text_color(rgb(collection_color(entry))),
                    )
                    .child(
                        button(("subject", i), entry.title.clone())
                            .truncate()
                            .max_w(ui_px(210.))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                app.knowledge_read((false, id), cx)
                            })),
                    );
            } else {
                chip = chip.child(label(tr("Source unavailable")));
            }
            filters = filters.child(chip.child(
                tool_button(("subject-remove", i), "close.svg", tr("Remove filter")).on_click(
                    cx.listener(move |app, _, _, cx| {
                        let state = &mut app.materials.explore;
                        state.set_subjects(state.subjects.remove(id));
                        cx.notify();
                    }),
                ),
            ));
        }
        if subjects.second.is_some() {
            for (both, caption) in [(false, tr("Either subject")), (true, tr("Both subjects"))] {
                filters = filters.child(
                    choice(
                        ("timeline-combine", usize::from(both)),
                        caption,
                        subjects.both == both,
                    )
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let state = &mut app.materials.explore;
                        state.set_subjects(Subjects {
                            both,
                            ..state.subjects
                        });
                        cx.notify();
                    })),
                );
            }
        } else {
            filters = filters.child(
                choice(
                    "subject-picker",
                    if subjects.active() {
                        tr("Compare another entry")
                    } else {
                        tr("Filter by linked entry")
                    },
                    state.subject_search.is_some(),
                )
                .on_click(cx.listener(|app, _, _, cx| app.toggle_subject_picker(cx))),
            );
        }
        let mut group = stack().gap_2().flex_none().mb_2().child(filters);
        let Some((query, _)) = &state.subject_search else {
            return group;
        };
        let text = query.read(cx).as_str().trim().to_lowercase();
        let mut choices = links
            .nodes
            .values()
            .copied()
            .filter(|m| {
                !subjects.contains(m.id)
                    && m.names().any(|name| name.to_lowercase().contains(&text))
            })
            .collect::<Vec<_>>();
        choices.sort_by_cached_key(|m| m.title.to_lowercase());
        let page = Slice::new(&choices, state.pages[5], 8);
        group = group.child(
            row()
                .child(
                    input("subject-name", query, tr("Search titles and aliases"))
                        .flex_1()
                        .min_w(ui_px(145.)),
                )
                .child(page.pager(5, cx)),
        );
        if page.items.is_empty() {
            return group.child(label(tr("No matches")));
        }
        group.child(
            row().children(page.items.iter().enumerate().map(|(i, item)| {
                let id = item.id;
                let title = format!("{} · {}", item.title, collection_name(item));
                button(("subject-pick", i), title.clone())
                    .aria_label(title)
                    .truncate()
                    .max_w(ui_px(260.))
                    .on_click(cx.listener(move |app, _, _, cx| {
                        let m = &mut app.materials;
                        if m.find((false, id)).is_some() && m.explore.subjects == subjects {
                            m.explore.set_subjects(subjects.plus(id));
                            cx.notify();
                        }
                    }))
            })),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_timelines_meet_only_via_real_private_connections() {
        let mut entries = (0..6)
            .map(|_| Material::new(Kind::Knowledge, "Same".into(), "Text".into()))
            .collect::<Vec<_>>();
        let ids = entries.iter().map(|m| m.id).collect::<Vec<_>>();
        entries[0].links.push(ids[2]);
        entries[2].links.push(ids[1]);
        entries[3].links.push(ids[0]);
        entries[5].id = ids[2];
        entries[5].author = Some(Uuid::new_v4());
        let links = Links::new(&entries);
        let either = Subjects::default().plus(ids[0]).plus(ids[1]);
        let both = Subjects {
            both: true,
            ..either
        };
        assert!(either.includes(&links, &entries[0]));
        assert!(either.includes(&links, &entries[3]));
        assert!(!both.includes(&links, &entries[3]));
        assert!(both.includes(&links, &entries[2]));
        assert!(!either.includes(&links, &entries[4]));
        assert!(!either.includes(&links, &entries[5]));
        let missing = Links::new(&entries[1..]);
        assert!(!either.includes(&missing, &entries[2]));
        assert!(both.remove(ids[0]).includes(&missing, &entries[2]));
    }
}
