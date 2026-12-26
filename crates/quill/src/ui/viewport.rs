//! The navigation directory has no transcript text. Resolve visible pages
//! in display order, including sparse search results and merged sessions.
use super::*;
use quill_core::storage::Index as ArchiveIndex;
use store::pages::PAGE_SIZE;

impl Timeline {
    pub(super) fn rebuild_directory(&mut self, data: &Transcript) {
        let dir = data.directory();
        for i in data.display_indices(self.session) {
            let h = &dir[i];
            let date = self.session.is_none().then(|| store::day(h.time));
            self.turn_break |= self.previous.is_none_or(|p| {
                let prev = &dir[p];
                prev.session != h.session || prev.foundry || h.foundry || prev.panel != h.panel
            }) || date != self.day;
            self.previous = Some(i);
            if data.binned.contains(&h.id)
                || (!self.query.is_empty()
                    && !matches!(&self.candidates,Candidates::Paged(ids) if ids.contains(&h.id)))
            {
                continue;
            }
            self.push_row(i, h.id, date);
        }
    }

    // The index supplies candidates. Use the same Rust matcher as the live
    // tail, including references, merged chapters and review state. Keep
    // only the matching IDs once each batch has been checked.
    pub(super) fn matching_ids(
        &mut self,
        data: &Transcript,
        refs: &ReferenceLibrary,
    ) -> StorageResult<HashSet<Uuid>> {
        let pages = data.pages.as_ref().expect("paged search");
        let folder = &pages.library.folder;
        if let Some(needs) = self.search_needs() {
            let sessions = data.sessions.iter().map(|s| s.id).collect::<Vec<_>>();
            self.metadata = Metadata::Ready(needs, Index::load(folder, &sessions, needs)?);
        }
        for (i, (_, note)) in data.highlights.iter().enumerate() {
            self.notes.entry(note.line).or_default().push(i);
        }
        let index = ArchiveIndex::snapshot(folder)?;
        let current: HashMap<_, _> = index.revisions()?.into_iter().collect();
        if data
            .revisions
            .iter()
            .any(|(id, s)| current.get(id) != Some(s))
        {
            return Err(io::Error::other("Transcript snapshot changed").into());
        }
        let candidates = if self.search_needs().is_none() {
            let query = self
                .compiled
                .as_ref()
                .and_then(|v| v.as_ref().ok())
                .expect("valid query");
            index.candidates(query, self.session, Some(refs))?
        } else {
            None
        };
        drop(index);
        let session = self.session;
        let mut matches = HashSet::new();
        let mut batch = Vec::with_capacity(PAGE_SIZE);
        let mut check = |batch: &mut Vec<Uuid>| -> StorageResult<()> {
            // Release each SQLite read lock before running the Rust
            // matcher so long searches cannot block the journal writer.
            if batch.is_empty() {
                return Ok(());
            }
            for line in pages.library.read_page(batch, &data.revisions)? {
                if self.matches(0, &line, None, data, refs) {
                    matches.insert(line.id);
                }
            }
            batch.clear();
            Ok(())
        };
        for i in data.display_indices(session) {
            let h = &pages.directory[i];
            if !data.binned.contains(&h.id)
                && (h.foundry || candidates.as_ref().is_none_or(|ids| ids.contains(&h.id)))
            {
                batch.push(h.id);
                if batch.len() == PAGE_SIZE {
                    check(&mut batch)?;
                }
            }
        }
        check(&mut batch)?;
        Ok(matches)
    }
}

impl Desktop {
    pub(super) fn search_directory(&mut self, query: Query, cx: &Context<Self>) {
        let Some(data) = self.transcript.as_ref() else {
            return;
        };
        let scan = query
            .uses_flags()
            .then(|| self.review_scan(self.session))
            .flatten();
        let count = data.count();
        let snapshot = data.search_snapshot();
        let lists = self
            .current_campaign()
            .zip(self.cast.as_ref())
            .filter(|_| query.uses_lists())
            .map(|(c, cast)| Lists::new(c, cast));
        let mut filter = Timeline {
            query: self.find.applied.clone(),
            compiled: Some(Ok(query)),
            session: self.session,
            lists,
            ..Default::default()
        };
        let request = Uuid::new_v4();
        if self.timeline.flagged.is_some() {
            self.timeline.flag_refresh = Some(request);
        } else {
            self.timeline.candidates = Candidates::Loading(request);
        }
        let refs = self.references.clone();
        let job = self.runtime.spawn_blocking(move || {
            if let Some(scan) = scan {
                let findings = scan.run(&refs).map_err(|e| e.to_string())?;
                filter.flagged = Some((count, findings.into_iter().map(|f| f.id).collect()));
            }
            filter.candidates = if snapshot.pages.is_some() {
                match filter.matching_ids(&snapshot, &refs) {
                    Ok(ids) => Candidates::Paged(ids),
                    Err(_) => return Ok(None),
                }
            } else {
                Candidates::Scan
            };
            Ok::<_, String>(Some(filter))
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                let t = &mut view.timeline;
                if t.flag_refresh == Some(request) {
                    t.flag_refresh = None;
                } else if !matches!(t.candidates, Candidates::Loading(id) if id == request) {
                    return;
                }
                match result {
                    Ok(Ok(Some(done))) => {
                        t.candidates = done.candidates;
                        t.metadata = done.metadata;
                        t.chapters = done.chapters;
                        t.scenes = done.scenes;
                        t.flagged = done.flagged;
                        t.all_references = done.all_references;
                        t.dirty = true;
                    }
                    Ok(Ok(None)) => view.replay_timeline(cx),
                    _ => {
                        t.flagged = None;
                        t.candidates = Candidates::Failed;
                        t.dirty = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn replay_timeline(&mut self, cx: &mut Context<Self>) {
        // Rebuild off the UI thread. The request token rejects late
        // deliveries if the user switches campaign or edits in the meantime.
        self.start_archive_load(true, cx);
    }

    pub(in crate::ui) fn request_pages(&mut self, index: usize, cx: &Context<Self>) {
        let Some(data) = self.transcript.as_mut() else {
            return;
        };
        let Some(pages) = data.pages.as_mut() else {
            return;
        };
        if pages.pending.is_some() {
            return;
        }
        if let Some((start, ids)) = self.timeline.next_page(index, pages) {
            self.fetch_page(Some(start), ids, cx);
            return;
        }
        // The virtualized review queue can show distant matches together.
        // Share the same five slots with the main timeline.
        if self.review_queue.is_some() {
            self.request_review_page(self.review_scroll.logical_scroll_top().item_ix, cx);
        }
    }

    pub(in crate::ui) fn request_review_page(&mut self, index: usize, cx: &Context<Self>) {
        let (Some(queue), Some(data)) = (&self.review_queue, self.transcript.as_ref()) else {
            return;
        };
        let Some(pages) = data.pages.as_ref() else {
            return;
        };
        if pages.pending.is_some() {
            return;
        }
        let mut missing = false;
        let mut ids = queue
            .findings
            .iter()
            .skip(index.saturating_sub(64))
            .take(192)
            .filter_map(|f| {
                let source = *self.timeline.by_id.get(&f.id)?;
                if source >= pages.directory.len() {
                    return None;
                }
                missing |= data.cached(source).is_none();
                Some(f.id)
            })
            .collect::<Vec<_>>();
        if let Some(&selected) = queue
            .selected
            .as_ref()
            .and_then(|id| self.timeline.by_id.get(id))
        {
            // Keep the selected finding's immediate context available even
            // when the queue and transcript are virtualized independently.
            for index in selected.saturating_sub(2)..=selected.saturating_add(2) {
                if let Some(row) = pages.directory.get(index)
                    && data.cached(index).is_none()
                    && !ids.contains(&row.id)
                {
                    ids.push(row.id);
                    missing = true;
                }
            }
        }
        if missing {
            self.fetch_page(None, ids, cx);
        }
    }

    fn fetch_page(&mut self, start: Option<usize>, ids: Vec<Uuid>, cx: &Context<Self>) {
        let Some(data) = self.transcript.as_mut() else {
            return;
        };
        let Some(pages) = data.pages.as_mut() else {
            return;
        };
        let library = pages.library.clone();
        let revisions = data.revisions.clone();
        let request = Uuid::new_v4();
        let key = if start.is_some() { ids[0] } else { request };
        pages.pending = Some(request);
        let job = self.runtime.spawn_blocking(move || {
            library
                .read_page(&ids, &revisions)
                .map_err(|e| e.to_string())
        });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |view, cx| {
                let Some(pages) = view.transcript.as_mut().and_then(|t| t.pages.as_mut()) else {
                    return;
                };
                if pages.pending != Some(request) {
                    return;
                }
                pages.pending = None;
                if let Ok(Ok(lines)) = result {
                    pages.insert(key, lines);
                    if let Some(start) = start {
                        let end = (start + PAGE_SIZE + 1).min(view.transcript_scroll.item_count());
                        if start < end {
                            view.transcript_scroll.remeasure_items(start..end);
                        }
                    } else {
                        let first = view
                            .review_scroll
                            .logical_scroll_top()
                            .item_ix
                            .saturating_sub(64);
                        let end = (first + 192).min(view.review_scroll.item_count());
                        if first < end {
                            view.review_scroll.remeasure_items(first..end);
                        }
                    }
                } else {
                    view.replay_timeline(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Timeline {
    fn next_page(
        &self,
        index: usize,
        pages: &mut store::pages::Pages,
    ) -> Option<(usize, Vec<Uuid>)> {
        let center = index.min(self.rows.len().saturating_sub(1)) / PAGE_SIZE;
        for page in [Some(center), Some(center + 1), center.checked_sub(1)]
            .into_iter()
            .flatten()
        {
            let start = page * PAGE_SIZE;
            let Some(row) = self.rows.get(start) else {
                continue;
            };
            if pages.touch(row.id) {
                continue;
            }
            let ids = self.rows[start..(start + PAGE_SIZE).min(self.rows.len())]
                .iter()
                .take_while(|r| r.index < pages.directory.len())
                .map(|r| r.id)
                .collect::<Vec<_>>();
            if !ids.is_empty() {
                return Some((start, ids));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(rows: usize) -> StorageResult<(tempfile::TempDir, Library, Uuid)> {
        let tmp = tempfile::tempdir()?;
        let library = Library {
            folder: tmp.path().join("Table/.callnotes"),
        };
        let session = Uuid::new_v4();
        let mut feed = Feed::open(&library, session)?;
        for n in 0..rows {
            let text = if n.is_multiple_of(507) {
                "North harbour"
            } else {
                "Cross the bay"
            };
            let line: Line = serde_json::from_value(json!({
                "id":Uuid::from_u128(n as u128+1),"time":100.+n as f64,
                "session":session,"sessionStart":100.,"speaker":if n==250 {"Sam"}else{"Taylor"},
                "actor":"The Captain","source":"Discord","text":text,"durationMs":980,
                "recordingOffset":n as f64*0.99
            }))?;
            feed.speech(&line, 0.)?;
        }
        feed.publish_due(1.)?;
        Ok((tmp, library, session))
    }

    #[test]
    fn campaign_search_pages_cross_the_archive_and_live_boundary_once() -> StorageResult<()> {
        let (_tmp, library, session) = fixture(1030)?;
        let mut data = library.open_timeline(|_| {})?;
        assert!(data.pages.is_some());
        assert!(data.cached(1014).is_none());
        for n in 1031..=1034 {
            let line = serde_json::from_value(json!({
                "id": Uuid::from_u128(n), "time": 100.0 + n as f64,
                "session": session, "sessionStart": 100., "speaker": "Robin",
                "text": "North harbour", "source": "Discord"
            }))?;
            assert!(data.append_live(line));
        }
        let search = |window| -> StorageResult<Vec<u128>> {
            Ok(Timeline::campaign_lines(
                "harbour",
                &data,
                &ReferenceLibrary::default(),
                None,
                vec![],
                &library.folder,
                window,
            )?
            .iter()
            .map(|line| line.id.as_u128())
            .collect())
        };
        assert_eq!(search(0..2)?, [1, 508]);
        assert_eq!(search(2..4)?, [1015, 1031]);
        assert_eq!(search(4..6)?, [1032, 1033]);
        assert_eq!(search(6..8)?, [1034]);
        assert!(search(8..10)?.is_empty());
        assert!(data.cached(1014).is_none());
        Ok(())
    }

    #[test]
    fn paged_rows_match_resident_search_and_grouping_across_hidden_breaks() -> StorageResult<()> {
        let (_tmp, library, session) = fixture(1030)?;
        let mut preview = 0;
        let mut data = library.open_timeline(|first| preview = first.len())?;
        assert_eq!(preview, PAGE_SIZE);
        assert!(data.lines.is_empty());
        assert!(data.cached(512).is_none());
        let mut eager = library.load_view()?;
        for snapshot in [&mut eager, &mut data] {
            snapshot.sessions[0].custom_name = Some("Last Crossing".into());
        }
        let refs = ReferenceLibrary::default();
        for scope in [None, Some(session)] {
            for input in [
                "",
                "harbour",
                "tag:unclassified AND (speaker:Sam OR harbour)",
                "is:unreviewed",
                r#"session:"Last Crossing" source:speaker has:actor"#,
                "source:microphone OR has:tag",
                "tag:(ic ooc unclassified) speaker:(Taylor Sam)",
                "has:(actor highlight) -source:microphone",
            ] {
                let mut expected = Timeline {
                    session: scope,
                    query: input.into(),
                    ..Default::default()
                };
                let mut actual = Timeline {
                    session: scope,
                    query: input.into(),
                    ..Default::default()
                };
                if !input.is_empty() {
                    actual.compiled = Some(Query::compile(input));
                    actual.candidates = Candidates::Paged(actual.matching_ids(&data, &refs)?);
                    if let Some(needs) = actual.search_needs() {
                        expected.metadata = Metadata::Ready(
                            needs,
                            Index::load(&library.folder, &[session], needs)?,
                        );
                    }
                }
                actual.rebuild(Some(&data), &refs, None);
                expected.rebuild(Some(&eager), &refs, None);
                assert_eq!(actual.rows, expected.rows, "{input}");
                assert_eq!(actual.by_id, expected.by_id);
                if input.starts_with("session:") {
                    assert_eq!(actual.rows.len(), 1030);
                }
                if input == "harbour" {
                    let ids = actual.rows.iter().map(|r| r.id).collect::<Vec<_>>();
                    assert_eq!(ids.len(), 3);
                    assert!(actual.rows[1].first);
                    let fetched = library.read_page(&ids, &data.revisions)?;
                    assert_eq!(fetched[2].id, eager.lines[1014].id);
                    assert_eq!(
                        fetched[2].recording_offset,
                        eager.lines[1014].recording_offset
                    );
                }
            }
        }
        assert!(data.cached(1014).is_none());
        Ok(())
    }

    #[test]
    fn keyboard_and_pointer_turns_survive_a_sparse_search_and_scope_change() -> StorageResult<()> {
        let (_tmp, library, session) = fixture(520)?;
        let campaign = Uuid::new_v4();
        let mut stack = store::RevisionStack::default();
        let refs = ReferenceLibrary::default();
        let selected = Some(session);
        let other = Some(Uuid::new_v4());
        let mut timeline = Timeline {
            query: "harbour".into(),
            compiled: Some(Query::compile("harbour")),
            ..Default::default()
        };
        let data = library.open_timeline(|_| {})?;
        timeline.candidates = Candidates::Paged(timeline.matching_ids(&data, &refs)?);
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(timeline.rows.len(), 2);
        let anchor = timeline.rows[1].id;
        assert!(
            TurnEdit::Tag("ic")
                .apply(&library, &data, other, session, anchor)?
                .is_none()
        );
        for (action, size) in [
            (TurnEdit::Speaker("Robin"), 269),
            (TurnEdit::Tag("ic"), 13),
            (TurnEdit::Actor(None), 13),
        ] {
            let snapshot = library.open_timeline(|_| {})?;
            let (revision, count) = action
                .apply(&library, &snapshot, selected, session, anchor)?
                .expect("turn");
            assert_eq!(count, size);
            stack.record(campaign, revision);
        }
        let snapshot = library.open_timeline(|_| {})?;
        assert!(
            stack
                .step(campaign, other, &library, &snapshot, false)?
                .is_none()
        );
        let check = |speaker, tag, actor| -> StorageResult<()> {
            let data = library.load_view()?;
            assert_eq!(data.lines[250].speaker, "Sam");
            assert_eq!(data.lines[251].speaker, speaker);
            assert_eq!(data.lines[506].tag, "unclassified");
            assert_eq!(data.lines[506].actor.as_deref(), Some("The Captain"));
            assert_eq!(data.lines[507].tag, tag);
            assert_eq!(data.lines[519].actor.as_deref(), actor);
            Ok(())
        };
        check("Robin", "ic", None)?;
        let mut step = |scope, redo| -> StorageResult<()> {
            let mut snapshot = library.open_timeline(|_| {})?;
            snapshot.pages.as_mut().expect("paged").clear();
            assert!(
                stack
                    .step(campaign, scope, &library, &snapshot, redo)?
                    .is_some()
            );
            Ok(())
        };
        step(None, false)?;
        check("Robin", "ic", Some("The Captain"))?;
        step(selected, false)?;
        step(None, false)?;
        check("Taylor", "unclassified", Some("The Captain"))?;
        step(selected, true)?;
        step(None, true)?;
        step(selected, true)?;
        check("Robin", "ic", None)
    }

    #[test]
    fn history_and_shortcut_restores_share_order_and_refuse_a_stale_dialog() -> StorageResult<()> {
        use quill_core::revisions;
        let (_tmp, library, session) = fixture(3)?;
        let campaign = Uuid::new_v4();
        let mut stack = store::RevisionStack::default();
        let rows = library.load_view()?.lines;
        let a = &rows[0];
        let (revision, _) = TurnEdit::Tag("narration")
            .apply(
                &library,
                &library.load_view()?,
                Some(session),
                session,
                a.id,
            )?
            .expect("cascade");
        stack.record(campaign, revision);
        let versions = revisions::history(&library.folder, session, a.id)?;
        let turn = &versions[1];
        stack.record(
            campaign,
            library.undo_group(session, turn.batch.expect("batch"), false)?,
        );
        assert!(
            library
                .restore_entry(a, versions[0].seq, turn.seq, "Restore")
                .is_err()
        );
        let seq = revisions::history(&library.folder, session, a.id)?
            .last()
            .expect("latest")
            .seq;
        stack.record(
            campaign,
            library.restore_entry(a, turn.seq, seq, "Restore")?,
        );
        let check = |expected: [&str; 3]| -> StorageResult<()> {
            let data = library.load_view()?;
            assert_eq!(
                data.lines
                    .iter()
                    .map(|l| l.tag.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
            Ok(())
        };
        let one = ["narration", "unclassified", "unclassified"];
        let all = ["narration"; 3];
        let none = ["unclassified"; 3];
        check(one)?;
        for (redo, expected) in [
            (false, none),
            (false, all),
            (false, none),
            (true, all),
            (true, none),
            (true, one),
        ] {
            stack.step(
                campaign,
                Some(session),
                &library,
                &library.load_view()?,
                redo,
            )?;
            check(expected)?;
        }
        Ok(())
    }

    #[test]
    fn cross_page_merge_undo_and_stale_snapshot_recovery() -> StorageResult<()> {
        let (_tmp, library, session) = fixture(530)?;
        let mut data = library.open_timeline(|_| {})?;
        let ids = BTreeSet::from([Uuid::from_u128(512), Uuid::from_u128(513)]);
        let selected = data.selected_rows(None, &ids)?;
        assert_eq!(selected.len(), 2);
        let mut stack = store::RevisionStack::default();
        let campaign = Uuid::new_v4();
        stack.record(
            campaign,
            library.merge_entries(&selected.iter().collect::<Vec<_>>())?,
        );
        let fresh = library.window(Some(session), |_| {})?;
        assert!(
            library
                .read_page(&[selected[0].id], &data.revisions)
                .is_err()
        );
        assert!(data.replace_session(session, fresh));
        assert_eq!(data.count(), 529);
        assert!(data.cached(511).is_none());
        assert_eq!(data.directory()[511].absorbed_ids, vec![selected[1].id]);
        assert!(
            stack
                .step(campaign, None, &library, &data, false)?
                .is_some()
        );
        assert!(data.replace_session(session, library.window(Some(session), |_| {})?));
        assert_eq!(data.count(), 530);
        assert_eq!(data.directory()[512].id, selected[1].id);
        std::fs::remove_file(library.folder.join("campaign.sqlite3"))?;
        assert_eq!(data.selected_rows(Some(session), &ids)?.len(), 2);
        Ok(())
    }

    #[test]
    fn flagged_uses_queue_findings_with_live_and_evicted_rows() -> StorageResult<()> {
        let (_tmp, library, session) = fixture(PAGE_SIZE + 1)?;
        let mut data = library.open_timeline(|_| {})?;
        let mut live = data
            .lookup(data.directory()[PAGE_SIZE].id)
            .expect("tail")
            .into_owned();
        live.id = Uuid::new_v4();
        live.time += 1.;
        live.speaker = "Discord speaker".into();
        let id = live.id;
        assert!(data.append_live(live));
        data.pages.as_mut().expect("paged").clear();
        let refs = ReferenceLibrary::default();
        let mut timeline = Timeline {
            query: "is:flagged".into(),
            compiled: Some(Query::compile("is:flagged")),
            ..Default::default()
        };
        let entries = review_scan::entries(&data, Some(session))?;
        assert_eq!(entries.len(), PAGE_SIZE + 2);
        let flagged = review::scan(&library.folder, &entries, &["Taylor".into()], &[], &refs)?;
        timeline.flagged = Some((data.count(), flagged.iter().map(|f| f.id).collect()));
        timeline.candidates = Candidates::Paged(timeline.matching_ids(&data, &refs)?);
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(
            timeline.rows.iter().map(|r| r.id).collect::<Vec<_>>(),
            [Uuid::from_u128(251), id]
        );
        Ok(())
    }

    #[test]
    fn live_tail_continues_an_evicted_turn_and_matches_search() -> StorageResult<()> {
        let (_tmp, library, session) = fixture(PAGE_SIZE + 1)?;
        let mut data = library.open_timeline(|_| {})?;
        data.pages.as_mut().expect("window").clear();
        let refs = ReferenceLibrary::default();
        let mut timeline = Timeline::default();
        timeline.rebuild(Some(&data), &refs, None);
        let mut live = data
            .lookup(data.directory()[PAGE_SIZE].id)
            .expect("tail")
            .into_owned();
        live.id = Uuid::new_v4();
        live.time += 1.;
        live.text = "A new harbour".into();
        assert!(data.append_live(live.clone()));
        timeline.append(&data, &refs);
        assert!(!timeline.rows[PAGE_SIZE].last);
        assert!(!timeline.rows[PAGE_SIZE + 1].first);
        assert_eq!(data.cached(PAGE_SIZE + 1).map(|l| l.id), Some(live.id));

        timeline.query = "harbour".into();
        timeline.compiled = Some(Query::compile(&timeline.query));
        timeline.candidates =
            Candidates::Paged(timeline.matching_ids(&data.search_snapshot(), &refs)?);
        timeline.rebuild(Some(&data), &refs, None);
        assert_eq!(timeline.rows.len(), 3);
        assert_eq!(timeline.rows.last().map(|r| r.id), Some(live.id));
        assert_eq!(live.session, session);
        Ok(())
    }

    #[test]
    fn cascade_across_pages_respects_intervening_sessions_and_hidden_copies() -> StorageResult<()> {
        let (_tmp, library, session) = fixture(PAGE_SIZE + 3)?;
        let mut data = library.open_timeline(|_| {})?;
        let snapshot = library.load_session_view(session)?;
        let pages = data.pages.as_mut().expect("window");
        let dir = std::sync::Arc::make_mut(&mut pages.directory);
        dir[PAGE_SIZE - 2].session = Uuid::new_v4();
        dir[PAGE_SIZE + 1].origin_line_id = Some(dir[0].id);
        let target = dir[PAGE_SIZE].id;
        let visible = data.turn_context(&snapshot, None, session, target);
        assert_eq!(
            visible.iter().map(|l| l.id).collect::<Vec<_>>(),
            [
                snapshot.lines[PAGE_SIZE - 1].id,
                target,
                snapshot.lines[PAGE_SIZE + 2].id
            ]
        );
        assert_eq!(
            data.turn_context(&snapshot, Some(session), session, target)
                .len(),
            PAGE_SIZE + 3
        );
        Ok(())
    }

    #[test]
    fn jump_prioritises_target_then_prefetches_neighbour() -> StorageResult<()> {
        let (_tmp, library, _) = fixture(PAGE_SIZE * 2 + 6)?;
        let mut data = library.open_timeline(|_| {})?;
        let mut timeline = Timeline::default();
        timeline.rebuild(Some(&data), &ReferenceLibrary::default(), None);
        let pages = data.pages.as_mut().expect("window");
        let last = timeline.rows.len() - 1;
        for (expected, size) in [(PAGE_SIZE * 2, 6), (PAGE_SIZE, PAGE_SIZE)] {
            let (start, ids) = timeline.next_page(last, pages).expect("uncached page");
            assert_eq!((start, ids.len()), (expected, size));
            pages.insert(ids[0], library.read_page(&ids, &data.revisions)?);
        }
        assert!(timeline.next_page(last, pages).is_none());
        assert!(timeline.next_page(0, pages).is_none());
        Ok(())
    }

    #[test]
    fn cache_evicts_the_least_recently_used_page_and_discards_pending_work() -> StorageResult<()> {
        let (_tmp, library, _) = fixture(520)?;
        let mut data = library.open_timeline(|_| {})?;
        let rows = library.read_page(
            &data.directory()[..6]
                .iter()
                .map(|h| h.id)
                .collect::<Vec<_>>(),
            &data.revisions,
        )?;
        let first = rows[0].id;
        let second = rows[1].id;
        let pages = data.pages.as_mut().expect("window");
        pages.clear();
        for (n, line) in rows.into_iter().enumerate() {
            if n == 5 {
                assert!(pages.touch(first));
            }
            pages.insert(line.id, vec![line]);
        }
        assert_eq!(pages.resident(), 5);
        assert!(pages.cached(first).is_some());
        assert!(pages.cached(second).is_none());
        pages.pending = Some(Uuid::new_v4());
        pages.clear();
        assert!(pages.pending.is_none());
        assert_eq!(pages.resident(), 0);
        Ok(())
    }
}
