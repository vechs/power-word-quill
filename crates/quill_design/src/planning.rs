//! Session plans are ordinary private Notebook drafts. No background publication.
use std::ops::Range;

/// A portable template used by all hosts. The date includes a UTC offset.
pub const TEMPLATE: &str = "When: YYYY-MM-DD HH:MM +00:00\n\n## Objectives\n- [ ] Open the session\n- [ ] Follow up a lead\n- [ ] Share handouts\n\n## Attendance\n\n## Opening scene\n\n## Unresolved leads\n\n## People and places\n\n## Encounters\n\n## Handouts to share\n";

/// Read the explicit UTC offset and schedule one hour before the session.
pub fn reminder(body: &str) -> Option<i64> {
    let stamp = body.lines().find_map(|line| line.strip_prefix("When: "))?;
    let mut parts = stamp.split_whitespace();
    let (day, clock, offset) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || day.len() != 10 || clock.len() != 5 || offset.len() != 6 {
        return None;
    }
    Some(
        format!("{day}T{clock}:00{offset}")
            .parse::<jiff::Timestamp>()
            .ok()?
            .as_second()
            - 3600,
    )
}

/// Only show a reminder that can be submitted during the server's scheduling window.
pub fn upcoming(body: &str, now: i64) -> Option<i64> {
    reminder(body).filter(|at| *at > now && *at <= now.saturating_add(31 * 86_400))
}

#[cfg(test)]
#[test]
fn reminder_window_is_strict_and_uses_the_offset() {
    let plan = "When: 2027-02-07 19:30 +11:00";
    let at = reminder("When: 2027-02-07 08:30 +00:00").expect("valid UTC date");
    assert_eq!(upcoming(plan, at), None);
    assert_eq!(upcoming(plan, at - 1), Some(at));
    assert_eq!(upcoming(plan, at - 31 * 86_400), Some(at));
    assert_eq!(upcoming(plan, at - 31 * 86_400 - 1), None);
    assert_eq!(reminder("When: 2027-02-30 19:30 +11:00"), None);
    assert_eq!(reminder("When: 2027-02-07 19:30"), None);
}

/// Construct a plan without letting a participant name introduce other tasks.
pub fn draft<'a>(names: impl IntoIterator<Item = &'a str>) -> String {
    let mut list = String::new();
    for name in names.into_iter().take(128) {
        let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
        if !name.is_empty() {
            list.push_str("- [ ] ");
            list.extend(name.chars().take(128));
            list.push('\n');
        }
    }
    TEMPLATE.replacen("## Attendance\n", &format!("## Attendance\n{list}"), 1)
}

/// A single task at a stable byte boundary in the reviewed version.
#[derive(Debug, PartialEq)]
pub struct Task<'a> {
    /// Visible task or participant name.
    pub label: &'a str,
    /// Whether completed or attended.
    pub checked: bool,
    /// True for a participant.
    pub attendance: bool,
    mark: Range<usize>,
}

/// Parse only the two recognised sections. Leave prose, code and other lists alone.
pub fn tasks(body: &str) -> Vec<Task<'_>> {
    let mut section = None;
    let mut offset = 0;
    let mut result = Vec::new();
    let mut fence = None;
    for line in body.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let line = line.trim_end();
        if let Some(marker) = fence {
            if line.starts_with(marker) {
                fence = None;
            }
            continue;
        }
        if let Some(marker) = ["```", "~~~"].into_iter().find(|m| line.starts_with(m)) {
            fence = Some(marker);
        } else if line.starts_with('#') {
            section = match line {
                "## Objectives" => Some(false),
                "## Attendance" => Some(true),
                _ => None,
            };
        } else if let Some(attendance) = section
            && let Some((mark, label)) = line.strip_prefix("- [").and_then(|s| s.split_once("] "))
            && matches!(mark, " " | "x" | "X")
            && !label.trim().is_empty()
        {
            result.push(Task {
                attendance,
                label,
                checked: mark != " ",
                mark: start + 3..start + 4,
            });
        }
    }
    result
}

/// Reuse checklist titles without carrying over the date, attendance or private prose.
pub fn from_plan(body: &str) -> String {
    let mut next = String::from("When: YYYY-MM-DD HH:MM +00:00\n");
    let rows = tasks(body);
    for (title, attendance) in [("Objectives", false), ("Attendance", true)] {
        next.push_str(&format!("\n## {title}\n"));
        for task in rows.iter().filter(|t| t.attendance == attendance) {
            next.push_str("- [ ] ");
            next.push_str(task.label);
            next.push('\n');
        }
    }
    if let Some((_, tail)) = TEMPLATE.split_once("## Attendance\n") {
        next.push_str(tail);
    }
    next
}

/// Toggle a single checkbox without reformatting any other part of the document.
pub fn toggle(body: &str, index: usize) -> Option<String> {
    let rows = tasks(body);
    let task = rows.get(index)?;
    let mut updated = body.to_owned();
    updated.replace_range(task.mark.clone(), if task.checked { " " } else { "x" });
    Some(updated)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fresh_plan_resets_the_roster_and_excludes_other_content() {
        let next = from_plan(
            "When: Yesterday\n## Objectives\n- [x] Unseal the chart\n## Attendance\n- [X] Robin\n## GM notes\n- [ ] Hidden clue",
        );
        assert_eq!(tasks(&next).len(), 2);
        assert!(tasks(&next).iter().all(|t| !t.checked));
        assert!(next.contains("Unseal the chart") && next.contains("Robin"));
        assert!(!next.contains("Yesterday") && !next.contains("Hidden clue"));
    }
    #[test]
    fn preserve_text_and_attendance() {
        let mut body = draft(["小明\n- [ ] no", "Alex"]).replace('\n', "\r\n");
        body.push_str("- [x] Not an objective");
        let changed = toggle(&body, 4).expect("attendee");
        assert_eq!(tasks(&changed).len(), 5);
        assert!(tasks(&changed)[4].attendance && tasks(&changed)[4].checked);
        assert_eq!(toggle(&changed, 4).as_ref(), Some(&body));
        assert_eq!(toggle(&body, 5), None);
        assert!(tasks("## Objectives\n```\n- [x] example\n```").is_empty());
    }
}

/// A short, labelled account for a private, editable extractive recap.
pub fn account(title: &str, status: &str, text: &str) -> String {
    let excerpt = text
        .split_whitespace()
        .take(64)
        .collect::<Vec<_>>()
        .join(" ");
    let excerpt = excerpt.chars().take(480).collect::<String>();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("## {title} · {status}\n{excerpt}\n\n")
}

/// Statistics over the host's visible, deduplicated speech rows. No dialogue is retained.
#[derive(Default)]
pub struct Statistics {
    speakers: std::collections::BTreeMap<String, (u64, usize)>,
    actors: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
}

impl Statistics {
    /// Include attributed speech once. Missing durations stay unmeasured.
    pub fn record(&mut self, session: &str, speaker: &str, actor: &str, duration_ms: Option<u64>) {
        let speaker = speaker.trim();
        if !speaker.is_empty() {
            let stats = self.speakers.entry(speaker.to_owned()).or_default();
            stats.0 = stats.0.saturating_add(duration_ms.unwrap_or_default());
            stats.1 += 1;
        }
        if !actor.trim().is_empty() {
            self.actors
                .entry(actor.trim().into())
                .or_default()
                .insert(session.to_owned());
        }
    }

    /// Display attributed speech time, with the number of utterances.
    pub fn speakers(&self) -> Vec<(&str, String)> {
        let mut rows: Vec<_> = self.speakers.iter().collect();
        rows.sort_by_key(|(_, s)| std::cmp::Reverse(s.0));
        rows.into_iter()
            .map(|(name, (ms, n))| {
                let t = ms / 1000;
                let duration = if *ms > 0 {
                    format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
                } else {
                    "—".into()
                };
                (name.as_str(), format!("{duration}  ·  {n}"))
            })
            .collect()
    }

    /// Count distinct appearances per session for each named character.
    pub fn actors(&self) -> Vec<(&str, usize)> {
        let mut rows: Vec<_> = self
            .actors
            .iter()
            .map(|(k, v)| (k.as_str(), v.len()))
            .collect();
        rows.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        rows
    }
}

#[cfg(test)]
mod statistics_tests {
    #[test]
    fn repeated_actors_and_missing_durations() {
        let mut stats = super::Statistics::default();
        stats.record("1", "Robin", "Finch", Some(65_000));
        stats.record("1", "Robin", "Finch", None);
        stats.record("2", "Alex", "Finch", None);
        assert_eq!(stats.actors(), vec![("Finch", 2)]);
        assert_eq!(
            stats.speakers(),
            vec![
                ("Robin", "0:01:05  ·  2".into()),
                ("Alex", "—  ·  1".into())
            ]
        );
    }
}

impl std::fmt::Debug for Statistics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Statistics").finish_non_exhaustive()
    }
}
