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
}

impl Events {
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
        self.world.events.selected = Some(id);
        if let Some(i) = self.world.events.rows.iter().position(|e| e.id == id) {
            self.world.offset = i / view::PAGE * view::PAGE;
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
            events.sort_by(|a, b| b.time.total_cmp(&a.time));
            Some(events)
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
                            if let Some(i) =
                                events.iter().position(|e| Some(e.id) == state.selected)
                            {
                                view.world.offset = i / view::PAGE * view::PAGE;
                            }
                            state.rows = events;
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
            .filter(|e| {
                !data.binned.contains(&e.id)
                    && (query.is_empty()
                        || [&e.who, &e.text, &e.kind]
                            .iter()
                            .any(|s| s.to_lowercase().contains(query)))
            })
            .collect();
        let choice = list
            .iter()
            .copied()
            .find(|e| Some(e.id) == state.selected)
            .or_else(|| list.first().copied());
        let mut sidebar = self.world_index(cx);
        let mut rows = div()
            .id("event-rows")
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
                    .when(choice.is_some_and(|c| c.id == id), |r| {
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
            Some(event) => {
                let id = event.id;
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
                    .child(
                        action_button("world-event-citation", "jump.svg", tr("Open in transcript"))
                            .on_click(cx.listener(move |v, _, _, cx| v.jump_to_entry(id, cx))),
                    )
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
