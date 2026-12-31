//! Project only visible Knowledge entries, linked notes and cited recording times.
use super::*;
mod fantasy;
use quill_design::Glyph;
use quill_design::timeline::{Clock, ORDER, PAGE_SIZE, compare, overlaps, valid_date};
use std::collections::BTreeMap;

fn related(x: &Value, y: &Value) -> bool {
    arr(x, "related").contains(&y["id"])
}

#[derive(Default)]
pub(super) struct Timeline {
    clock: Clock,
    reverse: bool,
    bars: bool,
    calendar: bool,
    custom: fantasy::Local,
    range: bool,
    filters: bool,
    subjects: [String; 2],
    both: bool,
    selected: Option<(String, String)>,
    pub(super) page: usize,
}

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
fn month_label(day: &str) -> &'static str {
    day.get(5..7)
        .and_then(|m| m.parse::<usize>().ok())
        .and_then(|i| MONTHS.get(i.checked_sub(1)?))
        .copied()
        .unwrap_or_default()
}
pub(super) fn day_label(day: &str) -> String {
    if !valid_date(day) {
        return "Undated".into();
    }
    format!("{} {}", &day[8..], &month_label(day)[..3])
}
fn day_number(day: &str) -> u32 {
    // Only called on a validated YYYY-MM-DD. A leap day ends February.
    let prev = day[..4].parse::<u32>().unwrap_or_default();
    let m = day[5..7].parse::<u32>().unwrap_or_default();
    let d = day[8..].parse::<u32>().unwrap_or_default();
    let leap = prev.is_multiple_of(4) && (!prev.is_multiple_of(100) || prev.is_multiple_of(400));
    let before = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][m as usize - 1];
    365 * prev + prev.div_ceil(4) - prev.div_ceil(100)
        + prev.div_ceil(400)
        + before
        + u32::from(leap && m > 2)
        + d
}

struct Moment<'a> {
    item: &'a Value,
    day: Option<&'a str>,
    end: Option<&'a str>,
    time: Option<&'a str>,
    label: &'static str,
}
impl<'a> Moment<'a> {
    fn key(&self) -> (Option<&'a str>, Option<&'a str>, &'a str) {
        (self.day, self.time, s(self.item, "id"))
    }
    fn span(&self) -> Option<(&'a str, &'a str)> {
        Some((self.day?, self.end.or(self.day)?))
    }
    fn append(item: &'a Value, clock: Clock, events: &mut Vec<Self>) {
        let start = s(item, "event_date");
        if clock != Clock::Recording && valid_date(start) {
            let end = s(item, "event_end");
            events.push(Self {
                item,
                day: Some(start),
                end: (valid_date(end) && end > start).then_some(end),
                time: None,
                label: "Event date",
            });
            return;
        }
        if clock == Clock::Story {
            return;
        }
        let mut times = BTreeMap::new();
        if item["session"].is_string() {
            for source in std::iter::once(item).chain(arr(item, "citations")) {
                let time = s(source, "time");
                if !source["line"].is_string() || time.is_empty() {
                    continue;
                }
                // Some server feeds carry a clock alone. Never infer a date from an edit or a login.
                let day = time.get(..10).filter(|s| valid_date(s));
                times.entry(day).or_insert(time);
                if clock == Clock::Mixed {
                    break;
                }
            }
        }
        if times.is_empty() && clock == Clock::Mixed {
            events.push(Self {
                item,
                day: None,
                end: None,
                time: None,
                label: "Undated",
            });
        }
        events.extend(times.into_iter().map(|(day, time)| Self {
            item,
            day,
            end: None,
            time: Some(time),
            label: "Source transcript",
        }));
    }
}

fn linked<'a>(items: &'a [Value], visible: &HashSet<&str>) -> HashSet<&'a str> {
    let mut set = HashSet::new();
    for item in items {
        let id = s(item, "id");
        for other in arr(item, "related").iter().filter_map(Value::as_str) {
            if other != id && visible.contains(other) {
                set.extend([id, other]);
            }
        }
    }
    set
}

impl App {
    pub(super) fn timeline_action(&mut self, action: &str, value: &str) {
        if let Some(action) = action.strip_prefix("custom:") {
            return self.calendar_action(action);
        }
        // The compact clock selector dispatches the same commands as the segment buttons.
        let action = if action == "clock" {
            match value {
                "all" | "story" | "recording" => value,
                _ => return,
            }
        } else {
            action
        };
        let t = &mut self.knowledge.timeline;
        if matches!(
            action,
            "calendar" | "range" | "clear" | "first" | "second" | "either" | "both"
        ) {
            t.custom.reset();
        }
        if matches!(action, "story" | "all" | "recording")
            && t.custom.config.is_some()
            && (action == "story") != (t.clock == Clock::Story)
        {
            t.calendar = false;
            t.range = false;
            t.custom.reset();
            self.fields.remove("k:from");
            self.fields.remove("k:through");
        }
        match action {
            "order" => t.reverse = value == "Newest first",
            "all" => t.clock = Clock::Mixed,
            "story" => t.clock = Clock::Story,
            "recording" => t.clock = Clock::Recording,
            "filters" => {
                t.filters = !t.filters;
                return;
            }
            "clear" => {
                t.subjects = Default::default();
                t.calendar = false;
                t.range = false;
                t.both = false;
                t.page = 0;
                for key in ["k:day", "k:month", "k:from", "k:through"] {
                    self.set(key, "");
                }
                return;
            }
            "either" => t.both = false,
            "both" => t.both = true,
            "first" | "second" => t.subjects[usize::from(action == "second")] = value.to_string(),
            "bars" => {
                t.bars = !t.bars;
                return;
            }
            "calendar" => {
                t.calendar = !t.calendar;
                t.range = false;
            }
            "range" => {
                t.range = !t.range;
                t.calendar = false;
            }
            "apply" => {}
            "next" => {
                t.page = t.page.saturating_add(1);
                return;
            }
            "prev" => {
                t.page = t.page.saturating_sub(1);
                return;
            }
            _ => {
                let Some((command, id)) = action.split_once(':') else {
                    return;
                };
                let (day, id) = if command == "pick" {
                    let Some(pair) = id.split_once(':') else {
                        return;
                    };
                    pair
                } else {
                    ("", id)
                };
                if !self.items.iter().any(|v| v["id"] == id) {
                    return;
                }
                match command {
                    "pick" => {
                        t.selected = Some((day.into(), id.into()));
                        return;
                    }
                    "graph" => {
                        self.knowledge_action(&format!("k:node:{id}"), "");
                        self.go("Graph");
                        return;
                    }
                    "linked" if self.role() != "viewer" => {
                        self.new_note("", "");
                        if self.modal == "n:edit" {
                            self.set("n:kind", "knowledge");
                            self.set("n:category", "Event");
                            self.set(&format!("n:related:{id}"), true);
                        }
                        return;
                    }
                    _ => return,
                }
            }
        }
        t.page = 0;
    }
    fn timeline_inspector(&self, item: &Value) -> Node {
        let id = s(item, "id");
        let mut content = vec![
            caption("small", "At this point in the story"),
            text("h2", s(item, "title")),
            text("p", excerpt(item)),
        ];
        let mut sources = vec![];
        if self.demo {
            for src in arr(item, "sources") {
                sources.push(text(
                    "small",
                    format!("{} · {}", origin(item, true), s(src, "label")),
                ));
            }
        }
        if item["session"].is_string() && self.selected["access"]["transcript"] != false {
            let citations = arr(item, "citations");
            let anchors = if citations.is_empty() {
                std::slice::from_ref(item)
            } else {
                citations
            };
            for line in anchors.iter().filter(|v| v["line"].is_string()) {
                let label = format!("Source · {}", s(line, "time"));
                sources.push(if self.demo {
                    text("small", label)
                } else {
                    button(label, format!("n:source:{id}:{}", s(line, "line")))
                });
            }
        }
        if !sources.is_empty() {
            content.extend([node("hr"), caption("h3", "Sources")]);
            content.extend(sources);
        }
        if self.role() != "viewer" {
            content.push(command("New linked event", format!("k:time:linked:{id}")));
        }
        let links = self
            .items
            .iter()
            .filter(|v| *v != item && (related(item, v) || related(v, item)))
            .take(8)
            .map(|v| {
                button(s(v, "title"), format!("read:{}", s(v, "id")))
                    .glyph(collection_glyph(collection_name(collection(v))).path())
            })
            .collect();
        content.extend([
            row(links),
            node("hr"),
            tool_command(quill_design::tools::Tool::ReadEntry, format!("read:{id}"))
                .class("primary"),
            command("Explore connections", format!("k:time:graph:{id}")).glyph(Glyph::Graph.path()),
        ]);
        content.extend(self.link_editor(item));
        group("story-inspector", content)
    }

    pub(super) fn timeline_view(&self, items: &[&Value], visible: &HashSet<&str>) -> Node {
        let t = &self.knowledge.timeline;
        let mut events = vec![];
        let links = linked(&self.items, visible);
        let subjects = t
            .subjects
            .iter()
            .filter_map(|id| self.items.iter().find(|v| v["id"] == *id))
            .collect::<Vec<_>>();
        for &item in items {
            if subjects.is_empty() {
                if item["kind"] != "knowledge" && !links.contains(s(item, "id")) {
                    continue;
                }
            } else {
                let mut matches = subjects
                    .iter()
                    .map(|other| *other == item || related(item, other) || related(other, item));
                if !(if t.both {
                    matches.all(|v| v)
                } else {
                    matches.any(|v| v)
                }) {
                    continue;
                }
            }
            Moment::append(item, t.clock, &mut events);
        }
        events.sort_by(|a, b| compare(a.key(), b.key(), t.reverse));
        let mut more = vec![];
        let mut date_summary = String::new();
        let custom = self.calendar_config();
        let mut grid = None;
        if let Some(cal) = custom
            && t.calendar
        {
            grid = fantasy::grid(cal, &t.custom, &mut events);
        } else if t.calendar {
            let mut months = std::collections::BTreeSet::new();
            for event in &events {
                if let Some((from, through)) = event.span() {
                    for day in [from, through] {
                        months.insert(&day[..7]);
                    }
                }
            }
            let month = self.get("k:month");
            let choices = std::iter::once(("".into(), "All months".into()))
                .chain(
                    months
                        .iter()
                        .map(|m| (m.to_string(), format!("{} {}", month_label(m), &m[..4]))),
                )
                .collect();
            more.push(
                select("k:month", month, choices)
                    .action("k:time:apply")
                    .hint("Month"),
            );
            if months.contains(month) {
                let mut days = vec![];
                for n in 1..=31 {
                    let day = format!("{month}-{n:02}");
                    if !valid_date(&day) {
                        continue;
                    }
                    let active = events.iter().any(|e| {
                        e.span()
                            .is_some_and(|(a, b)| overlaps(a, b, day.as_str(), day.as_str()))
                    });
                    days.push((day, active));
                }
                let selected = self.get("k:day");
                let day = days
                    .iter()
                    .find(|(d, a)| *a && d == selected)
                    .map(|_| selected);
                let choices = std::iter::once(("".into(), "All days".into()))
                    .chain(
                        days.into_iter()
                            .filter(|(_, a)| *a)
                            .map(|(d, _)| (d.clone(), day_label(&d))),
                    )
                    .collect();
                let day = day.unwrap_or_default();
                more.push(
                    select("k:day", day, choices)
                        .action("k:time:apply")
                        .hint("Day"),
                );
                date_summary = if day.is_empty() {
                    month.to_owned()
                } else {
                    day.to_owned()
                };
                events.retain(|e| {
                    e.span().is_some_and(|(a, b)| {
                        if day.is_empty() {
                            overlaps(&a[..7], &b[..7], month, month)
                        } else {
                            overlaps(a, b, day, day)
                        }
                    })
                });
            }
        } else if t.range {
            let (from, through) = (self.get("k:from"), self.get("k:through"));
            let input = |key: &str, value: &str| {
                if custom.is_some() {
                    field("textinput", key, value).hint("@0012-02-35")
                } else {
                    field("date", key, value)
                }
            };
            more.extend([
                labelled("From", input("k:from", from)),
                labelled("Through", input("k:through", through)),
                command("Apply dates", "k:time:apply"),
            ]);
            if let Some(cal) = custom {
                if let Some(summary) = fantasy::range(cal, &mut events, from, through) {
                    date_summary = summary;
                } else if !from.is_empty() || !through.is_empty() {
                    more.push(caption("small", "Choose a valid date range."));
                }
            } else if valid_date(from) && valid_date(through) && from <= through {
                date_summary = format!("{from} – {through}");
                events.retain(|v| v.span().is_some_and(|(a, b)| overlaps(a, b, from, through)));
            } else if !from.is_empty() || !through.is_empty() {
                more.push(caption("small", "Choose a valid date range."));
            }
        }
        let last = events.len().saturating_sub(1) / PAGE_SIZE;
        let current = t.page.min(last);
        let page = &events[current * PAGE_SIZE..events.len().min((current + 1) * PAGE_SIZE)];
        let month = page.first().and_then(|m| m.day).map_or_else(
            || "Timeline".into(),
            |day| {
                custom
                    .and_then(|cal| cal.date(day_number(day) - 1))
                    .map_or_else(
                        || format!("{} {}", month_label(day), &day[..4]),
                        |date| format!("{} {}", date.name, date.year),
                    )
            },
        );
        let title = if self.compact {
            month
        } else {
            format!("{} · {}", month, s(&self.selected, "campaign"))
        };
        let mut header = vec![text("h2", title)];
        if last > 0 {
            header.extend([
                command("Previous", "k:time:prev").disabled(current == 0),
                command("Next", "k:time:next").disabled(current == last),
            ]);
        }
        header.push(
            select(
                "k:order",
                ORDER[usize::from(t.reverse)],
                ORDER.map(|v| (v.into(), self.message(v).to_owned())).into(),
            )
            .action("k:time:order")
            .hint("Order"),
        );
        let count = subjects.len() + usize::from(!date_summary.is_empty());
        let mut filters = vec![
            command("Date range", "k:time:range").checked(t.range),
            command("Clear filters", "k:time:clear"),
        ];
        if t.filters {
            for (i, name) in ["first", "second"].into_iter().enumerate() {
                let choices = std::iter::once(("".into(), "All entries".into()))
                    .chain(
                        self.items
                            .iter()
                            .map(|item| (s(item, "id").to_owned(), s(item, "title").to_owned())),
                    )
                    .collect();
                let label = if i == 0 {
                    "First linked entry"
                } else {
                    "Second linked entry"
                };
                filters.push(labelled(
                    label,
                    select(&format!("k:{name}"), &t.subjects[i], choices)
                        .action(format!("k:time:{name}"))
                        .hint(label),
                ));
            }
            if subjects.len() == 2 {
                filters.extend([
                    command("Either", "k:time:either").checked(!t.both),
                    command("Both", "k:time:both").checked(t.both),
                ]);
            }
        }
        let mut clocks = Clock::CHOICES
            .into_iter()
            .zip(["k:time:all", "k:time:story", "k:time:recording"])
            .map(|((clock, label), action)| command(label, action).checked(t.clock == clock))
            .collect::<Vec<_>>();
        clocks.push(command("Timeline bars", "k:time:bars").checked(t.bars));
        if custom.is_some() {
            clocks.push(command("Calendar", "k:time:calendar").checked(t.calendar));
        } else {
            filters.insert(
                0,
                command("Filter by month", "k:time:calendar").checked(t.calendar),
            );
        }
        let clock_options = Clock::CHOICES
            .into_iter()
            .zip(["all", "story", "recording"]);
        if self.compact {
            let current = clock_options
                .clone()
                .find(|((clock, _), _)| *clock == t.clock)
                .map_or("all", |(_, code)| code);
            header.push(
                select(
                    "k:clock",
                    current,
                    clock_options
                        .map(|((_, label), key)| (key.into(), self.message(label).to_owned()))
                        .collect(),
                )
                .action("k:time:clock")
                .hint("Dates"),
            );
        }
        header.push(
            button(
                format!("{} · {count}", self.message("Filters")),
                "k:time:filters",
            )
            .checked(t.filters),
        );
        if !date_summary.is_empty() {
            header.push(text("small", date_summary));
        }
        let mut list = vec![group("row timeline-header", header)];
        if self.compact {
            if t.filters {
                filters.splice(0..0, clocks.into_iter().skip(Clock::CHOICES.len()));
                filters.push(self.calendar_controls());
            }
        } else {
            list.extend([self.calendar_controls(), row(clocks)]);
        }
        if t.filters {
            filters.extend(more);
            filters.push(command("Done", "k:time:filters").class("primary"));
            list.push(group("row time-filters", filters));
        }
        list.extend(grid);
        let selected = page
            .iter()
            .find(|event| {
                t.selected.as_ref().is_some_and(|(day, id)| {
                    event.item["id"] == *id && event.day.unwrap_or_default() == day
                })
            })
            .or_else(|| {
                page.iter().find(|e| {
                    t.selected
                        .as_ref()
                        .is_some_and(|(_, id)| e.item["id"] == *id)
                })
            })
            .or_else(|| page.first());
        let min = page.iter().filter_map(|e| e.day).min().map(day_number);
        let max = page
            .iter()
            .filter_map(|e| e.end.or(e.day))
            .max()
            .map(day_number);
        let mut timeline = vec![];
        for e in page {
            let item = e.item;
            let id = s(item, "id");
            let mut card = self.knowledge_card(item, visible, t.bars);
            card.action = format!("k:time:pick:{}:{id}", e.day.unwrap_or_default());
            card.checked = selected.is_some_and(|m| std::ptr::eq(e, m));
            let date_label = |d: &str| {
                self.custom_label(d)
                    .unwrap_or_else(|| format!("{} {}", day_label(d), &d[..4]))
            };
            let mut dates = vec![text(
                "timestamp",
                e.day.map_or_else(|| "Undated".into(), date_label),
            )];
            if let Some(d) = e.end {
                dates.push(text("small", format!("→ {}", date_label(d))));
            }
            if e.day.is_some() || e.time.is_some() {
                dates.push(caption("small", e.label));
            }
            if let Some(time) = e.time {
                dates.push(text("small", time));
            }
            let mut class = format!("event tint-{}", collection(item));
            if t.bars
                && let (Some((start, end)), Some(min), Some(max)) = (e.span(), min, max)
            {
                let size = max - min + 1;
                let left = (day_number(start) - min) * 24 / size;
                let right = ((day_number(end) - min + 1) * 24).div_ceil(size);
                class.push_str(&format!(" bar bar-left-{left} bar-span-{}", right - left));
            }
            timeline.push(group(&class, vec![group("moment", dates), card]));
        }
        if timeline.is_empty() {
            timeline.push(caption("p", "No matches"));
        }
        list.push(group("moments", timeline));
        let mut body = vec![group("story", list)];
        if let Some(selected) = selected {
            body.push(self.timeline_inspector(selected.item));
        }
        group("timeline-page", body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clocks_keep_story_dates_separate_from_citation_times() {
        let item = json!({"session":"S", "line":"L", "time":"19:12:21", "event_date":"2024-02-29", "event_end":"2024-03-01"});
        let mut events = vec![];
        Moment::append(&item, Clock::Mixed, &mut events);
        assert_eq!(events[0].span(), Some(("2024-02-29", "2024-03-01")));
        Moment::append(&item, Clock::Recording, &mut events);
        assert_eq!(events[1].day, None);
        assert_eq!(events[1].time, Some("19:12:21"));
        assert_eq!(day_number("2024-03-01") - day_number("2024-02-28"), 2);
        assert_eq!(day_number("2025-01-01") - day_number("2024-12-31"), 1);
        assert_eq!(day_label("2026-18-01"), "Undated");
    }
    #[test]
    fn hidden_targets_and_self_links_do_not_promote_unlinked_notes() {
        let items = vec![
            json!({"id":"n", "related":["n", "private"]}),
            json!({"id":"a", "related":["b"]}),
            json!({"id":"b"}),
        ];
        assert_eq!(
            linked(&items, &HashSet::from(["n", "a", "b"])),
            HashSet::from(["a", "b"])
        );
    }

    #[test]
    fn repeated_recording_citations_select_the_clicked_day() {
        let mut app = App {
            tab: "Timeline".into(),
            items: vec![json!({"id":"doc:a","kind":"knowledge","session":"S",
                "citations":[{"line":"a","time":"2024-02-29T15:33:22"},{"line":"b","time":"2024-03-01T10:20:31"}]})],
            ..Default::default()
        };
        fn checked(node: &Node) -> Option<&str> {
            if node.checked && node.action.starts_with("k:time:pick:") {
                return Some(&node.action);
            }
            node.children.iter().find_map(checked)
        }
        app.knowledge_action("k:time:recording", "");
        assert_eq!(
            checked(&app.knowledge_view()),
            Some("k:time:pick:2024-02-29:doc:a")
        );
        let clicked = "k:time:pick:2024-03-01:doc:a";
        app.knowledge_action(clicked, "");
        assert_eq!(checked(&app.knowledge_view()), Some(clicked));
    }

    #[test]
    fn compact_date_source_is_limited_to_clock_choices() {
        let mut app = App {
            tab: "Timeline".into(),
            compact: true,
            ..Default::default()
        };
        for (key, clock) in [
            ("story", Clock::Story),
            ("recording", Clock::Recording),
            ("filters", Clock::Recording),
            ("all", Clock::Mixed),
        ] {
            app.knowledge_action("k:time:clock", key);
            assert_eq!(app.knowledge.timeline.clock, clock);
            assert!(!app.knowledge.timeline.filters);
        }
    }

    #[test]
    fn periods_and_subjects_filter_only_authorised_links() {
        let mut app = App {
            tab: "Timeline".into(),
            items: vec![
                json!({"id":"a","kind":"knowledge","event_date":"2024-02-01","event_end":"2024-02-29","related":["b","X"]}),
                json!({"id":"b","kind":"knowledge","event_date":"2024-03-03"}),
                json!({"id":"c","kind":"knowledge","event_date":"2024-03-02"}),
            ],
            ..Default::default()
        };
        let count = |app: &App| {
            let mut result = vec![];
            fn count_in(n: &Node, out: &mut Vec<String>) {
                if n.action.starts_with("k:time:pick:") {
                    out.push(n.action.clone())
                }
                for child in &n.children {
                    count_in(child, out)
                }
            }
            count_in(&app.knowledge_view(), &mut result);
            result
        };
        app.knowledge_action("k:time:first", "a");
        assert_eq!(
            count(&app),
            ["k:time:pick:2024-02-01:a", "k:time:pick:2024-03-03:b"]
        );
        app.knowledge_action("k:time:range", "");
        app.set("k:from", "2024-02-29");
        app.set("k:through", "2024-03-02");
        assert_eq!(count(&app), ["k:time:pick:2024-02-01:a"]);
        app.knowledge_action("k:time:clear", "");
        assert_eq!(count(&app).len(), 3);
        assert!(app.get("k:through").is_empty());
        app.knowledge_action("k:time:linked:X", "");
        assert!(app.modal.is_empty());
    }
}
