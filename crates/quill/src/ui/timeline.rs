//! Keep archive order separate from list positions. Meter updates and playback
//! must not rebuild turns, search the archive, or mount an editor for every line.
use super::*;
use quill_core::search::{self, Index, Lists, Needs, Query, SyntaxError};
use std::collections::{HashMap, HashSet};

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
    compiled: Option<Result<Query, SyntaxError>>,
    metadata: Metadata,
    candidates: Candidates,
    lists: Option<Lists>,
    chapters: HashMap<Uuid, Uuid>,
    scenes: HashMap<Uuid, Uuid>,
    session_names: HashMap<Uuid, String>,
    all_references: std::cell::OnceCell<Option<ReferenceLibrary>>,
    flagged: Option<(usize, HashSet<Uuid>)>,
    flag_refresh: Option<Uuid>,
    zoom: u16,
    interface_zoom: u16,
    pub targets: tags::Metrics,
    pub notes: HashMap<Uuid, Vec<usize>>,
    day: Option<jiff::civil::Date>,
    source_len: usize,
    previous: Option<usize>,
    turn_break: bool,
}

#[derive(Default)]
enum Candidates {
    #[default]
    Idle,
    Loading(Uuid),
    Ready {
        ids: HashSet<Uuid>,
        verified: HashSet<Uuid>,
        covered: usize,
    },
    Scan,
    Failed,
    Paged(HashSet<Uuid>),
}

#[derive(Default)]
enum Metadata {
    #[default]
    Idle,
    Loading(Needs, Uuid),
    Ready(Needs, Index),
    Failed(Needs),
}

fn matches_text(line: &Line, query: &str, references: &ReferenceLibrary) -> bool {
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
        self.candidates = Candidates::Idle;
        self.metadata = Metadata::Idle;
        self.lists = None;
        self.flagged = None;
        self.flag_refresh = None;
        self.all_references.take();
        self.dirty = true;
    }

    pub(super) fn invalidate_lists(&mut self) {
        if self.lists.take().is_some()
            || self.flagged.is_some()
            || matches!(self.candidates, Candidates::Loading(_))
        {
            self.flag_refresh = None;
            self.flagged = None;
            self.candidates = Candidates::Idle;
            self.dirty = true;
        }
    }

    pub(super) fn query_status(&self) -> Option<&'static str> {
        match self.compiled.as_ref()? {
            Err(error) => Some(match error {
                SyntaxError::InvalidFilter => tr("Check search syntax"),
                SyntaxError::MissingTerm => tr("Missing search term"),
                SyntaxError::Parenthesis => tr("Unmatched parenthesis"),
                SyntaxError::Quote => tr("Unclosed quote"),
                SyntaxError::NestingLimit => tr("Too many nested groups"),
            }),
            Ok(_) if matches!(self.candidates, Candidates::Loading(_)) => Some(tr("Searching…")),
            Ok(_) if matches!(self.candidates, Candidates::Failed) => {
                Some(tr("Search unavailable"))
            }
            Ok(query) if query.needs().is_some() => match self.metadata {
                Metadata::Loading(..) => Some(tr("Searching…")),
                Metadata::Failed(_) => Some(tr("Search unavailable")),
                _ => None,
            },
            _ => None,
        }
    }

    fn search_needs(&self) -> Option<Needs> {
        self.compiled.as_ref()?.as_ref().ok()?.needs()
    }

    fn matches(
        &mut self,
        position: usize,
        line: &Line,
        date: Option<jiff::civil::Date>,
        data: &Transcript,
        references: &ReferenceLibrary,
    ) -> bool {
        if self.query.is_empty() {
            return true;
        }
        let Some(Ok(filter)) = &self.compiled else {
            return false;
        };
        if matches!(self.candidates, Candidates::Failed) {
            return false;
        }
        let (chapter, scene, reviewed) = if let Some(needs) = filter.needs() {
            let Metadata::Ready(loaded, index) = &self.metadata else {
                return false;
            };
            if *loaded != needs {
                return false;
            }
            // Advance even on nonmatching rows. A chapter includes intervening scenes
            // and ends at the next chapter in the same session, even in All Sessions.
            for &id in std::iter::once(&line.id).chain(&line.absorbed_ids) {
                if index.chapter(line.session, id).is_some() {
                    self.chapters.insert(line.session, id);
                    self.scenes.remove(&line.session);
                }
                if index.scene(line.session, id).is_some() {
                    self.scenes.insert(line.session, id);
                }
            }
            let title = self
                .chapters
                .get(&line.session)
                .and_then(|&id| index.chapter(line.session, id));
            let scene = self
                .scenes
                .get(&line.session)
                .and_then(|&id| index.scene(line.session, id));
            let reviewed = line
                .foundry
                .is_none()
                .then(|| index.reviewed(line.id, &line.speaker, line.actor.as_deref(), &line.text));
            (title, scene, reviewed)
        } else {
            (None, None, None)
        };
        // The UI can be newer than SQLite during recording or older after
        // external edits. Only skip rows from a verified, unchanged snapshot.
        // Event labels participate in desktop Find but aren't transcript text.
        if let Candidates::Ready {
            ids,
            verified,
            covered,
        } = &self.candidates
            && position < *covered
            && line.foundry.is_none()
            && verified.contains(&line.session)
            && data.revisions.contains_key(&line.session)
            && !ids.contains(&line.id)
        {
            return false;
        }
        let session_name = if filter.uses_sessions() {
            self.session_names
                .entry(line.session)
                .or_insert_with(|| {
                    data.sessions
                        .iter()
                        .find(|s| s.id == line.session)
                        .map(store::Session::label)
                        .unwrap_or_default()
                })
                .as_str()
        } else {
            ""
        };
        let row = search::Row {
            body: &line.text,
            session_name,
            source: &line.source,
            scene,
            flagged: self
                .flagged
                .as_ref()
                .is_some_and(|(_, ids)| ids.contains(&line.id)),
            session: line.session,
            lists: self.lists.as_ref(),
            speaker: &line.speaker,
            actor: line.actor.as_deref(),
            tag: line.foundry.is_none().then_some(line.tag.as_str()),
            day: date.unwrap_or_else(|| store::day(line.time)),
            words: &line.words,
            indexed_confidence: line.indexed_confidence,
            chapter,
            reviewed,
        };
        let colours = self
            .notes
            .get(&line.id)
            .into_iter()
            .flatten()
            .map(|&i| data.highlights[i].1.colour);
        filter.matches_with_references(
            &row,
            |needle| matches_text(line, needle, references),
            &colours,
            |name| {
                let library = if name.is_some() {
                    self.all_references
                        .get_or_init(|| {
                            references
                                .documents
                                .iter()
                                .any(|d| !d.active)
                                .then(|| references.including_inactive())
                        })
                        .as_ref()
                        .unwrap_or(references)
                } else {
                    references
                };
                library.matches_reference(&line.text, name)
            },
        )
    }

    fn consider(&mut self, index: usize, data: &Transcript, references: &ReferenceLibrary) {
        let line = &data.lines[index - data.directory().len()];
        let date = self.session.is_none().then(|| store::day(line.time));
        // Hidden intervening speakers still separate turns under search. Keep
        // that boundary even if the last line before a live append is hidden.
        self.turn_break |= self.previous.is_none_or(|i| {
            if let Some(previous) = data.cached(i) {
                return !previous.shares_panel(line);
            }
            // The indexed tail can have been evicted while browsing history.
            let Some(p) = data.pages.as_ref() else {
                return true;
            };
            let h = &p.directory[i];
            !p.tail.as_ref().is_some_and(|(id, speaker, actor)| {
                *id == h.id
                    && h.session == line.session
                    && line.foundry.is_none()
                    && line.speaker == *speaker
                    && line.actor == *actor
            })
        }) || self.day != date;
        self.previous = Some(index);
        if data.binned.contains(&line.id) || !self.matches(index, line, date, data, references) {
            return;
        }
        self.push_row(index, line.id, date);
    }

    fn push_row(&mut self, index: usize, id: Uuid, date: Option<jiff::civil::Date>) {
        let first = std::mem::take(&mut self.turn_break);
        if !first && let Some(previous) = self.rows.last_mut() {
            previous.last = false;
        }
        self.rows.push(Row {
            id,
            index,
            first,
            last: true,
            date: date != self.day,
        });
        self.day = date;
    }

    fn rebuild(
        &mut self,
        data: Option<&Transcript>,
        references: &ReferenceLibrary,
        context: Option<(&Campaign, &quill_core::actors::State)>,
    ) {
        self.dirty = false;
        self.rows.clear();
        self.by_id.clear();
        self.notes.clear();
        self.session_names.clear();
        if !matches!(self.candidates, Candidates::Paged(_)) {
            self.chapters.clear();
            self.scenes.clear();
        }
        self.compiled = (!self.query.is_empty()).then(|| Query::compile(&self.query));
        if self
            .compiled
            .as_ref()
            .is_some_and(|q| q.as_ref().is_ok_and(Query::uses_lists))
        {
            if self.lists.is_none() {
                self.lists = context.map(|(campaign, cast)| Lists::new(campaign, cast));
            }
        } else {
            self.lists = None;
        }
        if self.search_needs().is_none() {
            self.metadata = Metadata::Idle;
        }
        self.source_len = 0;
        self.day = None;
        self.previous = None;
        self.turn_break = true;
        let Some(data) = data else { return };
        self.source_len = data.count();
        for (i, (_, note)) in data.highlights.iter().enumerate() {
            self.notes.entry(note.line).or_default().push(i);
        }
        self.by_id
            .extend(data.directory().iter().enumerate().map(|(i, h)| (h.id, i)));
        self.by_id.extend(
            data.lines
                .iter()
                .enumerate()
                .map(|(i, l)| (l.id, i + data.directory().len())),
        );
        if matches!(self.candidates, Candidates::Loading(_)) {
            return;
        }
        if data.pages.is_some() {
            self.rebuild_directory(data);
            self.source_len = data.directory().len();
            self.append(data, references);
        } else {
            for line in data.display_rows(self.session) {
                self.consider(self.by_id[&line.id], data, references);
            }
        }
    }

    // append_live accepts only new original rows in chronological order. A
    // reload (including out-of-order delivery) invalidates this shortcut.
    fn append(&mut self, data: &Transcript, references: &ReferenceLibrary) {
        for index in self.source_len..data.count() {
            let line = &data.lines[index - data.directory().len()];
            self.by_id.insert(line.id, index);
            if self.session.is_some_and(|id| id != line.session) {
                continue;
            }
            if !matches!(self.candidates, Candidates::Loading(_)) {
                self.consider(index, data, references);
            }
        }
        self.source_len = data.count();
    }
}

impl Desktop {
    pub(super) fn invalidate_passages(&mut self) {
        self.passages.clear();
        self.timeline.invalidate();
    }

    // Load on demand in the background. Keep the same snapshot across keystrokes
    // and live appends. Invalidation discards stale workers after a campaign switch.
    fn ensure_search_metadata(&mut self, cx: &Context<Self>) {
        let Some(needs) = self.timeline.search_needs() else {
            return;
        };
        match &self.timeline.metadata {
            Metadata::Loading(n, _) | Metadata::Ready(n, _) | Metadata::Failed(n)
                if *n == needs =>
            {
                return;
            }
            _ => {}
        }
        let (Some(library), Some(data)) = (self.library(), &self.transcript) else {
            return;
        };
        let sessions: Vec<_> = data.sessions.iter().map(|session| session.id).collect();
        let request = Uuid::new_v4();
        self.timeline.metadata = Metadata::Loading(needs, request);
        let worker = self.runtime.spawn_blocking(move || {
            Index::load(&library.folder, &sessions, needs).map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = worker.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                if !matches!(view.timeline.metadata, Metadata::Loading(_, id) if id == request) {
                    return;
                }
                view.timeline.metadata = match result {
                    Ok(index) => Metadata::Ready(needs, index),
                    Err(error) => {
                        view.error = Some(error);
                        Metadata::Failed(needs)
                    }
                };
                view.timeline.dirty = true;
                cx.notify();
            });
        })
        .detach();
    }

    fn ensure_candidates(&mut self, cx: &Context<Self>) {
        if self.timeline.session != self.session || self.timeline.query != self.find.applied {
            self.timeline.flagged = None;
            self.timeline.flag_refresh = None;
            self.timeline.candidates = Candidates::Idle;
        }
        // Nearby new speech can change earlier findings. Keep the current
        // list usable while one scan catches up, even during a long call.
        if self.timeline.flag_refresh.is_none()
            && let Some((len, _)) = &self.timeline.flagged
            && self.transcript.as_ref().is_some_and(|t| t.count() != *len)
            && self
                .session
                .is_none_or(|id| self.live.as_ref().is_none_or(|live| live.id == id))
            && let Some(query) = Query::parse(&self.find.applied)
        {
            self.search_directory(query, cx);
            return;
        }
        if !matches!(self.timeline.candidates, Candidates::Idle) {
            return;
        }
        self.timeline.candidates = Candidates::Scan;
        // A small in-memory search costs less than reopening a campaign index.
        let Some(data) = &self.transcript else { return };
        let Some(query) =
            Query::parse(&self.find.applied).filter(|_| !self.find.applied.is_empty())
        else {
            return;
        };
        if data.pages.is_some() || query.uses_flags() {
            self.search_directory(query, cx);
            return;
        }
        let covered = data.lines.len();
        if covered < 512 || data.revisions.is_empty() {
            return;
        }
        let Some(plan) = query.index_plan(Some(&self.references)) else {
            return;
        };
        let Some(library) = self.library() else {
            return;
        };
        let session = self.session;
        let request = Uuid::new_v4();
        self.timeline.candidates = Candidates::Loading(request);
        let worker = self.runtime.spawn_blocking(move || {
            use quill_core::storage::Index;
            let index = match session {
                Some(id) => Index::open_session(&library.folder, id),
                None => Index::open(&library.folder),
            }
            .ok()?;
            let revisions = index.revisions().ok()?;
            let ids = index.run_plan(plan, session).ok()?;
            Some((ids, revisions))
        });
        cx.spawn(async move |this, cx| {
            let result = worker.await.ok().flatten();
            let _ = this.update(cx, |view, cx| {
                if !matches!(view.timeline.candidates, Candidates::Loading(id) if id == request) {
                    return;
                }
                view.timeline.candidates =
                    if let (Some((ids, revisions)), Some(data)) = (result, &view.transcript) {
                        let verified = revisions
                            .into_iter()
                            .filter_map(|(id, stamp)| {
                                (data.revisions.get(&id) == Some(&stamp)).then_some(id)
                            })
                            .collect();
                        Candidates::Ready {
                            ids,
                            verified,
                            covered,
                        }
                    } else {
                        Candidates::Scan
                    };
                view.timeline.dirty = true;
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn sync_timeline(&mut self, cx: &Context<Self>) {
        self.ensure_candidates(cx);
        let search = self.find.applied.as_str();
        let timeline = &mut self.timeline;
        let scroll = &self.transcript_scroll;
        let filter_changed = timeline.session != self.session || search != timeline.query;
        let prefs = match &self.dialog {
            Some(Dialog::Settings { draft, .. }) => draft,
            _ => &self.settings,
        };
        let zoom = prefs.dialogue_zoom();
        let targets = tags::Metrics {
            large: prefs.large_classification_targets,
        };
        if timeline.zoom != zoom
            || timeline.targets != targets
            || timeline.interface_zoom != prefs.interface_percent()
        {
            timeline.interface_zoom = prefs.interface_percent();
            timeline.zoom = zoom;
            timeline.targets = targets;
            scroll.remeasure();
            self.review_scroll.remeasure();
        }
        let count = self.transcript.as_ref().map_or(0, Transcript::count);
        if (filter_changed || (timeline.dirty && !search.is_empty()))
            && let Some(pages) = self.transcript.as_mut().and_then(|t| t.pages.as_mut())
        {
            pages.clear();
        }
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
                let context = self
                    .campaigns
                    .iter()
                    .find(|c| Some(c.id) == self.active)
                    .zip(self.cast.as_ref());
                timeline.rebuild(self.transcript.as_ref(), &self.references, context);
                scroll.reset_with_uniform_height(timeline.rows.len(), px(targets.row() + 16.));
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
        if matches!(timeline.candidates, Candidates::Loading(_)) {
            if self.transcript.as_ref().is_none_or(|t| t.pages.is_none()) {
                self.ensure_search_metadata(cx);
            }
            return;
        }
        if let Some(target) = self.jump_target.take() {
            let offset = self
                .nav
                .offset
                .take()
                .filter(|(id, _)| *id == target)
                .map_or(px(0.), |(_, value)| value);
            if let Some(index) = timeline.rows.iter().position(|r| r.id == target) {
                scroll.scroll_to(gpui::ListOffset {
                    item_ix: index,
                    offset_in_item: offset,
                });
            }
        } else if timeline.follow_pending {
            scroll.scroll_to_end();
        }
        timeline.follow_pending = false;
        self.ensure_search_metadata(cx);
        self.request_pages(self.transcript_scroll.logical_scroll_top().item_ix, cx);
    }
}

// Reuse Find's revision checks, metadata and final matcher. Keep only the
// requested result window, never an open index, while the search view is shown.
impl Timeline {
    pub(super) fn campaign_lines(
        expression: &str,
        data: &Transcript,
        refs: &ReferenceLibrary,
        lists: Option<Lists>,
        findings: Vec<Finding>,
        folder: &std::path::Path,
        window: std::ops::Range<usize>,
    ) -> StorageResult<Vec<Line>> {
        let limit = window.len();
        let mut offset = window.start;
        let mut filter = Self {
            query: expression.to_owned(),
            compiled: Some(Query::compile(expression)),
            lists,
            flagged: Some((data.count(), findings.into_iter().map(|f| f.id).collect())),
            ..Default::default()
        };
        let mut rows = Vec::new();
        if let Some(pages) = &data.pages {
            let matches = filter.matching_ids(data, refs)?;
            let ids = data
                .display_indices(None)
                .map(|i| pages.directory[i].id)
                .filter(|id| matches.contains(id))
                // The in-memory live tail follows these indexed rows. A page
                // can straddle the boundary, so carry any remaining skip.
                .filter(|_| {
                    if offset == 0 {
                        return true;
                    }
                    offset -= 1;
                    false
                })
                .take(limit)
                .collect::<Vec<_>>();
            if !ids.is_empty() {
                rows = pages.library.read_page(&ids, &data.revisions)?;
            }
        } else {
            if let Some(needs) = filter.search_needs() {
                let sessions = data.sessions.iter().map(|s| s.id).collect::<Vec<_>>();
                filter.metadata = Metadata::Ready(needs, Index::load(folder, &sessions, needs)?);
            }
            for (i, (_, note)) in data.highlights.iter().enumerate() {
                filter.notes.entry(note.line).or_default().push(i);
            }
        }
        for line in data.display_rows(None) {
            if rows.len() >= limit {
                break;
            }
            if !data.binned.contains(&line.id) && filter.matches(0, line, None, data, refs) {
                if offset > 0 {
                    offset -= 1;
                } else {
                    rows.push(line.clone());
                }
            }
        }
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_search_uses_visible_transcript_ids_and_limits_each_page() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let mut data = archive(vec![
            sample(1, "A", "ferry"),
            sample(2, "B", "boat"),
            sample(3, "B", "ferry"),
            sample(4, "A", "ferry"),
        ]);
        data.binned.insert(Uuid::from_u128(1));
        let run = |q, limit| {
            Timeline::campaign_lines(
                q,
                &data,
                &ReferenceLibrary::default(),
                None,
                vec![],
                dir.path(),
                limit,
            )
        };
        let hits = run(
            "workspace:(sessions comments) (speaker:A OR speaker:B) ferry",
            0..1,
        )?;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].id, Uuid::from_u128(3));
        let second = run("ferry", 1..2)?;
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].id, Uuid::from_u128(4));
        assert!(run("ferry", 2..52)?.is_empty());
        assert!(run("workspace:notebook OR title:ferry", 0..50)?.is_empty());
        Ok(())
    }

    fn sample(id: u128, speaker: &str, text: &str) -> Line {
        serde_json::from_value(json!({
            "id": Uuid::from_u128(id), "session": Uuid::nil(), "sessionStart": 0.,
            "time": id as f64, "speaker": speaker, "text": text, "source":"Discord"
        }))
        .expect("valid JSON fixture")
    }

    fn archive(lines: Vec<Line>) -> Transcript {
        Transcript {
            pages: None,
            lines,
            sessions: vec![],
            binned: Default::default(),
            highlights: vec![],
            revisions: Default::default(),
        }
    }

    #[test]
    fn candidate_filter_only_applies_to_verified_rows_and_preserves_live_appends() {
        let mut data = archive(vec![sample(1, "A", "needle"), sample(2, "B", "needle")]);
        let session = data.lines[0].session;
        data.revisions.insert(session, "version".into());
        let mut timeline = Timeline {
            query: "needle".into(),
            candidates: Candidates::Ready {
                ids: HashSet::from([data.lines[1].id]),
                verified: HashSet::from([session]),
                covered: 2,
            },
            ..Default::default()
        };
        let refs = ReferenceLibrary::default();
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(timeline.rows.len(), 1);
        data.lines.push(sample(3, "A", "needle"));
        timeline.append(&data, &refs);
        assert_eq!(timeline.rows.len(), 2);
        data.revisions.clear();
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(timeline.rows.len(), 3);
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
        timeline.rebuild(Some(&data), &refs, None);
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
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(
            positions(&timeline),
            [(0, true, false, true), (3, false, true, false)]
        );
        data.lines[3].actor = Some("Other".into());
        timeline.rebuild(Some(&data), &refs, None);
        assert!(timeline.rows[1].first);
    }

    #[test]
    fn live_extension_keeps_all_sessions_order_and_matches_a_full_reload() {
        let mut data = archive((1..=3000).map(|i| sample(i, "A", "one")).collect());
        let mut timeline = Timeline::default();
        let refs = ReferenceLibrary::default();
        timeline.rebuild(Some(&data), &refs, None);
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
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(appended, timeline.rows);
        timeline.session = Some(Uuid::nil());
        timeline.rebuild(Some(&data), &refs, None);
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
        timeline.rebuild(Some(&data), &refs, None);
        assert!(data.append_live(sample(3, "A", "keep")));
        timeline.append(&data, &refs);
        assert!(timeline.rows[0].last && timeline.rows[1].first);
        let appended = timeline.rows.clone();
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(appended, timeline.rows);
    }

    #[test]
    fn duplicate_merge_origins_are_skipped_only_in_all_sessions() {
        let mut merged = sample(2, "A", "merged");
        merged.origin_line_id = Some(Uuid::from_u128(1));
        merged.session = Uuid::from_u128(4);
        let data = archive(vec![sample(1, "A", "source"), merged]);
        let mut timeline = Timeline::default();
        timeline.rebuild(Some(&data), &ReferenceLibrary::default(), None);
        assert_eq!(timeline.rows.len(), 1);
        assert_eq!(timeline.rows[0].index, 0);
        timeline.session = Some(Uuid::from_u128(4));
        timeline.rebuild(Some(&data), &ReferenceLibrary::default(), None);
        assert_eq!(timeline.rows[0].index, 1);
    }
    #[test]
    fn chapter_and_review_filters_follow_versions_and_keep_sessions_separate() -> StorageResult<()>
    {
        let dir = tempfile::tempdir()?;
        let folder = dir.path();
        let mut adjacent = sample(3, "Robin", "Other session");
        adjacent.session = Uuid::from_u128(102);
        let mut data = archive(vec![
            sample(1, "Taylor", "Crossing begins"),
            sample(2, "Robin", "The old ferry"),
            adjacent,
            sample(4, "Robin", "The harbour"),
            sample(5, "Robin", "The docks"),
        ]);
        let file = archive::prepare_package(folder, Uuid::nil())?.join("chapters.json");
        store::write(
            &file,
            &json!({"markers": [
                {"id":Uuid::from_u128(7),"lineID":data.lines[0].id,"kind":"chapter","title":"The Crossing"},
                {"id":Uuid::from_u128(8),"lineID":data.lines[1].id,"kind":"scene","title":"At sea"},
                {"id":Uuid::from_u128(9),"lineID":data.lines[4].id,"kind":"chapter","title":"The Docks"},
            ]}),
        )?;
        review::mark(folder, &data.lines[1].review_entry())?;
        let query = r#"chapter:"The Crossing" -speaker:"Taylor" is:unreviewed"#;
        let needs = Query::parse(query)
            .and_then(|q| q.needs())
            .expect("metadata needed");
        let index = Index::load(folder, &[Uuid::nil(), data.lines[2].session], needs)?;
        let mut timeline = Timeline {
            query: query.to_owned(),
            metadata: Metadata::Ready(needs, index),
            ..Default::default()
        };
        let refs = ReferenceLibrary::default();
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(timeline.rows.len(), 1);
        assert_eq!(timeline.rows[0].index, 3);
        data.lines[1].text = "An edited ferry".into();
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(timeline.rows.len(), 2);
        assert_eq!(timeline.rows[0].index, 1);
        timeline.query = r#"scene:"At sea" chapter:"The Crossing""#.into();
        let needs = Query::compile(&timeline.query)
            .expect("valid query")
            .needs()
            .expect("markers");
        timeline.metadata = Metadata::Ready(
            needs,
            Index::load(folder, &[Uuid::nil(), data.lines[2].session], needs)?,
        );
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(
            timeline.rows.iter().map(|r| r.index).collect::<Vec<_>>(),
            [1, 3]
        );
        Ok(())
    }

    #[test]
    fn list_filters_follow_each_rows_session_and_refresh_after_cast_edits() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let mut campaign = campaigns::create(dir.path(), "Harbour", "Server")?;
        campaign.channel_members = vec!["Robin".into(), "Taylor".into()];
        campaign.gm = Some("Robin".into());
        campaign
            .default_actors
            .insert("Robin".into(), "Lark".into());
        let session = Uuid::nil();
        let other = Uuid::new_v4();
        let change = |session, action, name| {
            quill_core::actors::state(dir.path(), session, None, action, name, "")
        };
        change(None, "add", "Offstage")?;
        let cast = change(Some(session), "add", "Mira")?;
        let mut data = archive(vec![
            sample(1, "ROBIN", "One"),
            sample(2, "Taylor", "Two"),
            sample(3, "Robin", "Three"),
            sample(4, "Unknown", "Four"),
            sample(5, "Taylor", "Five"),
        ]);
        data.lines[0].actor = Some("lark".into());
        data.lines[1].actor = Some("MIRA".into());
        data.lines[2].actor = Some("Mira".into());
        data.lines[2].session = other;
        data.lines[3].actor = Some("Offstage".into());
        let refs = ReferenceLibrary::default();
        let mut timeline = Timeline::default();
        let indices = |t: &Timeline| t.rows.iter().map(|row| row.index).collect::<Vec<_>>();
        for (query, expected) in [
            ("speaker:@gm", vec![0, 2]),
            ("speaker:(@gm Taylor) has:actor", vec![0, 1, 2]),
            ("speaker NOT IN speakers", vec![3]),
            ("actor IN roster", vec![0]),
            ("actor: @roster", vec![0]),
            (r#"actor:"@roster""#, vec![]),
            (r#"actor:"*""#, vec![]),
            ("-actor:@roster", vec![1, 2, 3, 4]),
            ("actor:* NOT actor:@roster", vec![1, 2, 3]),
            ("-actor:*", vec![4]),
            ("speaker:@speakers actor:@actors", vec![1]),
            ("-speaker:@speakers", vec![3]),
            ("actor in actors", vec![1]),
            ("actor NOT in roster AND actor not IN actors", vec![2, 3, 4]),
            (
                "speaker:IN speakers (actor IN actors OR actor IN roster)",
                vec![0, 1],
            ),
            ("NOT (actor:not in actors)", vec![1]),
        ] {
            timeline.query = query.into();
            timeline.rebuild(Some(&data), &refs, Some((&campaign, &cast)));
            assert_eq!(indices(&timeline), expected, "{query}");
        }
        let cast = change(Some(other), "import", "Mira")?;
        timeline.invalidate_lists();
        assert!(timeline.dirty);
        timeline.rebuild(Some(&data), &refs, Some((&campaign, &cast)));
        assert_eq!(indices(&timeline), [1, 2]);
        let mut added = sample(6, "Robin", "Six");
        added.actor = Some("Mira".into());
        assert!(data.append_live(added));
        timeline.append(&data, &refs);
        assert_eq!(indices(&timeline), [1, 2, 5]);
        Ok(())
    }

    #[test]
    fn document_name_can_find_inactive_citations_without_adding_chips() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("Harbour Guide.md");
        std::fs::write(
            &path,
            "# Night Watch\nThe guard lights the signal lantern at sunset.\n",
        )?;
        let mut document = quill_core::references::Document::import(&path, None)?;
        let data = archive(vec![
            sample(1, "Taylor", "Night Watch"),
            sample(2, "Taylor", "The docks"),
        ]);
        for active in [false, true] {
            document.active = active;
            let refs = ReferenceLibrary::new(vec![document.clone()]);
            let mut timeline = Timeline::default();
            for (query, expected) in [
                (r#"reference:"harbour guide""#, 1),
                ("has:reference", usize::from(active)),
                (
                    r#"reference:"Harbour Guide" -has:reference"#,
                    usize::from(!active),
                ),
                ("reference:other", 0),
            ] {
                timeline.query = query.into();
                timeline.rebuild(Some(&data), &refs, None);
                assert_eq!(timeline.rows.len(), expected, "{query}");
            }
            assert_eq!(!refs.matches("Night Watch").is_empty(), active);
        }
        Ok(())
    }

    #[test]
    fn grouped_search_recovers_from_incomplete_input_and_filters_live_appends() {
        let mut data = archive(vec![
            sample(1, "Robin", "The harbour"),
            sample(2, "Taylor", "The ferry"),
            sample(3, "Robin", "The lighthouse"),
        ]);
        let refs = ReferenceLibrary::default();
        let mut timeline = Timeline {
            query: "(harbour OR ferry".into(),
            ..Default::default()
        };
        timeline.rebuild(Some(&data), &refs, None);
        assert!(timeline.rows.is_empty());
        assert_eq!(timeline.query_status(), Some(tr("Unmatched parenthesis")));
        timeline.query.push_str(") AND NOT speaker:Taylor");
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(timeline.query_status(), None);
        assert!(data.append_live(sample(4, "Robin", "The ferry")));
        timeline.append(&data, &refs);
        assert_eq!(
            timeline
                .rows
                .iter()
                .map(|row| row.index)
                .collect::<Vec<_>>(),
            [0, 3]
        );
    }

    #[test]
    fn filtered_live_append_respects_tag_and_note_colours() {
        let mut data = archive(vec![sample(1, "Robin", "Ferry")]);
        data.lines[0].tag = "ic".into();
        data.highlights.push((
            Uuid::nil(),
            store::Highlight {
                line: data.lines[0].id,
                id: Uuid::new_v4(),
                colour: Some(0),
                length: 5,
                location: 0,
                quote: None,
                note: None,
                shared_note: None,
                local_only: false,
            },
        ));
        let mut timeline = Timeline {
            query: "tag:ic has:highlight colour:1".into(),
            ..Default::default()
        };
        let refs = ReferenceLibrary::default();
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(timeline.rows.len(), 1);
        assert!(data.append_live(sample(2, "Robin", "Not tagged")));
        timeline.append(&data, &refs);
        assert_eq!(timeline.rows.len(), 1);
        timeline.query = "tag:unclassified".into();
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(timeline.rows.len(), 1);
        assert_eq!(timeline.rows[0].index, 1);
    }
}

#[cfg(test)]
#[path = "page_bench.rs"]
mod page_bench;
#[path = "viewport.rs"]
mod viewport;
