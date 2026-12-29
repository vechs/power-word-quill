//! The private book stores Gregorian dates even when a campaign uses another calendar.
use super::*;
use jiff::civil::{Date, date};
use quill_design::timeline::{Clock, FantasyCalendar};

const EPOCH: Date = date(0, 1, 1);

pub(super) fn ordinal(day: Date) -> Option<u32> {
    u32::try_from(day.duration_since(EPOCH).as_secs() / 86_400).ok()
}

pub(super) fn offset(day: Date, days: i64) -> Option<Date> {
    day.checked_add(jiff::SignedDuration::from_hours(days.checked_mul(24)?))
        .ok()
}

pub(super) fn stored(calendar: Option<&FantasyCalendar>, input: &str) -> String {
    calendar
        .and_then(|c| c.ordinal(input))
        .and_then(|n| offset(EPOCH, i64::from(n)))
        .map_or_else(|| input.to_owned(), |date| date.to_string())
}

pub(super) fn editable(calendar: Option<&FantasyCalendar>, date: Date) -> String {
    calendar
        .and_then(|c| c.date(ordinal(date)?))
        .map_or_else(|| date.to_string(), |d| d.numeric())
}

pub(super) fn label_date(calendar: Option<&FantasyCalendar>, date: Date) -> String {
    calendar
        .and_then(|c| c.date(ordinal(date)?))
        .map_or_else(|| date.to_string(), |d| d.label())
}

impl Book {
    pub(super) fn fantasy(&self) -> Option<&FantasyCalendar> {
        self.story_calendar.as_ref().filter(|c| c.valid())
    }
    pub(super) fn story_range(&self, item: &Material) -> Option<String> {
        let Some(c) = self.fantasy().filter(|_| item.author.is_none()) else {
            return item.date_range();
        };
        let first = label_date(Some(c), item.event_date.as_ref()?.parse().ok()?);
        Some(
            item.event_end
                .as_ref()
                .and_then(|s| s.parse().ok())
                .map_or_else(
                    || first.clone(),
                    |d| format!("{first} → {}", label_date(Some(c), d)),
                ),
        )
    }
}

pub(super) struct Setup {
    name: Field,
    months: Field,
    week: Field,
    invalid: bool,
}

impl Setup {
    fn new(c: Option<&FantasyCalendar>, cx: &mut Context<Desktop>) -> Self {
        Self {
            name: field(c.map_or("", FantasyCalendar::name), cx),
            months: field(c.map_or_else(String::new, FantasyCalendar::month_spec), cx),
            week: field(c.map_or_else(String::new, |c| c.weekdays().join(", ")), cx),
            invalid: false,
        }
    }
}

impl Desktop {
    pub(super) fn story_setup(&self, cx: &Context<Self>) -> Div {
        let m = &self.materials;
        let campaign = m.campaign;
        let generation = m.book.generation();
        let c = m.book.fantasy();
        let mut bar = view::row().child(
            choice(
                "story-setup",
                tr("Custom calendar"),
                m.calendar_setup.is_some(),
            )
            .on_click(cx.listener(move |app, _, w, cx| {
                let m = &mut app.materials;
                if m.calendar_setup.take().is_none() {
                    m.calendar_setup = Some(Setup::new(m.book.fantasy(), cx));
                } else {
                    w.focus(&app.focus, cx);
                }
                cx.notify();
            })),
        );
        if let Some(c) = c {
            bar = bar.child(view::chip(c.name().to_owned()));
        }
        let Some(setup) = &m.calendar_setup else {
            return bar;
        };
        let save = |reset| {
            cx.listener(move |app, _: &ClickEvent, w, cx| {
                let m = &mut app.materials;
                let Some(editor) = &mut m.calendar_setup else {
                    return;
                };
                let Some(path) = m.path.as_deref() else {
                    return;
                };
                if campaign != m.campaign
                    || campaign != app.active
                    || generation != m.book.generation()
                {
                    return;
                }
                let calendar = if reset {
                    None
                } else {
                    let Some(c) = FantasyCalendar::parse(
                        editor.name.read(cx).as_str(),
                        editor.months.read(cx).as_str(),
                        editor.week.read(cx).as_str(),
                    ) else {
                        editor.invalid = true;
                        cx.notify();
                        return;
                    };
                    Some(c)
                };
                if m.edit.is_some() || m.book.drafts.iter().any(Option::is_some) {
                    app.error =
                        Some(tr("Finish the current notebook or knowledge draft first.").into());
                } else if m
                    .book
                    .change(path, |b| b.story_calendar = calendar)
                    .is_err()
                {
                    app.error =
                        Some(tr("Could not save the draft. Check the campaign folder.").into());
                } else {
                    m.calendar_setup = None;
                    m.explore.story_clock(Clock::Story);
                    w.focus(&app.focus, cx);
                }
                cx.notify();
            })
        };
        view::stack()
            .child(bar)
            .child(label(tr(
                "Name up to 24 months of 1–60 days and 1–10 weekdays. Use unique names.",
            )))
            .child(input("story-name", &setup.name, tr("Calendar name")))
            .child(input(
                "story-months",
                &setup.months,
                "Dawn=32, Ember=40, Frost=30",
            ))
            .child(input(
                "story-week",
                &setup.week,
                "Sun, Moon, Star, Tide, Sky",
            ))
            .when(setup.invalid, |d| {
                d.child(label(tr("Check the calendar names and lengths.")))
            })
            .child(
                view::row()
                    .child(button("story-save", tr("Save calendar")).on_click(save(false)))
                    .when(c.is_some(), |r| {
                        r.child(button("story-reset", tr("Use Gregorian")).on_click(save(true)))
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_dates_preserve_the_original_day_and_unfinished_drafts() {
        let c = FantasyCalendar::parse("Sea", "Tide=50, Reef=1", "A,B")
            .expect("valid synthetic fixture");
        let iso = stored(Some(&c), "@0001-1-50");
        assert_eq!(iso, "0000-04-10");
        assert_eq!(
            editable(Some(&c), iso.parse().expect("valid synthetic fixture")),
            "@0001-01-50"
        );
        for date in ["@0001-02-02", "@0001-", "1088-03-02", "@4000000-1-1"] {
            assert_eq!(stored(Some(&c), date), date);
        }
    }
}
