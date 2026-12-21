use super::*;

#[derive(Default)]
pub(super) struct Selection {
    anchor: Option<Uuid>,
    cursor: Option<Uuid>,
    ids: BTreeSet<Uuid>,
}

impl Selection {
    pub(super) fn active(&self) -> bool {
        self.anchor.is_some()
    }

    pub(super) fn contains(&self, id: Uuid) -> bool {
        self.ids.contains(&id)
    }

    fn begin(&mut self, id: Uuid) {
        if self.active() {
            return;
        }
        self.anchor = Some(id);
        self.cursor = Some(id);
        self.ids.insert(id);
    }

    fn click(&mut self, id: Uuid, toggle: bool, range: bool, visible: &[Uuid]) {
        if !self.active() {
            return;
        }
        if range {
            if let (Some(start), Some(end)) = (
                visible.iter().position(|v| Some(*v) == self.anchor),
                visible.iter().position(|v| *v == id),
            ) {
                if !toggle {
                    self.ids.clear();
                }
                self.ids.extend(&visible[start.min(end)..=start.max(end)]);
                self.cursor = Some(id);
                return;
            }
        }
        if !toggle {
            self.ids.clear();
        }
        if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
        self.anchor = Some(id);
        self.cursor = Some(id);
    }
}

impl Desktop {
    fn visible_ids(&self, cx: &Context<Self>) -> Vec<Uuid> {
        self.visible_groups(cx)
            .into_iter()
            .flatten()
            .filter(|line| line.foundry.is_none())
            .map(|line| line.id)
            .collect()
    }

    pub(super) fn start_selection(
        &mut self,
        held: Option<Uuid>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.page != Page::Transcript
            || self.dialog.is_some()
            || self.review_queue.is_some()
            || self.selection.active()
        {
            return;
        }
        let visible = self.visible_ids(cx);
        let id = match held {
            Some(id) if visible.contains(&id) => id,
            Some(_) => return,
            None => {
                self.menu = None;
                let Some(&first) = visible.first() else {
                    cx.notify();
                    return;
                };
                first
            }
        };
        self.follow_live = false;
        self.menu = None;
        self.highlight_menu = None;
        self.selection.begin(id);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    pub(super) fn passage_press(
        &mut self,
        id: Uuid,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left
            || event.click_count != 1
            || self.selection.active()
            || self.dialog.is_some()
            || self.review_queue.is_some()
        {
            return;
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(500))
                .await;
            let _ = this.update_in(cx, |v, window, cx| {
                if window.is_window_active() {
                    v.start_selection(Some(id), window, cx);
                }
            });
        });
        self.hold = Some((event.position, task));
    }

    pub(super) fn selection_press(
        &mut self,
        id: Uuid,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button != MouseButton::Left
            || !self.selection.active()
            || self.dialog.is_some()
            || self.review_queue.is_some()
        {
            return;
        }
        self.selection.click(
            id,
            event.modifiers.control,
            event.modifiers.shift,
            &self.visible_ids(cx),
        );
        self.menu = None;
        window.focus(&self.focus, cx);
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn extend_selection(&mut self, direction: isize, cx: &mut Context<Self>) {
        let ids = self.visible_ids(cx);
        let Some(index) = ids.iter().position(|id| Some(*id) == self.selection.cursor) else {
            return;
        };
        if let Some(target) = index.checked_add_signed(direction).and_then(|i| ids.get(i)) {
            self.selection.click(*target, false, true, &ids);
            self.jump_target = Some(*target);
            cx.notify();
        }
    }

    fn apply_selection(
        &mut self,
        action: Option<Menu>,
        value: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let (Some(transcript), Some(library)) = (&self.transcript, self.library()) else {
            return;
        };
        let mut by_session: BTreeMap<Uuid, Vec<&Line>> = BTreeMap::new();
        for line in transcript.display_rows(self.session) {
            if !self.selection.contains(line.id) || transcript.binned.contains(&line.id) {
                continue;
            }
            match action {
                Some(Menu::BatchSpeaker) if value.as_ref() == Some(&line.speaker) => continue,
                Some(Menu::BatchActor) if value == line.actor => continue,
                _ => by_session.entry(line.session).or_default().push(line),
            }
        }
        let result = by_session
            .into_iter()
            .try_for_each(|(session, lines)| match action {
                Some(Menu::BatchSpeaker) => {
                    library.correct_many(session, &lines, json!({"speaker":value}))
                }
                Some(Menu::BatchActor) => {
                    library.correct_many(session, &lines, json!({"actor":value}))
                }
                _ => library.set_bin(session, lines.iter().map(|line| line.id), true),
            });
        self.result(result, cx);
        self.menu = None;
        if action.is_none() {
            self.selection = Default::default();
        }
        self.reload(cx);
        let visible = self.visible_ids(cx);
        self.selection.ids.retain(|id| visible.contains(id));
        if self.selection.ids.is_empty() {
            self.selection = Default::default();
        }
    }

    pub(super) fn selection_toolbar(&self, cx: &Context<Self>) -> Div {
        let action = self.menu;
        div()
            .px_6()
            .py_2()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .flex_wrap()
                    .child(
                        label(format!("Multi-Select  ·  {}", self.selection.ids.len()))
                            .text_color(color(GREEN)),
                    )
                    .child(
                        button("batch-speaker", "Speaker  ⌄").on_click(
                            cx.listener(|v, _, _, cx| v.toggle_menu(Menu::BatchSpeaker, cx)),
                        ),
                    )
                    .child(
                        button("batch-actor", "Actor  ⌄").on_click(
                            cx.listener(|v, _, _, cx| v.toggle_menu(Menu::BatchActor, cx)),
                        ),
                    )
                    .child(
                        button("batch-merge", "Merge")
                            .when(self.selection.ids.len() < 2, |b| {
                                b.opacity(0.45).cursor_default().tab_stop(false)
                            })
                            .when(self.selection.ids.len() >= 2, |b| {
                                b.on_click(cx.listener(|v, _, _, cx| v.merge_selection(cx)))
                            }),
                    )
                    .child(
                        icon_button("batch-bin", "bin.svg", "Bin selected entries")
                            .on_click(cx.listener(|v, _, _, cx| v.apply_selection(None, None, cx))),
                    )
                    .child(
                        button("batch-done", "Done").on_click(cx.listener(|v, _, _, cx| {
                            v.selection = Default::default();
                            v.menu = None;
                            cx.notify();
                        })),
                    ),
            )
            .when(
                matches!(action, Some(Menu::BatchSpeaker | Menu::BatchActor)),
                |view| {
                    let choices: Vec<Option<String>> = if action == Some(Menu::BatchSpeaker) {
                        self.current_campaign()
                            .into_iter()
                            .flat_map(|c| c.channel_members.iter().cloned())
                            .map(Some)
                            .collect()
                    } else {
                        std::iter::once(None)
                            .chain(self.actor_choices().into_iter().map(Some))
                            .collect()
                    };
                    view.child(
                        card()
                            .id("batch-options")
                            .max_h(px(160.))
                            .overflow_y_scroll()
                            .when(choices.is_empty(), |menu| {
                                menu.child(label("Add channel members in Campaign Settings."))
                            })
                            .children(choices.into_iter().enumerate().map(|(index, name)| {
                                menu_item(
                                    SharedString::from(format!("batch-choice-{index}")),
                                    name.clone().unwrap_or("No actor".into()),
                                )
                                .on_click(cx.listener(
                                    move |v, _, _, cx| v.apply_selection(action, name.clone(), cx),
                                ))
                            })),
                    )
                },
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn row_clicks_only_modify_an_existing_selection() {
        let ids = [Uuid::new_v4(), Uuid::new_v4()];
        let mut selection = Selection::default();
        for (toggle, range) in [(false, false), (true, false), (false, true)] {
            selection.click(ids[0], toggle, range, &ids);
            assert!(!selection.active());
            assert!(selection.ids.is_empty());
        }
        selection.begin(ids[1]);
        assert_eq!(selection.ids, BTreeSet::from([ids[1]]));
        selection.click(ids[0], false, false, &ids);
        assert_eq!(selection.ids, BTreeSet::from([ids[0]]));
    }

    #[test]
    fn range_follows_display_order_and_can_shrink() {
        let ids = [
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
            Uuid::new_v4(),
        ];
        let mut selection = Selection::default();
        selection.begin(ids[1]);
        selection.click(ids[3], false, true, &ids);
        assert_eq!(selection.ids.len(), 3);
        selection.click(ids[0], false, true, &ids);
        assert_eq!(selection.ids, BTreeSet::from([ids[0], ids[1]]));
        selection.click(ids[3], true, false, &ids);
        selection.click(ids[0], true, false, &ids);
        assert_eq!(selection.ids, BTreeSet::from([ids[1], ids[3]]));
    }
}
