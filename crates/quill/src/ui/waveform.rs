//! Non-destructive, recording-clock edits. The narrow strip always represents
//! the entire file. Hover reveals a zoomable detail view and transcript clips.
mod peaks;
use super::*;
use gpui::{Bounds, Pixels, point, size};
use peaks::Peaks;
pub(super) use peaks::preview_bytes;
use std::sync::atomic::{AtomicBool, Ordering};

#[cfg(test)]
pub(super) fn generate_test_preview(source: &std::path::Path) -> io::Result<()> {
    Peaks::load_with_preview(source, &AtomicBool::new(false), |_| {})?;
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Segment {
    id: Uuid,
    start: f64,
    end: f64,
    lane: usize,
}

impl Segment {
    fn contains(self, time: f64) -> bool {
        time >= self.start && time < self.end
    }
}

#[derive(Clone, Copy)]
struct View {
    start: f64,
    span: f64,
}

impl View {
    fn around(at: f64, span: f64, duration: f64) -> Self {
        let span = span.min(duration);
        Self {
            start: (at - span / 2.).clamp(0., duration - span),
            span,
        }
    }
    fn fraction(self, time: f64) -> f32 {
        ((time - self.start) / self.span) as f32
    }
    fn pointer_fraction(x: Pixels, bounds: Bounds<Pixels>) -> f64 {
        f64::from(((x - bounds.left()) / bounds.size.width.max(px(1.))).clamp(0., 1.))
    }
    fn time(self, x: Pixels, bounds: Bounds<Pixels>) -> f64 {
        let fraction = Self::pointer_fraction(x, bounds);
        // Use the same millisecond grid as the journal. Clicking the cut again
        // must hit the newly inserted clip, including fractional pixel hits.
        ((self.start + self.span * fraction) * 1000.).round() / 1000.
    }
}

#[derive(Debug, PartialEq)]
enum Wheel {
    Zoom(f64),
    Pan(Pixels),
}

impl Wheel {
    fn from_delta(delta: gpui::ScrollDelta, shift: bool) -> Option<Self> {
        let delta = delta.pixel_delta(px(28.));
        // Some platforms already transpose Shift-wheel. Use the dominant
        // axis so a diagonal trackpad gesture cannot both seek and zoom.
        if delta.y != px(0.) && delta.y.abs() >= delta.x.abs() {
            if shift {
                Some(Self::Pan(delta.y))
            } else {
                // Four wheel lines halve or double the visible interval.
                Some(Self::Zoom((-f64::from(delta.y / px(112.))).exp2()))
            }
        } else if delta.x != px(0.) {
            Some(Self::Pan(delta.x))
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
enum Gesture {
    Scrub,
    Range(f64),
    Edge(Segment, bool),
}

#[derive(Clone, Copy)]
struct Drag {
    origin: Pixels,
    bounds: Bounds<Pixels>,
    view: View,
    gesture: Gesture,
    resume: bool,
}

pub(super) struct Waveform {
    hovered: bool,
    pinned: bool,
    editing: bool,
    peaks: Arc<Peaks>,
    preview: Option<Arc<Peaks>>,
    pub(super) cancel: Arc<AtomicBool>,
    segments: Rc<Vec<Segment>>,
    latest_end: Vec<f64>,
    // Keep a single clip in memory and at most one lookup in flight when
    // scrubbing. Changing the segments also invalidates any pending request.
    cue: Option<Line>,
    cue_segment: Option<Uuid>,
    cue_request: Option<Uuid>,
    pub(super) selected: Option<Uuid>,
    span: f64,
    center: Option<f64>,
    drag: Option<Drag>,
    range: Option<(f64, f64)>,
    pub(super) mute_draft: Option<Arc<store::exports::MutedCopy>>,
    looping: bool,
    scroll_task: Option<Task<()>>,
    resume_scroll: bool,
    failed: bool,
}

impl Default for Waveform {
    fn default() -> Self {
        Self {
            hovered: false,
            pinned: false,
            editing: false,
            peaks: Default::default(),
            preview: None,
            cancel: Default::default(),
            segments: Default::default(),
            latest_end: Vec::new(),
            cue: None,
            cue_segment: None,
            cue_request: None,
            selected: None,
            span: 30.,
            center: None,
            drag: None,
            range: None,
            mute_draft: None,
            looping: false,
            scroll_task: None,
            resume_scroll: false,
            failed: false,
        }
    }
}
impl Drop for Waveform {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Waveform {
    pub(super) fn editing(&self) -> bool {
        self.editor_open() && (self.pinned || self.editing)
    }
    pub(super) fn editor_open(&self) -> bool {
        self.hovered || self.pinned || self.drag.is_some()
    }

    fn set_segments(&mut self, segments: Vec<Segment>) {
        // Prefix maxima bound both the hit test and the visible drawing
        // window, even when a long entry contains several short replies.
        let mut end = 0_f64;
        self.latest_end = segments
            .iter()
            .map(|s| {
                end = end.max(s.end);
                end
            })
            .collect();
        self.segments = Rc::new(segments);
        self.cue = None;
        self.cue_segment = None;
        self.cue_request = None;
        self.drag = None;
    }

    fn active(&self, at: f64, lane: Option<usize>) -> Option<Segment> {
        let start = self.latest_end.partition_point(|&t| t <= at);
        let end = self.segments.partition_point(|s| s.start <= at);
        let visible = &self.segments[start.min(end)..end];
        let mut hits = visible.iter().rev().filter(|s| s.contains(at));
        if let Some(lane) = lane {
            return hits.find(|s| s.lane == lane).copied();
        }
        let latest = hits.next()?;
        if let Some(id) = self.selected
            && id != latest.id
            && let Some(hit) = hits.find(|s| s.id == id)
        {
            return Some(*hit);
        }
        Some(*latest)
    }

    fn view(&self, at: f64, duration: f64) -> View {
        if let Some(drag) = self.drag
            && !matches!(drag.gesture, Gesture::Scrub)
        {
            return drag.view;
        }
        let viewport = View::around(self.center.unwrap_or(at), self.span, duration);
        if (0.0..=1.).contains(&viewport.fraction(at)) {
            viewport
        } else {
            View::around(at, self.span, duration)
        }
    }

    fn zoom(&mut self, at: f64, duration: f64, factor: f64, pointer: Option<f64>) {
        if self.drag.is_some() {
            return;
        }
        let view = self.view(at, duration);
        self.span = (view.span * factor).clamp(duration.min(1.), duration);
        self.center = pointer.map(|fraction| {
            // Keep the time under the pointer fixed as far as possible
            // while keeping the playhead visible.
            let start = (view.start + fraction * (view.span - self.span)).clamp(at - self.span, at);
            start + self.span / 2.
        });
    }

    pub(super) fn cancel_drag(&mut self) {
        if self.drag.take().is_some() {
            self.range = None;
        }
    }

    pub(super) fn frame_delay(&self) -> u64 {
        if self.hovered || self.pinned || self.looping {
            40
        } else {
            150
        }
    }
    pub(super) fn loop_bounds(&self) -> Option<(f64, f64)> {
        self.range.filter(|(a, b)| self.looping && b - a >= 0.15)
    }

    pub(super) fn will_resume(&self) -> bool {
        self.resume_scroll
            || self
                .drag
                .is_some_and(|d| matches!(d.gesture, Gesture::Scrub) && d.resume)
    }

    // Seeking suspends the player. A user pause must cancel that pending
    // restart, without discarding the playhead or the delayed transcript jump.
    pub(super) fn toggle_pending_resume(&mut self) -> bool {
        if let Some(drag) = &mut self.drag
            && matches!(drag.gesture, Gesture::Scrub)
        {
            drag.resume = !drag.resume;
            return true;
        }
        std::mem::take(&mut self.resume_scroll)
    }

    pub(super) fn selected_range(&self) -> Option<(f64, f64)> {
        self.range.filter(|(a, b)| self.drag.is_none() && a < b)
    }

    // Both lanes are highlighted. Include every intersecting clip, even a long
    // one that started off screen, but never one just touching a boundary.
    fn selected_clips(&self) -> BTreeSet<Uuid> {
        let Some((start, end)) = self.selected_range() else {
            return BTreeSet::new();
        };
        let first = self.latest_end.partition_point(|&t| t <= start);
        self.segments[first..]
            .iter()
            .take_while(|s| s.start < end)
            .filter(|s| s.end > start && s.end > s.start)
            .map(|s| s.id)
            .collect()
    }

    pub(super) fn stage_mutes(&mut self, copy: Arc<store::exports::MutedCopy>) {
        self.mute_draft = Some(copy);
        self.range = None;
        self.looping = false;
    }

    pub(super) fn reset_seek(&mut self) {
        self.drag = None;
        self.scroll_task = None;
        self.resume_scroll = false;
        self.center = None;
        self.selected = None;
        self.looping = false;
        self.range = None;
    }
}

impl Desktop {
    pub(super) fn load_peaks(&mut self, cx: &Context<Self>) {
        self.refresh_segments();
        let Some(p) = self.playback.as_ref() else {
            return;
        };
        let path = p.path.clone();
        let token = Arc::clone(&p.wave.cancel);
        let cancel = Arc::clone(&token);
        let (send, preview) = tokio::sync::oneshot::channel();
        let load = self.runtime.spawn_blocking(move || {
            Peaks::load_with_preview(&path, &cancel, |image| {
                let _ = send.send(image);
            })
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Some(image)) = preview.await {
                let _ = this.update(cx, |v, cx| {
                    if let Some(p) = &mut v.playback
                        && Arc::ptr_eq(&p.wave.cancel, &token)
                    {
                        p.wave.preview = Some(Arc::new(image));
                        cx.notify();
                    }
                });
            }
            if let Ok(result) = load.await {
                let _ = this.update(cx, |v, cx| {
                    if let Some(p) = &mut v.playback
                        && Arc::ptr_eq(&p.wave.cancel, &token)
                    {
                        match result {
                            Ok(peaks) => {
                                p.wave.peaks = Arc::new(peaks);
                                p.wave.preview = None;
                            }
                            Err(_) => p.wave.failed = true,
                        }
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub(super) fn refresh_segments(&mut self) {
        let Some(library) = self.library() else {
            return;
        };
        let (Some(p), Some(data)) = (&mut self.playback, &self.transcript) else {
            return;
        };
        let mut lookup = library.audio_lookup(false);
        let mut segments: Vec<_> = data
            .headers()
            .filter(|l| l.session == p.session && !l.foundry && !data.binned.contains(&l.id))
            .filter_map(|l| {
                let (path, start) = lookup.locate_header(&l).ok()??;
                let duration = l.duration_ms.unwrap_or(0) as f64 / 1000.;
                (path == p.path).then_some(Segment {
                    id: l.id,
                    start,
                    end: start + duration,
                    lane: usize::from(p.separated && l.discord),
                })
            })
            .collect();
        segments.sort_by(|a, b| a.start.total_cmp(&b.start));
        // Older sessions may lack durations. Bound estimates by the next
        // same-track entry and the end of the recording.
        let mut next = [p.duration; 2];
        for s in segments.iter_mut().rev() {
            if s.end <= s.start {
                s.end = next[s.lane].min(s.start + 5.);
            }
            next[s.lane] = s.start;
        }
        p.wave.set_segments(segments);
    }

    fn jump_from_wave(&mut self, cx: &mut Context<Self>) {
        if let Some(seg) = self.active_segment() {
            self.seek_entry(seg.id, cx);
        } else {
            self.jump_to_playback(cx);
        }
    }

    fn active_segment(&self) -> Option<Segment> {
        let p = self.playback.as_ref()?;
        p.wave.active(p.waypoint(), None)
    }

    pub(super) fn edit_wave_entry(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(seg) = self.active_segment() {
            self.pause_playback();
            self.open_edit(seg.id, window, cx);
        }
    }

    pub(super) fn split_wave(&mut self, cx: &mut Context<Self>) {
        self.pause_playback();
        if let Some(seg) = self.active_segment()
            && let Some(p) = &self.playback
        {
            self.apply_wave_edit(seg, seg.start, p.position, true, cx);
        } else {
            self.error = Some(tr("Choose a point inside a recorded speech entry.").into());
            cx.notify();
        }
    }

    pub(super) fn merge_highlighted(&mut self, cx: &mut Context<Self>) {
        if self.selection.active() {
            self.merge_selection(cx);
        } else {
            self.merge_wave_range(cx);
        }
    }

    fn merge_wave_range(&mut self, cx: &mut Context<Self>) {
        let Some(p) = &self.playback else { return };
        let session = p.session;
        if self.live.as_ref().is_some_and(|l| l.id == session)
            || self.session.is_some_and(|id| id != session)
            || p.wave.selected_range().is_none()
        {
            return;
        }
        let ids = p.wave.selected_clips();
        if ids.len() < 2 {
            self.error = Some(tr("Select two or more entries.").into());
            cx.notify();
            return;
        }
        if let Some(id) = self.merge_entries(Some(session), &ids, cx) {
            self.pause_playback();
            if let Some(p) = &mut self.playback {
                p.wave.reset_seek();
                p.wave.selected = Some(id);
                if let Some(seg) = p.wave.segments.iter().find(|seg| seg.id == id) {
                    p.position = seg.start;
                }
            }
        }
    }

    fn apply_wave_edit(
        &mut self,
        seg: Segment,
        start: f64,
        end: f64,
        split: bool,
        cx: &mut Context<Self>,
    ) {
        let (Some(p), Some(library), Some(line)) =
            (&self.playback, self.library(), self.line(seg.id))
        else {
            return;
        };
        if self.merging
            || self.importing_zip
            || self.live.as_ref().is_some_and(|l| l.id == p.session)
            || self
                .transcript
                .as_ref()
                .is_none_or(|t| t.binned.contains(&seg.id))
            || line.session != p.session
            || line.foundry.is_some()
            || !library
                .audio_location(&line, false)
                .ok()
                .flatten()
                .is_some_and(|(path, offset)| path == p.path && (offset - seg.start).abs() < 0.001)
        {
            return;
        }
        let session = line.session;
        let result = library.edit_clip(
            &line,
            seg.start,
            start,
            end,
            split.then_some(seg.end.min(p.duration)),
        );
        let Some((id, edit)) = self.result(result, cx) else {
            return;
        };
        self.record_revision(edit);
        self.error = None;
        self.refresh_sessions([session], cx);
        if let Some(p) = &mut self.playback {
            p.wave.reset_seek();
            p.position = ((if split { end } else { start }) * 1000.).round() / 1000.;
            p.wave.selected = Some(id);
        }
        self.seek_entry(id, cx);
    }

    fn wave_down(
        &mut self,
        event: &MouseDownEvent,
        bounds: Bounds<Pixels>,
        overview: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_some() || self.review_queue.is_some() || bounds.size.width <= px(0.) {
            return;
        }
        let resume =
            self.player.is_some() || self.playback.as_ref().is_some_and(|p| p.wave.resume_scroll);
        self.pause_playback();
        let Some(p) = &mut self.playback else { return };
        window.focus(&self.focus, cx);
        let wave = &mut p.wave;
        let view = if overview {
            View {
                start: 0.,
                span: p.duration,
            }
        } else {
            wave.view(p.position, p.duration)
        };
        let at = view.time(event.position.x, bounds);
        let lane =
            usize::from(p.separated && event.position.y >= bounds.top() + bounds.size.height / 2.);
        let active = wave.active(p.position, None);
        let clicked = wave.active(at, (!overview).then_some(lane));
        let tolerance = view.span * f64::from(px(6.) / bounds.size.width);
        let mut gesture = Gesture::Scrub;
        if event.modifiers.shift {
            gesture = Gesture::Range(at);
        } else if !overview
            && event.click_count == 1
            && let Some(s) = active.filter(|s| s.lane == lane)
        {
            let a = (at - s.start).abs();
            let b = (at - s.end).abs();
            if a.min(b) <= tolerance {
                gesture = Gesture::Edge(s, a <= b);
            }
        }
        wave.reset_seek();
        p.position = at;
        wave.selected = clicked.map(|s| s.id);
        wave.editing = true;
        wave.center = Some(if overview {
            at
        } else {
            view.start + view.span / 2.
        });
        if event.click_count == 2
            && let Some(seg) = clicked
        {
            self.open_edit(seg.id, window, cx);
        } else {
            wave.drag = Some(Drag {
                origin: event.position.x,
                bounds,
                view,
                gesture,
                resume,
            });
        }
        cx.notify();
    }

    pub(super) fn wave_drag(&mut self, x: Pixels, finish: bool, cx: &mut Context<Self>) {
        let Some(p) = &mut self.playback else { return };
        let Some(drag) = p.wave.drag else { return };
        let at = drag.view.time(x, drag.bounds);
        p.position = at;
        if finish {
            p.wave.drag = None;
        }
        match drag.gesture {
            Gesture::Range(a) => {
                p.wave.range = Some((a.min(at), a.max(at)));
                if finish {
                    p.position = a.min(at);
                }
            }
            Gesture::Scrub => {
                if drag.view.span == p.duration {
                    p.wave.center = Some(at);
                }
                if finish {
                    self.jump_from_wave(cx);
                    if drag.resume {
                        self.toggle_playback(cx);
                    }
                }
            }
            Gesture::Edge(seg, left) => {
                let (start, end) = if left { (at, seg.end) } else { (seg.start, at) };
                if finish {
                    p.wave.range = None;
                    if (x - drag.origin).abs() >= px(3.)
                        && end - start >= 0.02
                        && ((start - seg.start).abs() + (end - seg.end).abs()) > 0.005
                    {
                        self.apply_wave_edit(seg, start, end, false, cx);
                    }
                } else {
                    p.wave.range = Some((start, end));
                }
            }
        }
        cx.notify();
    }

    fn scroll_wave(
        &mut self,
        event: &gpui::ScrollEvent,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.dialog.is_some() || self.review_queue.is_some() {
            return;
        }
        let Some(action) = Wheel::from_delta(event.delta, event.modifiers.shift) else {
            return;
        };
        window.focus(&self.focus, cx);
        cx.stop_propagation();
        let dx = match action {
            Wheel::Zoom(factor) => {
                if let Some(p) = &mut self.playback {
                    let pointer = View::pointer_fraction(event.position.x, bounds);
                    p.wave.zoom(p.waypoint(), p.duration, factor, Some(pointer));
                    cx.notify();
                }
                return;
            }
            Wheel::Pan(dx) => dx,
        };
        let width = bounds.size.width;
        let playing = self.player.is_some();
        self.pause_playback();
        let Some(p) = &mut self.playback else { return };
        let wave = &mut p.wave;
        wave.cancel_drag();
        wave.looping = false;
        wave.range = None;
        wave.selected = None;
        wave.resume_scroll |= playing;
        p.position = (p.position - f64::from(dx / width.max(px(1.))) * wave.span.min(p.duration))
            .clamp(0., p.duration);
        wave.center = Some(p.position);
        let delay = Duration::from_millis(self.settings.waveform_debounce_ms.clamp(100, 2000));
        // Replacing this task cancels the old timer. Dropping a recording
        // cancels its pending seek as well.
        wave.scroll_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |v, cx| {
                if v.dialog.is_some() || v.review_queue.is_some() {
                    return;
                }
                let Some(p) = &mut v.playback else { return };
                let resume = std::mem::take(&mut p.wave.resume_scroll);
                v.jump_from_wave(cx);
                if resume && v.player.is_none() {
                    v.toggle_playback(cx);
                }
            });
        }));
        cx.notify();
    }
}

fn stamp(seconds: f64) -> String {
    let ms = (seconds * 1000.).round() as u64;
    format!("{}.{:03}", playback::clock((ms / 1000) as f64), ms % 1000)
}

impl Desktop {
    fn wave_lane(
        &self,
        p: &Playback,
        detail: View,
        overview: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let measure = Rc::clone(&bounds);
        let view = if overview {
            View {
                start: 0.,
                span: p.duration,
            }
        } else {
            detail
        };
        // Keep the playhead, viewport and selected range interactive over the
        // cached image. Only full, separate lanes can supply the detail view.
        let peaks = Arc::clone(if overview {
            p.wave.preview.as_ref().unwrap_or(&p.wave.peaks)
        } else {
            &p.wave.peaks
        });
        let clips = Rc::clone(&p.wave.segments);
        let first = p.wave.latest_end.partition_point(|&t| t <= view.start);
        let at = p.waypoint();
        let active = p.wave.active(at, None).map(|s| s.id);
        let lanes = if !overview && p.separated { 2 } else { 1 };
        let range = p.wave.range;
        let muted = p.wave.mute_draft.as_ref().map(Arc::clone);
        let mut lane = div()
            .id(("wave-lane", usize::from(overview)))
            .aria_label(tr("Jump to playback position"))
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(p.duration)
            .aria_numeric_value(at)
            .relative()
            .w_full()
            .flex_none()
            .h(px(if overview { 12. } else { 64. }))
            .rounded_sm()
            .overflow_hidden()
            .cursor_pointer()
            .bg(color(BACKGROUND))
            .child(
                gpui::canvas(
                    move |b, _, _| measure.set(b),
                    move |b, _, window, _| {
                        let width = f32::from(b.size.width);
                        let height = f32::from(b.size.height);
                        if width < 1. {
                            return;
                        }
                        let mut rect =
                            |x: f32, y: f32, w: f32, h: f32, tint: Tint, opacity: f32| {
                                let left = x.max(0.);
                                let right = (x + w).min(width);
                                if right > left && h > 0. {
                                    window.paint_quad(gpui::fill(
                                        Bounds::new(
                                            b.origin + point(px(left), px(y)),
                                            size(px(right - left), px(h)),
                                        ),
                                        color(tint).alpha(opacity),
                                    ));
                                }
                            };
                        let x = |time: f64| view.fraction(time) * width;
                        let row = height / lanes as f32;
                        if overview {
                            rect(
                                x(detail.start),
                                0.,
                                x(detail.start + detail.span) - x(detail.start),
                                height,
                                QUILL,
                                0.28,
                            );
                        } else {
                            for i in 1..8 {
                                rect(width * i as f32 / 8., 0., 1., height, BORDER, 0.7);
                            }
                            for s in clips[first..]
                                .iter()
                                .take_while(|s| s.start < view.start + view.span)
                                .filter(|s| s.end > view.start)
                            {
                                let y = row * s.lane as f32;
                                let selected = Some(s.id) == active;
                                let tint = if s.lane == 0 { DIE } else { QUILL };
                                rect(
                                    x(s.start),
                                    y + 1.,
                                    x(s.end) - x(s.start) - 1.,
                                    row - 2.,
                                    tint,
                                    if selected { 0.28 } else { 0.1 },
                                );
                                for t in [s.start, s.end] {
                                    rect(x(t) - 0.5, y + 1., 1., row - 2., tint, 0.55);
                                    if selected {
                                        rect(x(t) - 2., y + 1., 4., row - 2., TEXT, 0.95);
                                    }
                                }
                            }
                        }
                        for lane in 0..lanes {
                            rect(0., row * (lane as f32 + 0.5), width, 1., MUTED, 0.42);
                        }
                        let count = (width / 2.).ceil() as usize;
                        peaks.columns(view.start, view.span, count, |i, pair| {
                            for (lane, peak) in pair.into_iter().enumerate().take(lanes) {
                                let amp = if overview { pair[0].max(pair[1]) } else { peak };
                                let h = (f32::from(amp) / 255. * (row - 2.)).max(1.);
                                rect(
                                    2. * i as f32,
                                    lane as f32 * row + (row - h) / 2.,
                                    1.5,
                                    h,
                                    if lane == 0 { DIE } else { QUILL },
                                    0.95,
                                );
                            }
                        });
                        if let Some(copy) = muted {
                            let intervals = copy.ranges();
                            let start =
                                intervals.partition_point(|r| r.end as f64 <= view.start * 1000.);
                            for r in intervals[start..]
                                .iter()
                                .take_while(|r| (r.start as f64) < (view.start + view.span) * 1000.)
                            {
                                let left = x(r.start as f64 / 1000.);
                                let w = (x(r.end as f64 / 1000.) - left).max(2.);
                                rect(left, 0., w, height, DANGER, 0.25);
                                rect(left, 0., w, 2., DANGER, 1.);
                                rect(left, height - 2., w, 2., DANGER, 1.);
                            }
                        }
                        if let Some((a, b)) = range {
                            rect(x(a), 0., x(b) - x(a), height, QUILL, 0.34);
                        }
                        let cursor = x(at).clamp(0., (width - 2.).max(0.));
                        rect(cursor, 0., 2., height, TEXT, 1.);
                        rect(cursor - 3., 0., 8., 3., TEXT, 1.);
                    },
                )
                .absolute()
                .inset_0(),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, e, w, cx| v.wave_down(e, bounds.get(), overview, w, cx)),
            );
        if !overview {
            if p.separated {
                for (icon, y) in [("mic.svg", 14.), ("headphones.svg", 42.)] {
                    lane = lane.child(
                        div()
                            .absolute()
                            .left(px(1.))
                            .top(px(y))
                            .p(px(2.))
                            .rounded_sm()
                            .bg(color(BACKGROUND).alpha(0.8))
                            .child(glyph(icon, 12., TEXT)),
                    );
                }
            }
            for i in 0..=4 {
                let seconds = view.start + view.span * i as f64 / 4.;
                lane = lane.child(
                    label(if view.span < 60. {
                        stamp(seconds)
                    } else {
                        playback::clock(seconds)
                    })
                    .absolute()
                    .left(gpui::relative(i as f32 / 4.))
                    .ml(px(if i == 0 {
                        1.
                    } else if i == 4 {
                        -78.
                    } else {
                        -26.
                    }))
                    .text_size(px(10.))
                    .line_height(px(12.))
                    .px_1()
                    .bg(color(BACKGROUND).alpha(0.72)),
                );
            }
        }
        lane
    }

    pub(super) fn sync_wave_words(&mut self, cx: &Context<Self>) {
        let Some(playback) = self.playback.as_ref() else {
            return;
        };
        let wave = &playback.wave;
        if !wave.editor_open() || wave.cue_request.is_some() {
            return;
        }
        let Some(segment) = self.active_segment() else {
            return;
        };
        if wave.cue_segment == Some(segment.id) {
            return;
        }
        let (Some(data), Some(library)) = (&self.transcript, self.library()) else {
            return;
        };
        let session = playback.session;
        let id = segment.id;
        let cached = self
            .timeline
            .by_id
            .get(&id)
            .and_then(|&i| data.cached(i))
            .filter(|line| line.session == session && line.id == id);
        let Some(playback) = &mut self.playback else {
            return;
        };
        playback.wave.cue_segment = Some(id);
        playback.wave.cue = cached.cloned();
        if cached.is_some_and(|line| line.indexed_confidence.is_none()) {
            return;
        }
        // Never load an evicted transcript synchronously during a render. Keep
        // the compact cue visible while the worker resolves its word timings.
        let line = cached.cloned();
        let revision = data.revisions.get(&session).cloned();
        let request = Uuid::new_v4();
        playback.wave.cue_request = Some(request);
        let job = self
            .runtime
            .spawn_blocking(move || load_cue(&library, session, id, revision, line));
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(p) = &mut v.playback
                    && p.wave.cue_request == Some(request)
                {
                    p.wave.cue_request = None;
                    if let Ok(Some(cue)) = result {
                        p.wave.cue = Some(cue);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn word_strip(&self, seg: Segment, at: f64, cx: &Context<Self>) -> Div {
        let mut strip = div()
            .id("word-cues")
            .flex()
            .gap_1()
            .items_center()
            .w_full()
            .overflow_x_scroll()
            .h(px(26.))
            .flex_none();
        if let Some(line) = self
            .playback
            .as_ref()
            .and_then(|p| p.wave.cue.as_ref())
            .filter(|line| line.id == seg.id)
        {
            strip = strip.child(
                label(line.speaker.clone())
                    .flex_none()
                    .text_color(color(ACCENT)),
            );
            if line.words.is_empty() {
                strip = strip.child(label(line.text.clone()).truncate());
            } else {
                for (i, word) in line.words.iter().enumerate() {
                    let start = seg.start + word.start_ms as f64 / 1000.;
                    let end = seg.start + word.end_ms as f64 / 1000.;
                    let mut help = format!("{} – {}", stamp(start), stamp(end));
                    if !word.corrected {
                        help.push_str(&format!(
                            " · {} {:.0}%",
                            tr("Confidence"),
                            100. * word.confidence
                        ));
                    }
                    let uncertain =
                        !word.corrected && word.confidence < quill_core::timing::UNCERTAIN;
                    strip = strip.child(
                        control(("wave-word", i))
                            .child(if uncertain && self.settings.show_confidence {
                                gpui::StyledText::new(word.text.clone()).with_highlights([(
                                    0..word.text.len(),
                                    gpui::HighlightStyle {
                                        underline: Some(confidence::rule(color(PANEL))),
                                        ..Default::default()
                                    },
                                )])
                            } else {
                                gpui::StyledText::new(word.text.clone())
                            })
                            .flex_none()
                            .px_1()
                            .text_size(px(12.))
                            .aria_label(format!("{} · {help}", word.text))
                            .when(uncertain && !self.settings.show_confidence, |b| {
                                b.border_b_2().border_color(color(DANGER))
                            })
                            .when((start..end).contains(&at), |b| {
                                b.bg(color(SELECTED)).text_color(color(ACCENT))
                            })
                            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(help.clone())).into())
                            .on_click(cx.listener(move |v, _, window, cx| {
                                window.focus(&v.focus, cx);
                                v.pause_playback();
                                v.seek_recording(start);
                                if let Some(p) = &mut v.playback {
                                    p.wave.selected = Some(seg.id);
                                }
                                v.toggle_playback(cx);
                            })),
                    );
                }
            }
        }
        div().child(strip)
    }

    pub(super) fn waveform(&self, p: &Playback, cx: &Context<Self>) -> Stateful<Div> {
        let wave = &p.wave;
        let open = wave.editor_open();
        let at = p.waypoint();
        let detail = wave.view(at, p.duration);
        let active = wave.active(at, None);
        let range = wave.selected_range();
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let measure = Rc::clone(&bounds);
        let mut panel = div()
            .id("waveform")
            .aria_expanded(open)
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .py(px(2.))
            .gap_1()
            .child(
                gpui::canvas(move |r, _, _| measure.set(r), |_, _, _, _| {})
                    .absolute()
                    .inset_0(),
            )
            .child(self.wave_lane(p, detail, true, cx))
            .on_hover(cx.listener(|v, hover: &bool, _, cx| {
                if let Some(p) = &mut v.playback {
                    p.wave.hovered = *hover;
                    if !*hover {
                        p.wave.editing = false;
                    }
                    cx.notify();
                }
            }))
            .on_scroll(cx.listener(move |v, e, w, cx| v.scroll_wave(e, bounds.get(), w, cx)));
        if open {
            let mut tools = div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap_1()
                .child(label(stamp(at)).w(px(82.)))
                .child(
                    tool_button("wave-cut", "scissors.svg", tr("Split at playhead")).on_click(
                        cx.listener(|v, _, w, cx| {
                            w.focus(&v.focus, cx);
                            v.split_wave(cx)
                        }),
                    ),
                )
                .child(
                    tool_button("wave-edit", "edit.svg", tr("Edit selected clip"))
                        .on_click(cx.listener(|v, _, w, cx| v.edit_wave_entry(w, cx))),
                );
            for (name, factor, title) in [("−", 2., tr("Zoom out")), ("+", 0.5, tr("Zoom in"))] {
                tools = tools.child(
                    button(("wave-zoom", usize::from(factor > 1.)), name)
                        .aria_label(title)
                        .on_click(cx.listener(move |v, _, w, cx| {
                            w.focus(&v.focus, cx);
                            if let Some(p) = &mut v.playback {
                                p.wave.zoom(p.waypoint(), p.duration, factor, None);
                                cx.notify();
                            }
                        })),
                );
            }
            if let Some((start, end)) = range {
                tools = tools
                    .child(label(format!("{} – {}", stamp(start), stamp(end))))
                    .child(
                        tool_button("wave-merge", "merge.svg", tr("Merge")).on_click(cx.listener(
                            |v, _, w, cx| {
                                w.focus(&v.focus, cx);
                                v.merge_wave_range(cx);
                            },
                        )),
                    )
                    .when(end - start >= 0.15, |tools| {
                        tools.child(
                            button("wave-loop", tr("Loop"))
                                .when(wave.looping, |b| b.text_color(color(ACCENT)))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    w.focus(&v.focus, cx);
                                    let enable =
                                        v.playback.as_ref().is_some_and(|p| !p.wave.looping);
                                    if let Some(p) = &mut v.playback {
                                        p.wave.looping = enable;
                                    }
                                    if enable {
                                        v.pause_playback();
                                        if let Some(p) = &mut v.playback {
                                            p.position = start;
                                        }
                                        v.toggle_playback(cx);
                                    }
                                    cx.notify();
                                })),
                        )
                    })
                    .child(
                        button("wave-review", tr("Rewhisper range")).on_click(cx.listener(
                            move |v, _, w, cx| {
                                w.focus(&v.focus, cx);
                                v.rewhisper_range(start, end, cx)
                            },
                        )),
                    );
            } else {
                tools = tools.child(
                    label(if wave.failed {
                        tr("Waveform unavailable")
                    } else {
                        tr("Shift-drag to select audio")
                    })
                    .truncate(),
                );
            }
            if range.is_some() && wave.mute_draft.is_none() {
                tools = tools.child(
                    tool_button(
                        "wave-mute-copy",
                        "muted.svg",
                        tr("Mute range in copy (.wav)"),
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.preview_mute(cx))),
                );
            }
            if let Some(copy) = &wave.mute_draft {
                tools = tools
                    .child(
                        button(
                            "wave-mutes",
                            format!("{} · {}", tr("Review muted ranges"), copy.ranges().len()),
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.preview_mute(cx))),
                    )
                    .child(
                        tool_button("clear-wave-mutes", "close.svg", tr("Clear staged ranges"))
                            .on_click(cx.listener(|v, _, _, cx| {
                                if let Some(p) = &mut v.playback {
                                    p.wave.mute_draft = None;
                                }
                                cx.notify();
                            })),
                    );
            }
            tools = tools.child(div().flex_1()).child(
                tool_button(
                    "wave-pin",
                    "pin.svg",
                    if wave.pinned { tr("Unpin") } else { tr("Pin") },
                )
                .aria_selected(wave.pinned)
                .when(wave.pinned, |b| b.bg(color(SELECTED)))
                .on_click(cx.listener(|v, _, w, cx| {
                    w.focus(&v.focus, cx);
                    if let Some(p) = &mut v.playback {
                        p.wave.pinned = !p.wave.pinned;
                        p.wave.editing = p.wave.pinned;
                        cx.notify();
                    }
                })),
            );
            panel = panel
                .child(self.wave_lane(p, detail, false, cx))
                .child(tools)
                .child(active.map_or_else(|| div().h(px(26.)), |s| self.word_strip(s, at, cx)));
        }
        panel
    }
}

fn load_cue(
    library: &Library,
    session: Uuid,
    id: Uuid,
    revision: Option<String>,
    cached: Option<Line>,
) -> Option<Line> {
    let line = cached
        .or_else(|| {
            let revisions = [(session, revision?)].into();
            library.read_page(&[id], &revisions).ok()?.pop()
        })
        .or_else(|| {
            let data = library.load_session_view(session).ok()?;
            data.lines
                .into_iter()
                .find(|line| line.id == id && !data.binned.contains(&id))
        })?;
    if line.session != session || line.id != id {
        return None;
    }
    match library.timed_line(&line) {
        Ok(std::borrow::Cow::Owned(timed)) => Some(timed),
        _ => Some(line),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uncached_word_cue_loads_only_the_requested_session_and_row() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let session = Uuid::new_v4();
        let id = Uuid::new_v4();
        library.package(session)?;
        archive::append_line(
            &library.folder,
            session,
            &json!({
                "id": id, "session": session, "sessionStart": 1., "time": 2.,
                "speaker": "Taylor", "source": "Discord", "text": "Harbour",
                "words": [{"text": "Harbour", "confidence": 0.9, "start_ms": 50, "end_ms": 920}]
            }),
        )?;
        let revision = library
            .load_session_view(session)?
            .revisions
            .remove(&session);
        assert!(revision.is_some());
        let cue = load_cue(&library, session, id, revision, None).expect("indexed cue");
        assert_eq!(cue.words[0].start_ms, 50);
        let replayed = load_cue(&library, session, id, None, None).expect("session fallback");
        assert_eq!(replayed.words, cue.words);
        assert!(load_cue(&library, Uuid::new_v4(), id, None, None).is_none());
        assert!(load_cue(&library, session, Uuid::new_v4(), None, Some(cue)).is_none());
        Ok(())
    }

    #[test]
    fn merge_uses_both_lanes_and_only_strictly_overlapping_clips() {
        let clip = |id, start, end, lane| Segment {
            id: Uuid::from_u128(id),
            start,
            end,
            lane,
        };
        let mut wave = Waveform::default();
        wave.set_segments(vec![
            clip(1, 0., 6., 0),
            clip(2, 1., 2., 1),
            clip(3, 2., 2.8, 1),
            clip(4, 2.8, 4., 1),
            clip(5, 4., 5., 1),
        ]);
        wave.range = Some((2., 4.));
        assert_eq!(wave.selected_clips(), [1, 3, 4].map(Uuid::from_u128).into());
        wave.range = Some((2.79, 2.81));
        assert_eq!(wave.selected_clips(), [1, 3, 4].map(Uuid::from_u128).into());
        wave.range = Some((5., 5.));
        assert!(wave.selected_clips().is_empty());
        wave.reset_seek();
        assert!(wave.selected_range().is_none());
    }

    #[test]
    fn pause_during_scrubbing_cancels_the_automatic_restart() {
        let mut wave = Waveform::default();
        wave.resume_scroll = true;
        assert!(wave.will_resume());
        assert!(wave.toggle_pending_resume());
        assert!(!wave.will_resume());
        // A second press must now reach the actual player.
        assert!(!wave.toggle_pending_resume());
        wave.drag = Some(Drag {
            origin: px(0.),
            bounds: Bounds::default(),
            view: View::around(0., 30., 60.),
            gesture: Gesture::Scrub,
            resume: true,
        });
        assert!(wave.toggle_pending_resume());
        assert!(!wave.will_resume());
        assert!(wave.toggle_pending_resume());
        assert!(wave.will_resume());
        wave.reset_seek();
        assert!(!wave.will_resume());
    }

    #[test]
    fn wheel_zooms_and_shift_pans_on_both_platform_axis_conventions() {
        use gpui::ScrollDelta::{Lines, Pixels};
        let up = Lines(point(0., 4.));
        assert_eq!(Wheel::from_delta(up, false), Some(Wheel::Zoom(0.5)));
        assert_eq!(Wheel::from_delta(up, true), Some(Wheel::Pan(px(112.))));
        let down = Pixels(point(px(1.), px(-112.)));
        assert_eq!(Wheel::from_delta(down, false), Some(Wheel::Zoom(2.)));
        for shift in [false, true] {
            assert_eq!(
                Wheel::from_delta(Lines(point(-1., 0.)), shift),
                Some(Wheel::Pan(px(-28.)))
            );
            assert_eq!(Wheel::from_delta(Default::default(), shift), None);
        }
    }

    #[test]
    fn zoom_keeps_cursor_time_and_loop_and_respects_recording_limits() {
        let mut wave = Waveform::default();
        wave.range = Some((58., 62.));
        wave.looping = true;
        let rect = Bounds::new(point(px(20.), px(0.)), size(px(200.), px(10.)));
        let x = px(70.);
        let pointer = Some(View::pointer_fraction(x, rect));
        let before = wave.view(60., 120.).time(x, rect);
        wave.zoom(60., 120., 0.5, pointer);
        assert_eq!(wave.span, 15.);
        assert_eq!(wave.view(60., 120.).time(x, rect), before);
        assert_eq!(wave.loop_bounds(), Some((58., 62.)));
        wave.zoom(60., 120., 100., pointer);
        assert_eq!(wave.span, 120.);
        wave.zoom(60., 120., 0.001, pointer);
        assert_eq!(wave.span, 1.);
        assert!((0.0..=1.).contains(&wave.view(60., 120.).fraction(60.)));
        wave.zoom(0., 0.5, 0.5, pointer);
        assert_eq!(wave.span, 0.5);
    }

    #[test]
    fn zoomed_position_maps_recording_edges_and_overlaps() {
        let rect = Bounds::new(point(px(20.), px(0.)), size(px(200.), px(10.)));
        let view = View::around(119., 20., 120.);
        assert_eq!(view.time(px(0.), rect), 100.);
        assert_eq!(view.time(px(120.), rect), 110.);
        assert_eq!(view.time(px(250.), rect), 120.);
        let mic = Segment {
            id: Uuid::new_v4(),
            start: 1.,
            end: 3.,
            lane: 0,
        };
        let discord = Segment {
            id: Uuid::new_v4(),
            start: 2.,
            end: 4.,
            lane: 1,
        };
        let mut wave = Waveform::default();
        wave.set_segments(vec![mic, discord]);
        assert_eq!(wave.active(2.5, Some(0)), Some(mic));
        assert_eq!(wave.active(2.5, None), Some(discord));
        assert_eq!(wave.active(4., None), None);
    }
}
