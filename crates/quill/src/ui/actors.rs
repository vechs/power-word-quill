use super::*;
use quill_core::actors::state;

const GM: &str = "GM";

/// Whisper can finish an earlier phrase after the GM has switched roles.
/// Keep changes on the capture clock, including pauses, until the worker drains.
pub(super) struct GmActor {
    anchor: Instant,
    changes: Vec<(f64, Option<String>)>,
}

impl GmActor {
    pub(super) fn new(anchor: Instant) -> Self {
        Self {
            anchor,
            changes: Vec::new(),
        }
    }

    pub(super) fn current(&self) -> Option<&str> {
        self.changes.last()?.1.as_deref()
    }

    pub(super) fn at(&self, seconds: f64) -> Option<&str> {
        self.changes
            .iter()
            .rev()
            .find(|(start, _)| *start <= seconds)?
            .1
            .as_deref()
    }

    fn set(&mut self, actor: Option<String>, now: Instant) {
        if actor.as_deref() != self.current() {
            self.changes.push((
                now.saturating_duration_since(self.anchor).as_secs_f64(),
                actor,
            ));
        }
    }
}

fn available(cast: Option<&quill_core::actors::State>, session: Uuid, name: &str) -> bool {
    name == GM
        || cast
            .and_then(|cast| cast.stages.get(&session))
            .is_some_and(|stage| stage.iter().any(|actor| actor == name))
}

fn gm_options(cast: Option<&quill_core::actors::State>, session: Uuid) -> Vec<String> {
    let mut actors = cast
        .and_then(|cast| cast.stages.get(&session))
        .cloned()
        .unwrap_or_default();
    actors.retain(|name| !name.eq_ignore_ascii_case(GM));
    actors.sort_by_cached_key(|name| name.to_lowercase());
    actors.insert(0, GM.into());
    actors
}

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
    pub(super) fn gm_options(&self, session: Uuid) -> Vec<String> {
        gm_options(self.cast.as_ref(), session)
    }

    pub(super) fn set_gm_actor(&mut self, session: Uuid, actor: Option<String>) {
        if let Some(live) = &mut self.live
            && live.id == session
            && !live.stopping
            && let Some(gm) = &mut live.gm_actor
            && actor
                .as_deref()
                .is_none_or(|name| available(self.cast.as_ref(), session, name))
        {
            gm.set(actor, Instant::now());
            if live.mode == store::TranscriptionMode::Deferred
                && let Ok(mut roles) = live.roles.lock()
            {
                roles.clone_from(&gm.changes);
            }
        }
    }

    fn cast_changed(&mut self) {
        self.refresh_foundry_cast();
        self.timeline.invalidate_lists();
        if let Some(live) = &mut self.live
            && let Some(gm) = &mut live.gm_actor
            && let Some(actor) = gm.current()
            && !available(self.cast.as_ref(), live.id, actor)
        {
            gm.set(None, Instant::now());
            if live.mode == store::TranscriptionMode::Deferred
                && let Ok(mut roles) = live.roles.lock()
            {
                roles.clone_from(&gm.changes);
            }
        }
    }

    pub(super) fn gm_actor_picker(&self, cx: &Context<Self>) -> Option<Div> {
        let live = self.live.as_ref().filter(|live| !live.stopping)?;
        let session = live.id;
        let selected = live.gm_actor.as_ref()?.current();
        let title = tr("GM Actor");
        let caption = selected.map_or_else(|| title.to_owned(), |name| format!("{title} · {name}"));
        let trigger = picker_button("gm-actor", caption.clone())
            .aria_label(caption)
            .min_w_0()
            .when(selected.is_some(), |button| {
                button.text_color(color(ACCENT))
            });
        Some(
            div()
                .flex()
                .items_center()
                .min_w_0()
                .max_w(px(235.))
                .rounded_md()
                .bg(color(PANEL))
                .child(self.picker(Menu::GmActor(session), trigger, cx))
                .when(selected.is_some(), |row| {
                    row.child(
                        tool_button("clear-gm-actor", "close.svg", tr("Clear GM actor"))
                            .mr_1()
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.set_gm_actor(session, None);
                                window.focus(&view.focus, cx);
                                cx.notify();
                            })),
                    )
                }),
        )
    }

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
        self.cast_changed();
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
            self.cast_changed();
            self.error = None;
            self.menu = None;
            if action == "remove" {
                self.update_foundry_cast(name, None);
            }
            if action == "add" {
                self.actor.update(cx, |field, cx| field.emplace("", cx));
            }
            if action == "group" {
                self.dialog = None;
            }
        }
    }

    fn edit_actor(&mut self, original: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(campaign) = self.active else { return };
        let name = field(original, cx);
        window.focus(&name.focus_handle(cx), cx);
        self.error = None;
        self.menu = None;
        self.dialog = Some(Dialog::RenameActor {
            campaign,
            original: original.to_owned(),
            name,
        });
        cx.notify();
    }

    pub(super) fn submit_actor_name(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::RenameActor {
            campaign,
            original,
            name,
        }) = &self.dialog
        else {
            return;
        };
        if self.active != Some(*campaign) {
            self.dialog = None;
            cx.notify();
            return;
        }
        let replacement = name.read(cx).as_str().trim().to_owned();
        let changes = (original != &replacement).then(|| (original.clone(), replacement.clone()));
        let result = campaigns::rename_actor(
            &self.settings.root,
            *campaign,
            self.session,
            original,
            &replacement,
        );
        let rename_gm = original != GM
            && self
                .live
                .as_ref()
                .and_then(|live| live.gm_actor.as_ref())
                .and_then(GmActor::current)
                == Some(original.as_str());
        let Some((campaign, cast)) = self.result(result, cx) else {
            return;
        };
        if let Some(current) = self.campaigns.iter_mut().find(|c| c.id == campaign.id) {
            *current = campaign.clone();
        }
        self.update_vision_configuration();
        self.cast = Some(cast);
        if rename_gm && let Some(live) = &self.live {
            self.set_gm_actor(live.id, Some(replacement));
        }
        self.cast_changed();
        self.error = None;
        self.dialog = None;
        if let Some(pair) = changes {
            self.update_foundry_cast(&pair.0, Some(&pair.1));
            self.offer_rename(&campaign, rename::Label::Actor, vec![pair], cx);
        }
    }

    pub(super) fn search_actor(
        &mut self,
        actor: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let expression = quill_core::search::with_actor(
            &self
                .highlight_view
                .categories
                .resolve(self.search.read(cx).as_str()),
            actor,
        );
        if self.knowledge_tool(Page::Actors) {
            self.remember_source(cx);
            self.go_to(Workspace::Sessions, cx);
            self.page = Page::Transcript;
        }
        self.set_search(&expression, cx);
        self.follow_live = false;
        window.focus(&self.search.focus_handle(cx), cx);
        cx.notify();
    }

    fn actor_row(&self, name: &str, current: bool, cx: &Context<Self>) -> Div {
        let actor = SharedString::from(name.to_owned());
        let label = actor.clone();
        let search = actor.clone();
        let edit = actor.clone();
        let id = |action: &str| SharedString::from(format!("actor-{action}-{name}"));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_1()
            .child(
                div()
                    .id(id("label"))
                    .flex_1()
                    .min_w_0()
                    .whitespace_normal()
                    .child(actor.clone())
                    .on_click(cx.listener(move |v, event: &ClickEvent, window, cx| {
                        if event.click_count() == 2 {
                            v.edit_actor(&label, window, cx);
                        }
                    })),
            )
            .when(!current, |row| {
                row.child(self.picker(
                    Menu::ActorGroup(name.to_owned()),
                    tool_button(id("group"), "group-add.svg", tr("Change actor group")),
                    cx,
                ))
            })
            .child(
                tool_button(
                    id("search"),
                    "search.svg",
                    tr("Search transcripts for this actor"),
                )
                .on_click(cx.listener(move |v, _, window, cx| v.search_actor(&search, window, cx))),
            )
            .child(
                tool_button(id("edit"), "edit.svg", tr("Rename actor"))
                    .on_click(cx.listener(move |v, _, window, cx| v.edit_actor(&edit, window, cx))),
            )
            .when(!current && self.session.is_some(), |row| {
                let import = actor.clone();
                row.child(
                    tool_button(id("import"), "import.svg", tr("Import into current actors"))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.actor_action("import", &import, "", cx)
                        })),
                )
            })
            .child(
                tool_button(
                    id("remove"),
                    "remove.svg",
                    if current {
                        tr("Remove from session")
                    } else {
                        tr("Remove from campaign")
                    },
                )
                .on_click(cx.listener(move |v, _, _, cx| {
                    v.actor_action(if current { "dismiss" } else { "remove" }, &actor, "", cx)
                })),
            )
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
        let mut panel = div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .child(self.world_links("Cast", cx))
            .child(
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
                .children(
                    cast.current
                        .iter()
                        .map(|actor| self.actor_row(actor, true, cx)),
                );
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
            panel = panel.children(
                members
                    .into_iter()
                    .map(|actor| self.actor_row(actor, false, cx)),
            );
        }
        panel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gm_choices_use_live_cast_even_while_reading_another_session() {
        let live = Uuid::new_v4();
        let old = Uuid::new_v4();
        let cast = quill_core::actors::State {
            actors: vec!["Mara".into(), "Briar".into(), "ash".into(), "GM".into()],
            current: vec!["Mara".into()],
            groups: BTreeMap::new(),
            stages: BTreeMap::from([
                (old, vec!["Mara".into()]),
                (live, vec!["Briar".into(), "GM".into(), "ash".into()]),
            ]),
        };
        assert_eq!(gm_options(Some(&cast), live), ["GM", "ash", "Briar"]);
        assert!(!available(Some(&cast), live, "Mara"));
        assert!(available(Some(&cast), live, "ash"));
        assert_eq!(gm_options(None, live), ["GM"]);
        assert!(available(None, live, "GM"));
    }

    #[test]
    fn delayed_gm_phrases_keep_the_actor_at_voice_onset() {
        let start = Instant::now();
        let mut gm = GmActor::new(start);
        gm.set(Some("Finch".into()), start + Duration::from_secs(1));
        gm.set(Some("GM".into()), start + Duration::from_secs(5));
        gm.set(None, start + Duration::from_secs(12));
        assert_eq!(gm.current(), None);
        assert_eq!(gm.at(0.5), None);
        assert_eq!(gm.at(1.), Some("Finch"));
        assert_eq!(gm.at(4.9), Some("Finch"));
        assert_eq!(gm.at(5.), Some("GM"));
        assert_eq!(gm.at(12.), None);
    }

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
