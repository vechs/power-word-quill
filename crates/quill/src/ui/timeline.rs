//! Keep archive order separate from list positions. Meter updates and playback
//! must not rebuild turns, search the archive, or mount an editor for every line.
use super::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub index: usize,
    pub id: Uuid,
    pub first: bool,
    pub last: bool,
    pub date: bool,
}

#[derive(Default)]
pub(super) struct Timeline {
    pub rows: Vec<Row>,
    pub by_id: HashMap<Uuid, usize>,
    pub follow_pending: bool,
    dirty: bool,
    session: Option<Uuid>,
    query: String,
    zoom: u16,
    pub notes: HashMap<Uuid, Vec<usize>>,
    day: Option<chrono::NaiveDate>,
    source_len: usize,
    previous: Option<usize>,
    turn_break: bool,
}

fn matches_query(line: &Line, query: &str, references: &ReferenceLibrary) -> bool {
    query.is_empty()
        || line.text.to_lowercase().contains(query)
        || line.foundry.as_ref().is_some_and(|event| {
            "foundryvtt".contains(query) || event.kind.replace('_', " ").contains(query)
        })
        || line.speaker.to_lowercase().contains(query)
        || line
            .actor
            .as_ref()
            .is_some_and(|name| name.to_lowercase().contains(query))
        || (!references.documents.is_empty()
            && references
                .matches(&line.text)
                .iter()
                .filter_map(|citation| references.get(citation))
                .any(|(document, section)| {
                    section.heading.to_lowercase().contains(query)
                        || document.title.to_lowercase().contains(query)
                }))
}

impl Timeline {
    pub fn text_scale(&self) -> f32 {
        f32::from(self.zoom.max(75)) / 100.
    }

    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    fn consider(
        &mut self,
        index: usize,
        data: &Transcript,
        query: &str,
        references: &ReferenceLibrary,
    ) {
        let line = &data.lines[index];
        let date = self.session.is_none().then(|| store::day(line.time));
        // Hidden intervening speakers still separate turns under search. Keep
        // that boundary even if the last line before a live append is hidden.
        self.turn_break |= self
            .previous
            .is_none_or(|i| !data.lines[i].shares_panel(line))
            || self.day != date;
        self.previous = Some(index);
        if data.binned.contains(&line.id) || !matches_query(line, query, references) {
            return;
        }
        let first = std::mem::take(&mut self.turn_break);
        if !first && let Some(previous) = self.rows.last_mut() {
            previous.last = false;
        }
        self.rows.push(Row {
            id: line.id,
            index,
            first,
            last: true,
            date: date != self.day,
        });
        self.day = date;
    }

    fn rebuild(&mut self, data: Option<&Transcript>, references: &ReferenceLibrary) {
        self.dirty = false;
        self.rows.clear();
        self.by_id.clear();
        self.notes.clear();
        self.source_len = 0;
        self.day = None;
        self.previous = None;
        self.turn_break = true;
        let Some(data) = data else { return };
        self.source_len = data.lines.len();
        for (i, (_, note)) in data.highlights.iter().enumerate() {
            self.notes.entry(note.line).or_default().push(i);
        }
        self.by_id
            .extend(data.lines.iter().enumerate().map(|(i, l)| (l.id, i)));
        let query = self.query.to_lowercase();
        for line in data.display_rows(self.session) {
            self.consider(self.by_id[&line.id], data, &query, references);
        }
    }

    // append_live accepts only new original rows in chronological order. A
    // reload (including out-of-order delivery) invalidates this shortcut.
    fn append(&mut self, data: &Transcript, references: &ReferenceLibrary) {
        let query = self.query.to_lowercase();
        for index in self.source_len..data.lines.len() {
            let line = &data.lines[index];
            self.by_id.insert(line.id, index);
            if self.session.is_some_and(|id| id != line.session) {
                continue;
            }
            self.consider(index, data, &query, references);
        }
        self.source_len = data.lines.len();
    }
}

impl Desktop {
    pub(super) fn invalidate_passages(&mut self) {
        self.passages.clear();
        self.timeline.invalidate();
    }

    pub(super) fn sync_timeline(&mut self, cx: &Context<Self>) {
        let search = self.search.read(cx).as_str().trim();
        let timeline = &mut self.timeline;
        let scroll = &self.transcript_scroll;
        let filter_changed = timeline.session != self.session || search != timeline.query;
        let zoom = match &self.dialog {
            Some(Dialog::Settings { draft, .. }) => draft.dialogue_zoom(),
            _ => self.settings.dialogue_zoom(),
        };
        if timeline.zoom != zoom {
            timeline.zoom = zoom;
            scroll.remeasure();
            self.review_scroll.remeasure();
        }
        let count = self.transcript.as_ref().map_or(0, |t| t.lines.len());
        if timeline.dirty || filter_changed || count != timeline.source_len {
            let old_len = timeline.rows.len();
            if !timeline.dirty
                && !filter_changed
                && count > timeline.source_len
                && let Some(data) = &self.transcript
            {
                timeline.append(data, &self.references);
                if timeline.rows.len() > old_len {
                    // Re-measure the previous tail too (divider and turn boundary).
                    let from = old_len.saturating_sub(1);
                    scroll.splice(from..old_len, timeline.rows.len() - from);
                }
            } else {
                let mut anchor = scroll.logical_scroll_top();
                let top_id = timeline.rows.get(anchor.item_ix).map(|r| r.id);
                timeline.session = self.session;
                timeline.query = search.to_owned();
                timeline.rebuild(self.transcript.as_ref(), &self.references);
                scroll.reset_with_uniform_height(timeline.rows.len(), px(86.));
                if !filter_changed && !timeline.rows.is_empty() {
                    anchor.item_ix = timeline
                        .rows
                        .iter()
                        .position(|r| Some(r.id) == top_id)
                        .unwrap_or_else(|| anchor.item_ix.min(timeline.rows.len() - 1));
                    scroll.scroll_to(anchor);
                }
            }
        }
        if let Some(target) = self.jump_target.take() {
            if let Some(index) = timeline.rows.iter().position(|r| r.id == target) {
                scroll.scroll_to(gpui::ListOffset {
                    item_ix: index,
                    offset_in_item: px(0.),
                });
            }
        } else if timeline.follow_pending {
            scroll.scroll_to_end();
        }
        timeline.follow_pending = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: u128, speaker: &str, text: &str) -> Line {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(id), "session": Uuid::nil(), "sessionStart": 0.,
            "time": id as f64, "speaker": speaker, "text": text, "source":"Discord"
        }))
        .expect("valid JSON fixture")
    }

    fn archive(lines: Vec<Line>) -> Transcript {
        Transcript {
            lines,
            sessions: vec![],
            binned: Default::default(),
            highlights: vec![],
        }
    }

    #[test]
    fn filters_keep_turn_boundaries_and_indices_for_jump_and_review() {
        let mut data = archive(vec![
            sample(1, "A", "found"),
            sample(2, "B", "hidden"),
            sample(3, "A", "found again"),
            sample(4, "A", "found too"),
        ]);
        let mut timeline = Timeline {
            query: "Found".into(),
            ..Default::default()
        };
        let refs = ReferenceLibrary::default();
        timeline.rebuild(Some(&data), &refs);
        let positions = |t: &Timeline| {
            t.rows
                .iter()
                .map(|r| (r.index, r.first, r.last, r.date))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            positions(&timeline),
            [
                (0, true, true, true),
                (2, true, false, false),
                (3, false, true, false)
            ]
        );
        assert_eq!(timeline.by_id[&Uuid::from_u128(2)], 1);
        data.lines[1].speaker = "A".into();
        data.binned.insert(data.lines[2].id);
        timeline.rebuild(Some(&data), &refs);
        assert_eq!(
            positions(&timeline),
            [(0, true, false, true), (3, false, true, false)]
        );
        data.lines[3].actor = Some("Other".into());
        timeline.rebuild(Some(&data), &refs);
        assert!(timeline.rows[1].first);
    }

    #[test]
    fn live_extension_keeps_all_sessions_order_and_matches_a_full_reload() {
        let mut data = archive((1..=3000).map(|i| sample(i, "A", "one")).collect());
        let mut timeline = Timeline::default();
        let refs = ReferenceLibrary::default();
        timeline.rebuild(Some(&data), &refs);
        assert!(data.append_live(sample(3001, "A", "two")));
        let mut next_day = sample(3002, "A", "three");
        next_day.time += 86400.;
        assert!(data.append_live(next_day));
        timeline.append(&data, &refs);
        assert_eq!(timeline.rows.len(), 3002);
        assert!(!timeline.rows[2999].last);
        assert!(timeline.rows[3000].last);
        assert!(timeline.rows[3001].first && timeline.rows[3001].date);
        let appended = timeline.rows.clone();
        timeline.rebuild(Some(&data), &refs);
        assert_eq!(appended, timeline.rows);
        timeline.session = Some(Uuid::nil());
        timeline.rebuild(Some(&data), &refs);
        assert!(!timeline.rows[3001].first && !timeline.rows[3001].date);
    }

    #[test]
    fn filtered_live_tail_preserves_a_hidden_speaker_change() {
        let mut data = archive(vec![sample(1, "A", "keep"), sample(2, "B", "hidden")]);
        let mut timeline = Timeline {
            query: "keep".into(),
            ..Default::default()
        };
        let refs = ReferenceLibrary::default();
        timeline.rebuild(Some(&data), &refs);
        assert!(data.append_live(sample(3, "A", "keep")));
        timeline.append(&data, &refs);
        assert!(timeline.rows[0].last && timeline.rows[1].first);
        let appended = timeline.rows.clone();
        timeline.rebuild(Some(&data), &refs);
        assert_eq!(appended, timeline.rows);
    }

    #[test]
    fn duplicate_merge_origins_are_skipped_only_in_all_sessions() {
        let mut merged = sample(2, "A", "merged");
        merged.origin_line_id = Some(Uuid::from_u128(1));
        merged.session = Uuid::from_u128(4);
        let data = archive(vec![sample(1, "A", "source"), merged]);
        let mut timeline = Timeline::default();
        timeline.rebuild(Some(&data), &ReferenceLibrary::default());
        assert_eq!(timeline.rows.len(), 1);
        assert_eq!(timeline.rows[0].index, 0);
        timeline.session = Some(Uuid::from_u128(4));
        timeline.rebuild(Some(&data), &ReferenceLibrary::default());
        assert_eq!(timeline.rows[0].index, 1);
    }
}
