//! Local event history survives disconnection. The directory flags let us
//! read just the immutable event rows without loading campaign dialogue.
use super::*;

struct Event {
    id: Uuid,
    session: Uuid,
    time: f64,
    who: String,
    text: String,
    kind: String,
    roll: Option<(u8, i64, i32)>,
    die_style: Option<quill_core::foundry::DieStyle>,
    dice: Option<(quill_core::foundry::Dice, i64, i32)>,
}

impl Event {
    fn marker(&self) -> bool {
        matches!(
            self.kind.as_str(),
            "encounter start" | "encounter end" | "round" | "turn"
        )
    }

    fn matches(&self, query: &str, encounters_only: bool, binned: &BTreeSet<Uuid>) -> bool {
        (!encounters_only || self.marker())
            && !binned.contains(&self.id)
            && (query.is_empty()
                || [&self.who, &self.text, &self.kind]
                    .iter()
                    .any(|s| s.to_lowercase().contains(query)))
    }

    fn from_line(line: &Line) -> Option<Self> {
        let event = line.foundry.as_ref()?;
        Some(Self {
            id: line.id,
            session: line.session,
            time: line.time,
            text: line.text.clone(),
            roll: event.roll(),
            die_style: event.die_style,
            dice: event.breakdown().map(|(d, m, t)| (d.clone(), m, t)),
            kind: event.kind.replace('_', " "),
            who: event.token.as_ref().map_or_else(
                || event.user.clone(),
                |token| format!("{} · {token}", event.user),
            ),
        })
    }
}

#[derive(Default)]
pub(super) struct Events {
    rows: Vec<Event>,
    request: Option<Uuid>,
    snapshot: Option<(usize, usize, usize)>,
    selected: Option<Uuid>,
    encounters_only: bool,
    scroll: gpui::ScrollHandle,
}

// Preserve feed order for simultaneous markers (start, round, turn) when
// traversing forward. The sidebar displays the latest occurrence first.
fn newest_first(mut rows: Vec<Event>) -> Vec<Event> {
    let mut seen = BTreeSet::new();
    rows.retain(|e| seen.insert(e.id));
    rows.sort_by(|a, b| a.time.total_cmp(&b.time));
    rows.reverse();
    rows
}

// Only traverse the already filtered, visible rows. A turn label is a public
// observation, not evidence of a complete combat history or initiative order.
fn neighbours(list: &[&Event], index: usize) -> [Option<usize>; 2] {
    let session = list[index].session;
    let eligible = |i: &usize| list[*i].session == session && list[*i].marker();
    [
        (index + 1..list.len()).find(eligible),
        (0..index).rev().find(eligible),
    ]
}

impl Events {
    pub(super) fn start_page(&mut self) {
        self.selected = None;
        self.scroll.scroll_to_top_of_item(0);
    }

    fn reveal(&self, index: usize) -> usize {
        let slot = index % view::PAGE;
        self.scroll.scroll_to_item(slot);
        index - slot
    }

    pub(super) fn reveal_selected(&self, query: &str, binned: &BTreeSet<Uuid>) -> Option<usize> {
        let id = self.selected?;
        let index = self
            .rows
            .iter()
            .filter(|event| event.matches(query, self.encounters_only, binned))
            .position(|event| event.id == id)?;
        Some(self.reveal(index))
    }

    fn restore_page(&mut self, offset: usize, query: &str, binned: &BTreeSet<Uuid>) -> usize {
        if let Some(selected) = self.reveal_selected(query, binned) {
            return selected;
        }
        if offset > 0
            && self
                .rows
                .iter()
                .filter(|event| event.matches(query, self.encounters_only, binned))
                .nth(offset)
                .is_none()
        {
            self.start_page();
            return 0;
        }
        offset
    }

    pub(super) fn invalidate(&mut self) {
        self.snapshot = None;
        self.request = None;
    }
}

impl Desktop {
    pub(in crate::ui) fn show_world_event(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.remember_source(cx);
        self.open_world(cx);
        self.world.tab = Kind::Events;
        self.world.clear_search(cx);
        self.world.draft = None;
        self.world.events.encounters_only = false;
        self.world.events.selected = Some(id);
        if let Some(data) = &self.transcript {
            self.world.offset = self
                .world
                .events
                .reveal_selected("", &data.binned)
                .unwrap_or_default();
        }
        cx.notify();
    }

    pub(super) fn load_world_events(&mut self, cx: &Context<Self>) {
        let (Some(data), Some(library)) = (&self.transcript, self.library()) else {
            return;
        };
        let stamp = (data.directory().len(), data.lines.len(), data.binned.len());
        let state = &mut self.world.events;
        if state.request.is_some() || state.snapshot == Some(stamp) {
            return;
        }
        let request = Uuid::new_v4();
        let campaign = self.active;
        let ids = data
            .directory()
            .iter()
            .filter_map(|h| (h.foundry && !data.binned.contains(&h.id)).then_some(h.id))
            .collect::<Vec<_>>();
        let mut live = data
            .lines
            .iter()
            .filter(|l| l.foundry.is_some() && !data.binned.contains(&l.id))
            .filter_map(Event::from_line)
            .collect::<Vec<_>>();
        state.request = Some(request);
        let revisions = data.revisions.clone();
        let revision_check = revisions.clone();
        let task = self.runtime.spawn_blocking(move || -> Option<Vec<Event>> {
            let mut events = Vec::new();
            for batch in ids.chunks(store::pages::PAGE_SIZE) {
                match library.read_page(batch, &revisions) {
                    Ok(rows) => events.extend(rows.iter().filter_map(Event::from_line)),
                    Err(_) => {
                        let wanted: BTreeSet<_> = ids.iter().copied().collect();
                        events = library
                            .load_view()
                            .ok()?
                            .lines
                            .iter()
                            .filter(|l| wanted.contains(&l.id))
                            .filter_map(Event::from_line)
                            .collect();
                        break;
                    }
                }
            }
            events.append(&mut live);
            Some(newest_first(events))
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |view, cx| {
                let state = &mut view.world.events;
                if view.active != campaign || state.request != Some(request) {
                    return;
                }
                state.request = None;
                if view
                    .transcript
                    .as_ref()
                    .is_some_and(|d| d.revisions == revision_check)
                {
                    state.snapshot = Some(stamp);
                    match result {
                        Ok(Some(events)) => {
                            state.rows = events;
                            if view.world.tab == Kind::Events
                                && let Some(data) = &view.transcript
                            {
                                let query = view
                                    .world
                                    .search
                                    .as_ref()
                                    .map(|(s, _)| s.read(cx).as_str().trim().to_lowercase())
                                    .unwrap_or_default();
                                view.world.offset =
                                    state.restore_page(view.world.offset, &query, &data.binned);
                            }
                        }
                        _ => view.error = Some(tr("Could not read Foundry events.").into()),
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn world_events(&self, query: &str, cx: &Context<Self>) -> AnyElement {
        let state = &self.world.events;
        let Some(data) = &self.transcript else {
            return label(tr("No recorded events.")).into_any_element();
        };
        let list: Vec<_> = state
            .rows
            .iter()
            .filter(|e| e.matches(query, state.encounters_only, &data.binned))
            .collect();
        let choice = list
            .iter()
            .position(|e| Some(e.id) == state.selected)
            .or_else(|| {
                (!list.is_empty()).then_some(self.world.offset.min(list.len().saturating_sub(1)))
            });
        let mut sidebar = self.world_index(cx).child(
            option_switch(
                "world-encounters",
                tr("Encounters only"),
                state.encounters_only,
            )
            .flex_none()
            .on_click(cx.listener(|v, _, _, cx| {
                let events = &mut v.world.events;
                events.encounters_only = !events.encounters_only;
                events.start_page();
                v.world.offset = 0;
                cx.notify();
            })),
        );
        let mut rows = div()
            .id("event-rows")
            .track_scroll(&state.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll();
        for e in list.iter().skip(self.world.offset).take(view::PAGE) {
            let id = e.id;
            rows = rows.child(
                control(SharedString::from(format!("event-{id}")))
                    .w_full()
                    .mb_1()
                    .p_2()
                    .when(choice.is_some_and(|i| list[i].id == id), |r| {
                        r.bg(color(SELECTED))
                            .border_l_2()
                            .border_color(color(FOUNDRY))
                    })
                    .child(
                        label(format!("{} · {}", store::clock(e.time), e.who))
                            .truncate()
                            .text_color(color(FOUNDRY)),
                    )
                    .child(div().truncate().child(e.text.clone()))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.world.events.selected = Some(id);
                        cx.notify();
                    })),
            );
        }
        sidebar = sidebar
            .child(rows)
            .child(self.world_pagination(list.len(), cx));
        let detail = match choice {
            None => label(if state.request.is_some() {
                tr("Loading…")
            } else {
                tr("No recorded events.")
            })
            .m_5()
            .into_any_element(),
            Some(index) => {
                let event = list[index];
                let id = event.id;
                let [earlier, later] = neighbours(&list, index);
                let mut actions = div().flex().items_center().flex_wrap().gap_2().child(
                    action_button("world-event-citation", "jump.svg", tr("Open in transcript"))
                        .on_click(cx.listener(move |v, _, _, cx| v.jump_to_entry(id, cx))),
                );
                for (target, key, icon, title) in [
                    (
                        earlier,
                        "world-event-earlier",
                        "previous.svg",
                        tr("Earlier marker"),
                    ),
                    (later, "world-event-later", "next.svg", tr("Later marker")),
                ] {
                    if let Some(i) = target {
                        let target_id = list[i].id;
                        actions = actions.child(action_button(key, icon, title).on_click(
                            cx.listener(move |v, _, _, cx| {
                                v.world.events.selected = Some(target_id);
                                v.world.offset = v.world.events.reveal(i);
                                cx.notify();
                            }),
                        ));
                    }
                }
                let source = event.session;
                actions = actions.child(
                    action_button(
                        "world-event-knowledge",
                        "knowledge.svg",
                        tr("New linked event"),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(line) = v
                            .line(id)
                            .filter(|l| l.session == source && l.foundry.is_some())
                            .map(|l| l.into_owned())
                        {
                            v.note_from_line(&line, true, cx);
                        } else {
                            v.inform(tr("Source unavailable").to_owned(), cx);
                        }
                    })),
                );
                let session = data
                    .sessions
                    .iter()
                    .find(|s| s.id == event.session)
                    .map_or_else(|| store::day_label(event.time), store::Session::label);
                div()
                    .id("world-event-detail")
                    .flex_1()
                    .min_w_0()
                    .overflow_y_scroll()
                    .p_6()
                    .child(label(tr("Read only")).text_color(color(FOUNDRY)))
                    .child(heading_style().my_2().child(event.who.clone()))
                    .child(label(format!(
                        "{} · {session} · {}",
                        event.kind,
                        store::clock(event.time)
                    )))
                    .child(
                        card()
                            .my_4()
                            .p_4()
                            .whitespace_normal()
                            .child(foundry::event_body(
                                &event.text,
                                event.roll,
                                event.die_style,
                                event.dice.as_ref().map(|(d, m, t)| (d, *m, *t)),
                            )),
                    )
                    .child(actions)
                    .into_any_element()
            }
        };
        div()
            .flex()
            .size_full()
            .child(sidebar)
            .child(detail)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(session: Uuid, kind: &str, time: f64) -> Event {
        Event {
            id: Uuid::new_v4(),
            session,
            time,
            kind: kind.into(),
            who: "Robin".into(),
            text: "Round 3".into(),
            roll: None,
            die_style: None,
            dice: None,
        }
    }

    #[test]
    fn event_jumps_page_with_the_visible_results_and_reveal_the_selected_marker() {
        let session = Uuid::new_v4();
        let mut state = Events {
            rows: (0..=view::PAGE)
                .map(|i| event(session, "round", i as f64))
                .collect(),
            ..Default::default()
        };
        let target = event(session, "turn", 6.);
        state.selected = Some(target.id);
        state.rows.push(target);
        let bin = BTreeSet::new();
        assert_eq!(state.reveal_selected("", &bin), Some(view::PAGE));
        assert_eq!(state.reveal_selected("turn", &bin), Some(0));
        let bin = BTreeSet::from([state.rows[1].id, state.rows[4].id]);
        assert_eq!(state.reveal_selected("", &bin), Some(0));
        assert_eq!(state.reveal_selected("absent", &bin), None);
        state.start_page();
        assert_eq!(state.reveal_selected("", &bin), None);
        assert_eq!(
            state.restore_page(view::PAGE, "", &BTreeSet::new()),
            view::PAGE
        );
        assert_eq!(state.restore_page(view::PAGE, "", &bin), 0);
    }

    #[test]
    fn navigation_follows_visible_markers_in_one_session_even_when_times_tie() {
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        let duplicate = event(a, "turn", 1.);
        let mut turn = event(a, "turn", 1.);
        turn.id = duplicate.id;
        let binned = event(a, "encounter end", 5.);
        let bin = BTreeSet::from([binned.id]);
        let rows = newest_first(vec![
            event(a, "encounter start", 1.),
            event(a, "round", 1.),
            turn,
            event(a, "roll", 2.),
            event(b, "turn", 3.),
            binned,
            duplicate,
        ]);
        let all: Vec<_> = rows.iter().filter(|e| e.matches("", false, &bin)).collect();
        assert_eq!(all.len(), 5);
        assert_eq!(all[2].kind, "turn");
        assert_eq!(neighbours(&all, 1), [Some(2), None]);
        assert_eq!(neighbours(&all, 3), [Some(4), Some(2)]);
        assert_eq!(neighbours(&all, 0), [None, None]);
        let turns: Vec<_> = rows
            .iter()
            .filter(|e| e.matches("turn", true, &bin))
            .collect();
        assert_eq!(turns.len(), 2);
        assert_eq!(neighbours(&turns, 1), [None, None]);
        assert_eq!(
            rows.iter()
                .filter(|e| e.matches("robin", true, &bin))
                .count(),
            4
        );
    }
}
