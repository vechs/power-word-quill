//! Compare only overlapping worker output for the same revision and recording.
//! Exclude ambiguous overlaps and never infer replacement timings.
use super::*;
use std::collections::BTreeMap;

fn comparable(a: &Value, b: &Value) -> bool {
    let start = |v: &Value| v["start_ms"].as_u64().unwrap_or_default();
    let end = |v: &Value| v["end_ms"].as_u64().unwrap_or(u64::MAX);
    a["id"] != b["id"]
        && b["has_speech"] == true
        && b["status"] == "completed"
        && a["upload_id"].is_string()
        && ["upload_id", "track", "version"]
            .iter()
            .all(|key| a[key] == b[key])
        && start(a).max(start(b)) < end(a).min(end(b))
}

struct Unit<'a> {
    text: &'a str,
    segment: usize,
    start: u64,
    end: u64,
    whole: bool,
}
fn units(job: &Value) -> Vec<Unit<'_>> {
    let mut result = vec![];
    for (segment, line) in arr(job, "segments").iter().enumerate() {
        let words = arr(line, "words");
        let whole = words.is_empty();
        for v in if whole {
            std::slice::from_ref(line)
        } else {
            words
        } {
            if let (Some(start), Some(end)) = (v["start_ms"].as_u64(), v["end_ms"].as_u64())
                && start < end
            {
                result.push(Unit {
                    text: s(v, "text").trim(),
                    segment,
                    start,
                    end,
                    whole,
                });
            }
        }
    }
    result.sort_by_key(|u| u.start);
    let mut previous = 0;
    let mut iter = result.into_iter().peekable();
    let mut unique = vec![];
    while let Some(u) = iter.next() {
        let keep = previous <= u.start && iter.peek().is_none_or(|next| u.end <= next.start);
        previous = previous.max(u.end);
        if keep {
            unique.push(u);
        }
    }
    unique
}
fn differences(a: &Value, b: &Value) -> BTreeMap<usize, Vec<String>> {
    let mut differences = BTreeMap::<usize, Vec<String>>::new();
    let alternatives = units(b);
    let mut i = 0;
    for u in units(a) {
        while alternatives.get(i).is_some_and(|v| v.end <= u.start) {
            i += 1;
        }
        for v in alternatives[i..].iter().take_while(|v| v.start < u.end) {
            let overlap = u.end.min(v.end) - u.start.max(v.start);
            if u.whole != v.whole || overlap <= (u.end - u.start).max(v.end - v.start) / 2 {
                continue;
            }
            if u.text != v.text {
                differences
                    .entry(u.segment)
                    .or_default()
                    .push(format!("{} → {}", u.text, v.text));
            }
            break;
        }
    }
    differences
}

#[derive(Default)]
pub(super) struct Comparison {
    selected: String,
    changes: BTreeMap<usize, Vec<String>>,
    offset: usize,
    filter: String,
}

impl App {
    pub(super) fn speech_view(&self) -> Node {
        let mut parts = vec![];
        let job = &self.sessions.details;
        if let Some(result) = job["result"].as_str() {
            parts.push(text("p", result));
        }
        if self.sessions.audio.is_object() {
            parts.push(self.player_view());
        }
        let segments = arr(job, "segments");
        if !segments.is_empty() {
            let compare = &self.sessions.comparison;
            let mut options = vec![("".into(), "Compare with…".into())];
            for other in rows(&self.sessions.jobs)
                .iter()
                .filter(|other| comparable(job, other))
            {
                options.push((
                    s(other, "id").into(),
                    format!(
                        "{} · {} · {}",
                        s(other, "kind"),
                        s(other, "model"),
                        s(other, "id").chars().take(8).collect::<String>()
                    ),
                ));
            }
            let mut actions = vec![
                command("All segments", "s:speech-all"),
                command("Uncertain passages", "s:speech-low"),
            ];
            if options.len() > 1 {
                actions.push(select("compare", &compare.selected, options).action("s:compare"));
            }
            if !compare.selected.is_empty() {
                actions.push(button(
                    format!("Differences · {}", compare.changes.len()),
                    "s:speech-diff",
                ));
            }
            parts.push(row(actions));
            let low = |word: &Value| word["confidence"].as_f64().is_some_and(|n| n < 0.65);
            let matches = segments
                .iter()
                .enumerate()
                .filter(|(i, segment)| match compare.filter.as_str() {
                    "speech-low" => low(segment) || arr(segment, "words").iter().any(&low),
                    "speech-diff" => compare.changes.contains_key(i),
                    _ => true,
                })
                .collect::<Vec<_>>();
            let offset = compare.offset;
            parts.push(row(vec![
                command("Previous", "s:speech-prev").disabled(offset == 0),
                text("small", format!("{} passages", matches.len())),
                command("Next", "s:speech-next").disabled(offset + 15 >= matches.len()),
            ]));
            for (i, segment) in matches.into_iter().skip(offset).take(15) {
                let at = segment["start_ms"].as_u64().unwrap_or(0);
                let stamp = format!("{}:{:02}.{:03}", at / 60000, at / 1000 % 60, at % 1000);
                let mut card = vec![row(vec![
                    button(stamp, format!("s:segment:{i}"))
                        .class("cue")
                        .disabled(job["current_audio"] != true),
                    text("p", s(segment, "text")),
                ])];
                for word in arr(segment, "words").iter().filter(|w| low(w)) {
                    card.push(text(
                        "small",
                        format!(
                            "{} · {:.0}% confidence",
                            s(word, "text"),
                            word["confidence"].as_f64().unwrap_or_default() * 100.
                        ),
                    ));
                }
                if let Some(changes) = compare.changes.get(&i) {
                    card.push(text("mark", changes.join(" · ")));
                }
                parts.push(group("card", card));
            }
        }
        sheet("Worker result", parts)
    }
    pub(super) fn compare_action(&mut self, cmd: &str, value: &str) {
        if self.modal != "s:result" {
            return;
        }
        let compare = &mut self.sessions.comparison;
        match cmd {
            "compare" => {
                *compare = Comparison::default();
                if rows(&self.sessions.jobs)
                    .iter()
                    .any(|v| v["id"] == value && comparable(&self.sessions.details, v))
                {
                    compare.selected = value.into();
                    self.session_get("s:comparison", &format!("/jobs/{value}"));
                }
            }
            "speech-next" => compare.offset += 15,
            "speech-prev" => compare.offset = compare.offset.saturating_sub(15),
            _ => {
                compare.filter = cmd.into();
                compare.offset = 0;
            }
        }
    }
    pub(super) fn comparison_reply(&mut self, data: &Value) {
        if self.modal == "s:result"
            && data["id"] == self.sessions.comparison.selected
            && rows(&self.sessions.jobs).iter().any(|v| {
                v["id"] == data["id"]
                    && comparable(&self.sessions.details, v)
                    && ["track", "upload_id", "version"]
                        .iter()
                        .all(|k| v[k] == data[k])
            })
        {
            self.sessions.comparison.changes = differences(&self.sessions.details, data);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compares_only_unambiguous_majority_overlap() {
        let first = json!({"segments":[{"words":[{"text":"boat","start_ms":0,"end_ms":100}]}]});
        let mut second =
            json!({"segments":[{"words":[{"text":"coat","start_ms":50,"end_ms":150}]}]});
        assert!(differences(&first, &second).is_empty());
        second["segments"][0]["words"][0]["start_ms"] = json!(45);
        assert_eq!(differences(&first, &second)[&0], ["boat → coat"]);
        second["segments"][0]["words"]
            .as_array_mut()
            .expect("words")
            .push(json!({"text":"float","start_ms":90,"end_ms":110}));
        assert!(differences(&first, &second).is_empty());
    }
}
