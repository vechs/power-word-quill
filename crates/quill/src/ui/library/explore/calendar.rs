//! A campaign month is a view of dated records, independent of recordings.
//! Work in ranges so a long-lived event costs no more than a single day.
use super::*;
use chrono::{Datelike, Months};

#[derive(Clone, Copy, Default, Eq, PartialEq)]
pub(super) enum Clock {
    #[default]
    Mixed,
    Story,
    Recording,
}

impl Clock {
    pub(super) fn moment(self, item: &Material, source: Option<f64>) -> Option<Moment> {
        match self {
            Self::Mixed => Some(Moment::new(item, source)),
            Self::Story => Moment::story(item),
            Self::Recording => source.and_then(Moment::recording),
        }
    }
}

impl Moment {
    pub(super) fn story(item: &Material) -> Option<Self> {
        let start = item.event_date.as_deref()?.parse::<NaiveDate>().ok()?;
        let end = item
            .event_end
            .as_deref()
            .and_then(|s| s.parse().ok())
            .filter(|&d| d > start);
        Some(Self {
            day: Some(start),
            end,
            time: None,
            label: tr("Event date"),
        })
    }
    pub(super) fn recording(source: f64) -> Option<Self> {
        source.is_finite().then(|| Self {
            day: Some(store::day(source)),
            end: None,
            time: NaiveTime::parse_from_str(&store::clock(source), "%H:%M:%S").ok(),
            label: tr("Source transcript"),
        })
    }
    fn span(&self) -> Option<(NaiveDate, NaiveDate)> {
        Some((self.day?, self.end.or(self.day)?))
    }
    fn overlaps(&self, start: NaiveDate, end: NaiveDate) -> bool {
        self.span().is_some_and(|(a, b)| a <= end && b >= start)
    }
}

#[derive(Default)]
pub(super) struct Calendar {
    clock: Clock,
    pub(super) open: bool,
    month: Option<NaiveDate>,
    day: Option<NaiveDate>,
}

#[derive(Default)]
struct Month {
    first: NaiveDate,
    last: NaiveDate,
    before: Option<NaiveDate>,
    after: Option<NaiveDate>,
    counts: [usize; 31],
}
impl Month {
    fn containing(day: NaiveDate, events: &[(Moment, &Material)]) -> Option<Self> {
        let first = day.with_day(1)?;
        let last = first.checked_add_months(Months::new(1))?.pred_opt()?;
        let mut month = Self {
            first,
            last,
            ..Self::default()
        };
        for (start, end) in events.iter().filter_map(|(moment, _)| moment.span()) {
            if start < first {
                let candidate = end.min(first.pred_opt()?);
                month.before = month.before.max(Some(candidate));
            }
            if end > last {
                let candidate = start.max(last.succ_opt()?);
                month.after = Some(month.after.map_or(candidate, |old| old.min(candidate)));
            }
            if start <= last && end >= first {
                for count in &mut month.counts
                    [start.max(first).day0() as usize..end.min(last).day() as usize]
                {
                    *count += 1;
                }
            }
        }
        Some(month)
    }
}

impl Calendar {
    pub(super) fn reset(&mut self) {
        self.month = None;
        self.day = None;
    }
    pub(super) fn project(&self, item: &Material, source: Option<f64>) -> Option<Moment> {
        self.clock.moment(item, source)
    }
    pub(super) fn render(
        &self,
        events: &mut Vec<(Moment, &Material)>,
        cx: &Context<Desktop>,
    ) -> Div {
        let clock_buttons = view::row()
            .children(
                [
                    (Clock::Mixed, tr("All")),
                    (Clock::Story, tr("In-world dates")),
                    (Clock::Recording, tr("Recording dates")),
                ]
                .into_iter()
                .enumerate()
                .map(|(i, (mode, title))| {
                    choice(("timeline-clock", i), title, self.clock == mode).on_click(cx.listener(
                        move |app, _, _, cx| {
                            let state = &mut app.materials.explore;
                            state.calendar.clock = mode;
                            state.reset_calendar();
                            cx.notify();
                        },
                    ))
                }),
            )
            .child(
                choice("timeline-calendar", tr("Calendar"), self.open).on_click(cx.listener(
                    |app, _, _, cx| {
                        let state = &mut app.materials.explore;
                        state.calendar.open = !state.calendar.open;
                        state.reset_calendar();
                        cx.notify();
                    },
                )),
            );
        let pane = view::stack().flex_none().mb_4().child(clock_buttons);
        if !self.open {
            return pane;
        }
        let Some(start) = events.iter().find_map(|(m, _)| m.day) else {
            return pane.child(label(tr("No dates to display.")));
        };
        let Some(month) = self
            .month
            .and_then(|d| Month::containing(d, events))
            .filter(|m| m.counts.iter().any(|&n| n > 0))
            .or_else(|| Month::containing(start, events))
        else {
            return pane;
        };
        let selected = self.day.filter(|&day| {
            day >= month.first && day <= month.last && month.counts[day.day0() as usize] > 0
        });
        let goto = |target: NaiveDate| {
            cx.listener(move |app, _: &ClickEvent, _, cx| {
                let state = &mut app.materials.explore;
                state.reset_calendar();
                state.calendar.month = Some(target);
                cx.notify();
            })
        };
        let mut grid = view::stack().gap_1().child(
            view::row()
                .when_some(month.before, |r, prev| {
                    r.child(button("cal-prev", tr("Previous")).on_click(goto(prev)))
                })
                .child(
                    heading(month.first.format("%Y-%m").to_string())
                        .flex_1()
                        .text_center(),
                )
                .when_some(month.after, |r, next| {
                    r.child(button("cal-next", tr("Next")).on_click(goto(next)))
                }),
        );
        let weekdays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        grid = grid.child(div().flex().gap_1().children(
            weekdays.map(|name| label(tr(name)).flex_1().min_w_0().text_center().truncate()),
        ));
        let offset = month.first.weekday().num_days_from_monday();
        for week in 0..(offset + month.last.day()).div_ceil(7) {
            let mut row = div().flex().gap_1();
            for column in 0..7 {
                let date = (week * 7 + column)
                    .checked_sub(offset)
                    .and_then(|n| month.first.with_day0(n));
                let Some(day) = date else {
                    row = row.child(div().flex_1());
                    continue;
                };
                let count = month.counts[day.day0() as usize];
                let current = selected == Some(day);
                let cell = div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .h(px(45.))
                    .rounded_md()
                    .flex_1()
                    .min_w_0()
                    .child(day.day().to_string());
                if count == 0 {
                    row = row.child(cell.text_color(color(MUTED)));
                } else {
                    row = row.child(
                        cell.id(("story-day", day.day() as usize))
                            .cursor_pointer()
                            .role(Role::Button)
                            .aria_label(format!("{day} · {count}"))
                            .aria_selected(current)
                            .bg(color(if current { ACCENT } else { PANEL }))
                            .text_color(color(if current { BACKGROUND } else { ACCENT }))
                            .child(div().text_size(ui_px(11.)).child(format!("● {count}")))
                            .hover(|s| s.bg(color(SELECTED)).text_color(color(TEXT)))
                            .on_click(cx.listener(move |app, _, _, cx| {
                                let state = &mut app.materials.explore;
                                state.reset_calendar();
                                state.calendar.month = Some(day);
                                state.calendar.day = (!current).then_some(day);
                                cx.notify();
                            })),
                    );
                }
            }
            grid = grid.child(row);
        }
        events.retain(|(event, _)| {
            selected.map_or_else(
                || event.overlaps(month.first, month.last),
                |day| event.overlaps(day, day),
            )
        });
        pane.child(grid)
    }
}

impl State {
    fn reset_calendar(&mut self) {
        self.calendar.reset();
        self.pages[3] = 0;
        self.moment = None;
    }
}

impl Desktop {
    pub(super) fn linked_event(&self, item: &Material, cx: &Context<Self>) -> Stateful<Div> {
        let key = item.key();
        let campaign = self.materials.campaign;
        button("timeline-linked-event", tr("New linked event")).on_click(cx.listener(
            move |app, _, _, cx| {
                if campaign != app.materials.campaign || key.0 || app.materials.find(key).is_none()
                {
                    return;
                }
                let mut draft = Material::new(Kind::Knowledge, String::new(), String::new());
                draft.category = "Event".into();
                let calendar = &app.materials.explore.calendar;
                if calendar.clock == Clock::Story {
                    draft.event_date = calendar.day.map(|day| day.to_string());
                }
                draft.links.push(key.1);
                app.new_material(draft, cx);
            },
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_spans_cover_leap_days_and_the_calendar_skips_empty_years() {
        let mut entry = Material::new(Kind::Knowledge, "Voyage".into(), "Clue".into());
        entry.event_date = Some("1056-02-28".into());
        entry.event_end = Some("1056-03-02".into());
        let mut later = entry.clone();
        later.event_date = Some("1740-10-27".into());
        later.event_end = None;
        let events = [&entry, &later].map(|v| (Moment::new(v, None), v));
        let feb = Month::containing(events[0].0.day.expect("start"), &events).expect("February");
        assert_eq!(feb.counts[27..], [1, 1, 0, 0]);
        let march = Month::containing(feb.after.expect("still underway"), &events).expect("March");
        assert_eq!(march.counts[..3], [1, 1, 0]);
        assert_eq!(march.after, events[1].0.day);
        assert_eq!(march.before, Some(feb.last));
        assert!(entry.valid());
        entry.event_end = Some("1056-02-01".into());
        assert!(!entry.valid());
        entry.event_date = None;
        assert!(!entry.valid());
    }
    #[test]
    fn story_and_recording_filters_do_not_use_creation_time() {
        let mut entry = Material::new(Kind::Knowledge, "Voyage".into(), "Clue".into());
        assert!(Clock::Story.moment(&entry, Some(1000.)).is_none());
        assert!(Clock::Mixed.moment(&entry, None).is_some());
        entry.event_date = Some("1056-02-28".into());
        assert!(Clock::Recording.moment(&entry, None).is_none());
        let story = Clock::Story.moment(&entry, Some(1000.)).expect("story");
        let recording = Clock::Recording
            .moment(&entry, Some(1000.))
            .expect("source");
        assert_ne!(story.day, recording.day);
        assert!(recording.end.is_none());
    }
}
