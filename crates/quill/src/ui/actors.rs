use super::*;
use quill_core::actors::state;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ActorSection {
    Current,
    Group(String),
    Ungrouped,
}

// Filtering is a presentation rule. The underlying group stays intact so
// dismissing an actor immediately returns them to their catalogue section.
fn catalogue(cast: &quill_core::actors::State) -> Vec<(ActorSection, Vec<&String>)> {
    let current: BTreeSet<_> = cast.current.iter().collect();
    let grouped: BTreeSet<_> = cast.groups.values().flatten().collect();
    let mut sections = cast
        .groups
        .iter()
        .map(|(group, actors)| {
            (
                ActorSection::Group(group.clone()),
                actors.iter().filter(|a| !current.contains(a)).collect(),
            )
        })
        .collect::<Vec<_>>();
    let others = cast
        .actors
        .iter()
        .filter(|a| !current.contains(a) && !grouped.contains(a))
        .collect();
    sections.push((ActorSection::Ungrouped, others));
    sections
}

impl Desktop {
    fn new_actor_group(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = field("", cx);
        window.focus(&name.focus_handle(cx), cx);
        self.error = None;
        self.dialog = Some(Dialog::NewActorGroup { name });
        cx.notify();
    }

    pub(super) fn submit_actor_group(&mut self, cx: &mut Context<Self>) {
        if let Some(Dialog::NewActorGroup { name }) = &self.dialog {
            let name = name.read(cx).as_str().to_owned();
            self.actor_action("group", "", &name, cx);
        }
    }

    pub(super) fn load_cast(&mut self, previous: Option<Uuid>, cx: &mut Context<Self>) {
        self.cast = self.library().and_then(|library| {
            self.result(
                state(&library.folder, self.session, previous, "", "", ""),
                cx,
            )
        });
    }

    pub(super) fn actor_action(
        &mut self,
        action: &str,
        name: &str,
        group: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(library) = self.library() else {
            return;
        };
        if let Some(cast) = self.result(
            state(&library.folder, self.session, None, action, name, group),
            cx,
        ) {
            self.cast = Some(cast);
            self.error = None;
            self.menu = None;
            if action == "add" {
                self.actor.update(cx, |field, cx| field.emplace("", cx));
            }
            if action == "group" {
                self.dialog = None;
            }
        }
    }

    fn actor_heading(
        &self,
        section: ActorSection,
        count: usize,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let expanded = !self.collapsed_actor_sections.contains(&section);
        let (id, title) = match &section {
            ActorSection::Current => ("actor-current".into(), tr("Current Actors")),
            ActorSection::Group(group) => (format!("actor-group-heading-{group}"), group.as_str()),
            ActorSection::Ungrouped => ("actor-ungrouped".into(), tr("Ungrouped")),
        };
        div()
            .id(SharedString::from(id))
            .role(Role::Button)
            .aria_expanded(expanded)
            .aria_label(crate::i18n::tr_format!(
                "{title}, {count} actors",
                [title, count]
            ))
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .rounded_sm()
            .hover(|style| style.bg(color(BORDER)))
            .focus_visible(|style| style.bg(color(BORDER)))
            .when(section != ActorSection::Current, |row| row.mt_2())
            .child(glyph(
                if expanded {
                    "chevron-down.svg"
                } else {
                    "chevron-right.svg"
                },
                12.,
                ACCENT,
            ))
            .child(if section == ActorSection::Current {
                self.section_title(tr("Current Actors"))
            } else {
                div()
                    .min_w_0()
                    .whitespace_normal()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(title.to_owned())
            })
            .child(label(count.to_string()))
            .on_click(cx.listener(move |view, _, _, cx| {
                if !view.collapsed_actor_sections.remove(&section) {
                    view.collapsed_actor_sections.insert(section.clone());
                }
                view.menu = None;
                cx.notify();
            }))
    }

    pub(super) fn actors_page(&self, cx: &Context<Self>) -> Div {
        let Some(cast) = &self.cast else {
            return label(tr("Select a campaign to manage actors."));
        };
        let mut panel = div().flex_none().flex().flex_col().gap_1().child(
            div()
                .flex()
                .items_center()
                .gap_1()
                .child(
                    self.actor_heading(ActorSection::Current, cast.current.len(), cx)
                        .min_w_0()
                        .flex_1(),
                )
                .child(
                    collapse_button(
                        "collapse-current",
                        self.collapsed_actor_sections
                            .contains(&ActorSection::Current),
                    )
                    .on_click(cx.listener(|v, _, _, cx| {
                        if !v.collapsed_actor_sections.remove(&ActorSection::Current) {
                            v.collapsed_actor_sections.insert(ActorSection::Current);
                        }
                        cx.notify();
                    })),
                ),
        );
        if !self
            .collapsed_actor_sections
            .contains(&ActorSection::Current)
        {
            panel = panel
                .when(self.session.is_none(), |row| {
                    row.child(label(tr("Select a session to manage its current actors.")))
                })
                .when(self.session.is_some() && cast.current.is_empty(), |row| {
                    row.child(label(tr("Add an actor or import one from the catalogue.")))
                })
                .children(cast.current.iter().map(|actor| {
                    let name = actor.clone();
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal()
                                .child(name.clone()),
                        )
                        .child(
                            tool_button(
                                SharedString::from(format!("dismiss-{name}")),
                                "remove.svg",
                                tr("Remove from session"),
                            )
                            .on_click(cx.listener(
                                move |v, _, _, cx| v.actor_action("dismiss", &name, "", cx),
                            )),
                        )
                }));
        }
        let groups = catalogue(cast);
        let collapsed = groups
            .iter()
            .all(|(section, _)| self.collapsed_actor_sections.contains(section));
        panel = panel
            .child(div().h(px(1.)).bg(color(BORDER)).my_2())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .mb_1()
                    .child(self.section_title(tr("All Actors")).flex_1().min_w_0())
                    .child(
                        collapse_button("collapse-catalogue", collapsed).on_click(cx.listener(
                            move |v, _, _, cx| {
                                v.collapsed_actor_sections
                                    .retain(|s| *s == ActorSection::Current);
                                if !collapsed && let Some(cast) = &v.cast {
                                    v.collapsed_actor_sections.extend(
                                        cast.groups.keys().cloned().map(ActorSection::Group),
                                    );
                                    v.collapsed_actor_sections.insert(ActorSection::Ungrouped);
                                }
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(input(
                        "actor-name",
                        &self.actor,
                        tr("Actor name"),
                    )))
                    .child(
                        tool_button("add-actor", "add.svg", tr("Add actor")).on_click(cx.listener(
                            |v, _, _, cx| {
                                let name = v.actor.read(cx).as_str().to_owned();
                                v.actor_action("add", &name, "", cx);
                            },
                        )),
                    )
                    .child(
                        tool_button("add-group", "folder-add.svg", tr("New actor group")).on_click(
                            cx.listener(|v, _, window, cx| v.new_actor_group(window, cx)),
                        ),
                    ),
            );
        for (section, members) in groups {
            let collapsed = self.collapsed_actor_sections.contains(&section);
            panel = panel.child(self.actor_heading(section, members.len(), cx));
            if collapsed {
                continue;
            }
            for name in members {
                let actor = name.clone();
                let removed = name.clone();
                panel = panel.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .whitespace_normal()
                                .child(name.clone()),
                        )
                        .when(self.session.is_some(), |row| {
                            row.child(
                                tool_button(
                                    SharedString::from(format!("import-actor-{name}")),
                                    "import.svg",
                                    tr("Import into current actors"),
                                )
                                .on_click(cx.listener(
                                    move |v, _, _, cx| v.actor_action("import", &actor, "", cx),
                                )),
                            )
                        })
                        .child(self.picker(
                            Menu::ActorGroup(name.clone()),
                            picker_button(
                                SharedString::from(format!("actor-group-{name}")),
                                tr("Group"),
                            ),
                            cx,
                        ))
                        .child(
                            tool_button(
                                SharedString::from(format!("actor-remove-{name}")),
                                "remove.svg",
                                tr("Remove from campaign"),
                            )
                            .on_click(cx.listener(
                                move |v, _, _, cx| v.actor_action("remove", &removed, "", cx),
                            )),
                        ),
                );
            }
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_cast_filters_both_kinds_of_section_without_losing_membership() {
        let mut cast = quill_core::actors::State {
            actors: vec!["A".into(), "B".into(), "C".into(), "D".into()],
            groups: BTreeMap::from([("North".into(), vec!["A".into(), "B".into()])]),
            current: vec!["A".into(), "C".into()],
            stages: BTreeMap::new(),
        };
        let names = |state: &quill_core::actors::State| {
            catalogue(state)
                .into_iter()
                .map(|(_, names)| names.into_iter().cloned().collect::<Vec<_>>())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(&cast), [vec!["B"], vec!["D"]]);
        cast.current = cast.actors.clone();
        assert!(names(&cast).iter().all(Vec::is_empty));
        cast.current.clear();
        assert_eq!(names(&cast), [vec!["A", "B"], vec!["C", "D"]]);
    }
}
