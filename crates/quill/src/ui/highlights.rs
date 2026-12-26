//! Keep transcript text selectable with the same read-only GPUI editor.
//! Paint passages at the editor's actual bounds, including soft wraps.
use super::*;
mod categories;
use std::ops::Range;

// Indices are persisted in highlights.json and portable archives. None follows the theme.
const INKS: [u32; 10] = [
    0xffcf45, 0xff903d, 0xfa5667, 0xf767b5, 0xaf83ff, 0x758dff, 0x41aeff, 0x21c6ce, 0x38c58a,
    0x97cb48,
];

pub(super) const SWATCHES: [[u32; 10]; vision::PROFILES.len()] = [
    INKS,
    [
        0xfff454, 0xffab1f, 0xc8651b, 0xffc0b8, 0xb271b0, 0x5266b0, 0x1795fe, 0x77d5fc, 0x2c7f59,
        0x99b57f,
    ],
    [
        0xffcf73, 0xff9768, 0xd44155, 0xb3a2e1, 0xb4719c, 0x51629d, 0x1b93b3, 0x63cbda, 0x785a0d,
        0x97fcc5,
    ],
    [
        0xfbf45b, 0xfac587, 0xcf713e, 0xffc2e9, 0xc295f2, 0x6560ac, 0x1f76fe, 0xa4ffdd, 0x33b0a0,
        0xada91f,
    ],
    [
        0xfdfdfd, 0x999999, 0x353535, 0xd6d6d6, 0x717171, 0x141414, 0xbababa, 0x535353, 0xeaeaea,
        0x858585,
    ],
];

pub(super) fn colours() -> [&'static str; 11] {
    [
        tr("Theme quill"),
        tr("Yellow"),
        tr("Orange"),
        tr("Red"),
        tr("Pink"),
        tr("Purple"),
        tr("Indigo"),
        tr("Blue"),
        tr("Turquoise"),
        tr("Green"),
        tr("Lime"),
    ]
}

fn ink(index: Option<u8>) -> gpui::Rgba {
    index
        .and_then(|i| SWATCHES[vision_profile()].get(usize::from(i)))
        .map_or_else(
            || {
                if vision::PROFILES[vision_profile()] == "monochrome" {
                    color(TEXT)
                } else {
                    color(QUILL)
                }
            },
            |&c| rgb(c),
        )
}

pub(super) fn sample(index: usize, surface: gpui::Rgba) -> Div {
    vision::swatch(rgb(SWATCHES[vision_profile()][index]), surface)
        .rounded(px(4.))
        .when(vision_profile() != 0, |swatch| {
            swatch
                .text_size(ui_px(12.))
                .line_height(ui_px(14.))
                .font_weight(gpui::FontWeight::BOLD)
                .child((index + 1).to_string())
        })
}

// Resolve overlapping notes once, so the newest colour wins without layering opacity.
fn visible_spans(spans: Vec<(Range<usize>, gpui::Rgba)>) -> Vec<(Range<usize>, gpui::Rgba)> {
    if spans.len() < 2 {
        return spans;
    }
    let mut edges: Vec<_> = spans.iter().flat_map(|(r, _)| [r.start, r.end]).collect();
    edges.sort_unstable();
    edges.dedup();
    edges
        .windows(2)
        .filter_map(|w| {
            let (_, c) = spans.iter().rev().find(|(r, _)| r.contains(&w[0]))?;
            Some((w[0]..w[1], *c))
        })
        .collect()
}

// Paint only the actual text, even across soft wraps and hard line breaks.
pub(super) fn visual_bounds(
    text: &str,
    range: Range<usize>,
    bounds_for: impl Fn(&Range<usize>) -> Option<gpui::Bounds<gpui::Pixels>>,
    right: gpui::Pixels,
) -> Vec<gpui::Bounds<gpui::Pixels>> {
    let mut result = Vec::new();
    let mut start = range.start;
    while start < range.end {
        let Some(bounds) = bounds_for(&(start..range.end)) else {
            break;
        };
        let Some(caret) = bounds_for(&(start..start)) else {
            break;
        };
        let (end, rect) = if bounds.size.height <= caret.size.height + px(0.5) {
            (range.end, bounds)
        } else {
            let mut end = range.end;
            let mut rect = caret;
            for (index, ch) in text[start..range.end].char_indices() {
                let at = start + index + ch.len_utf8();
                let Some(next) = bounds_for(&(start..at)) else {
                    break;
                };
                if next.size.height > caret.size.height + px(0.5) {
                    end = at;
                    if ch != '\n' {
                        rect.size.width = right - rect.left();
                    }
                    break;
                }
                rect = next;
            }
            (end, rect)
        };
        if rect.size.width > px(0.) {
            result.push(rect);
        }
        start = end;
    }
    result
}

impl Desktop {
    pub(super) fn highlight_selected(
        &mut self,
        local_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.page != Page::Transcript
            || self.dialog.is_some()
            || self.review_queue.is_some()
            || self.selection.active()
            || self.menu.is_some()
        {
            return false;
        }
        let Some((&id, (field, _))) = self
            .passages
            .iter()
            .find(|(_, (f, _))| f.focus_handle(cx).is_focused(window))
        else {
            return false;
        };
        let Some(range) = field
            .update(cx, |s, cx| s.selected_range(window, cx))
            .filter(|r| !r.is_empty())
        else {
            return false;
        };
        self.save_highlight(id, range, local_only, window, cx);
        true
    }

    pub(super) fn save_highlight(
        &mut self,
        id: Uuid,
        range: Range<usize>,
        local_only: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(line), Some(library), Some((field, _))) =
            (self.line(id), self.library(), self.passages.get(&id))
        else {
            return;
        };
        if field.read(cx).as_str() != line.text {
            return;
        }
        let session = line.session;
        let result = if local_only {
            library.add_local_highlight(&line, range)
        } else {
            library.add_highlight(&line, range)
        };
        if let Some(editor) = field.read(cx).passage().cloned() {
            editor.update(cx, |e, cx| e.unselect(window, cx));
        }
        self.highlight_menu = None;
        window.focus(&self.focus, cx);
        self.result(result, cx);
        self.refresh_sessions([session], cx);
    }

    pub(super) fn passage_marks(&self, line: &Line) -> Vec<(Range<usize>, &store::Highlight)> {
        let Some(data) = self.transcript.as_ref() else {
            return Vec::new();
        };
        self.timeline
            .notes
            .get(&line.id)
            .into_iter()
            .flatten()
            .filter_map(|&i| data.highlights.get(i))
            .filter(|(session, h)| *session == line.session && h.line == line.id)
            .filter_map(|(_, h)| Some((h.bytes(line)?, h)))
            .collect()
    }

    // Connect the underlined passages to the same numbers in the picker and
    // sidebar. Keep a bounded footprint even on heavily annotated lines.
    pub(super) fn highlight_key(
        line: &Line,
        surface: gpui::Rgba,
        mut marks: Vec<(Range<usize>, &store::Highlight)>,
    ) -> Option<Div> {
        if vision_profile() == 0 || marks.is_empty() {
            return None;
        }
        marks.sort_by_key(|(range, _)| range.start);
        let titles = colours();
        let mut keys = div().flex().items_center().gap_1();
        for (range, mark) in marks.iter().take(3) {
            let index = mark.colour.map(usize::from).filter(|&i| i < INKS.len());
            let swatch = match index {
                Some(i) => sample(i, surface).size(px(18.)),
                None => div().child(glyph("note.svg", 14., TEXT)),
            };
            let title = format!(
                "{} · {}",
                titles[index.map_or(0, |i| i + 1)],
                &line.text[range.clone()]
            );
            keys = keys.child(
                swatch
                    .id(SharedString::from(format!("highlight-key-{}", mark.id)))
                    .aria_label(title.clone())
                    .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(title.clone())).into()),
            );
        }
        if marks.len() > 3 {
            keys = keys.child(label(format!("+{}", marks.len() - 3)));
        }
        Some(keys)
    }

    pub(super) fn passage_colours(
        marks: &[(Range<usize>, &store::Highlight)],
        field: &Field,
        surface: gpui::Rgba,
    ) -> Option<impl IntoElement + use<>> {
        if marks.is_empty() {
            return None;
        }
        let spans = visible_spans(
            marks
                .iter()
                .map(|(range, h)| (range.clone(), ink(h.colour)))
                .collect(),
        );
        let surface = vision::raw(surface);
        let text = vision::raw(color(TEXT));
        let field = field.clone();
        Some(
            gpui::canvas(
                |_, _, _| (),
                move |_, _, window, cx| {
                    let state = field.read(cx);
                    let Some(editor) = state.passage() else {
                        return;
                    };
                    let editor = editor.read(cx);
                    for (range, colour) in spans {
                        let base = vision::raw(colour);
                        let alpha = vision::tint(base, surface, text, true);
                        let underline =
                            rgb(vision::readable(base, palette::mix(surface, base, alpha)));
                        for rect in visual_bounds(
                            state.as_str(),
                            range,
                            |r| editor.range_to_bounds(r),
                            editor.input_bounds().right(),
                        ) {
                            window.paint_quad(gpui::fill(rect, colour.alpha(alpha as f32 / 100.)));
                            let mut rule = rect;
                            rule.origin.y = rect.bottom() - px(1.5);
                            rule.size.height = px(1.5);
                            window.paint_quad(gpui::fill(rule, underline));
                        }
                    }
                },
            )
            .absolute()
            .inset_0(),
        )
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Sort {
    #[default]
    Session,
    Speaker,
    Colour,
}

impl Sort {
    pub(super) const ALL: [Self; 3] = [Self::Session, Self::Speaker, Self::Colour];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Session => tr("Session"),
            Self::Speaker => tr("Speaker"),
            Self::Colour => tr("Colour"),
        }
    }
}

#[derive(Default)]
pub(super) struct View {
    pub(super) categories: categories::Categories,
    edit: Option<categories::Editor>,
    pub(super) sort: Sort,
    descending: bool,
    pub(super) collapsed: BTreeSet<(Uuid, Uuid)>,
}

struct Entry<'a> {
    time: f64,
    name: &'a str,
    mark: &'a store::Highlight,
    quote: String,
    session: &'a store::Session,
    speaker: String,
}

// The mark is stored in UTF-16. Resolve it against the current text before
// using the first overlapping word's clip-relative time. Untimed clips and
// quotes that can't be relocated safely still have an entry waypoint.
fn highlight_location(
    library: &Library,
    line: &Line,
    mark: &store::Highlight,
) -> StorageResult<(PathBuf, f64)> {
    let Some((path, offset)) = library.audio_location(line, false)? else {
        return Err(io::Error::other(tr("No audio recording is available for this entry.")).into());
    };
    let line = &*library.timed_line(line)?;
    let word = mark.bytes(line).and_then(|range| {
        let mut tail = line.text.as_str();
        for word in &line.words {
            tail = tail.trim_start().strip_prefix(&word.text)?;
            if line.text.len() - tail.len() > range.start {
                return Some(word);
            }
        }
        None
    });
    Ok((
        path,
        offset + word.map_or(0., |w| w.start_ms as f64 / 1000.),
    ))
}

impl View {
    fn order(&self, entries: &mut [Entry<'_>]) {
        entries.sort_by(|a, b| {
            let group = match self.sort {
                Sort::Session => std::cmp::Ordering::Equal,
                Sort::Speaker => a.speaker.cmp(&b.speaker),
                Sort::Colour => a.mark.colour.cmp(&b.mark.colour),
            };
            let order = group
                .then_with(|| a.session.start.total_cmp(&b.session.start))
                .then_with(|| a.session.id.cmp(&b.session.id))
                .then_with(|| a.time.total_cmp(&b.time))
                .then_with(|| a.mark.location.cmp(&b.mark.location))
                .then_with(|| a.mark.id.cmp(&b.mark.id));
            if self.descending {
                order.reverse()
            } else {
                order
            }
        });
    }
}

impl Desktop {
    fn highlight_source(
        &self,
        session: Uuid,
        id: Uuid,
    ) -> Option<(std::borrow::Cow<'_, Line>, &store::Highlight)> {
        let data = self.transcript.as_ref()?;
        let (_, mark) = data
            .highlights
            .iter()
            .find(|(s, h)| *s == session && h.id == id)?;
        let line = self.line(mark.line)?;
        (line.session == session && !data.binned.contains(&line.id)).then_some((line, mark))
    }

    fn jump_to_highlight(&mut self, session: Uuid, id: Uuid, cx: &mut Context<Self>) {
        let (Some(library), Some((line, mark))) =
            (self.library(), self.highlight_source(session, id))
        else {
            return;
        };
        if self
            .live
            .as_ref()
            .is_some_and(|live| live.id == session || Some(live.id) == line.audio_session_id)
        {
            self.error = Some(tr("This recording is still being saved.").into());
            cx.notify();
            return;
        }
        let target = line.id;
        let location = highlight_location(&library, &line, mark);
        let Some((path, offset)) = self.result(location, cx) else {
            cx.notify();
            return;
        };
        let playing = self.player.is_some();
        self.pause_playback();
        // Switch sessions before seeking. Selecting the new recording resets
        // playback and would otherwise discard the highlight's word offset.
        self.jump_to_entry(target, cx);
        self.set_recording(session, path, cx);
        self.seek_recording(offset);
        if let Some(playback) = &mut self.playback {
            playback.wave.selected = Some(target);
        }
        if playing {
            self.toggle_playback(cx);
        }
    }

    fn open_note(&mut self, session: Uuid, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(campaign), Some((line, mark))) =
            (self.active, self.highlight_source(session, id))
        else {
            return;
        };
        let Some(quote) = mark.excerpt(&line) else {
            return;
        };
        let local_only = mark.local_only;
        let original = Box::new(mark.clone());
        let text = field(mark.note.as_deref().unwrap_or_default(), cx);
        let shared = mark.shared_note.as_deref().map(|s| field(s, cx));
        window.focus(&text.focus_handle(cx), cx);
        self.error = None;
        self.menu = None;
        self.dialog = Some(Dialog::HighlightNote {
            campaign,
            session,
            original,
            text,
            shared,
            local_only,
            quote,
        });
        cx.notify();
    }

    pub(super) fn save_note(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::HighlightNote {
            campaign,
            session,
            original,
            text,
            shared,
            local_only,
            ..
        }) = &self.dialog
        else {
            return;
        };
        if self.active != Some(*campaign) {
            return;
        }
        let (session, id) = (*session, original.id);
        let Some(library) = self.library() else {
            return;
        };
        let result = library.note_highlight(
            session,
            original,
            text.read(cx).as_str(),
            shared.as_ref().map_or("", |s| s.read(cx).as_str()),
            *local_only,
        );
        if self.result(result, cx).is_some() {
            self.highlight_view.collapsed.remove(&(session, id));
            self.dialog = None;
            self.refresh_sessions([session], cx);
        }
    }

    pub(super) fn highlights_page(&self, cx: &Context<Self>) -> Div {
        let mut entries = vec![];
        if let Some(data) = &self.transcript {
            let sessions: BTreeMap<_, _> = data.sessions.iter().map(|s| (s.id, s)).collect();
            entries.extend(data.highlights.iter().filter_map(|(session, mark)| {
                let i = *self.timeline.by_id.get(&mark.line)?;
                if data.binned.contains(&mark.line) {
                    return None;
                }
                let (name, time, quote) = if let Some(line) = data.cached(i) {
                    if line.session != *session {
                        return None;
                    }
                    (line.speaker.as_str(), line.time, mark.excerpt(line)?)
                } else {
                    let pages = data.pages.as_ref()?;
                    let h = pages.directory.get(i)?;
                    if h.session != *session {
                        return None;
                    }
                    (
                        pages.speakers.get(&mark.line)?.as_str(),
                        h.time,
                        mark.quote.clone()?,
                    )
                };
                Some(Entry {
                    time,
                    name,
                    mark,
                    quote,
                    session: sessions.get(session)?,
                    speaker: name.to_lowercase(),
                })
            }));
        }
        self.highlight_view.order(&mut entries);
        let notes: Vec<_> = entries
            .iter()
            .filter(|e| e.mark.note.is_some() || e.mark.shared_note.is_some())
            .map(|e| (e.session.id, e.mark.id))
            .collect();
        let collapsed = !notes.is_empty()
            && notes
                .iter()
                .all(|key| self.highlight_view.collapsed.contains(key));
        let (icon, order) = if self.highlight_view.descending {
            ("arrow-down-wide-short.svg", tr("Descending"))
        } else {
            ("arrow-down-short-wide.svg", tr("Ascending"))
        };
        let mode = self.highlight_view.sort.label();
        let sort_label = crate::i18n::tr_format!("Sort By · {mode}", [mode]);
        let header = div()
            .flex()
            .items_center()
            .gap_1()
            .flex_none()
            .child(self.section_title(tr("Highlights")).flex_1().min_w_0())
            .child(
                collapse_button("collapse-notes", collapsed)
                    .aria_disabled(notes.is_empty())
                    .tab_stop(!notes.is_empty())
                    .when(notes.is_empty(), |b| b.opacity(0.45).cursor_default())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if collapsed {
                            v.highlight_view.collapsed.clear();
                        } else {
                            v.highlight_view.collapsed.extend(notes.iter().copied());
                        }
                        cx.notify();
                    })),
            )
            .child(self.category_button(cx))
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .items_center()
                    .min_w_0()
                    .child(
                        self.picker(
                            Menu::HighlightSort,
                            picker_button("sort-highlights", sort_label.clone())
                                .aria_label(sort_label)
                                .rounded_r_none()
                                .h(px(24.))
                                .max_w(px(160.)),
                            cx,
                        ),
                    )
                    .child(
                        control("highlight-direction")
                            .rounded_l_none()
                            .flex_none()
                            .p_0()
                            .h(px(24.))
                            .w(px(27.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .aria_label(order)
                            .child(glyph(icon, 17., ACCENT))
                            .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(order.into())).into())
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.highlight_view.descending = !v.highlight_view.descending;
                                cx.notify();
                            })),
                    ),
            );
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(header)
            .children(self.category_editor(cx))
            .children(
                entries
                    .into_iter()
                    .map(|entry| self.highlight_card(entry, cx)),
            )
    }

    fn highlight_card(&self, entry: Entry<'_>, cx: &Context<Self>) -> Stateful<Div> {
        let Entry {
            name,
            time,
            mark,
            quote,
            session: source,
            ..
        } = entry;
        let (session, id) = (source.id, mark.id);
        let key = (session, id);
        let opened = !self.highlight_view.collapsed.contains(&key);
        let ink = ink(mark.colour);
        let base = vision::raw(ink);
        let sidebar = vision::raw(color(SIDEBAR));
        let alpha = vision::tint(base, sidebar, vision::raw(color(TEXT)), false);
        let surface = palette::mix(sidebar, base, alpha);
        let readable = rgb(vision::readable(base, surface));
        let number = mark
            .colour
            .map(usize::from)
            .filter(|&i| i < INKS.len())
            .map(|i| i + 1);
        let title = format!(
            "{} · {}",
            tr("Highlight colour"),
            self.highlight_view
                .categories
                .label(number.unwrap_or(0), colours()[number.unwrap_or(0)])
        );
        let help = tr("Double-click to edit the highlight note");
        let mut caption = format!("{} · {}", name, store::clock(time));
        if mark.local_only {
            caption.push_str(" · ");
            caption.push_str(tr("Local only"));
        }
        if let Some(category) = number
            .map(|n| &self.highlight_view.categories.names[n - 1])
            .filter(|s| !s.is_empty())
        {
            caption.push_str(" · ");
            caption.push_str(category);
        }
        if self
            .transcript
            .as_ref()
            .is_some_and(|t| t.sessions.len() > 1)
        {
            caption.push_str(" · ");
            caption.push_str(&source.label());
        }
        card()
            .id(SharedString::from(format!("highlight-{session}-{id}")))
            .flex_none()
            .flex()
            .flex_col()
            .gap_1()
            .bg(rgb(surface))
            .px_3()
            .py_2()
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(format!("{caption} · {help}"))
            .focus_visible(|s| s.border_color(color(ACCENT)))
            .on_click(cx.listener(move |v, event: &ClickEvent, window, cx| {
                if event.click_count() == 2 || event.is_keyboard() {
                    v.open_note(session, id, window, cx);
                }
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(mark.note.is_some() || mark.shared_note.is_some(), |row| {
                        row.child(
                            tool_button(
                                SharedString::from(format!("fold-note-{id}")),
                                if opened {
                                    "chevron-down.svg"
                                } else {
                                    "chevron-right.svg"
                                },
                                if opened {
                                    tr("Collapse note")
                                } else {
                                    tr("Expand note")
                                },
                            )
                            .aria_expanded(opened)
                            .on_click(cx.listener(
                                move |v, _, _, cx| {
                                    cx.stop_propagation();
                                    if !v.highlight_view.collapsed.remove(&key) {
                                        v.highlight_view.collapsed.insert(key);
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .child(
                        label(caption)
                            .text_color(rgb(vision::readable(vision::raw(color(MUTED)), surface)))
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .child(
                        self.picker(
                            Menu::NoteColour(session, id),
                            control(SharedString::from(format!("note-{id}")))
                                .p_1()
                                .bg(gpui::transparent_black())
                                .flex()
                                .items_center()
                                .gap_1()
                                .aria_label(title.clone())
                                .tooltip(move |_, cx| {
                                    cx.new(|_| ReferenceTooltip(title.clone())).into()
                                })
                                .when_some(number.filter(|_| vision_profile() != 0), |button, n| {
                                    button.child(sample(n - 1, rgb(surface)).size(px(20.)))
                                })
                                .child(glyph("note.svg", 16., QUILL).text_color(readable)),
                            cx,
                        ),
                    )
                    .child(
                        tool_button(
                            SharedString::from(format!("jump-highlight-{session}-{id}")),
                            "jump.svg",
                            tr("Jump to playback position"),
                        )
                        .on_click(cx.listener(move |v, _, window, cx| {
                            cx.stop_propagation();
                            window.focus(&v.focus, cx);
                            v.jump_to_highlight(session, id, cx);
                        })),
                    )
                    .child(
                        tool_button(
                            SharedString::from(id.to_string()),
                            "remove.svg",
                            tr("Remove highlight"),
                        )
                        .on_click(cx.listener(move |v, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(library) = v.library()
                                && v.result(library.remove_highlight(session, id), cx)
                                    .is_some()
                            {
                                v.highlight_view.collapsed.remove(&key);
                                v.refresh_sessions([session], cx);
                            }
                        })),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("quote-{id}")))
                    .text_color(readable)
                    .whitespace_normal()
                    .child(quote)
                    .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(help.into())).into()),
            )
            .when(opened, |mut card| {
                for (audience, body) in [
                    ("Private note", &mark.note),
                    (
                        if mark.local_only {
                            "Unpublished note"
                        } else {
                            "Shared note"
                        },
                        &mark.shared_note,
                    ),
                ] {
                    if let Some(note) = body {
                        card = card
                            .child(div().flex_none().h(px(1.)).bg(readable).my_1())
                            .child(label(tr(audience)))
                            .child(
                                div()
                                    .whitespace_normal()
                                    .text_color(color(TEXT))
                                    .child(note.clone()),
                            );
                    }
                }
                card
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn highlight_seeks_the_marked_word_on_the_original_recording() -> StorageResult<()> {
        let dir = tempfile::tempdir()?;
        let library = Library {
            folder: dir.path().join(".callnotes"),
        };
        let source = Uuid::new_v4();
        let package = library.package(source)?;
        let path = package.join("recording.wav");
        store::write(&package.join("recording-start.json"), &100.)?;
        std::fs::write(&path, b"sample")?;
        let mut line: Line = serde_json::from_value(json!({
            "id": Uuid::new_v4(), "session": Uuid::new_v4(), "sessionStart": 100.,
            "audioSessionID": source, "recordingOffset": 3.25, "time": 152.,
            "speaker": "Taylor", "source": "Discord", "text": "🌊 tide  tide",
            "words": [
                {"text":"🌊", "start_ms":0, "end_ms":100, "confidence":1.},
                {"text":"tide", "start_ms":100, "end_ms":350, "confidence":1.},
                {"text":"tide", "start_ms":500, "end_ms":850, "confidence":1.}
            ]
        }))?;
        let mut mark = store::Highlight {
            id: Uuid::new_v4(),
            line: line.id,
            location: 9,
            length: 4,
            quote: Some("tide".into()),
            note: None,
            shared_note: None,
            local_only: false,
            colour: None,
        };
        assert_eq!(highlight_location(&library, &line, &mark)?, (path, 3.75));
        mark.location = 0; // Ambiguous repeated quote after an edit.
        assert_eq!(highlight_location(&library, &line, &mark)?.1, 3.25);
        mark.location = 9;
        line.words.clear();
        assert_eq!(highlight_location(&library, &line, &mark)?.1, 3.25);
        line.recording_offset = None;
        assert_eq!(highlight_location(&library, &line, &mark)?.1, 52.);
        line.audio_session_id = None;
        assert!(highlight_location(&library, &line, &mark).is_err());
        Ok(())
    }

    #[test]
    fn grouping_orders_sessions_before_timestamps_and_reverses_consistently() {
        let sessions = [1_u128, 2].map(|n| store::Session {
            id: Uuid::from_u128(n),
            start: n as f64,
            latest: 5.,
            merged_name: None,
            custom_name: None,
            read_only: false,
        });
        let samples = [
            (1, "Pat", 2., Some(1)),
            (0, "pat", 4., Some(3)),
            (0, "Sam", 1., None),
            (0, "Pat", 3., Some(1)),
        ];
        let lines = samples.map(|(session,speaker,time,_)| {
            serde_json::from_value::<Line>(json!({
                "id": Uuid::new_v4(), "session": sessions[session].id, "sessionStart": sessions[session].start,
                "time": time, "speaker": speaker, "text": "Example", "source": "Discord"
            })).expect("sample line")
        });
        let marks = samples.map(|(_, _, _, colour)| store::Highlight {
            id: Uuid::new_v4(),
            line: Uuid::nil(),
            colour,
            quote: None,
            note: None,
            shared_note: None,
            local_only: false,
            location: 0,
            length: 1,
        });
        let mut entries: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| Entry {
                name: &line.speaker,
                time: line.time,
                mark: &marks[i],
                quote: String::new(),
                session: &sessions[samples[i].0],
                speaker: line.speaker.to_lowercase(),
            })
            .collect();
        for (sort, expected) in [
            (Sort::Session, [1., 3., 4., 2.]),
            (Sort::Speaker, [3., 4., 2., 1.]),
            (Sort::Colour, [1., 3., 2., 4.]),
        ] {
            for descending in [false, true] {
                let view = View {
                    sort,
                    descending,
                    ..Default::default()
                };
                view.order(&mut entries);
                let mut wanted = expected;
                if descending {
                    wanted.reverse();
                }
                assert_eq!(entries.iter().map(|e| e.time).collect::<Vec<_>>(), wanted);
            }
        }
    }

    #[test]
    fn overlapping_highlights_keep_one_layer_of_colour() {
        let (a, b) = (ink(Some(1)), ink(Some(2)));
        assert_eq!(
            visible_spans(vec![(0..10, a), (2..6, b)]),
            vec![(0..2, a), (2..6, b), (6..10, a)]
        );
        assert_eq!(ink(None), color(QUILL));
        assert_eq!(ink(Some(255)), ink(None));
        assert_eq!(colours().len(), INKS.len() + 1);
    }
}
