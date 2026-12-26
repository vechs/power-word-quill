//! Keep per-word evidence off the compact timeline. Fetch only the visible
//! neighbourhood, independently of the playback cursor and audio meters.
use super::*;
use gpui::{Bounds, Pixels, Point, UnderlineStyle};
use quill_core::timing::{self, Word};
use std::ops::Range;

#[derive(Default)]
pub(super) struct Cache {
    words: BTreeMap<Uuid, Vec<Word>>,
    pending: Option<Uuid>,
    pub(super) pressed: Option<(Target, Bounds<Pixels>)>,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Target {
    campaign: Option<Uuid>,
    session: Uuid,
    id: Uuid,
    draft: Option<bool>,
    index: usize,
    text: String,
}

struct Span {
    bytes: Range<usize>,
    index: usize,
    confidence: f32,
    choices: bool,
}

fn uncertain(text: &str, words: &[Word]) -> Vec<Span> {
    let mut rest = text;
    let mut spans = Vec::new();
    for (index, word) in words.iter().enumerate() {
        rest = rest.trim_start();
        let start = text.len() - rest.len();
        let Some(tail) = rest.strip_prefix(&word.text) else {
            return Vec::new();
        };
        if word.text.is_empty() || (!tail.is_empty() && !tail.starts_with(char::is_whitespace)) {
            return Vec::new();
        }
        rest = tail;
        if !word.corrected && word.confidence < timing::UNCERTAIN {
            spans.push(Span {
                bytes: start..start + word.text.len(),
                index,
                confidence: word.confidence,
                choices: !word.alternatives.is_empty(),
            });
        }
    }
    if rest.trim().is_empty() {
        spans
    } else {
        Vec::new()
    }
}

pub(super) fn score(value: Option<f32>) -> String {
    value.map_or_else(
        || tr("No word scores").into(),
        |p| {
            let percent = p * 100.;
            if p < timing::UNCERTAIN && percent.round() >= timing::UNCERTAIN * 100. {
                "Whisper <65%".into()
            } else {
                format!("Whisper {percent:.0}%")
            }
        },
    )
}

fn breakdown(words: &[Word]) -> String {
    let scored = words.iter().filter(|w| !w.corrected).count();
    let low = words
        .iter()
        .filter(|w| !w.corrected && w.confidence < timing::UNCERTAIN)
        .count();
    let corrected = words.len() - scored;
    crate::i18n::tr_format!(
        "Scored words {scored} · Below 65% {low} · Corrected {corrected}",
        [scored, low, corrected]
    )
}

fn help(span: &Span) -> String {
    let hint = if span.choices {
        tr("Click for decoder alternatives.")
    } else {
        tr("No alternatives recorded. Click to edit.")
    };
    format!(
        "{} · {} {hint}",
        score(Some(span.confidence)),
        tr("The decoder scored this word below 65%.")
    )
}

pub(super) fn rule(surface: gpui::Rgba) -> UnderlineStyle {
    let blue = highlights::SWATCHES[vision_profile()][6];
    let ink = vision::readable(blue, vision::raw(surface));
    UnderlineStyle {
        thickness: px(1.25),
        color: Some(rgb(ink).into()),
        wavy: true,
    }
}

impl Desktop {
    pub(super) fn request_confidence(&mut self, cx: &Context<Self>) {
        if !self.settings.show_confidence
            || self.confidence.pending.is_some()
            || self.page != Page::Transcript
        {
            return;
        }
        let Some(data) = self.transcript.as_ref() else {
            return;
        };
        let top = self.transcript_scroll.logical_scroll_top().item_ix;
        let mut nearby = BTreeSet::new();
        for row in self
            .timeline
            .rows
            .iter()
            .skip(top.saturating_sub(16))
            .take(80)
        {
            if let Some(line) = data.cached(row.index)
                && line.indexed_confidence.is_some()
            {
                nearby.insert(row.id);
            }
        }
        if let Some(queue) = &self.review_queue {
            let start = self.review_scroll.logical_scroll_top().item_ix;
            for finding in queue.findings.iter().skip(start.saturating_sub(8)).take(32) {
                if finding.confidence.is_some()
                    && self
                        .timeline
                        .by_id
                        .get(&finding.id)
                        .and_then(|&i| data.cached(i))
                        .is_some_and(|l| l.indexed_confidence.is_some())
                {
                    nearby.insert(finding.id);
                }
            }
        }
        let cache = &mut self.confidence;
        if cache.words.len() > 192 {
            cache.words.retain(|id, _| nearby.contains(id));
        }
        let ids: Vec<_> = nearby
            .into_iter()
            .filter(|id| !cache.words.contains_key(id))
            .collect();
        if ids.is_empty() {
            return;
        }
        let Some(library) = self.library() else {
            return;
        };
        let request = Uuid::new_v4();
        self.confidence.pending = Some(request);
        let job = self.runtime.spawn_blocking(move || {
            let words = quill_core::storage::Index::snapshot(&library.folder)
                .and_then(|index| index.words_batch(&ids))
                .unwrap_or_default();
            (ids, words)
        });
        cx.spawn(async move |this, cx| {
            let loaded = job.await;
            let _ = this.update(cx, |view, cx| {
                let cache = &mut view.confidence;
                if cache.pending != Some(request) {
                    return;
                }
                cache.pending = None;
                if let Ok((ids, mut words)) = loaded {
                    for id in ids {
                        cache
                            .words
                            .insert(id, words.remove(&id).unwrap_or_default());
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn displayed_words<'a>(&'a self, line: &'a Line) -> &'a [Word] {
        if line.indexed_confidence.is_some() {
            self.confidence
                .words
                .get(&line.id)
                .map_or(&[], Vec::as_slice)
        } else {
            &line.words
        }
    }

    pub(super) fn confidence_badge(&self, line: &Line, links: usize) -> Stateful<Div> {
        let roster = self.current_campaign();
        let known = roster.is_some_and(|c| {
            c.channel_members
                .iter()
                .any(|s| s.eq_ignore_ascii_case(&line.speaker))
        });
        let mut evidence = vec![score(line.confidence())];
        let words = self.displayed_words(line);
        if !words.is_empty() {
            evidence.push(breakdown(words));
        }
        if line.confidence().is_some() {
            evidence.push(tr("Whisper averages unedited words. Speaker, actor and reference evidence is separate.").into());
        }
        let speaker = if known {
            tr("Speaker matches roster")
        } else if line.speaker == "You" && line.source.eq_ignore_ascii_case("microphone") {
            tr("Microphone")
        } else {
            tr("Speaker unverified")
        };
        evidence.push(speaker.into());
        if let Some(durations) = &line.speaker_durations_ms
            && !durations.is_empty()
        {
            if durations.len() > 1 {
                if line.source.eq_ignore_ascii_case("microphone") {
                    evidence.push(tr("Overlapping table speech").into());
                } else {
                    evidence.push(tr("Multiple speakers detected").into());
                    evidence.push(tr("Activity duration can include a rapid exchange.").into());
                }
            }
            let mut ranked = durations.iter().collect::<Vec<_>>();
            ranked.sort_by_key(|&(_, ms)| std::cmp::Reverse(*ms));
            for (who, ms) in ranked.into_iter().take(5) {
                evidence.push(format!("{} · {:.1} s", who, *ms as f64 / 1000.));
            }
        }
        let actor = match line.actor.as_ref() {
            None => tr("No actor"),
            Some(a) if roster.and_then(|c| c.default_actors.get(&line.speaker)) == Some(a) => {
                tr("Matches default actor")
            }
            Some(a)
                if self
                    .cast
                    .as_ref()
                    .and_then(|c| c.stages.get(&line.session))
                    .is_some_and(|cast| cast.contains(a)) =>
            {
                tr("Actor in this session’s cast")
            }
            Some(a) if self.cast.as_ref().is_some_and(|c| c.actors.contains(a)) => {
                tr("Actor in campaign")
            }
            _ => tr("Actor unverified"),
        };
        evidence.push(actor.into());
        if links > 0 {
            evidence.push(crate::i18n::tr_format!("{} reference matches", [], links));
        }
        let title = evidence.join("\n");
        label(score(line.confidence()))
            .id(SharedString::from(format!("confidence-{}", line.id)))
            .aria_label(title.clone())
            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.clone())).into())
    }

    pub(super) fn decorate_passage(
        &self,
        passage: Stateful<Div>,
        line: &Line,
        field: &Field,
        surface: gpui::Rgba,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        if !self.settings.show_confidence || self.selection.active() {
            return passage;
        }
        let spans = uncertain(&line.text, self.displayed_words(line));
        if spans.is_empty() {
            return passage;
        }
        // Use the editor's actual shaped bounds for both hit testing and ink.
        // The overlay never intercepts selection or drag gestures.
        let hits = Rc::new(std::cell::RefCell::new(
            Vec::<(Bounds<Pixels>, usize)>::new(),
        ));
        let hover = Rc::clone(&hits);
        let paint = Rc::clone(&hits);
        let spans = Rc::new(spans);
        let tips = Rc::clone(&spans);
        let ink = rule(surface);
        let field = field.clone();
        let (id, session) = (line.id, line.session);
        let fallback = score(line.confidence());
        passage
            .child(
                gpui::canvas(
                    |_, _, _| (),
                    move |_, _, window, cx| {
                        let state = field.read(cx);
                        let Some(editor) = state.passage() else {
                            return;
                        };
                        let editor = editor.read(cx);
                        let mut hits = paint.borrow_mut();
                        hits.clear();
                        for (n, span) in spans.iter().enumerate() {
                            for bounds in super::highlights::visual_bounds(
                                state.as_str(),
                                span.bytes.clone(),
                                |r| editor.range_to_bounds(r),
                                editor.input_bounds().right(),
                            ) {
                                window.paint_underline(
                                    gpui::point(bounds.left(), bounds.bottom() - px(3.)),
                                    bounds.size.width,
                                    &ink,
                                );
                                hits.push((bounds, n));
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .tooltip(move |window, cx| {
                let message = hover
                    .borrow()
                    .iter()
                    .find(|(b, _)| b.contains(&window.mouse_position()))
                    .map_or_else(|| fallback.clone(), |(_, i)| help(&tips[*i]));
                cx.new(|_| ReferenceTooltip(message)).into()
            })
            .capture_any_mouse_down(cx.listener(move |v, event: &MouseDownEvent, _, _| {
                if event.button == MouseButton::Left
                    && event.click_count == 1
                    && !event.modifiers.modified()
                    && let Some(&(bounds, index)) = hits
                        .borrow()
                        .iter()
                        .find(|(b, _)| b.contains(&event.position))
                    && let Some(row) = v.line(id)
                    && let Some(span) = uncertain(&row.text, v.displayed_words(&row)).get(index)
                {
                    let target = Target {
                        campaign: v.active,
                        session,
                        id,
                        draft: None,
                        index: span.index,
                        text: row.text.clone(),
                    };
                    v.confidence.pressed = Some((target, bounds));
                }
            }))
    }

    pub(super) fn release_word(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((target, bounds)) = self.confidence.pressed.take()
            && self.hold.is_some()
            && !self.selection.active()
            && bounds.contains(&position)
            && self.dialog.is_none()
            && self.review_queue.is_none()
            && self.menu.is_none()
        {
            self.open_picker(Menu::Word(target), bounds, window, cx);
        }
    }

    pub(super) fn scored_text(
        &self,
        line: &Line,
        draft: Option<bool>,
        text: &str,
        words: &[Word],
        cx: &Context<Self>,
    ) -> AnyElement {
        if !self.settings.show_confidence {
            return text.to_owned().into_any_element();
        }
        let spans = Rc::new(uncertain(text, words));
        if spans.is_empty() {
            return text.to_owned().into_any_element();
        }
        let style = gpui::HighlightStyle {
            underline: Some(rule(color(PANEL))),
            ..Default::default()
        };
        let styled = gpui::StyledText::new(text.to_owned())
            .with_highlights(spans.iter().map(|s| (s.bytes.clone(), style)));
        let target = Target {
            campaign: self.active,
            session: line.session,
            id: line.id,
            draft,
            index: 0,
            text: text.into(),
        };
        let entity = cx.weak_entity();
        let tips = Rc::clone(&spans);
        gpui::InteractiveText::new(SharedString::from(format!("words-{}", line.id)), styled)
            .tooltip(move |at, _, cx| {
                let span = tips.iter().find(|s| s.bytes.contains(&at))?;
                Some(cx.new(|_| ReferenceTooltip(help(span))).into())
            })
            .on_click(
                spans.iter().map(|s| s.bytes.clone()).collect(),
                move |n, window, cx| {
                    let mut target = target.clone();
                    target.index = spans[n].index;
                    let _ = entity.update(cx, |v, cx| {
                        let anchor = Bounds::new(window.mouse_position(), Default::default());
                        v.open_picker(Menu::Word(target), anchor, window, cx);
                        cx.stop_propagation();
                    });
                },
            )
            .into_any_element()
    }

    pub(super) fn word_choices(&self, target: &Target) -> Vec<String> {
        if target.campaign != self.active {
            return Vec::new();
        }
        let choices = |text: &str, words: &[Word]| {
            words
                .get(target.index)
                .filter(|w| text == target.text && !w.corrected && w.confidence < timing::UNCERTAIN)
                .map(|w| w.alternatives.clone())
                .unwrap_or_default()
        };
        if let Some(gap) = target.draft {
            self.batch
                .current_words(target.id, gap)
                .map(|(t, w)| choices(t, w))
                .unwrap_or_default()
        } else {
            self.line(target.id)
                .filter(|l| l.session == target.session)
                .map(|l| choices(&l.text, self.displayed_words(&l)))
                .unwrap_or_default()
        }
    }

    pub(super) fn edit_word(
        &mut self,
        target: &Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if target.campaign != self.active {
            return;
        }
        if let Some(gap) = target.draft {
            if self
                .batch
                .current_words(target.id, gap)
                .is_some_and(|(s, _)| s == target.text)
            {
                self.edit_proposal(window, cx);
            }
        } else if self
            .line(target.id)
            .is_some_and(|l| l.session == target.session && l.text == target.text)
        {
            self.open_edit(target.id, window, cx);
        }
    }

    pub(super) fn choose_word(
        &mut self,
        target: &Target,
        replacement: &str,
        cx: &mut Context<Self>,
    ) {
        if self.active != target.campaign || self.merging || self.importing_zip {
            return;
        }
        if let Some(gap) = target.draft {
            if self
                .batch
                .current_words(target.id, gap)
                .is_some_and(|(text, _)| text == target.text)
                && self
                    .batch
                    .replace_word(target.id, gap, target.index, replacement)
            {
                cx.notify();
            }
            return;
        }
        let Some(library) = self.library() else {
            return;
        };
        let result = correct_word(&library, target, replacement);
        if let Some(edit) = self.result(result, cx) {
            self.record_revision(edit);
            self.error = None;
            self.refresh_sessions([target.session], cx);
            if self.review_queue.is_some() {
                self.open_review_queue(cx);
            }
        }
    }
}

fn correct_word(
    library: &Library,
    target: &Target,
    replacement: &str,
) -> StorageResult<store::Revision> {
    let stale = || io::Error::other(tr("This entry changed. Reopen its history."));
    let data = library
        .window(Some(target.session), |_| {})
        .or_else(|_| library.load_session_view(target.session))?;
    let rows = data.selected_rows(Some(target.session), &BTreeSet::from([target.id]))?;
    let line = rows
        .first()
        .filter(|l| l.text == target.text && l.foundry.is_none())
        .ok_or_else(stale)?;
    let mut updated = library.timed_line(line)?.into_owned();
    if !timing::replace_word(
        &mut updated.text,
        &mut updated.words,
        target.index,
        replacement,
    ) {
        return Err(stale().into());
    }
    library
        .correct_entry(
            line,
            json!({"text":updated.text,"words":updated.words,"edit_source":"Edit"}),
        )?
        .ok_or_else(|| stale().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn heard(text: &str, confidence: f32) -> Word {
        Word {
            text: text.into(),
            start_ms: 0,
            end_ms: 950,
            confidence,
            alternatives: vec!["Harbour".into()],
            corrected: false,
        }
    }

    #[test]
    fn explain_threshold_without_rounding_low_words_up_or_counting_edits() {
        let mut words = [
            heard("Blue", 0.6499),
            heard("water", timing::UNCERTAIN),
            heard("today.", 0.2),
        ];
        words[2].corrected = true;
        assert_eq!(score(Some(0.6499)), "Whisper <65%");
        assert_eq!(score(Some(timing::UNCERTAIN)), "Whisper 65%");
        assert_eq!(
            breakdown(&words),
            "Scored words 2 · Below 65% 1 · Corrected 1"
        );
    }

    #[test]
    fn only_uncertain_unedited_words_on_exact_utf8_boundaries() {
        let mut words = [
            heard("À", timing::UNCERTAIN),
            heard("port,", 0.3),
            heard("船", 0.4),
        ];
        words[2].corrected = true;
        let text = "  À\t port,   船";
        let spans = uncertain(text, &words);
        assert_eq!(spans.len(), 1);
        assert_eq!(&text[spans[0].bytes.clone()], "port,");
        assert_eq!(spans[0].index, 1);
        assert!(uncertain("À port, 船!", &words).is_empty());
        assert!(uncertain("À port, 船 more", &words).is_empty());
    }

    #[test]
    fn decoder_choice_preserves_timing_rejects_stale_edits_and_reverses() -> StorageResult<()> {
        let root = tempfile::tempdir()?;
        let library = Library {
            folder: root.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let campaign = Uuid::new_v4();
        let id = Uuid::new_v4();
        let mut feed = Feed::open(&library, session)?;
        let mut line: Line = serde_json::from_value(
            json!({"id":id, "time":700000000., "session":session, "sessionStart":700000000., "speaker":"Robin", "source":"Discord", "text":"Harbor","durationMs":950}),
        )?;
        line.words = vec![heard("Harbor", 0.45)];
        feed.speech(&line, 0.)?;
        feed.publish_due(1.)?;
        let target = Target {
            campaign: Some(campaign),
            session,
            id,
            draft: None,
            index: 0,
            text: line.text,
        };
        assert!(correct_word(&library, &target, "Invented").is_err());
        let edit = correct_word(&library, &target, "Harbour")?;
        assert!(correct_word(&library, &target, "Harbour").is_err());
        let compact = library.load_session_view(session)?;
        assert_eq!(compact.lines[0].confidence(), None);
        assert_eq!(compact.lines[0].words[0].end_ms, 950);
        let mut history = store::RevisionStack::default();
        history.record(campaign, edit);
        for redo in [false, true] {
            history.step(
                campaign,
                Some(session),
                &library,
                &library.load_session_view(session)?,
                redo,
            )?;
            let data = library.load(false)?;
            let row = &data.lines[0];
            assert_eq!(row.text, if redo { "Harbour" } else { "Harbor" });
            assert_eq!(row.words[0].corrected, redo);
            assert_eq!(row.words[0].end_ms, 950);
        }
        Ok(())
    }
}
