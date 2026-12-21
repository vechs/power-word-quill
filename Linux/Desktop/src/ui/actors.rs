use super::*;
use call_notes_backend::actors::state;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum ActorSection {
    Current,
    Group(String),
    Ungrouped,
}

impl Desktop {
    pub(super) fn load_cast(&mut self, previous: Option<Uuid>, cx: &mut Context<Self>) {
        self.cast = self.library().and_then(|library| {
            self.result(
                state(&library.folder, self.session, previous, "", "", ""),
                cx,
            )
        });
    }

    fn actor_action(&mut self, action: &str, name: &str, group: &str, cx: &mut Context<Self>) {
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
                self.actor_group
                    .update(cx, |field, cx| field.emplace("", cx));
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
            ActorSection::Current => ("actor-current".into(), "Current Actors"),
            ActorSection::Group(group) => (format!("actor-group-heading-{group}"), group.as_str()),
            ActorSection::Ungrouped => ("actor-ungrouped".into(), "Ungrouped"),
        };
        div()
            .id(SharedString::from(id))
            .role(Role::Button)
            .aria_expanded(expanded)
            .aria_label(format!("{title}, {count} actors"))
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
            .when(section == ActorSection::Current, |row| row.text_xl())
            .when(section != ActorSection::Current, |row| {
                row.mt_3().text_color(color(GREEN))
            })
            .child(
                div()
                    .w_4()
                    .text_color(color(GREEN))
                    .child(if expanded { "⌄" } else { "›" }),
            )
            .child(div().min_w_0().whitespace_normal().child(title.to_owned()))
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
            return label("Select a campaign to manage actors.");
        };
        let mut panel = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .child(self.actor_heading(ActorSection::Current, cast.current.len(), cx));
        if !self
            .collapsed_actor_sections
            .contains(&ActorSection::Current)
        {
            panel = panel
                .when(self.session.is_none(), |row| {
                    row.child(label("Select a session to manage its current actors."))
                })
                .when(self.session.is_some() && cast.current.is_empty(), |row| {
                    row.child(label("Add an actor or import one from the catalogue."))
                })
                .children(cast.current.iter().enumerate().map(|(index, actor)| {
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
                            button(
                                SharedString::from(format!("dismiss-{index}")),
                                "Remove from session",
                            )
                            .on_click(cx.listener(
                                move |v, _, _, cx| v.actor_action("dismiss", &name, "", cx),
                            )),
                        )
                }));
        }
        panel = panel
            .child(div().h(px(1.)).bg(color(BORDER)).my_2())
            .child(div().text_xl().child("All Actors"))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(input("actor-name", &self.actor, "Actor name"))
                    .child(button("add-actor", "Add actor").on_click(cx.listener(
                        |v, _, _, cx| {
                            let name = v.actor.read(cx).as_str().to_owned();
                            v.actor_action("add", &name, "", cx);
                        },
                    ))),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(input("group-name", &self.actor_group, "Group name"))
                    .child(button("add-group", "Create group").on_click(cx.listener(
                        |v, _, _, cx| {
                            let group = v.actor_group.read(cx).as_str().to_owned();
                            v.actor_action("group", "", &group, cx);
                        },
                    ))),
            );
        let grouped: BTreeSet<_> = cast.groups.values().flatten().collect();
        let others: Vec<_> = cast
            .actors
            .iter()
            .filter(|name| !grouped.contains(name))
            .cloned()
            .collect();
        let mut index = 0;
        for (section, members) in cast
            .groups
            .iter()
            .map(|(g, n)| (ActorSection::Group(g.clone()), n))
            .chain(std::iter::once((ActorSection::Ungrouped, &others)))
        {
            let collapsed = self.collapsed_actor_sections.contains(&section);
            panel = panel.child(self.actor_heading(section, members.len(), cx));
            if collapsed {
                // Keep the remaining menus attached to the same actors.
                index += members.len();
                continue;
            }
            for name in members {
                index += 1;
                let actor = name.clone();
                let removed = name.clone();
                let menu = Menu::ActorGroup(index);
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
                        .when(
                            self.session.is_some() && !cast.current.contains(name),
                            |row| {
                                row.child(
                                    button(
                                        SharedString::from(format!("import-actor-{index}")),
                                        "Import",
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| v.actor_action("import", &actor, "", cx),
                                    )),
                                )
                            },
                        )
                        .when(cast.current.contains(name), |row| {
                            row.child(label("Current"))
                        })
                        .child(
                            button(
                                SharedString::from(format!("actor-group-{index}")),
                                "Group  ⌄",
                            )
                            .on_click(cx.listener(move |v, _, _, cx| v.toggle_menu(menu, cx))),
                        )
                        .child(
                            button(
                                SharedString::from(format!("actor-remove-{index}")),
                                "Remove actor",
                            )
                            .text_color(color(DANGER))
                            .on_click(cx.listener(
                                move |v, _, _, cx| v.actor_action("remove", &removed, "", cx),
                            )),
                        ),
                );
                if self.menu == Some(menu) {
                    panel = panel.child(
                        card().children(
                            std::iter::once(String::new())
                                .chain(cast.groups.keys().cloned())
                                .enumerate()
                                .map(|(i, title)| {
                                    let actor = name.clone();
                                    menu_item(
                                        SharedString::from(format!("actor-move-{i}")),
                                        if title.is_empty() {
                                            "Ungrouped".to_string()
                                        } else {
                                            title.clone()
                                        },
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, _, cx| {
                                            v.actor_action("assign", &actor, &title, cx)
                                        },
                                    ))
                                }),
                        ),
                    );
                }
            }
        }
        panel
    }
}
