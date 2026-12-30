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

    pub(super) fn adjacent(&self, rows: &[timeline::Row], index: usize) -> (bool, bool) {
        let row = rows[index];
        let above = !row.date && index > 0 && self.contains(rows[index - 1].id);
        let below = rows
            .get(index + 1)
            .is_some_and(|r| !r.date && self.contains(r.id));
        (above, below)
    }

    pub(super) fn contains(&self, id: Uuid) -> bool {
        self.ids.contains(&id)
    }

    pub(super) fn ids(&self) -> &BTreeSet<Uuid> {
        &self.ids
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
        if range
            && let (Some(start), Some(end)) = (
                visible.iter().position(|v| Some(*v) == self.anchor),
                visible.iter().position(|v| *v == id),
            )
        {
            if !toggle {
                self.ids.clear();
            }
            self.ids.extend(&visible[start.min(end)..=start.max(end)]);
            self.cursor = Some(id);
            return;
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
    fn visible_ids(&self) -> Vec<Uuid> {
        let Some(data) = &self.transcript else {
            return Vec::new();
        };
        self.timeline
            .rows
            .iter()
            .filter_map(|row| data.header(row.index))
            .filter(|line| !line.foundry)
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
        let visible = self.visible_ids();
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
        window: &Window,
        cx: &Context<Self>,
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
            || (!event.modifiers.shift && !self.selection.active())
            || self.dialog.is_some()
            || self.review_queue.is_some()
        {
            return;
        }
        if !self.selection.active() {
            self.start_selection(Some(id), window, cx);
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        self.selection.click(
            id,
            event.modifiers.control,
            event.modifiers.shift,
            &self.visible_ids(),
        );
        self.menu = None;
        window.prevent_default();
        window.focus(&self.focus, cx);
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn extend_selection(&mut self, direction: isize, cx: &mut Context<Self>) {
        let ids = self.visible_ids();
        let Some(index) = ids.iter().position(|id| Some(*id) == self.selection.cursor) else {
            return;
        };
        if let Some(target) = index.checked_add_signed(direction).and_then(|i| ids.get(i)) {
            self.selection.click(*target, false, true, &ids);
            self.jump_target = Some(*target);
            cx.notify();
        }
    }

    pub(super) fn apply_selection(
        &mut self,
        action: Option<&Menu>,
        value: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let (Some(transcript), Some(library)) = (&self.transcript, self.library()) else {
            return;
        };
        let rows = transcript.selected_rows(self.session, self.selection.ids());
        let Some(rows) = self.result(rows, cx) else {
            return;
        };
        let mut by_session: BTreeMap<Uuid, Vec<&Line>> = BTreeMap::new();
        for line in rows.iter().filter(|line| line.foundry.is_none()) {
            match action {
                Some(Menu::BatchSpeaker) if value == Some(line.speaker.as_str()) => continue,
                Some(Menu::BatchActor) if value == line.actor.as_deref() => continue,
                _ => by_session.entry(line.session).or_default().push(line),
            }
        }
        let sessions = by_session.keys().copied().collect::<Vec<_>>();
        let Some(_edits) = self.result(
            archive::session_edits(&library.folder, sessions.iter().copied()),
            cx,
        ) else {
            return;
        };
        for (session, lines) in by_session {
            let result = match action {
                Some(Menu::BatchSpeaker) => {
                    library.correct_many(session, &lines, json!({"speaker":value}))
                }
                Some(Menu::BatchActor) => {
                    library.correct_many(session, &lines, json!({"actor":value}))
                }
                _ => library
                    .set_bin(session, lines.iter().map(|line| line.id), true)
                    .map(|()| None),
            };
            let Some(edit) = self.result(result, cx) else {
                break;
            };
            if let Some(edit) = edit {
                self.record_revision(edit);
            }
        }
        self.menu = None;
        if action.is_none() {
            self.selection = Default::default();
        }
        self.refresh_sessions(sessions, cx);
        self.sync_timeline(cx);
        let visible = self.visible_ids();
        self.selection.ids.retain(|id| visible.contains(id));
        if self.selection.ids.is_empty() {
            self.selection = Default::default();
        }
    }

    pub(super) fn selection_toolbar(&self, cx: &Context<Self>) -> Div {
        div().px_6().py_2().flex().flex_col().gap_1().child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .flex_wrap()
                .child(
                    label(crate::i18n::tr_format!(
                        "Multi-Select  ·  {}",
                        [],
                        self.selection.ids.len()
                    ))
                    .text_color(color(ACCENT)),
                )
                .child(self.picker(
                    Menu::BatchSpeaker,
                    picker_button("batch-speaker", tr("Speaker")),
                    cx,
                ))
                .child(self.picker(
                    Menu::BatchActor,
                    picker_button("batch-actor", tr("Actor")),
                    cx,
                ))
                .when(self.live.is_none() && self.rewhispering.is_none(), |row| {
                    row.child(
                        tool_button("batch-ear", "ear.svg", tr("Rewhisper selection")).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.rewhisper_selected(v.selection.ids.clone(), cx)
                            }),
                        ),
                    )
                })
                .child(
                    button("batch-merge", tr("Merge"))
                        .when(self.selection.ids.len() < 2, |b| {
                            b.opacity(0.45).cursor_default().tab_stop(false)
                        })
                        .when(self.selection.ids.len() >= 2, |b| {
                            b.on_click(cx.listener(|v, _, _, cx| v.merge_selection(cx)))
                        }),
                )
                .child(
                    tool_button("batch-bin", "bin.svg", tr("Bin selected entries"))
                        .on_click(cx.listener(|v, _, _, cx| v.apply_selection(None, None, cx))),
                )
                .child(
                    button("batch-done", tr("Done")).on_click(cx.listener(|v, _, _, cx| {
                        v.selection = Default::default();
                        v.menu = None;
                        cx.notify();
                    })),
                ),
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
    fn outlines_join_across_speakers_but_stop_at_gaps_and_dates() {
        let mut rows: Vec<_> = (0..5)
            .map(|index| timeline::Row {
                index,
                id: Uuid::new_v4(),
                first: true,
                last: true,
                date: false,
            })
            .collect();
        rows[2].date = true;
        let ids: Vec<_> = rows.iter().map(|r| r.id).collect();
        let mut selection = Selection::default();
        selection.begin(ids[0]);
        selection.click(ids[2], false, true, &ids);
        selection.click(ids[4], true, false, &ids);
        assert_eq!(selection.adjacent(&rows, 0), (false, true));
        assert_eq!(selection.adjacent(&rows, 1), (true, false));
        assert_eq!(selection.adjacent(&rows, 2), (false, false));
        assert_eq!(selection.adjacent(&rows, 4), (false, false));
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
