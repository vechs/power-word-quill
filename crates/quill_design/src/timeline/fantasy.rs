//! A fixed-length fantasy year projected onto the existing private day index.
//! The host owns day storage, real-world timestamps and localised date formatting.
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// A campaign-specific year and repeating week.
pub struct FantasyCalendar {
    name: String,
    months: Vec<(String, u8)>,
    weekdays: Vec<String>,
}

#[derive(Debug, PartialEq, Eq)]
/// A single day with its calendar-specific month label.
pub struct StoryDate<'a> {
    /// Zero-based year.
    pub year: u32,
    /// One-based month number.
    pub month: usize,
    /// Month name.
    pub name: &'a str,
    /// One-based day of month.
    pub day: u8,
    /// Days in the current month.
    pub length: u8,
}

impl StoryDate<'_> {
    /// Editable fantasy date including its disambiguating prefix.
    pub fn numeric(&self) -> String {
        format!("@{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// Human-readable date using the month name.
    pub fn label(&self) -> String {
        format!("{} {} {}", self.day, self.name, self.year)
    }
}

fn valid_name(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 48
        && value.trim() == value
        && !value.contains([',', '='])
        && !value.contains(char::is_control)
}

fn valid_names<'a>(names: impl Iterator<Item = &'a str>) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    names
        .into_iter()
        .all(|s| valid_name(s) && seen.insert(s.to_lowercase()))
}

impl FantasyCalendar {
    /// Accept "Dawn=32, Ember=40" and a comma-separated list of weekdays.
    pub fn parse(name: &str, months: &str, weekdays: &str) -> Option<Self> {
        if months.len() > 2048 || weekdays.len() > 600 {
            return None;
        }
        let calendar = Self {
            name: name.trim().into(),
            months: months
                .split(',')
                .map(|pair| {
                    let (label, count) = pair.split_once('=')?;
                    Some((label.trim().to_owned(), count.trim().parse().ok()?))
                })
                .collect::<Option<Vec<_>>>()?,
            weekdays: weekdays.split(',').map(|s| s.trim().to_owned()).collect(),
        };
        calendar.valid().then_some(calendar)
    }

    /// Check the specification after reading stored settings.
    pub fn valid(&self) -> bool {
        valid_name(&self.name)
            && (1..=24).contains(&self.months.len())
            && (1..=10).contains(&self.weekdays.len())
            && self.months.iter().all(|(_, days)| (1..=60).contains(days))
            && valid_names(self.months.iter().map(|(label, _)| label.as_str()))
            && valid_names(self.weekdays.iter().map(String::as_str))
    }

    /// Calendar name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Editable month list.
    pub fn month_spec(&self) -> String {
        self.months
            .iter()
            .map(|(m, n)| format!("{m}={n}"))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// Ordered weekday labels starting with day zero.
    pub fn weekdays(&self) -> &[String] {
        &self.weekdays
    }

    fn year_days(&self) -> u32 {
        self.months.iter().map(|(_, days)| u32::from(*days)).sum()
    }

    /// Day zero of the stored range is the start of fantasy year zero.
    pub fn date(&self, ordinal: u32) -> Option<StoryDate<'_>> {
        let total = self.year_days();
        let year = ordinal.checked_div(total)?;
        let mut remaining = ordinal % total;
        for (index, (name, length)) in self.months.iter().enumerate() {
            if remaining < u32::from(*length) {
                return Some(StoryDate {
                    year,
                    month: index + 1,
                    name,
                    day: remaining as u8 + 1,
                    length: *length,
                });
            }
            remaining -= u32::from(*length);
        }
        None
    }

    /// A prefix keeps unfinished fantasy dates distinct from Gregorian dates in old drafts.
    pub fn ordinal(&self, input: &str) -> Option<u32> {
        let mut parts = input.strip_prefix('@')?.split('-');
        let mut part = || {
            let s = parts.next()?;
            s.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| s.parse::<u32>().ok())
                .flatten()
        };
        let year = part()?;
        let month = part()?.checked_sub(1)? as usize;
        let day = part()?.checked_sub(1)?;
        if parts.next().is_some() || day >= u32::from(self.months.get(month)?.1) {
            return None;
        }
        let offset: u32 = self.months[..month]
            .iter()
            .map(|(_, days)| u32::from(*days))
            .sum();
        year.checked_mul(self.year_days())?
            .checked_add(offset)?
            .checked_add(day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_dates_round_trip_across_years_and_short_months() {
        let cal = FantasyCalendar::parse("Tide", "Moon=35, Sun=2, 雪=1", "A,B,C,D,E")
            .expect("valid synthetic fixture");
        assert_eq!(
            cal.date(35).expect("valid synthetic fixture").label(),
            "1 Sun 0"
        );
        assert_eq!(
            cal.date(38).expect("valid synthetic fixture").numeric(),
            "@0001-01-01"
        );
        for day in [0, 1, 34, 35, 37, 38, 145_008, 3_652_424] {
            assert_eq!(
                cal.ordinal(&cal.date(day).expect("valid synthetic fixture").numeric()),
                Some(day)
            );
        }
        for input in [
            "1-1-1",
            "@1-1-36",
            "@1-0-1",
            "@1-3-0",
            "@1-3-2",
            "@2-2-2-3",
            "@4294967295-1-2",
        ] {
            assert!(cal.ordinal(input).is_none());
        }
    }

    #[test]
    fn custom_calendars_bound_months_and_reject_ambiguous_labels() {
        for months in ["", "A=1, a=1", "A=61", "A=0", "A", "=12"] {
            assert!(FantasyCalendar::parse("Tide", months, "A").is_none());
        }
        for week in ["", "X,X", "a,b,c,d,e,f,g,h,i,j,k"] {
            assert!(FantasyCalendar::parse("Tide", "A=2", week).is_none());
        }
    }
}
