//! Local, opt-in second passes. Workers checkpoint private drafts. The UI owns
//! proposals, checks the current revision and publishes only accepted changes.
use super::*;
use quill_core::{rewhisper::Review, timing::Word};
use std::{
    collections::VecDeque,
    sync::atomic::{AtomicBool, Ordering},
};
use store::TranscriptionMode;

mod range;
use range::Selection as RangeSelection;

enum Scope {
    Session(Uuid),
    Solo(Uuid, Arc<media::speakers::Track>),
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
                Self::Solo(session, track) => {
                    *session == line.session
                        && line.source.eq_ignore_ascii_case("Discord")
                        && line.speaker == track.speaker
                }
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
            Self::Solo(_, track) => track.matches(path),
            Self::Range(_, file, start, end) => {
                file == path
                    && offset < *end
                    && (offset >= *start || offset + duration.unwrap_or(0) as f64 / 1000. > *start)
            }
            _ => true,
        }
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
enum Change {
    Text(Vec<Word>),
    Gap {
        offset: f64,
        next: Uuid,
        time: f64,
        words: Vec<Word>,
    },
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Proposal {
    before: Line,
    draft: EntryContent,
    change: Change,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    selection_start_ms: Option<u64>,
}

impl Proposal {
    fn path(&self, folder: &std::path::Path) -> StorageResult<PathBuf> {
        let package = archive::package(folder, self.before.session);
        let drafts = package.join("rewhisper-drafts");
        let (id, gap) = self.key();
        let path = drafts.join(format!("{id}-{gap}.json"));
        if package.is_symlink() || !package.is_dir() || drafts.is_symlink() || path.is_symlink() {
            return Err(io::Error::other(tr("Entry changed while Rewhisper was running.")).into());
        }
        Ok(path)
    }

    fn checkpoint(&self, folder: &std::path::Path, replace: bool) -> StorageResult<()> {
        let _edit = archive::session_edit(folder, self.before.session)?;
        let path = self.path(folder)?;
        if !replace
            && let Some(saved) = store::read::<Proposal>(&path)?
            && self.key() == saved.key()
            && saved.unchanged(&self.before)
        {
            return Ok(());
        }
        store::write(&path, self)?;
        Ok(())
    }

    fn remove(&self, folder: &std::path::Path) -> StorageResult<()> {
        let _edit = archive::session_edit(folder, self.before.session)?;
        let path = self.path(folder)?;
        if path.try_exists()? {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }

    fn replacement(line: &Line, text: String, words: Vec<quill_core::timing::Word>) -> Self {
        Self {
            before: line.clone(),
            selection_start_ms: None,
            draft: EntryContent::for_line(line, text),
            change: Change::Text(words),
        }
    }

    fn recovered(line: &Line, gap: GapDraft, next: &Line) -> Self {
        Self {
            before: line.clone(),
            selection_start_ms: None,
            draft: EntryContent::recovered(gap.text),
            change: Change::Gap {
                words: gap.words,
                offset: gap.offset_after_entry,
                next: next.id,
                time: next.time,
            },
        }
    }

    fn words(&self) -> &[Word] {
        match &self.change {
            Change::Text(words) | Change::Gap { words, .. } => words,
        }
    }

    fn words_mut(&mut self) -> &mut Vec<Word> {
        match &mut self.change {
            Change::Text(words) | Change::Gap { words, .. } => words,
        }
    }

    // One source line can have both a replacement and a separate gap draft.
    fn key(&self) -> (Uuid, bool) {
        (self.before.id, matches!(self.change, Change::Gap { .. }))
    }

    fn playback_offset(&self) -> f64 {
        match self.change {
            Change::Text(_) => self.selection_start_ms.unwrap_or_default() as f64 / 1000.,
            Change::Gap { offset, .. } => offset,
        }
    }

    fn replacement_patch(&self) -> serde_json::Value {
        let mut patch = self.draft.patch(&self.before);
        if let Change::Text(words) = &self.change
            && patch.get("text").is_some()
        {
            patch["words"] = json!(words);
        }
        if patch.as_object().is_some_and(|fields| !fields.is_empty()) {
            patch["edit_source"] = json!("Rewhisper");
        }
        patch
    }

    #[cfg(test)]
    fn matches_archive(&self, data: &Transcript) -> bool {
        Anchors::new(data, self.before.session)
            .source(self)
            .is_some()
    }

    fn revalidate(&self, library: &Library) -> StorageResult<bool> {
        // Rechecking the head of the queue must not materialise every line
        // during playback. Keep the same fail-closed checks on archive fallback.
        let session = self.before.session;
        let next = match self.change {
            Change::Text(_) => None,
            Change::Gap { next, time, .. } => Some((next, time)),
        };
        quill_core::storage::Index::open_session(&library.folder, session)
            .and_then(|index| index.review_anchor(session, self.before.id, next))
            .and_then(|value| {
                let Some(value) = value else { return Ok(false) };
                let line: Line = serde_json::from_value(value)?;
                Ok(self.unchanged(&line)
                    && (self.selection_start_ms.is_none() || self.before.words == line.words))
            })
            .or_else(|_| {
                let data = library.load_session_view(session)?;
                Anchors::new(&data, session).matches(self, library)
            })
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
    boundaries: usize,
}

#[derive(Default)]
pub(super) struct Batch {
    cancel: Arc<AtomicBool>,
    folder: Option<PathBuf>,
    progress: Progress,
    running: bool,
    proposals: VecDeque<Proposal>,
}

// Build once for the entire restore pass, or on archive fallback. Hidden
// entries cannot anchor a draft but still occupy space between two anchors.
struct Anchors<'a> {
    visible: std::collections::HashMap<Uuid, &'a Line>,
    times: Vec<f64>,
}

impl<'a> Anchors<'a> {
    fn new(data: &'a Transcript, session: Uuid) -> Self {
        let rows = data.lines.iter().filter(|line| line.session == session);
        let visible = rows
            .clone()
            .filter(|line| !data.binned.contains(&line.id))
            .map(|line| (line.id, line))
            .collect();
        let mut times: Vec<_> = rows.map(|line| line.time).collect();
        times.sort_by(f64::total_cmp);
        Self { visible, times }
    }

    fn source(&self, draft: &Proposal) -> Option<&'a Line> {
        let &line = self.visible.get(&draft.before.id)?;
        if !draft.unchanged(line) {
            return None;
        }
        if let Change::Gap { next, time, .. } = draft.change {
            let after = self.times.partition_point(|&t| t <= line.time);
            if self.visible.get(&next)?.time != time || self.times.get(after) != Some(&time) {
                return None;
            }
        }
        Some(line)
    }

    fn matches(&self, draft: &Proposal, library: &Library) -> StorageResult<bool> {
        let Some(line) = self.source(draft) else {
            return Ok(false);
        };
        Ok(draft.selection_start_ms.is_none()
            || library.timed_line(line)?.words == draft.before.words)
    }
}

fn restore(library: &Library) -> StorageResult<VecDeque<Proposal>> {
    let mut drafts = VecDeque::new();
    for package in archive::list_packages(&library.folder)? {
        let folder = package.join("rewhisper-drafts");
        if package.is_symlink() || folder.is_symlink() || !folder.is_dir() {
            continue;
        }
        let Some(session) = package
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.parse().ok())
        else {
            continue;
        };
        if archive::package(&library.folder, session) != package
            || archive::session_locked(&library.folder, session)?
        {
            continue;
        }
        let mut entries = std::fs::read_dir(&folder)?.peekable();
        if entries.peek().is_none() {
            continue;
        }
        let data = library.load_session_view(session)?;
        let anchors = Anchors::new(&data, session);
        for entry in entries {
            let path = entry?.path();
            if path.is_symlink()
                || !path.is_file()
                || path.extension().is_none_or(|ext| ext != "json")
            {
                continue;
            }
            if let Some(proposal) = store::read::<Proposal>(&path)?
                && proposal.before.session == session
                && proposal.path(&library.folder)? == path
                && anchors.matches(&proposal, library)?
            {
                drafts.push_back(proposal);
            }
        }
    }
    drafts.make_contiguous().sort_by(|a, b| {
        a.before
            .time
            .total_cmp(&b.before.time)
            .then_with(|| b.key().cmp(&a.key()))
    });
    Ok(drafts)
}

#[cfg(pwq_frame_bench)]
impl Batch {
    pub(super) fn bench_fill(&mut self, lines: &[Line]) {
        self.proposals = lines
            .iter()
            .map(|line| {
                Proposal::replacement(
                    line,
                    line.text.replace("lighthouse", "light house"),
                    line.words.clone(),
                )
            })
            .collect();
    }

    pub(super) fn bench_next(&mut self, library: &Library) {
        let front = self.proposals.front().expect("non-empty queue");
        assert!(front.revalidate(library).expect("source check"));
        self.proposals.rotate_left(1);
    }
}

impl Batch {
    fn discard(&mut self, all: bool) -> StorageResult<()> {
        while let Some(proposal) = self.proposals.front() {
            if let Some(folder) = &self.folder {
                proposal.remove(folder)?;
            }
            self.proposals.pop_front();
            if !all {
                break;
            }
        }
        Ok(())
    }

    pub(super) fn current_words(&self, id: Uuid, gap: bool) -> Option<(&str, &[Word])> {
        let proposal = self.proposals.front().filter(|p| p.key() == (id, gap))?;
        Some((&proposal.draft.text, proposal.words()))
    }

    pub(super) fn replace_word(
        &mut self,
        id: Uuid,
        gap: bool,
        index: usize,
        alternative: &str,
    ) -> bool {
        let Some(proposal) = self.proposals.front_mut().filter(|p| p.key() == (id, gap)) else {
            return false;
        };
        let words = match &mut proposal.change {
            Change::Text(words) | Change::Gap { words, .. } => words,
        };
        if !quill_core::timing::replace_word(&mut proposal.draft.text, words, index, alternative) {
            return false;
        }
        if let Some(folder) = &self.folder {
            return proposal.checkpoint(folder, true).is_ok();
        }
        true
    }

    fn revise(&mut self, key: (Uuid, bool), draft: EntryContent) -> StorageResult<()> {
        let proposal = self
            .proposals
            .front_mut()
            .filter(|p| p.key() == key)
            .ok_or_else(|| io::Error::other(tr("Entry changed while Rewhisper was running.")))?;
        if draft.text != proposal.draft.text {
            // Attribution alone doesn't invalidate the decoder's word timings.
            proposal.words_mut().clear();
        }
        proposal.draft = draft;
        if let Some(folder) = &self.folder {
            proposal.checkpoint(folder, true)?;
        }
        Ok(())
    }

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
                review_gap =
                    !matches!(scope, Scope::Solo(..)) && !transcript.binned.contains(&next.id);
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
    let transcript = match scope {
        Scope::Solo(id, track) => {
            track.validate(library, *id)?;
            library.load_session_view(*id)?
        }
        Scope::Session(id) | Scope::Section(id, ..) | Scope::Range(id, ..) => {
            library.load_session_view(*id)?
        }
        Scope::Selection(_) => library.load_view()?,
    };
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
    let mut boundaries = 0;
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
        let mut clip = Clip {
            speaker: line.speaker.clone(),
            recording: item.path,
            offset: item.offset,
            duration_ms: line.duration_ms,
            microphone: Some(line.source.eq_ignore_ascii_case("microphone")),
            seconds_to_next: item.seconds_to_next,
            context,
        };
        let previous = proposals.len();
        let selection = RangeSelection::prepare(scope, library, line, &mut clip)?;
        match selection {
            RangeSelection::Skip => boundaries += 1,
            RangeSelection::Part(part) => {
                let mut skipped = part.trimmed;
                match decode(&clip, false) {
                    Ok(result) => {
                        if let Some(text) = result.text {
                            if let Some(draft) = part.propose(line, &text, result.words) {
                                if draft.draft.text != line.text {
                                    proposals.push_back(draft);
                                }
                            } else {
                                skipped = true;
                            }
                        }
                    }
                    Err(_) => failed += 1,
                }
                boundaries += usize::from(skipped);
            }
            RangeSelection::Full => match decode(&clip, item.review_gap) {
                Ok(result) => {
                    if let Some(gap) = result.gap
                        && let Some(next) = sorted.get(item.index + 1)
                    {
                        proposals.push_back(Proposal::recovered(line, gap, next));
                    }
                    if let Some(text) = result
                        .text
                        .filter(|value| !value.trim().is_empty() && *value != line.text)
                    {
                        proposals.push_back(Proposal::replacement(line, text, result.words));
                    }
                }
                Err(_) => failed += 1,
            },
        }
        if !cancel.load(Ordering::Relaxed) {
            for proposal in proposals.range(previous..) {
                proposal.checkpoint(&library.folder, false)?;
            }
        }
        if progress
            .send(Progress {
                done: completed + 1,
                total,
                failed,
                boundaries,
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
        match scope {
            Scope::Solo(_, track) => Some(Arc::clone(track)),
            _ => None,
        },
    )?;
    process(library, scope, cancel, progress, reviewer)
}

impl Desktop {
    fn discard_proposals(&mut self, all: bool, cx: &mut Context<Self>) {
        let result = self.batch.discard(all);
        self.result(result, cx);
    }
    pub(super) fn restore_proposals(&mut self, cx: &Context<Self>) {
        let Some(library) = self.library() else {
            return;
        };
        let folder = library.folder.clone();
        let active = self.active;
        let token = Uuid::new_v4();
        self.rewhispering = Some(token);
        self.menu = None;
        let job = self
            .runtime
            .spawn_blocking(move || restore(&library).map_err(|e| e.to_string()));
        cx.spawn(async move |this, cx| {
            let result = job.await.map_err(|e| e.to_string()).and_then(|r| r);
            let _ = this.update(cx, |view, cx| {
                if view.rewhispering != Some(token) {
                    return;
                }
                view.rewhispering = None;
                cx.notify();
                if view.active != active || view.library().is_none_or(|l| l.folder != folder) {
                    return;
                }
                match result {
                    Ok(proposals) => {
                        view.batch.folder = Some(folder);
                        let mut seen: BTreeSet<_> =
                            view.batch.proposals.iter().map(Proposal::key).collect();
                        let previous = view.batch.proposals.len();
                        view.batch
                            .proposals
                            .extend(proposals.into_iter().filter(|p| seen.insert(p.key())));
                        if view.batch.proposals.len() == previous {
                            view.inform(tr("No pending work found."), cx);
                        }
                    }
                    Err(error) => view.error = Some(error),
                }
            });
        })
        .detach();
    }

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
    pub(super) fn rewhisper_solo(
        &mut self,
        id: Uuid,
        track: Arc<media::speakers::Track>,
        cx: &mut Context<Self>,
    ) {
        if self.exportable_speakers().is_some_and(|p| {
            p.session == id
                && p.speakers
                    .selected
                    .as_ref()
                    .is_some_and(|current| Arc::ptr_eq(current, &track))
        }) {
            self.start_batch(Scope::Solo(id, track), cx);
        }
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
        let settings = self.audio_settings().clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.batch.cancel = Arc::clone(&cancel);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let job = self.runtime.spawn_blocking(move || {
            run(&library, &scope, &settings, &cancel, &tx).map_err(|e| e.to_string())
        });
        self.menu = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            while let Some(mut progress) = rx.recv().await {
                // Coalesce pending updates when decoding outruns the UI.
                // Always include the last counts before publishing results.
                while let Ok(newer) = rx.try_recv() {
                    progress = newer;
                }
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
                        let mut seen: BTreeSet<_> =
                            v.batch.proposals.iter().map(Proposal::key).collect();
                        v.batch
                            .proposals
                            .extend(proposals.into_iter().filter(|p| seen.insert(p.key())));
                        let status = &v.batch.progress;
                        if status.total == 0 {
                            v.inform(tr("No matching transcript entries."), cx);
                        } else if status.failed > 0 || status.boundaries > 0 {
                            let mut messages = Vec::new();
                            if status.boundaries > 0 {
                                let count = status.boundaries;
                                messages.push(crate::i18n::tr_format!(
                                    "Skipped cut or untimed words in {count} entries.",
                                    [count]
                                ));
                            }
                            if status.failed > 0 {
                                messages.push(format!(
                                    "{} · {}/{} {}",
                                    tr("Rewhisper"),
                                    status.failed,
                                    status.total,
                                    tr("skipped")
                                ));
                            }
                            v.inform(messages.join(" "), cx);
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

    pub(super) fn edit_proposal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.batch.proposals.front() else {
            return;
        };
        let (id, gap) = item.key();
        self.error = None;
        self.edit_entry(
            id,
            item.draft.clone(),
            EditTarget::Suggestion { gap },
            window,
            cx,
        );
    }

    pub(super) fn submit_proposal(
        &mut self,
        key: (Uuid, bool),
        draft: EntryContent,
        cx: &mut Context<Self>,
    ) {
        let result = self.batch.revise(key, draft);
        if self.result(result, cx).is_some() {
            self.dialog = None;
            self.menu = None;
            self.error = None;
        }
    }

    // Recheck the original anchor and (for insertions) the next line immediately
    // before publication, including edits made while the dialog was open.
    fn proposal_library(&mut self, key: (Uuid, bool), cx: &mut Context<Self>) -> Option<Library> {
        let proposal = self.batch.proposals.front().filter(|p| p.key() == key)?;
        let library = self.library()?;
        let fresh = if self.batch.folder.as_ref() == Some(&library.folder) {
            proposal.revalidate(&library)
        } else {
            Ok(false)
        };
        if !self.result(fresh, cx)? {
            self.discard_proposals(false, cx);
            self.dialog = None;
            self.error = Some(tr("Entry changed while Rewhisper was running.").into());
            return None;
        }
        Some(library)
    }

    pub(super) fn insert_proposal(
        &mut self,
        id: Uuid,
        draft: EntryContent,
        cx: &mut Context<Self>,
    ) {
        if self.proposal_library((id, true), cx).is_none() {
            return;
        }
        let Some(proposal) = self.batch.proposals.front() else {
            return;
        };
        let words = if draft.text == proposal.draft.text {
            proposal.words().to_vec()
        } else {
            Vec::new()
        };
        if self.add_manual_entry(id, Some((proposal.playback_offset(), draft, words)), cx) {
            self.discard_proposals(false, cx);
            self.dialog = None;
            self.menu = None;
            self.error = None;
        }
    }

    fn accept_proposal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(proposal) = self.batch.proposals.front() else {
            return;
        };
        if matches!(proposal.change, Change::Gap { .. }) {
            // Cancel must leave this draft and its saved attribution in the queue.
            self.edit_entry(
                proposal.before.id,
                proposal.draft.clone(),
                EditTarget::ConfirmGap,
                window,
                cx,
            );
            return;
        }
        let Some(library) = self.proposal_library(proposal.key(), cx) else {
            return;
        };
        let Some(proposal) = self.batch.proposals.front() else {
            return;
        };
        let session = proposal.before.session;
        let saved = library.correct_entry(&proposal.before, proposal.replacement_patch());
        if let Some(revision) = self.result(saved, cx) {
            if let Some(revision) = revision {
                self.record_revision(revision);
            }
            self.discard_proposals(false, cx);
            self.refresh_sessions([session], cx);
        }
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
        let relative = item.playback_offset();
        let time = item.before.time + relative;
        let title = match &item.change {
            Change::Text(..) => tr("✓ Accept"),
            Change::Gap { .. } => tr("Review recovered speech"),
        };
        let help = tr("Double-click to edit this suggestion");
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
                            "{} · {} · {} {} · {} · {} · {}",
                            tr("Rewhisper"),
                            self.batch.proposals.len(),
                            store::day(time),
                            store::clock(time),
                            item.draft.speaker,
                            item.draft
                                .actor
                                .as_deref()
                                .unwrap_or_else(|| tr("No actor")),
                            tags::name(&item.draft.tag)
                        )))
                        .child(
                            tool_button("listen-rewhisper", "play.svg", tr("Play entry")).on_click(
                                cx.listener(move |v, _, window, cx| {
                                    window.focus(&v.focus, cx);
                                    v.play_line_at(id, relative, cx);
                                }),
                            ),
                        )
                        .child(button("accept-rewhisper", title).on_click(
                            cx.listener(move |v, _, window, cx| v.accept_proposal(window, cx)),
                        ))
                        .child(
                            button("reject-rewhisper", tr("✗ Reject")).on_click(cx.listener(
                                |v, _, _, cx| {
                                    v.discard_proposals(false, cx);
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
                                v.discard_proposals(true, cx);
                                cx.notify();
                            })),
                        ),
                )
                .child(label(item.before.text.clone()).whitespace_normal())
                .child(
                    div()
                        .id("rewhisper-suggestion")
                        .role(Role::Button)
                        .aria_label(format!("{} · {}", tr("Edit suggestion"), item.draft.text))
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .rounded_sm()
                        .hover(|s| s.bg(color(BORDER)))
                        .focus_visible(|s| s.bg(color(BORDER)))
                        .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(help.into())).into())
                        .on_click(cx.listener(|v, event: &ClickEvent, window, cx| {
                            if event.click_count() == 2 || event.is_keyboard() {
                                v.edit_proposal(window, cx);
                            }
                        }))
                        .text_color(color(ACCENT))
                        .whitespace_normal()
                        .child(self.scored_text(
                            &item.before,
                            Some(item.key().1),
                            &item.draft.text,
                            item.words(),
                            cx,
                        )),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    mod benchmark;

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
            indexed_confidence: None,
            absorbed_ids: Vec::new(),
        }
    }

    fn timed(text: &str, start_ms: u64, end_ms: u64) -> Word {
        Word {
            text: text.into(),
            start_ms,
            end_ms,
            confidence: 0.8,
            alternatives: vec![],
            corrected: false,
        }
    }

    #[test]
    fn range_splices_only_selected_words_and_keeps_paused_clock_and_annotations()
    -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let library = Library {
            folder: temp.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let package = library.package(session)?;
        store::write(&package.join("recording-start.json"), &100.)?;
        let path = package.join("recording.wav");
        std::fs::write(&path, b"synthetic")?;
        let mut row = line(session, 91.);
        row.recording_offset = Some(7.);
        row.text = "Élan  crossed   water.".into();
        row.actor = Some("Lark".into());
        row.tag = "ic".into();
        row.words = vec![
            timed("Élan", 0, 200),
            timed("crossed", 300, 600),
            timed("water.", 800, 990),
        ];
        let mut feed = Feed::open(&library, session)?;
        feed.speech(&row, 0.)?;
        feed.publish_due(1.)?;
        library.add_highlight(&row, 16..22)?;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let cancel = AtomicBool::new(false);
        let drafts = process(
            &library,
            &Scope::Range(session, path, 7.2505, 7.7505),
            &cancel,
            &tx,
            |clip, gap| {
                assert!(!gap);
                assert_eq!(clip.duration_ms, Some(499));
                assert!((clip.offset - 7.251).abs() < 1e-8);
                Ok(Review {
                    text: Some("waded through".into()),
                    words: vec![timed("waded", 0, 170), timed("through", 205, 480)],
                    gap: None,
                })
            },
        )?;
        assert_eq!(drafts.len(), 1);
        assert_eq!(rx.try_recv()?.total, 1);
        assert_eq!(rx.try_recv()?.boundaries, 0);
        let draft = restore(&library)?.pop_front().expect("range restored");
        assert!(draft.revalidate(&library)?);
        assert_eq!(draft.playback_offset(), 0.251);
        assert_eq!(draft.draft.text, "Élan  waded through   water.");
        assert_eq!(
            draft.words(),
            &[
                row.words[0].clone(),
                timed("waded", 251, 421),
                timed("through", 456, 731),
                row.words[2].clone()
            ]
        );
        assert_eq!(library.load(false)?.lines[0].text, row.text);
        let revision = library
            .correct_entry(&draft.before, draft.replacement_patch())?
            .expect("edit");
        let data = library.load(false)?;
        assert!(!draft.revalidate(&library)?);
        let updated = &data.lines[0];
        assert_eq!(updated.actor, row.actor);
        assert_eq!(updated.tag, row.tag);
        assert_eq!(updated.recording_offset, row.recording_offset);
        assert_eq!(updated.words, draft.words());
        assert_eq!(data.highlights[0].1.bytes(updated), Some(23..29));
        let campaign = Uuid::new_v4();
        let mut history = store::RevisionStack::default();
        history.record(campaign, revision);
        history.step(
            campaign,
            Some(session),
            &library,
            &library.load_session_view(session)?,
            false,
        )?;
        assert_eq!(library.load(false)?.lines[0].words, row.words);
        Ok(())
    }

    #[test]
    fn range_rejects_ambiguous_words_and_trims_only_inward() -> StorageResult<()> {
        let temp = tempfile::tempdir()?;
        let library = Library {
            folder: temp.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let path = PathBuf::from("example.wav");
        let mut row = line(session, 1.);
        let scope = Scope::Range(session, path.clone(), 1.1, 1.9);
        let mut clip = Clip {
            speaker: row.speaker.clone(),
            recording: path,
            microphone: Some(true),
            offset: 1.,
            duration_ms: Some(1000),
            seconds_to_next: Some(4.),
            context: vec![],
        };
        assert!(matches!(
            RangeSelection::prepare(&scope, &library, &row, &mut clip)?,
            RangeSelection::Skip
        ));
        row.text = "One two three".into();
        row.words = vec![
            timed("One", 0, 250),
            timed("other", 250, 650),
            timed("three", 725, 1000),
        ];
        assert!(matches!(
            RangeSelection::prepare(&scope, &library, &row, &mut clip)?,
            RangeSelection::Skip
        ));
        row.words[1].text = "two".into();
        let RangeSelection::Part(part) =
            RangeSelection::prepare(&scope, &library, &row, &mut clip)?
        else {
            panic!("middle word")
        };
        assert!(part.trimmed);
        assert_eq!(clip.offset, 1.25);
        assert_eq!(clip.duration_ms, Some(475));
        assert!(clip.seconds_to_next.is_none());
        assert!(part.propose(&row, "three", vec![]).is_none());
        Ok(())
    }

    #[test]
    fn suggestion_edits_are_local_to_the_current_draft() -> StorageResult<()> {
        let mut row = line(Uuid::new_v4(), 5.);
        row.actor = Some("Mira".into());
        row.tag = "ic".into();
        let mut batch = Batch::default();
        batch.proposals.push_back(Proposal::recovered(
            &row,
            GapDraft {
                words: vec![],
                text: "At the port.".into(),
                offset_after_entry: 1.25,
            },
            &line(row.session, 10.),
        ));
        batch.proposals.push_back(Proposal::replacement(
            &row,
            "Wait.".into(),
            vec![quill_core::timing::Word {
                alternatives: Vec::new(),
                corrected: false,
                text: "Wait.".into(),
                start_ms: 0,
                end_ms: 320,
                confidence: 0.98,
            }],
        ));
        let gap = batch.proposals[0].key();
        let replacement = batch.proposals[1].key();
        let mut draft = batch.proposals[0].draft.clone();
        assert_eq!(draft.speaker, "Discord speaker");
        assert!(draft.actor.is_none());
        assert_eq!(draft.tag, "unclassified");
        draft.text = "At the fort.".into();
        draft.speaker = "Robin".into();
        draft.actor = Some("Lark".into());
        draft.tag = "narration".into();
        assert!(batch.revise(replacement, draft.clone()).is_err());
        batch.revise(gap, draft)?;
        assert_eq!(batch.proposals.len(), 2);
        let saved = &batch.proposals[0];
        assert_eq!(saved.draft.text, "At the fort.");
        assert_eq!(saved.draft.speaker, "Robin");
        assert_eq!(saved.draft.actor.as_deref(), Some("Lark"));
        assert_eq!(saved.draft.tag, "narration");
        assert_eq!(saved.playback_offset(), 1.25);
        assert!(saved.unchanged(&row));
        batch.proposals.pop_front();
        let mut draft = batch.proposals[0].draft.clone();
        assert!(batch.revise(gap, draft.clone()).is_err());
        assert_eq!(draft.speaker, row.speaker);
        assert_eq!(draft.actor, row.actor);
        assert_eq!(draft.tag, row.tag);
        draft.speaker = "Taylor".into();
        draft.actor = None;
        draft.tag = "rules".into();
        batch.revise(replacement, draft.clone())?;
        let patch = batch.proposals[0].replacement_patch();
        assert_eq!(patch["words"][0]["text"], "Wait.");
        draft.text = "Wait!".into();
        batch.revise(replacement, draft.clone())?;
        assert_eq!(
            batch.proposals[0].replacement_patch(),
            json!({
                "speaker":"Taylor", "actor":null, "tag":"rules", "text":"Wait!", "words":[],
                "edit_source":"Rewhisper"
            })
        );
        assert!(batch.proposals[0].unchanged(&row));
        draft.text.clone_from(&row.text);
        batch.revise(replacement, draft)?;
        assert_eq!(
            batch.proposals[0].replacement_patch(),
            json!({
                "speaker":"Taylor", "actor":null, "tag":"rules", "edit_source":"Rewhisper"
            })
        );
        Ok(())
    }

    #[test]
    fn batch_word_choice_changes_only_the_active_draft() {
        let mut batch = Batch::default();
        let row = line(Uuid::new_v4(), 1.);
        let word = Word {
            text: "Gate.".into(),
            start_ms: 30,
            end_ms: 180,
            confidence: 0.3,
            alternatives: vec!["Wait.".into()],
            corrected: false,
        };
        batch
            .proposals
            .push_back(Proposal::replacement(&row, "Gate.".into(), vec![word]));
        assert!(!batch.replace_word(row.id, true, 0, "Wait."));
        assert!(!batch.replace_word(row.id, false, 0, "Late."));
        assert!(batch.replace_word(row.id, false, 0, "Wait."));
        let (text, words) = batch.current_words(row.id, false).expect("current draft");
        assert_eq!(text, "Wait.");
        assert!(words[0].corrected);
        assert_eq!(words[0].start_ms, 30);
        assert_eq!(batch.proposals[0].before.text, row.text);
        let patch = batch.proposals[0].replacement_patch();
        assert_eq!(patch["words"][0]["corrected"], true);
    }

    #[test]
    fn accepted_proposal_reopens_as_a_single_local_correction() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let first = line(session, 1.);
        let next = line(session, 3.);
        let mut feed = Feed::open(&library, session)?;
        feed.speech(&first, 0.)?;
        feed.speech(&next, 0.)?;
        feed.publish_due(1.)?;
        let mut proposal = Proposal::replacement(&first, "Revised.".into(), Vec::new());
        proposal.draft.speaker = "Taylor".into();
        proposal.draft.actor = Some("Lark".into());
        proposal.draft.tag = "ic".into();
        assert!(proposal.matches_archive(&library.load(false)?));
        let edit = library
            .correct_entry(&proposal.before, proposal.replacement_patch())?
            .expect("changed");
        let campaign = Uuid::new_v4();
        let mut stack = store::RevisionStack::default();
        stack.record(campaign, edit);
        let data = library.load(false)?;
        assert!(!proposal.matches_archive(&data));
        assert_eq!(data.lines.len(), 2);
        let updated = &data.lines[0];
        assert_eq!(updated.speaker, "Taylor");
        assert_eq!(updated.actor.as_deref(), Some("Lark"));
        assert_eq!(updated.tag, "ic");
        assert_eq!(updated.text, "Revised.");
        assert_eq!(updated.time, first.time);
        assert_eq!(data.lines[1].speaker, next.speaker);
        assert_eq!(data.lines[1].actor, next.actor);
        assert_eq!(data.lines[1].tag, next.tag);
        let events =
            archive::read_complete_lines(&library.package(session)?.join("feed-journal.jsonl"))?;
        assert_eq!(events.len(), 3);
        for (redo, expected) in [(false, &first), (true, updated)] {
            stack.step(
                campaign,
                Some(session),
                &library,
                &library.load(false)?,
                redo,
            )?;
            let current = library.load(false)?;
            let actual = &current.lines[0];
            assert_eq!(actual.speaker, expected.speaker);
            assert_eq!(actual.actor, expected.actor);
            assert_eq!(actual.tag, expected.tag);
            assert_eq!(actual.text, expected.text);
            assert_eq!(current.lines[1].text, next.text);
        }
        Ok(())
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
    fn solo_scope_keeps_the_selected_stem_clock_and_never_recovers_a_mixed_gap() -> StorageResult<()>
    {
        let temp = tempfile::tempdir()?;
        let library = Library {
            folder: temp.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let package = library.package(session)?;
        store::write(&package.join("recording-start.json"), &100.)?;
        let mut recorder = quill_core::recording::Recorder::new(package.join("recording.wav"), 0.)?;
        let stem = Uuid::new_v4();
        recorder.ingest_speaker(stem, "Example", &[0.25; 16000], 7.)?;
        recorder.ingest_speaker(Uuid::new_v4(), "Other", &[0.5; 16000], 11.)?;
        recorder.finish()?;
        let (path, _) = library.recording(session, false)?.expect("session audio");
        let selected = media::speakers::list(&path)?
            .into_iter()
            .find(|t| t.id == stem)
            .expect("selected track");
        let mut feed = Feed::open(&library, session)?;
        let mut target = line(session, 91.);
        target.recording_offset = Some(7.);
        target.source = "Discord".into();
        let mut other = line(session, 95.);
        other.source = "Discord".into();
        other.recording_offset = Some(11.);
        other.speaker = "Other".into();
        let mut edited = line(session, 96.);
        edited.source = "Discord".into();
        for entry in [&target, &other, &edited, &line(session, 98.)] {
            feed.speech(entry, 0.)?;
        }
        feed.correct(edited.id, json!({"text":"Manual correction"}))?;
        feed.publish_due(1.)?;
        let (tx, mut rx) = mpsc::unbounded_channel();
        let cancel = AtomicBool::new(false);
        let scope = Scope::Solo(session, Arc::new(selected));
        let drafts = process(&library, &scope, &cancel, &tx, |clip, gap| {
            assert!(!gap);
            assert_eq!(clip.offset, 7.);
            assert_eq!(clip.recording, path);
            assert_eq!(clip.speaker, "Example");
            Ok(Review {
                text: Some("New wording".into()),
                words: vec![],
                gap: None,
            })
        })?;
        assert_eq!(rx.try_recv()?.total, 1);
        assert_eq!(drafts.len(), 1);
        assert_eq!(drafts[0].before.id, target.id);
        assert_eq!(library.load(false)?.lines[0].text, target.text);
        std::fs::remove_file(package.join("recording.speakers.json"))?;
        assert!(
            process(&library, &scope, &cancel, &tx, |_, _| panic!(
                "stale speaker index"
            ))
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn batch_keeps_drafts_private_and_respects_manual_edits_pauses_and_cancellation()
    -> StorageResult<()> {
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
                        words: vec![],
                        text: "Missed phrase".into(),
                        offset_after_entry: 1.75,
                    }),
                })
            },
        )?;
        assert_eq!(offsets, [1., 5., 7.]);
        assert_eq!(rx.try_recv()?.total, 3);
        assert_eq!(proposals.len(), 4);
        let mut restored = Batch {
            folder: Some(library.folder.clone()),
            proposals: restore(&library)?,
            progress: Default::default(),
            running: false,
            cancel: Default::default(),
        };
        assert_eq!(restored.proposals.len(), 4);
        let key = restored.proposals[0].key();
        let mut draft = restored.proposals[0].draft.clone();
        draft.text = "Private revision".into();
        restored.revise(key, draft)?;
        assert_eq!(restore(&library)?[0].draft.text, "Private revision");
        restored.discard(false)?;
        assert_eq!(restore(&library)?.len(), 3);
        restored.discard(true)?;
        assert!(restore(&library)?.is_empty());
        assert!(matches!(proposals[0].change, Change::Gap { .. }));
        assert_eq!(proposals[0].playback_offset(), 1.75);
        assert_eq!(proposals[1].playback_offset(), 0.);
        let mut data = library.load(false)?;
        assert!(proposals[0].matches_archive(&data));
        assert!(proposals[0].revalidate(&library)?);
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
