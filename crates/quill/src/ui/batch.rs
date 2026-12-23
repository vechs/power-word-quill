//! Local, opt-in second passes. Workers only read the archive. The UI owns
//! proposals, checks the current revision and publishes only accepted changes.
use super::*;
use quill_core::rewhisper::Review;
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, Ordering},
};
use store::TranscriptionMode;

enum Scope {
    Session(Uuid),
    Selection(BTreeSet<Uuid>),
    Section(Uuid, Uuid, Option<Uuid>),
    Range(Uuid, PathBuf, f64, f64),
}

impl Scope {
    fn candidates(&self, lines: &[Line]) -> BTreeSet<Uuid> {
        let mut result = BTreeSet::new();
        let mut inside = false;
        for line in lines {
            let include = match self {
                Self::Session(id) | Self::Range(id, ..) => *id == line.session,
                Self::Selection(ids) => ids.contains(&line.id),
                Self::Section(session, first, end) => {
                    if line.session != *session {
                        continue;
                    }
                    if Some(line.id) == *end {
                        break;
                    }
                    inside |= line.id == *first;
                    inside
                }
            };
            if include {
                result.insert(line.id);
            }
        }
        result
    }

    fn includes(&self, path: &std::path::Path, offset: f64, duration: Option<u64>) -> bool {
        match self {
            Self::Range(_, file, start, end) => {
                file == path
                    && offset < *end
                    && (offset >= *start || offset + duration.unwrap_or(0) as f64 / 1000. > *start)
            }
            _ => true,
        }
    }
}

enum Change {
    Text(String, Vec<quill_core::timing::Word>),
    Gap(GapDraft, Uuid, f64),
}

struct Proposal {
    before: Line,
    change: Change,
}

impl Proposal {
    fn matches_archive(&self, data: &Transcript) -> bool {
        if data.binned.contains(&self.before.id)
            || !data.lines.iter().any(|line| self.unchanged(line))
        {
            return false;
        }
        if let Change::Gap(_, next, time) = self.change {
            // Another editor may already have inserted a row in this gap.
            !data.binned.contains(&next)
                && data.lines.iter().any(|line| {
                    line.session == self.before.session && line.id == next && line.time == time
                })
                && !data.lines.iter().any(|line| {
                    line.session == self.before.session
                        && line.time > self.before.time
                        && line.time < time
                })
        } else {
            true
        }
    }

    fn unchanged(&self, current: &Line) -> bool {
        let old = &self.before;
        current.id == old.id
            && current.session == old.session
            && current.time == old.time
            && current.recording_offset == old.recording_offset
            && current.audio_session_id == old.audio_session_id
            && current.duration_ms == old.duration_ms
            && current.tag == old.tag
            && current.actor == old.actor
            && current.speaker == old.speaker
            && current.text == old.text
            && current.original_text == old.original_text
            && current.source == old.source
            && current.foundry.is_none()
            && current.absorbed_ids.is_empty()
    }
}

#[derive(Default)]
struct Progress {
    done: usize,
    total: usize,
    failed: usize,
}

#[derive(Default)]
pub(super) struct Batch {
    cancel: Arc<AtomicBool>,
    folder: Option<PathBuf>,
    progress: Progress,
    running: bool,
    proposals: VecDeque<Proposal>,
}

impl Batch {
    pub(super) fn retain_campaign(&mut self, library: Option<&Library>) {
        if self.folder.as_ref() != library.map(|lib| &lib.folder) {
            self.clear();
        }
    }

    pub(super) fn clear(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        *self = Self::default();
    }
}

impl Drop for Batch {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn protected(folder: &std::path::Path, sessions: BTreeSet<Uuid>) -> StorageResult<BTreeSet<Uuid>> {
    // Original text captures most edits, but manual insertions and speaker-only
    // corrections can still have no originalText field.
    let mut skip = BTreeSet::new();
    for id in sessions {
        let journal = archive::package(folder, id).join("feed-journal.jsonl");
        for row in archive::read_complete_lines(&journal)? {
            let event: serde_json::Value = serde_json::from_str(&row)?;
            let record = &event["record"];
            if record["type"] == "correction"
                && !matches!(
                    record["edit_source"].as_str(),
                    Some("Discord activity" | "Table activity")
                )
                && let Some(id) = event["lineID"]
                    .as_str()
                    .and_then(|s| s.parse::<Uuid>().ok())
            {
                skip.insert(id);
            }
        }
    }
    Ok(skip)
}

struct Target<'a> {
    line: &'a Line,
    path: PathBuf,
    offset: f64,
    seconds_to_next: Option<f64>,
    review_gap: bool,
    index: usize,
}

fn targets<'a>(
    library: &Library,
    transcript: &'a Transcript,
    scope: &Scope,
    sorted: &[&'a Line],
) -> StorageResult<Vec<Target<'a>>> {
    let ids = scope.candidates(&transcript.lines);
    let skip = protected(
        &library.folder,
        sorted
            .iter()
            .filter(|line| ids.contains(&line.id))
            .map(|l| l.session)
            .collect(),
    )?;
    let reviewed = store::read::<BTreeMap<Uuid, serde_json::Value>>(
        &library.folder.join("ReviewedEntries.json"),
    )?
    .unwrap_or_default();
    let mut audio = library.audio_lookup(false);
    let mut targets = Vec::new();
    for (index, &line) in sorted.iter().enumerate() {
        if !ids.contains(&line.id)
            || transcript.binned.contains(&line.id)
            || skip.contains(&line.id)
            || line.foundry.is_some()
            || line.original_text.is_some()
            || !line.absorbed_ids.is_empty()
            || reviewed.get(&line.id).is_some_and(|v| {
                v["text"] == line.text
                    && v["speaker"] == line.speaker
                    && v["actor"].as_str() == line.actor.as_deref()
            })
        {
            continue;
        }
        let Some((path, offset)) = audio.locate(line)? else {
            continue;
        };
        if !scope.includes(path, offset, line.duration_ms) {
            continue;
        }
        let path = path.to_owned();
        let mut seconds_to_next = None;
        let mut review_gap = false;
        if let Some(&next) = sorted
            .get(index + 1)
            .filter(|other| other.session == line.session)
            && let Some((next_path, next_offset)) = audio.locate(next)?
            && next_path == path
        {
            let delta = next_offset - offset;
            if delta > 0. && (delta - (next.time - line.time)).abs() < 0.25 {
                seconds_to_next = Some(if let Scope::Range(_, _, _, end) = scope {
                    delta.min(*end - offset)
                } else {
                    delta
                });
                review_gap = !transcript.binned.contains(&next.id);
            }
        }
        targets.push(Target {
            line,
            path,
            offset,
            seconds_to_next,
            review_gap,
            index,
        });
    }
    Ok(targets)
}

fn process(
    library: &Library,
    scope: &Scope,
    cancel: &AtomicBool,
    progress: &mpsc::UnboundedSender<Progress>,
    mut decode: impl FnMut(&Clip, bool) -> StorageResult<Review>,
) -> StorageResult<VecDeque<Proposal>> {
    let transcript = library.load(false)?;
    let mut sorted: Vec<_> = transcript.lines.iter().collect();
    sorted.sort_by(|a, b| {
        a.session
            .cmp(&b.session)
            .then_with(|| a.time.total_cmp(&b.time))
    });
    let targets = targets(library, &transcript, scope, &sorted)?;
    let total = targets.len();
    let mut proposals = VecDeque::new();
    let mut failed = 0;
    let _ = progress.send(Progress {
        total,
        ..Default::default()
    });
    for (completed, item) in targets.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let line = item.line;
        let nearby = |other: &&Line| {
            other.session == line.session && (other.time - line.time).abs() <= CONTEXT_SECONDS
        };
        let before = sorted[..item.index]
            .iter()
            .rev()
            .copied()
            .take_while(nearby);
        let after = sorted[item.index + 1..].iter().copied().take_while(nearby);
        let mut context: Vec<_> = before
            .chain(after)
            .filter(|other| !transcript.binned.contains(&other.id))
            .map(|other| ContextLine {
                relative_seconds: other.time - line.time,
                text: other.text.clone(),
            })
            .collect();
        context.sort_by(|a, b| a.relative_seconds.total_cmp(&b.relative_seconds));
        let clip = Clip {
            speaker: line.speaker.clone(),
            recording: item.path,
            offset: item.offset,
            duration_ms: line.duration_ms,
            microphone: Some(line.source.eq_ignore_ascii_case("microphone")),
            seconds_to_next: item.seconds_to_next,
            context,
        };
        match decode(&clip, item.review_gap) {
            Ok(result) => {
                if let Some(gap) = result.gap
                    && let Some(next) = sorted.get(item.index + 1)
                {
                    proposals.push_back(Proposal {
                        before: line.clone(),
                        change: Change::Gap(gap, next.id, next.time),
                    });
                }
                if let Some(text) = result
                    .text
                    .filter(|value| !value.trim().is_empty() && *value != line.text)
                {
                    proposals.push_back(Proposal {
                        before: line.clone(),
                        change: Change::Text(text, result.words),
                    });
                }
            }
            Err(_) => failed += 1,
        }
        if progress
            .send(Progress {
                done: completed + 1,
                total,
                failed,
            })
            .is_err()
        {
            break;
        }
    }
    Ok(proposals)
}

fn run(
    library: &Library,
    scope: &Scope,
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &mpsc::UnboundedSender<Progress>,
) -> StorageResult<VecDeque<Proposal>> {
    let reviewer = media::open_reviewer(
        settings.review_model(),
        &settings.acceleration,
        settings.processing,
    )?;
    process(library, scope, cancel, progress, reviewer)
}

impl Desktop {
    pub(super) fn mode_settings(&self, draft: &Settings, cx: &Context<Self>) -> Div {
        use TranscriptionMode::{Deferred, Hybrid, Live};
        let detail = match draft.transcription_mode {
            Live => tr("Transcribe while recording."),
            Deferred => tr("Record first. Transcribe when recording stops."),
            Hybrid => tr("Transcribe live, then suggest changes after recording."),
        };
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(setting_row(
                tr("Transcription"),
                div().flex().flex_wrap().gap_1().children(
                    [
                        (Live, tr("Live")),
                        (Deferred, tr("Deferred")),
                        (Hybrid, tr("Hybrid")),
                    ]
                    .into_iter()
                    .enumerate()
                    .map(|(i, (mode, title))| {
                        let selected = draft.transcription_mode == mode;
                        button(("transcription-mode", i), title)
                            .aria_selected(selected)
                            .when(selected, |b| {
                                b.bg(color(ACCENT)).text_color(color(BACKGROUND))
                            })
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(Dialog::Settings { draft, .. }) = &mut v.dialog {
                                    draft.transcription_mode = mode;
                                    cx.notify();
                                }
                            }))
                    }),
                ),
            ))
            .child(label(detail).whitespace_normal())
    }

    pub(super) fn rewhisper_session(&mut self, id: Uuid, cx: &mut Context<Self>) {
        self.start_batch(Scope::Session(id), cx);
    }
    pub(super) fn rewhisper_selected(&mut self, ids: BTreeSet<Uuid>, cx: &mut Context<Self>) {
        self.start_batch(Scope::Selection(ids), cx);
    }
    pub(super) fn rewhisper_chapter(
        &mut self,
        session: Uuid,
        first: Uuid,
        next: Option<Uuid>,
        cx: &mut Context<Self>,
    ) {
        self.start_batch(Scope::Section(session, first, next), cx);
    }
    pub(super) fn rewhisper_range(&mut self, start: f64, end: f64, cx: &mut Context<Self>) {
        if let Some(playback) = &self.playback
            && start < end
        {
            self.start_batch(
                Scope::Range(playback.session, playback.path.clone(), start, end),
                cx,
            );
        }
    }
    fn start_batch(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.live.is_some() || self.merging || self.rewhispering.is_some() || self.importing_zip
        {
            return;
        }
        let Some(library) = self.library() else {
            return;
        };
        self.batch.retain_campaign(Some(&library));
        self.batch.folder = Some(library.folder.clone());
        let token = Uuid::new_v4();
        self.rewhispering = Some(token);
        self.batch.running = true;
        self.batch.progress = Progress::default();
        let settings = self.settings.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.batch.cancel = Arc::clone(&cancel);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let job = self.runtime.spawn_blocking(move || {
            run(&library, &scope, &settings, &cancel, &tx).map_err(|e| e.to_string())
        });
        self.menu = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            while let Some(progress) = rx.recv().await {
                if this
                    .update(cx, |v, cx| {
                        if v.rewhispering == Some(token) && v.batch.running {
                            v.batch.progress = progress;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |v, cx| {
                if v.rewhispering != Some(token) {
                    return;
                }
                v.rewhispering = None;
                cx.notify();
                if !v.batch.running {
                    return;
                }
                v.batch.running = false;
                if v.batch.cancel.load(Ordering::Relaxed) {
                    return;
                }
                match result {
                    Ok(proposals) => {
                        let mut seen: BTreeSet<_> = v
                            .batch
                            .proposals
                            .iter()
                            .map(|p| (p.before.id, matches!(p.change, Change::Gap(..))))
                            .collect();
                        v.batch.proposals.extend(proposals.into_iter().filter(|p| {
                            seen.insert((p.before.id, matches!(p.change, Change::Gap(..))))
                        }));
                        let status = &v.batch.progress;
                        if status.total == 0 {
                            v.inform(tr("No matching transcript entries."), cx);
                        } else if status.failed > 0 {
                            v.inform(
                                format!(
                                    "{} · {}/{} {}",
                                    tr("Rewhisper"),
                                    status.failed,
                                    status.total,
                                    tr("skipped")
                                ),
                                cx,
                            );
                        } else if v.batch.proposals.is_empty() {
                            v.inform(tr("No text would change."), cx);
                        }
                    }
                    Err(error) => v.error = Some(error),
                }
            });
        })
        .detach();
    }

    fn accept_proposal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(proposal), Some(library)) = (self.batch.proposals.front(), self.library()) else {
            return;
        };
        let id = proposal.before.id;
        let fresh = library.load(false).map(|data| {
            self.batch.folder.as_ref() == Some(&library.folder) && proposal.matches_archive(&data)
        });
        let Some(fresh) = self.result(fresh, cx) else {
            return;
        };
        if !fresh {
            self.batch.proposals.pop_front();
            self.error = Some(tr("Entry changed while Rewhisper was running.").into());
            cx.notify();
            return;
        }
        let Some(proposal) = self.batch.proposals.front() else {
            return;
        };
        match &proposal.change {
            Change::Text(text, words) => {
                let saved = library.correct(
                    &proposal.before,
                    json!({"text":text,"words":words,"edit_source":"Rewhisper"}),
                );
                if self.result(saved, cx).is_none() {
                    return;
                }
                self.reload(cx);
            }
            Change::Gap(draft, ..) => {
                let text = field(draft.text.clone(), cx);
                window.focus(&text.read(cx).focus_handle(cx), cx);
                self.dialog = Some(Dialog::Edit {
                    id,
                    text,
                    speaker: "Discord speaker".into(),
                    actor: None,
                    tag: quill_core::classification::unclassified(),
                    recovered_offset: Some(draft.offset_after_entry),
                });
            }
        }
        self.batch.proposals.pop_front();
        cx.notify();
    }

    pub(super) fn batch_panel(&self, cx: &Context<Self>) -> Option<Div> {
        if self.batch.running {
            let p = &self.batch.progress;
            return Some(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(label(format!(
                        "{} {}/{}",
                        tr("Rewhispering…"),
                        p.done,
                        p.total
                    )))
                    .when(!self.batch.cancel.load(Ordering::Relaxed), |row| {
                        row.child(button("stop-rewhisper", tr("Cancel")).on_click(cx.listener(
                            |v, _, _, cx| {
                                v.batch.cancel.store(true, Ordering::Relaxed);
                                cx.notify();
                            },
                        )))
                    }),
            );
        }
        if self.live.is_some() || self.page != Page::Transcript {
            return None;
        }
        let item = self.batch.proposals.front()?;
        let id = item.before.id;
        let (title, text) = match &item.change {
            Change::Text(text, _) => (tr("✓ Accept"), text),
            Change::Gap(gap, ..) => (tr("Review recovered speech"), &gap.text),
        };
        Some(
            card()
                .flex_none()
                .p_2()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_2()
                        .child(label(format!(
                            "{} · {} · {} {} · {}",
                            tr("Rewhisper"),
                            self.batch.proposals.len(),
                            store::day(item.before.time),
                            store::clock(item.before.time),
                            item.before.speaker
                        )))
                        .child(
                            tool_button("listen-rewhisper", "play.svg", tr("Play entry"))
                                .on_click(cx.listener(move |v, _, _, cx| v.play_line(id, cx))),
                        )
                        .child(button("accept-rewhisper", title).on_click(
                            cx.listener(move |v, _, window, cx| v.accept_proposal(window, cx)),
                        ))
                        .child(
                            button("reject-rewhisper", tr("✗ Reject")).on_click(cx.listener(
                                |v, _, _, cx| {
                                    v.batch.proposals.pop_front();
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            tool_button(
                                "discard-rewhisper",
                                "close.svg",
                                tr("Dismiss all suggestions"),
                            )
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.batch.clear();
                                cx.notify();
                            })),
                        ),
                )
                .child(label(item.before.text.clone()).whitespace_normal())
                .child(
                    div()
                        .text_color(color(ACCENT))
                        .whitespace_normal()
                        .child(text.clone()),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(session: Uuid, time: f64) -> Line {
        Line {
            session,
            id: Uuid::new_v4(),
            time: 100. + time,
            session_start: 100.,
            speaker: "Example".into(),
            source: "Microphone".into(),
            foundry: None,
            text: format!("Sample {time}"),
            words: Vec::new(),
            duration_ms: Some(1000),
            actor: None,
            original_text: None,
            speaker_durations_ms: None,
            audio_session_id: None,
            recording_offset: None,
            origin_line_id: None,
            tag: quill_core::classification::unclassified(),
            absorbed_ids: Vec::new(),
        }
    }

    #[test]
    fn models_and_modes_roundtrip_with_live_legacy_default() -> StorageResult<()> {
        let mut settings: Settings = serde_json::from_value(json!({"model":"a.bin"}))?;
        assert_eq!(settings.transcription_mode, TranscriptionMode::Live);
        assert_eq!(settings.review_model(), settings.model);
        settings.review_model = "b.bin".into();
        for mode in [TranscriptionMode::Deferred, TranscriptionMode::Hybrid] {
            settings.transcription_mode = mode;
            let roundtrip: Settings = serde_json::from_value(serde_json::to_value(&settings)?)?;
            assert_eq!(roundtrip.transcription_mode, mode);
            assert_eq!(roundtrip.review_model(), std::path::Path::new("b.bin"));
            assert_eq!(roundtrip.model, settings.model);
        }
        Ok(())
    }

    #[test]
    fn scopes_select_only_matching_sessions_and_overlap_in_playback_time() {
        let session = Uuid::new_v4();
        let rows = [
            line(session, 1.),
            line(session, 2.),
            line(Uuid::new_v4(), 2.1),
            line(session, 3.),
            line(session, 4.),
        ];
        let expected = BTreeSet::from([rows[1].id, rows[3].id]);
        assert_eq!(
            Scope::Section(session, rows[1].id, Some(rows[4].id)).candidates(&rows),
            expected
        );
        assert_eq!(
            Scope::Selection(expected.clone()).candidates(&rows),
            expected
        );
        let path = std::path::Path::new("clip.wav");
        let range = Scope::Range(session, path.into(), 5., 6.);
        assert!(range.includes(path, 4.25, Some(1000)));
        assert!(!range.includes(path, 4., Some(1000)));
        assert!(!range.includes(path, 6., None));
        assert!(!range.includes(std::path::Path::new("other.wav"), 5., None));
    }

    #[test]
    fn batch_does_not_write_and_respects_manual_edits_pauses_and_cancellation() -> StorageResult<()>
    {
        let temp = tempfile::tempdir()?;
        let library = Library {
            folder: temp.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let package = library.package(session)?;
        store::write(&package.join("recording-start.json"), &100.)?;
        std::fs::write(package.join("recording.wav"), b"fake")?;
        let mut feed = Feed::open(&library, session)?;
        let first = line(session, 1.);
        let after = line(session, 5.);
        let mut resumed = line(session, 95.);
        resumed.recording_offset = Some(7.);
        let actor = line(session, 97.);
        let reviewed = line(session, 98.);
        let revised = line(session, 101.);
        for row in [&first, &after, &resumed, &actor, &reviewed, &revised] {
            feed.speech(row, 0.)?;
        }
        feed.correct(
            first.id,
            json!({"speaker":"Example two","edit_source":"Discord activity"}),
        )?;
        feed.correct(actor.id, json!({"actor":"Someone"}))?;
        feed.correct(revised.id, json!({"text":"Custom text"}))?;
        feed.insert(&line(session, 103.), revised.id, 0.)?;
        feed.publish_due(1.)?;
        review::mark(&library.folder, &reviewed.review_entry())?;
        let journal = package.join("feed-journal.jsonl");
        let original = std::fs::read(&journal)?;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let cancel = AtomicBool::new(false);
        let mut offsets = Vec::new();
        let proposals = process(
            &library,
            &Scope::Session(session),
            &cancel,
            &tx,
            |clip, gap| {
                offsets.push(clip.offset);
                if offsets.len() == 1 {
                    assert_eq!(clip.context.len(), 1);
                    assert_eq!(clip.seconds_to_next, Some(4.));
                    assert!(gap);
                    assert_eq!(clip.speaker, "Example two");
                } else {
                    assert!(!gap);
                    assert!(clip.seconds_to_next.is_none());
                }
                Ok(Review {
                    text: Some("Revision".into()),
                    words: Vec::new(),
                    gap: gap.then(|| GapDraft {
                        text: "Missed phrase".into(),
                        offset_after_entry: 1.,
                    }),
                })
            },
        )?;
        assert_eq!(offsets, [1., 5., 7.]);
        assert_eq!(rx.try_recv()?.total, 3);
        assert_eq!(proposals.len(), 4);
        assert!(matches!(proposals[0].change, Change::Gap(..)));
        let mut data = library.load(false)?;
        assert!(proposals[0].matches_archive(&data));
        data.lines.push(line(session, 2.));
        assert!(!proposals[0].matches_archive(&data));
        data.binned.insert(first.id);
        assert!(!proposals[1].matches_archive(&data));
        let mut changed = after.clone();
        assert!(proposals[2].unchanged(&changed));
        changed.actor = Some("Other".into());
        assert!(!proposals[2].unchanged(&changed));
        changed = after;
        changed.recording_offset = Some(4.);
        assert!(!proposals[2].unchanged(&changed));
        cancel.store(true, Ordering::Relaxed);
        assert!(
            process(
                &library,
                &Scope::Session(session),
                &cancel,
                &tx,
                |_, _| panic!("cancelled")
            )?
            .is_empty()
        );
        assert_eq!(std::fs::read(journal)?, original);
        Ok(())
    }
}
