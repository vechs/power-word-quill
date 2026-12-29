//! In-memory projection of the current campaign's authorised story dates.
use super::*;
use quill_design::timeline::FantasyCalendar;

#[derive(Default)]
pub(super) struct Local {
    scope: [String; 4],
    pub(super) config: Option<FantasyCalendar>,
    editing: bool,
    invalid: bool,
    month: Option<u32>,
    day: Option<u32>,
}

impl Local {
    pub(super) fn reset(&mut self) {
        self.month = None;
        self.day = None;
    }
}

fn ordinal(day: &str) -> u32 {
    day_number(day) - 1
}

fn span(m: &Moment<'_>) -> Option<(u32, u32)> {
    let (a, b) = m.span()?;
    Some((ordinal(a), ordinal(b)))
}

impl App {
    fn calendar_scope(&self) -> [&str; 4] {
        [
            if self.demo { "demo" } else { "server" },
            s(&self.workspace, "user_id"),
            s(&self.workspace, "id"),
            s(&self.selected, "campaign_id"),
        ]
    }

    fn local_calendar(&self) -> Option<&Local> {
        let local = &self.knowledge.timeline.custom;
        (local.scope == self.calendar_scope()).then_some(local)
    }

    pub(super) fn calendar_config(&self) -> Option<&FantasyCalendar> {
        if self.tab != "Timeline" || self.knowledge.timeline.clock != Clock::Story {
            return None;
        }
        self.local_calendar()?.config.as_ref()
    }

    pub(in crate::knowledge) fn custom_label(&self, day: &str) -> Option<String> {
        let calendar = self.calendar_config()?;
        valid_date(day)
            .then(|| calendar.date(ordinal(day)))?
            .map(|date| date.label())
    }

    pub(super) fn calendar_action(&mut self, action: &str) {
        if self.tab != "Timeline" {
            return;
        }
        let scope = self.calendar_scope().map(str::to_owned);
        let t = &mut self.knowledge.timeline;
        if t.custom.scope != scope {
            t.custom = Local {
                scope,
                ..Default::default()
            };
        }
        let local = &mut t.custom;
        match action {
            "edit" => {
                local.editing = !local.editing;
                local.invalid = false;
                let values = local
                    .config
                    .as_ref()
                    .filter(|_| local.editing)
                    .map(|c| [c.name().to_owned(), c.month_spec(), c.weekdays().join(", ")])
                    .unwrap_or_default();
                for (key, val) in KEYS.into_iter().zip(values) {
                    self.set(key, val);
                }
            }
            "save" | "remove" if local.editing => {
                local.config = if action == "save" {
                    let [name, months, week] =
                        KEYS.map(|key| self.fields.get(key).map_or("", String::as_str));
                    let Some(calendar) = FantasyCalendar::parse(name, months, week) else {
                        local.invalid = true;
                        return;
                    };
                    Some(calendar)
                } else {
                    None
                };
                local.editing = false;
                local.reset();
                t.clock = Clock::Story;
                t.calendar = local.config.is_some();
                t.range = false;
                t.page = 0;
                for key in KEYS
                    .into_iter()
                    .chain(["k:month", "k:day", "k:from", "k:through"])
                {
                    self.fields.remove(key);
                }
            }
            _ if t.clock == Clock::Story && t.calendar && local.config.is_some() => {
                let Some((key, raw)) = action.split_once(':') else {
                    return;
                };
                let Some(index) = raw
                    .parse::<u32>()
                    .ok()
                    .filter(|n| *n <= ordinal("9999-12-31"))
                else {
                    return;
                };
                local.day = match key {
                    "month" => None,
                    "day" => (local.day != Some(index)).then_some(index),
                    _ => return,
                };
                local.month = Some(index);
                t.page = 0;
            }
            _ => {}
        }
    }

    pub(super) fn calendar_controls(&self) -> Node {
        let local = self.local_calendar();
        let editing = local.is_some_and(|l| l.editing);
        let config = local.and_then(|l| l.config.as_ref());
        let mut controls = vec![command("Custom calendar", "k:time:custom:edit").checked(editing)];
        if let Some(c) = config {
            controls.push(text("small", c.name()));
        }
        if editing {
            for (key, (label, hint)) in KEYS.into_iter().zip([
                ("Calendar name", "Lantern year"),
                ("Months", "Dawn=32, Ember=40, Frost=30"),
                ("Weekdays", "Sun, Moon, Star, Tide, Sky"),
            ]) {
                controls.push(labelled(
                    label,
                    field("textinput", key, self.get(key)).hint(hint),
                ));
            }
            controls.push(command("Save calendar", "k:time:custom:save").class("primary"));
            if config.is_some() {
                controls.push(command("Use Gregorian", "k:time:custom:remove"));
            }
            controls.push(caption(
                "small",
                "Only in this tab for this campaign. Reloading clears the calendar.",
            ));
            if local.is_some_and(|l| l.invalid) {
                controls.push(caption("small","Enter a calendar name, 1–24 unique months (Name=1–60) and 1–10 unique weekdays. Use at most 48 bytes per name."));
            }
        }
        group("row calendar-settings", controls)
    }
}

const KEYS: [&str; 3] = ["k:calendar-name", "k:calendar-months", "k:calendar-week"];

pub(super) fn range(
    cal: &FantasyCalendar,
    events: &mut Vec<Moment<'_>>,
    from: &str,
    through: &str,
) -> Option<String> {
    let convert = |s: &str| {
        if valid_date(s) {
            Some(ordinal(s))
        } else {
            cal.ordinal(s)
        }
    };
    let (a, b) = (convert(from)?, convert(through)?);
    if a > b || b > ordinal("9999-12-31") {
        return None;
    }
    events.retain(|m| span(m).is_some_and(|(x, y)| x <= b && y >= a));
    Some(format!(
        "{} – {}",
        cal.date(a)?.label(),
        cal.date(b)?.label()
    ))
}

/// Clip spans before counting. The grid never expands a long event into individual months.
pub(super) fn grid(
    cal: &FantasyCalendar,
    custom: &Local,
    events: &mut Vec<Moment<'_>>,
) -> Option<Node> {
    let anchor = custom
        .month
        .filter(|n| {
            events
                .iter()
                .filter_map(span)
                .any(|(a, b)| a <= *n && *n <= b)
        })
        .or_else(|| span(events.first()?).map(|(a, _)| a))?;
    let date = cal.date(anchor)?;
    let first = anchor + 1 - u32::from(date.day);
    let end = first + u32::from(date.length);
    let mut counts = vec![0usize; date.length as usize];
    let mut prev = None;
    let mut next = None;
    for (a, b) in events.iter().filter_map(span) {
        if a < first {
            prev = prev.max(Some(b.min(first - 1)));
        }
        if b >= end {
            next = Some(next.unwrap_or(u32::MAX).min(a.max(end)));
        }
        for n in a.max(first)..=b.min(end - 1) {
            counts[(n - first) as usize] += 1;
        }
    }
    let selected = custom
        .day
        .filter(|n| (first..end).contains(n) && counts[(*n - first) as usize] > 0);
    let (a, b) = selected.map_or((first, end - 1), |n| (n, n));
    events.retain(|m| span(m).is_some_and(|(x, y)| x <= b && y >= a));
    let nav = |label, n: Option<u32>| {
        command(
            label,
            format!("k:time:custom:month:{}", n.unwrap_or_default()),
        )
        .disabled(n.is_none())
    };
    let heading = group(
        "row story-month",
        vec![
            nav("Previous month", prev),
            text("h3", format!("{} {}", date.name, date.year)),
            nav("Next month", next),
        ],
    );
    let week = cal.weekdays();
    let mut rows = vec![group(
        "row story-week",
        week.iter().map(|w| text("small", w)).collect(),
    )];
    let offset = first as usize % week.len();
    let mut cells = vec![text("small", ""); offset];
    for (i, count) in counts.into_iter().enumerate() {
        let n = first + i as u32;
        let day = i + 1;
        cells.push(if count == 0 {
            text("small", day.to_string())
        } else {
            button(
                format!("{day}  ● {count}"),
                format!("k:time:custom:day:{n}"),
            )
            .hint(format!(
                "{day} {} {} · {count} {}",
                date.name,
                date.year,
                if count == 1 { "event" } else { "events" }
            ))
            .checked(selected == Some(n))
        });
    }
    cells.resize(cells.len().next_multiple_of(week.len()), text("small", ""));
    rows.extend(
        cells
            .chunks(week.len())
            .map(|row| group("row story-week", row.to_vec())),
    );
    Some(group(
        "story-calendar",
        vec![heading, group("story-grid", rows)],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clicks(node: &Node) -> usize {
        usize::from(node.action.starts_with("k:time:pick:"))
            + node.children.iter().map(clicks).sum::<usize>()
    }

    #[test]
    fn local_projection_tracks_only_visible_spans_and_current_campaign() {
        let mut app = App {
            tab: "Timeline".into(),
            workspace: json!({"id":"w","user_id":"me"}),
            selected: json!({"campaign_id":"c"}),
            items: vec![
                json!({"id":"a","kind":"knowledge","event_date":"0000-02-01","event_end":"0000-02-03"}),
                json!({"id":"b","kind":"knowledge","event_date":"0000-02-02"}),
                json!({"id":"c","kind":"knowledge","event_date":"0000-02-08"}),
                json!({"id":"d","kind":"knowledge","session":"x","line":"y","time":"2025-04-02T12:00:00"}),
            ],
            ..Default::default()
        };
        let before = app.items.clone();
        app.calendar_action("edit");
        app.set(KEYS[0], "Lantern");
        app.set(KEYS[1], "Dawn=32,Ember=40");
        app.set(KEYS[2], "Sun, Sun");
        app.calendar_action("save");
        assert!(app.calendar_config().is_none());
        app.set(KEYS[2], "Sun, Moon");
        app.calendar_action("save");
        assert_eq!(app.custom_label("0000-02-02").as_deref(), Some("1 Ember 0"));
        assert_eq!(clicks(&app.knowledge_view()), 1);
        app.calendar_action("month:32");
        assert_eq!(clicks(&app.knowledge_view()), 3);
        app.calendar_action("day:32");
        assert_eq!(clicks(&app.knowledge_view()), 2);
        app.timeline_action("range", "");
        app.set("k:from", "@0000-02-02");
        app.set("k:through", "@0000-02-02");
        assert_eq!(clicks(&app.knowledge_view()), 1);
        app.timeline_action("recording", "");
        assert_eq!(clicks(&app.knowledge_view()), 1);
        assert!(app.custom_label("2025-04-02").is_none());
        assert_eq!(before, app.items);
        assert!(app.effects.is_empty());
        app.timeline_action("story", "");
        app.calendar_action("edit");
        app.set(KEYS[0], "Pending");
        app.workspace["user_id"] = json!("other");
        assert!(!format!("{:?}", app.knowledge_view()).contains("Pending"));
        app.workspace["user_id"] = json!("me");
        app.selected["campaign_id"] = json!("other");
        assert!(app.calendar_config().is_none());
        app.calendar_action("edit");
        assert!(app.get(KEYS[0]).is_empty());
    }
}
