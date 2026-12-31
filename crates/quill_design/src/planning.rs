//! Session plans are ordinary private Notebook drafts. No background publication.
use std::ops::Range;

/// A portable template used by all hosts. The date includes a UTC offset.
pub const TEMPLATE: &str = "When: YYYY-MM-DD HH:MM +00:00\n\n## Objectives\n- [ ] Open the session\n- [ ] Follow up a lead\n- [ ] Share handouts\n\n## Attendance\n\n## Opening scene\n\n## Unresolved leads\n\n## People and places\n\n## Encounters\n\n## Handouts to share\n";

/// Ignore examples in fenced blocks while preserving byte offsets for toggles.
fn plan_lines(body: &str) -> impl Iterator<Item = (usize, &str)> {
    let mut offset = 0;
    let mut fence = None;
    body.split_inclusive('\n').filter_map(move |line| {
        let start = offset;
        offset += line.len();
        let line = line.trim_end();
        if let Some(marker) = fence {
            if line.starts_with(marker) {
                fence = None;
            }
            return None;
        }
        if let Some(marker) = ["```", "~~~"].into_iter().find(|m| line.starts_with(m)) {
            fence = Some(marker);
            return None;
        }
        Some((start, line))
    })
}

/// Return the displayed date and UTC instant only for a valid plan schedule.
pub fn schedule(body: &str) -> Option<(&str, i64)> {
    let stamp = plan_lines(body).find_map(|(_, line)| line.strip_prefix("When: "))?;
    let mut parts = stamp.split_whitespace();
    let (day, clock, offset) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || day.len() != 10 || clock.len() != 5 || offset.len() != 6 {
        return None;
    }
    let start = format!("{day}T{clock}:00{offset}")
        .parse::<jiff::Timestamp>()
        .ok()?
        .as_second();
    Some((stamp, start))
}

/// Read the explicit UTC offset and schedule one hour before the session.
pub fn reminder(body: &str) -> Option<i64> {
    Some(schedule(body)?.1 - 3600)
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
    let mut result = Vec::new();
    for (start, line) in plan_lines(body) {
        if line.starts_with('#') {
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

/// Summarise missing basics from one authorised plan, without exposing prose or names.
/// An unchecked objective or participant counts as planned. Completion is separate.
pub fn readiness<'a>(
    body: &str,
    rows: &[Task<'_>],
    tr: impl Fn(&'static str) -> &'a str,
) -> String {
    let mut opening = false;
    let has_scene = plan_lines(body).any(|(_, line)| {
        if line.starts_with('#') {
            opening = line == "## Opening scene";
            return false;
        }
        opening && !line.is_empty()
    });
    let missing = [
        (schedule(body).is_some(), "Set a session time"),
        (rows.iter().any(|task| !task.attendance), "Add objectives"),
        (rows.iter().any(|task| task.attendance), "Add participants"),
        (has_scene, "Add an opening scene"),
    ]
    .into_iter()
    .filter(|(present, _)| !present)
    .map(|(_, message)| tr(message))
    .collect::<Vec<_>>();
    if missing.is_empty() {
        tr("Plan basics ready").to_owned()
    } else {
        missing.join(" · ")
    }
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
    fn readiness_counts_planned_rows_without_leaking_their_content() {
        let summary = |plan: &str| readiness(plan, &tasks(plan), |key| key);
        assert_eq!(
            summary(TEMPLATE),
            "Set a session time · Add participants · Add an opening scene"
        );
        let plan = "When: 2027-05-12 19:00 +10:00\n## Objectives\n- [ ] Secret\n## Attendance\n- [ ] Private name\n## Opening scene\nA private opening";
        assert_eq!(summary(plan), "Plan basics ready");
        assert_eq!(
            summary(&toggle(plan, 1).expect("attendance")),
            "Plan basics ready"
        );
        let example = "~~~\nWhen: 2027-05-12 19:00 +10:00\n~~~\n## Opening scene\n\n```\nExample\n```\n## Encounters\nHidden";
        assert_eq!(
            summary(example),
            "Set a session time · Add objectives · Add participants · Add an opening scene"
        );
        assert_eq!(reminder(example), None);
    }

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

/// Bound the human review to the same twelve entries on every host.
pub const RECAP_LIMIT: usize = 12;

/// Presentation of one approved source after the extraction pass. An open
/// question may still be included. Do not imply the facts were confirmed.
pub fn recap_status(index: usize, included: &[usize], unresolved: &[usize]) -> &'static str {
    if !included.contains(&index) {
        "Not included"
    } else if unresolved.contains(&index) {
        "Open question"
    } else {
        "Included"
    }
}

#[test]
fn recap_review_distinguishes_open_and_omitted_accounts() {
    assert_eq!(recap_status(0, &[0, 2], &[0, 1]), "Open question");
    assert_eq!(recap_status(1, &[0, 2], &[0, 1]), "Not included");
    assert_eq!(recap_status(2, &[0, 2], &[0, 1]), "Included");
}

/// The exact excerpt in a draft, without duplicating its Markdown heading in a card.
pub fn account_excerpt(text: &str) -> String {
    text.split_whitespace()
        .take(64)
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(480)
        .collect()
}

#[test]
fn recap_cards_and_drafts_show_the_same_bounded_body() {
    for body in [
        "🔥".repeat(501),
        "daybreak   ".repeat(100),
        "One\ntwo".into(),
    ] {
        let value = account_excerpt(&body);
        assert!(value.chars().count() <= 480 && value.split_whitespace().count() <= 64);
        assert_eq!(
            account("Bay", "Verified", &body),
            format!("## Bay · Verified\n{value}\n\n")
        );
    }
}

/// A short, labelled account for a private, editable extractive recap.
pub fn account(title: &str, status: &str, text: &str) -> String {
    let excerpt = account_excerpt(text);
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    format!("## {title} · {status}\n{excerpt}\n\n")
}

/// Statistics over the host's visible, deduplicated speech rows. No dialogue is retained.
#[derive(Default)]
pub struct Statistics {
    speakers: std::collections::BTreeMap<String, (u64, usize)>,
    actors: std::collections::BTreeMap<String, std::collections::BTreeSet<String>>,
}

/// Format local counters and server totals with the same missing-duration marker.
pub fn speech_summary(ms: u64, lines: u64) -> String {
    let t = ms / 1000;
    let duration = if ms > 0 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        "—".into()
    };
    format!("{duration}  ·  {lines}")
}

/// Upcoming plans in chronological order, then unscheduled drafts, then past games.
/// The caller must supply the clock, including for the browser host.
pub fn schedule_order(body: &str, now: i64) -> (u8, i64) {
    match reminder(body).map(|r| r + 3600) {
        Some(start) if start >= now => (0, start),
        Some(start) => (2, -start),
        None => (1, 0),
    }
}

/// Completed and total tasks in one section of the selected plan.
pub fn progress(rows: &[Task<'_>], attendance: bool) -> String {
    let mut done = 0;
    let mut total = 0;
    for task in rows.iter().filter(|task| task.attendance == attendance) {
        total += 1;
        done += usize::from(task.checked);
    }
    if total == 0 {
        return "—".into();
    }
    format!("{done} / {total}   ·   {}%", 100 * done / total)
}

#[test]
fn rank_upcoming_before_drafts_and_past_sessions() {
    let mut entries = [
        "When: 2027-01-01 00:00 +00:00",
        "draft",
        "When: 2027-01-04 00:00 +00:00",
        "When: 2027-01-03 00:00 +11:00",
    ];
    let now = reminder("When: 2027-01-02 01:00 +00:00").expect("valid date");
    entries.sort_by_key(|m| schedule_order(m, now));
    assert!(entries[0].contains("01-03"));
    assert_eq!(entries[2], "draft");
    let rows = tasks("## Objectives\n- [x] One\n- [ ] Two");
    assert_eq!(progress(&rows, false), "1 / 2   ·   50%");
    assert_eq!(progress(&rows, true), "—");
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
            .map(|(name, (ms, n))| (name.as_str(), speech_summary(*ms, *n as u64)))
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

/// Export only an explicitly scheduled start, with a fresh opaque calendar
/// identifier. No campaign, session, player, location or draft data is included.
pub fn calendar_event(body: &str, now: jiff::Timestamp, nonce: &str) -> Option<String> {
    if !(16..=36).contains(&nonce.len())
        || !nonce.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
    {
        return None;
    }
    let start = jiff::Timestamp::from_second(reminder(body)? + 3600).ok()?;
    let utc = |stamp: jiff::Timestamp| stamp.strftime("%Y%m%dT%H%M%SZ").to_string();
    Some(format!(
        "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Power Word Quill//Session//EN\r\nBEGIN:VEVENT\r\nUID:{nonce}@pwq.app\r\nDTSTAMP:{}\r\nDTSTART:{}\r\nSUMMARY:PWQ session\r\nCLASS:PRIVATE\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        utc(now),
        utc(start)
    ))
}

#[test]
fn calendar_export_rolls_over_to_utc_without_disclosing_the_plan() {
    let now = "2027-01-02T02:03:04Z".parse().expect("fixture time");
    let key = "abcde01234567890";
    let event = calendar_event(
        "When: 2027-01-01 00:30 +11:00\n## Secrets\nATTENDEE:secret",
        now,
        key,
    )
    .expect("scheduled");
    assert!(event.contains("DTSTART:20261231T133000Z\r\n"));
    assert!(event.contains("DTSTAMP:20270102T020304Z\r\n"));
    assert!(!event.contains("ATTENDEE"));
    assert!(calendar_event(TEMPLATE, now, key).is_none());
    assert!(calendar_event("When: 2027-01-01 00:30 +11:00", now, "abc\nATTENDEE:secret").is_none());
}
