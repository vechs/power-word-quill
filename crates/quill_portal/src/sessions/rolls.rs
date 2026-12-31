//! Microphone-room clocks never share a timeline with a desktop publication.
use super::*;

const PAGE: usize = 30;

#[derive(Default)]
pub(super) struct Rolls {
    items: Option<Vec<Value>>,
    page: usize,
}

impl App {
    pub(super) fn room_rolls_available(&self) -> bool {
        self.tab == "Foundry"
            && self.can_hear_session()
            && self.selected["access"]["transcript"] != false
            && self.selected["notebook"] != true
            && self.selected["id"].is_string()
    }
    fn room_audio(&self, event: &Value) -> Option<usize> {
        let offset = event["offset_ms"].as_u64().filter(|ms| *ms < 86_400_000)?;
        if !event["room"].is_string() || !event["opened_ms"].is_u64() {
            return None;
        }
        rows(&self.sessions.tracks)
            .iter()
            .enumerate()
            .filter(|(_, t)| {
                t["room"] == event["room"]
                    && t["opened_ms"] == event["opened_ms"]
                    && t["size"].as_u64().is_some_and(|n| n > 44 + 32 * offset)
                    && t["upload_id"].is_string()
            })
            .min_by_key(|(_, t)| t["upload_id"] != self.sessions.audio["upload"])
            .map(|(i, _)| i)
    }
    pub(super) fn room_roll_action(&mut self, cmd: &str, index: usize) {
        if !self.room_rolls_available() {
            return;
        }
        match cmd {
            "room-rolls" => {
                self.sessions.rolls = Rolls::default();
                self.session_get("s:tracks", "/audio");
                self.session_get("s:room-rolls", "/foundry-rolls");
            }
            "room-hide" => self.sessions.rolls = Rolls::default(),
            "room-page"
                if self
                    .sessions
                    .rolls
                    .items
                    .as_ref()
                    .is_some_and(|v| index < v.len().div_ceil(PAGE)) =>
            {
                self.sessions.rolls.page = index;
            }
            "room-play" => {
                if let Some(event) = self
                    .sessions
                    .rolls
                    .items
                    .as_ref()
                    .and_then(|v| v.get(index))
                    && let Some(track) = self.room_audio(event)
                    && let Some(offset) = event["offset_ms"].as_u64()
                {
                    self.start_play(track, offset);
                }
            }
            _ => {}
        }
    }
    pub(super) fn room_roll_reply(&mut self, data: &Value) {
        if self.room_rolls_available() {
            self.sessions.rolls = Rolls {
                items: Some(rows(data).iter().rev().take(10_000).cloned().collect()),
                page: 0,
            };
        }
    }
    pub(super) fn room_roll_rows(&self, panel: &mut Vec<Node>) {
        if !self.room_rolls_available() {
            return;
        }
        let Some(items) = self.sessions.rolls.items.as_ref() else {
            let rolls = command("Recorded room rolls", "s:room-rolls")
                .glyph(quill_design::Glyph::Die.path());
            if let Some(bar) = panel.last_mut().filter(|n| n.has("foundry-actions")) {
                bar.children.push(rolls);
            } else {
                panel.push(row(vec![rolls]));
            }
            return;
        };
        let page = self.sessions.rolls.page;
        let mut actions = vec![
            caption("strong", "Recorded room rolls"),
            refresh_button("Refresh rolls", "s:room-rolls"),
            command("Hide rolls", "s:room-hide"),
        ];
        if page > 0 {
            actions.push(command("Newer rolls", format!("s:room-page:{}", page - 1)))
        }
        if page + 1 < items.len().div_ceil(PAGE) {
            actions.push(command(
                "Earlier rolls",
                format!("s:room-page:{}", page + 1),
            ))
        }
        panel.push(row(actions));
        if items.is_empty() {
            panel.push(caption("small", "No public rolls saved for this session."))
        }
        let mut room = None;
        for (i, event) in items.iter().enumerate().skip(page * PAGE).take(PAGE) {
            if room != Some(&event["room"]) {
                let Some(opened) = event["opened_ms"]
                    .as_i64()
                    .and_then(|ms| jiff::Timestamp::from_millisecond(ms).ok())
                else {
                    continue;
                };
                panel.push(text(
                    "small",
                    format!(
                        "Microphone room · {}",
                        opened.strftime("%Y-%m-%d %H:%M:%S UTC")
                    ),
                ));
                room = Some(&event["room"]);
            }
            let Some(ms) = event["offset_ms"].as_u64() else {
                continue;
            };
            let time = format!("+{}:{:02}", ms / 60_000, ms / 1000 % 60);
            let cue = if self.room_audio(event).is_some() {
                button(time, format!("s:room-play:{i}"))
                    .class("cue")
                    .hint("Play room recording")
            } else {
                text("timestamp", time)
            };
            panel.push(row(vec![
                text("strong", format!("Foundry VTT · {}", event_kind(event)))
                    .class("roll-label")
                    .glyph(quill_design::Glyph::D20.path()),
                cue,
                text("strong", dialogue::result(&event["event_details"])).class("roll-result"),
            ]));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_rolls_never_seek_the_desktop_mix_or_a_different_opening() {
        let mut app = App {
            tab: "Foundry".into(),
            selected: json!({"id":"c/s"}),
            ..Default::default()
        };
        app.sessions_reply("s:room-rolls",json!([{"room":"a","opened_ms":90,"offset_ms":1200,"event_details":{"kind":"roll","total":20}}]));
        app.sessions.tracks = json!([{"track":"mixed","upload_id":"desktop"},{"track":"first","upload_id":"x","room":"a","opened_ms":99,"size":48044},
            {"track":"second","upload_id":"y","room":"a","opened_ms":90,"size":32044}]);
        app.sessions_action("s:room-play:0", "");
        assert!(app.effects.is_empty());
        app.sessions.tracks[2]["size"] = json!(48044);
        app.sessions_action("s:room-play:0", "");
        assert_eq!(app.sessions.listen["upload"], "y");
        assert_eq!(app.sessions.listen["at"], 1200);
        app.effects.clear();
        app.selected["access"] = json!({"audio":false});
        app.sessions_action("s:room-play:0", "");
        assert!(app.effects.is_empty());
    }
}
