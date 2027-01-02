//! A campaign month is a view of dated records, independent of recordings.
//! Work in ranges so a long-lived event costs no more than a single day.
use super::*;

use quill_design::timeline::{Clock, FantasyCalendar};

pub(super) fn month_title(calendar: Option<&FantasyCalendar>, day: Date) -> String {
    calendar
        .and_then(|c| c.date(fantasy::ordinal(day)?))
        .map_or_else(
            || i18n::date_label(day, i18n::DateLabel::Month),
            |d| format!("{} {}", d.name, d.year),
        )
}

pub(super) fn day_title(calendar: Option<&FantasyCalendar>, day: Date) -> String {
    if calendar.is_some() {
        fantasy::label_date(calendar, day)
    } else {
        i18n::date_label(day, i18n::DateLabel::DayAndYear)
    }
}

trait ClockMoment {
    fn moment(self, item: &Material, source: Option<f64>) -> Option<Moment>;
}
impl ClockMoment for Clock {
    fn moment(self, item: &Material, source: Option<f64>) -> Option<Moment> {
        match self {
            Self::Mixed => Some(Moment::new(item, source)),
            Self::Story => Moment::story(item),
            Self::Recording => source.and_then(Moment::recording),
        }
    }
}

impl Moment {
    pub(super) fn story(item: &Material) -> Option<Self> {
        let start = item.event_date.as_deref()?.parse::<Date>().ok()?;
        let end = item
            .event_end
            .as_deref()
            .and_then(|s| s.parse().ok())
            .filter(|&d| d > start);
        Some(Self {
            anchors: Vec::new(),
            day: Some(start),
            end,
            time: None,
            label: tr("Event date"),
        })
    }
    pub(super) fn recording(source: f64) -> Option<Self> {
        source.is_finite().then(|| Self {
            anchors: Vec::new(),
            day: Some(store::day(source)),
            end: None,
            time: Time::strptime("%H:%M:%S", store::clock(source)).ok(),
            label: tr("Source transcript"),
        })
    }
    fn span(&self) -> Option<(Date, Date)> {
        Some((self.day?, self.end.or(self.day)?))
    }
    fn overlaps(&self, start: Date, end: Date) -> bool {
        self.span()
            .is_some_and(|(a, b)| quill_design::timeline::overlaps(a, b, start, end))
    }
}

#[derive(Clone, Copy, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Calendar {
    clock: Clock,
    pub(super) open: bool,
    pub(super) bars: bool,
    #[serde(with = "date")]
    month: Option<Date>,
    #[serde(with = "date")]
    day: Option<Date>,
    #[serde(with = "date")]
    from: Option<Date>,
    #[serde(with = "date")]
    through: Option<Date>,
}

impl Calendar {
    pub(super) fn shareable(&self) -> bool {
        self.from.is_some() == self.through.is_some()
            && self.from <= self.through
            && [self.month, self.day, self.from, self.through]
                .into_iter()
                .flatten()
                .all(|date| date.year() > 0)
    }
}

pub(super) struct PeriodEditor {
    start: Field,
    end: Field,
    invalid: bool,
}

fn parse_period(from: &str, through: &str) -> Option<(Date, Date)> {
    let (a, b) = (from.trim(), through.trim());
    if !quill_sync::knowledge::valid_date(a) || !quill_sync::knowledge::valid_date(b) {
        return None;
    }
    let (a, b) = (a.parse().ok()?, b.parse().ok()?);
    (a <= b).then_some((a, b))
}

impl PeriodEditor {
    fn render(&self, cx: &Context<Desktop>) -> Div {
        let dates = view::row()
            .child(
                input("timeline-from", &self.start, tr("From (YYYY-MM-DD)"))
                    .flex_1()
                    .min_w(ui_px(160.)),
            )
            .child(
                input("timeline-through", &self.end, tr("Through (YYYY-MM-DD)"))
                    .flex_1()
                    .min_w(ui_px(160.)),
            )
            .child(
                button("timeline-apply-period", tr("Apply dates")).on_click(cx.listener(
                    |app, _, w, cx| {
                        let state = &mut app.materials.explore;
                        let custom = app
                            .materials
                            .book
                            .fantasy()
                            .filter(|_| state.calendar.is_story());
                        let Some(editor) = &mut state.period_editor else {
                            return;
                        };
                        match parse_period(
                            &fantasy::stored(custom, editor.start.read(cx).as_str().trim()),
                            &fantasy::stored(custom, editor.end.read(cx).as_str().trim()),
                        ) {
                            Some(period) => {
                                state.set_period(Some(period));
                                w.focus(&app.focus, cx);
                            }
                            None => editor.invalid = true,
                        }
                        cx.notify();
                    },
                )),
            )
            .child(
                button("timeline-cancel-period", tr("Cancel")).on_click(cx.listener(
                    |app, _, w, cx| {
                        app.materials.explore.period_editor = None;
                        w.focus(&app.focus, cx);
                        cx.notify();
                    },
                )),
            );
        view::stack().child(dates).when(self.invalid, |r| {
            r.child(label(tr(
                "Enter two dates in YYYY-MM-DD order with the earlier date first.",
            )))
        })
    }
}

mod date {
    use jiff::civil::Date;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(date: &Option<Date>, s: S) -> Result<S::Ok, S::Error> {
        date.map(|d| d.to_string()).serialize(s)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Date>, D::Error> {
        Ok(Option::<String>::deserialize(d)?.and_then(|s| s.parse().ok()))
    }
}

#[derive(Default)]
struct Month {
    first: Date,
    last: Date,
    before: Option<Date>,
    after: Option<Date>,
    counts: Vec<usize>,
}
impl Month {
    fn index(&self, day: Date) -> usize {
        (day.duration_since(self.first).as_secs() / 86_400) as usize
    }
    fn containing(
        day: Date,
        events: &[(Moment, &Material)],
        custom: Option<&FantasyCalendar>,
    ) -> Option<Self> {
        let (first, last) = if let Some(calendar) = custom {
            let date = calendar.date(fantasy::ordinal(day)?)?;
            let first = fantasy::offset(day, 1 - i64::from(date.day))?;
            (
                first,
                fantasy::offset(first, i64::from(date.length) - 1).unwrap_or(Date::MAX),
            )
        } else {
            (day.first_of_month(), day.last_of_month())
        };
        let mut month = Self {
            first,
            last,
            ..Self::default()
        };
        month.counts.resize(month.index(last) + 1, 0);
        for (start, end) in events.iter().filter_map(|(moment, _)| moment.span()) {
            if start < first {
                let candidate = end.min(first.yesterday().ok()?);
                month.before = month.before.max(Some(candidate));
            }
            if end > last {
                let candidate = start.max(last.tomorrow().ok()?);
                month.after = Some(month.after.map_or(candidate, |old| old.min(candidate)));
            }
            if start <= last && end >= first {
                let range = month.index(start.max(first))..=month.index(end.min(last));
                for count in &mut month.counts[range] {
                    *count += 1;
                }
            }
        }
        Some(month)
    }
}

impl Calendar {
    pub(super) fn is_story(self) -> bool {
        self.clock == Clock::Story
    }
    fn period(self) -> Option<(Date, Date)> {
        self.from
            .zip(self.through)
            .filter(|(a, b)| !self.open && a <= b)
    }
    pub(super) fn unfiltered(self) -> bool {
        self.clock == Clock::Mixed && !self.open && self.period().is_none()
    }
    pub(super) fn reset(&mut self) {
        self.month = None;
        self.day = None;
    }
    pub(super) fn append<'a>(
        &self,
        item: &'a Material,
        mut sources: impl Iterator<Item = (f64, Uuid, Uuid)>,
        events: &mut Vec<(Moment, &'a Material)>,
    ) {
        // Recording evidence on separate dates is not one continuous story event.
        if self.clock == Clock::Recording {
            let mut days = BTreeMap::<Date, Moment>::new();
            for (source, session, id) in sources {
                let Some(moment) = Moment::recording(source) else {
                    continue;
                };
                if let (Some(day), Some(time)) = (moment.day, moment.time) {
                    days.entry(day)
                        .or_insert(moment)
                        .anchors
                        .push((time, session, id));
                }
            }
            for mut moment in days.into_values() {
                moment.anchors.sort_unstable();
                moment.anchors.dedup();
                moment.time = moment.anchors.first().map(|a| a.0);
                events.push((moment, item));
            }
        } else if let Some(moment) = self.clock.moment(item, sources.next().map(|a| a.0)) {
            events.push((moment, item));
        }
    }
    pub(super) fn render(
        &self,
        events: &mut Vec<(Moment, &Material)>,
        editor: Option<&PeriodEditor>,
        custom: Option<&FantasyCalendar>,
        cx: &Context<Desktop>,
    ) -> (Div, Option<(Date, Date)>) {
        let clock_buttons = view::row()
            .children(
                Clock::CHOICES
                    .map(|(clock, label)| (clock, tr(label)))
                    .into_iter()
                    .enumerate()
                    .map(|(i, (mode, title))| {
                        choice(("timeline-clock", i), title, self.clock == mode).on_click(
                            cx.listener(move |app, _, _, cx| {
                                let state = &mut app.materials.explore;
                                state.calendar.clock = mode;
                                state.reset_calendar();
                                cx.notify();
                            }),
                        )
                    }),
            )
            .child(
                choice("timeline-bars", tr("Timeline bars"), self.bars).on_click(cx.listener(
                    |app, _, _, cx| {
                        let cal = &mut app.materials.explore.calendar;
                        cal.bars = !cal.bars;
                        cx.notify();
                    },
                )),
            )
            .child(
                choice("timeline-calendar", tr("Calendar"), self.open).on_click(cx.listener(
                    |app, _, _, cx| {
                        let state = &mut app.materials.explore;
                        let open = !state.calendar.open;
                        state.set_period(None);
                        state.calendar.open = open;
                        cx.notify();
                    },
                )),
            );
        let period = self.period();
        let controls = clock_buttons.child(
            choice(
                "timeline-period",
                tr("Date range"),
                editor.is_some() || period.is_some(),
            )
            .on_click(cx.listener(|app, _, w, cx| {
                let state = &mut app.materials.explore;
                if state.period_editor.take().is_none() {
                    let calendar = state.calendar;
                    let (from, through) = calendar
                        .period()
                        .or_else(|| calendar.day.map(|d| (d, d)))
                        .unzip();
                    let custom = app.materials.book.fantasy().filter(|_| calendar.is_story());
                    let start = field(
                        from.map_or_else(String::new, |d| fantasy::editable(custom, d)),
                        cx,
                    );
                    let end = field(
                        through.map_or_else(String::new, |d| fantasy::editable(custom, d)),
                        cx,
                    );
                    state.period_editor = Some(PeriodEditor {
                        start,
                        end,
                        invalid: false,
                    });
                } else {
                    w.focus(&app.focus, cx);
                }
                cx.notify();
            })),
        );
        let pane = view::stack()
            .flex_none()
            .mb_4()
            .child(controls)
            .when_some(editor, |r, e| r.child(e.render(cx)));
        if let Some((from, through)) = period {
            events.retain(|(m, _)| m.overlaps(from, through));
            let summary = view::row()
                .child(view::chip(format!(
                    "{} – {}",
                    fantasy::label_date(custom, from),
                    fantasy::label_date(custom, through)
                )))
                .child(
                    button("timeline-clear-period", tr("Clear")).on_click(cx.listener(
                        |app, _, w, cx| {
                            app.materials.explore.set_period(None);
                            w.focus(&app.focus, cx);
                            cx.notify();
                        },
                    )),
                );
            return (pane.child(summary), period);
        }
        if !self.open {
            return (pane, None);
        }
        let Some(start) = events.iter().find_map(|(m, _)| m.day) else {
            return (pane.child(label(tr("No dates to display."))), None);
        };
        let Some(month) = self
            .month
            .and_then(|d| Month::containing(d, events, custom))
            .filter(|m| m.counts.iter().any(|&n| n > 0))
            .or_else(|| Month::containing(start, events, custom))
        else {
            return (pane, None);
        };
        let selected = self.day.filter(|&day| {
            day >= month.first && day <= month.last && month.counts[month.index(day)] > 0
        });
        let goto = |target: Date| {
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
                    heading(month_title(custom, month.first))
                        .flex_1()
                        .text_center(),
                )
                .when_some(month.after, |r, next| {
                    r.child(button("cal-next", tr("Next")).on_click(goto(next)))
                }),
        );
        let weekdays: Vec<_> = match custom {
            Some(c) => c.weekdays().iter().map(String::as_str).collect(),
            None => ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                .into_iter()
                .map(tr)
                .collect(),
        };
        let columns = weekdays.len();
        grid = grid.child(
            div()
                .flex()
                .gap_1()
                .children(weekdays.into_iter().map(|name| {
                    label(name.to_owned())
                        .flex_1()
                        .min_w_0()
                        .text_center()
                        .truncate()
                })),
        );
        let offset = if custom.is_some() {
            fantasy::ordinal(month.first).unwrap_or_default() as usize % columns
        } else {
            month.first.weekday().to_monday_zero_offset() as usize
        };
        for week in 0..(offset + month.counts.len()).div_ceil(columns) {
            let mut row = div().flex().gap_1();
            for column in 0..columns {
                let date = (week * columns + column)
                    .checked_sub(offset)
                    .filter(|&index| index < month.counts.len())
                    .and_then(|index| fantasy::offset(month.first, index as i64));
                let Some(day) = date else {
                    row = row.child(div().flex_1());
                    continue;
                };
                let count = month.counts[month.index(day)];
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
                    .child((month.index(day) + 1).to_string());
                if count == 0 {
                    row = row.child(cell.text_color(color(MUTED)));
                } else {
                    row = row.child(
                        cell.id(("story-day", month.index(day) + 1))
                            .cursor_pointer()
                            .role(Role::Button)
                            .aria_label(format!("{} · {count}", fantasy::label_date(custom, day)))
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
        (
            pane.child(grid),
            Some(selected.map_or((month.first, month.last), |d| (d, d))),
        )
    }
}

impl State {
    pub(in crate::ui::library) fn story_clock(&mut self, clock: Clock) {
        self.calendar.clock = clock;
        self.set_period(None);
    }
    fn set_period(&mut self, range: Option<(Date, Date)>) {
        self.period_editor = None;
        self.calendar.open = false;
        (self.calendar.from, self.calendar.through) = range.unzip();
        self.reset_calendar();
    }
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
    fn saved_period_is_inclusive_survives_search_and_overlaps_spanning_entries() {
        let (a, b) = parse_period(" 1056-02-29 ", "1056-03-08").expect("leap day");
        let mut state = State::default();
        state.calendar.open = true;
        state.pages[3] = 42;
        state.set_period(Some((a, b)));
        state.calendar.reset();
        assert!(!state.calendar.open);
        assert_eq!(state.pages[3], 0);
        let serialized = serde_json::to_string(&state.calendar).expect("save");
        let saved: Calendar = serde_json::from_str(&serialized).expect("reload");
        assert_eq!(saved.period(), Some((a, b)));
        let mut entry = Material::new(Kind::Knowledge, "Crossing".into(), "Travelling".into());
        for (start, end, expected) in [
            ("1056-01-01", "1056-02-29", true),
            ("1056-01-01", "1056-03-10", true),
            ("1056-03-08", "1056-03-09", true),
            ("1056-03-09", "1056-03-10", false),
            ("1056-02-27", "1056-02-28", false),
        ] {
            entry.event_date = Some(start.into());
            entry.event_end = Some(end.into());
            assert_eq!(
                Moment::story(&entry).expect("date").overlaps(a, b),
                expected
            );
        }
        state.set_period(None);
        assert!(state.calendar.unfiltered());
    }
    #[test]
    fn reject_invalid_periods_and_load_old_calendar_views() {
        for (a, b) in [
            ("", "1056-03-01"),
            ("1055-02-29", "1056-03-01"),
            ("1056-03-02", "1056-03-01"),
            ("1056-3-1", "1056-03-01"),
        ] {
            assert!(parse_period(a, b).is_none());
        }
        assert!(parse_period("1056-03-01", "1056-03-01").is_some());
        let legacy: Calendar =
            serde_json::from_str(r#"{"bars":true,"open":false}"#).expect("old calendar");
        assert!(legacy.bars && legacy.unfiltered());
        assert!(legacy.shareable());
        for key in ["month", "day", "from", "through"] {
            let old: Calendar = serde_json::from_value(serde_json::json!({(key):"0000-01-01"}))
                .expect("local calendar epoch");
            assert!(!old.shareable());
        }
    }
    #[test]
    fn event_spans_cover_leap_days_and_the_calendar_skips_empty_years() {
        let mut entry = Material::new(Kind::Knowledge, "Voyage".into(), "Clue".into());
        entry.event_date = Some("1056-02-28".into());
        entry.event_end = Some("1056-03-02".into());
        let mut later = entry.clone();
        later.event_date = Some("1740-10-27".into());
        later.event_end = None;
        let events = [&entry, &later].map(|v| (Moment::new(v, None), v));
        let feb =
            Month::containing(events[0].0.day.expect("start"), &events, None).expect("February");
        assert_eq!(feb.counts[27..], [1, 1]);
        let march =
            Month::containing(feb.after.expect("still underway"), &events, None).expect("March");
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
#[cfg(test)]
mod citation_tests {
    use super::*;
    #[test]
    fn distinct_recordings_only_appear_on_cited_days_and_deduplicate_primary_line() {
        let item = Material::new(Kind::Knowledge, "Voyage".into(), "Clue".into());
        let mut events = Vec::new();
        let calendar = Calendar {
            clock: Clock::Recording,
            ..Calendar::default()
        };
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        let base = 1000.;
        let anchor = (base, session, id);
        calendar.append(
            &item,
            [
                (base + 5. * 86400., Uuid::new_v4(), id),
                anchor,
                anchor,
                (base + 1., session, Uuid::new_v4()),
                (f64::NAN, session, id),
            ]
            .into_iter(),
            &mut events,
        );
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].0.anchors.len(), 2);
        let (a, b) = events[0].0.dates().expect("recording");
        assert_eq!(b.duration_since(a).as_secs(), 1);
        assert_eq!(events[1].0.anchors.len(), 1);
        assert!(
            !events
                .iter()
                .any(|(e, _)| e.day == Some(store::day(base + 86400.)))
        );
    }
}

#[cfg(pwq_knowledge_capture)]
impl State {
    pub(in crate::ui::library) fn capture_month(&mut self) {
        self.story_clock(Clock::Story);
        self.calendar.open = true;
    }
}

#[cfg(test)]
mod custom_tests {
    use super::*;

    #[test]
    fn uneven_story_months_count_inclusive_spans_and_skip_empty_years() {
        let calendar = FantasyCalendar::parse("Tide", "Wind=42, Rain=1", "A,B,C")
            .expect("valid synthetic fixture");
        let mut item = Material::new(Kind::Knowledge, "Flood".into(), "Water".into());
        item.event_date = Some(fantasy::stored(Some(&calendar), "@1-1-42"));
        item.event_end = Some(fantasy::stored(Some(&calendar), "@2-1-2"));
        let mut later = item.clone();
        later.event_date = Some(fantasy::stored(Some(&calendar), "@2000-1-2"));
        later.event_end = None;
        let events =
            [&item, &later].map(|m| (Moment::story(m).expect("valid synthetic fixture"), m));
        let at =
            |d| Month::containing(d, &events, Some(&calendar)).expect("valid synthetic fixture");
        let wind = at(events[0].0.day.expect("valid synthetic fixture"));
        assert_eq!(wind.counts.len(), 42);
        assert_eq!(wind.counts[41], 1);
        let rain = at(wind.after.expect("valid synthetic fixture"));
        assert_eq!(rain.counts, vec![1]);
        assert_eq!(rain.before, Some(wind.last));
        let next = at(rain.after.expect("valid synthetic fixture"));
        assert_eq!(next.counts[..3], [1, 1, 0]);
        assert_eq!(next.after, events[1].0.day);
    }
}
