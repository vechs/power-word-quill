//! Keep transcript text selectable with the same read-only GPUI editor.
//! Paint passages at the editor's actual bounds, including soft wraps.
use super::*;
use std::ops::Range;

// Indices are persisted in highlights.json and portable archives. None follows the theme.
const INKS: [u32; 10] = [
    0xffcf45, 0xff903d, 0xfa5667, 0xf767b5, 0xaf83ff, 0x758dff, 0x41aeff, 0x21c6ce, 0x38c58a,
    0x97cb48,
];

const SWATCHES: [[u32; 10]; 4] = [
    INKS,
    [
        0xffe256, 0xffac50, 0xc96b1f, 0xf1afd5, 0xb271b0, 0x5266b0, 0x459fe6, 0x98ddff, 0x289485,
        0xb6b367,
    ],
    [
        0xffcf73, 0xff9768, 0xd44155, 0xfbb5c5, 0xbc6489, 0x51629d, 0x2886a3, 0x63cbda, 0x238565,
        0x89efba,
    ],
    [
        0xffeb70, 0xffbc6c, 0xcf713e, 0xf3c5dc, 0xbb89e6, 0x6761b6, 0x4a95e7, 0x96e1ef, 0x38b5a4,
        0xa8ad55,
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

pub(super) fn ink(index: Option<u8>) -> gpui::Rgba {
    index
        .and_then(|i| SWATCHES[vision_profile()].get(usize::from(i)))
        .map_or_else(|| color(QUILL), |&c| rgb(c))
}

pub(super) fn readable_ink(ink: gpui::Rgba) -> gpui::Rgba {
    let base = u32::from(ink) >> 8;
    let surface = palette::mix(u32::from(color(SIDEBAR)) >> 8, base, 14);
    let text = u32::from(color(TEXT)) >> 8;
    (0..=20)
        .map(|step| palette::mix(base, text, step * 5))
        .find(|&shade| palette::contrast(shade, surface) >= 4.5)
        .map_or_else(|| color(TEXT), rgb)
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

impl Desktop {
    pub(super) fn highlight_selected(
        &mut self,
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
        self.save_highlight(id, range, window, cx);
        true
    }

    pub(super) fn save_highlight(
        &mut self,
        id: Uuid,
        range: Range<usize>,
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
        let result = library.add_highlight(line, range);
        if let Some(editor) = field.read(cx).passage().cloned() {
            editor.update(cx, |e, cx| e.unselect(window, cx));
        }
        self.highlight_menu = None;
        window.focus(&self.focus, cx);
        self.result(result, cx);
        self.reload(cx);
    }

    pub(super) fn passage_colours(
        &self,
        line: &Line,
        field: &Field,
    ) -> Option<impl IntoElement + use<>> {
        let notes = &self.transcript.as_ref()?.highlights;
        let spans: Vec<_> = self
            .timeline
            .notes
            .get(&line.id)?
            .iter()
            .filter_map(|&i| notes.get(i))
            .filter(|(s, h)| *s == line.session && h.line == line.id)
            .filter_map(|(_, h)| Some((h.bytes(line)?, ink(h.colour))))
            .collect();
        if spans.is_empty() {
            return None;
        }
        let spans = visible_spans(spans);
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
                        // Split at the editor's actual visual line breaks, without
                        // extending a highlight into the blank part of a short line.
                        let mut start = range.start;
                        while start < range.end {
                            let Some(bounds) = editor.range_to_bounds(&(start..range.end)) else {
                                break;
                            };
                            let Some(caret) = editor.range_to_bounds(&(start..start)) else {
                                break;
                            };
                            let (end, rect) = if bounds.size.height <= caret.size.height + px(0.5) {
                                (range.end, bounds)
                            } else {
                                let mut end = range.end;
                                let mut rect = caret;
                                for (index, ch) in state.as_str()[start..range.end].char_indices() {
                                    let at = start + index + ch.len_utf8();
                                    let Some(next) = editor.range_to_bounds(&(start..at)) else {
                                        break;
                                    };
                                    if next.size.height > caret.size.height + px(0.5) {
                                        end = at;
                                        if ch != '\n' {
                                            rect.size.width =
                                                editor.input_bounds().right() - rect.left();
                                        }
                                        break;
                                    }
                                    rect = next;
                                }
                                (end, rect)
                            };
                            if rect.size.width > px(0.) {
                                window.paint_quad(gpui::fill(rect, colour.alpha(0.26)));
                            }
                            start = end;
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
    pub(super) sort: Sort,
    descending: bool,
    pub(super) collapsed: BTreeSet<(Uuid, Uuid)>,
}

struct Entry<'a> {
    line: &'a Line,
    mark: &'a store::Highlight,
    quote: String,
    session: &'a store::Session,
    speaker: String,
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
                .then_with(|| a.line.time.total_cmp(&b.line.time))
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
    fn open_note(&mut self, session: Uuid, id: Uuid, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(campaign), Some(data)) = (self.active, self.transcript.as_ref()) else {
            return;
        };
        let Some((_, mark)) = data
            .highlights
            .iter()
            .find(|(s, h)| *s == session && h.id == id)
        else {
            return;
        };
        let Some(quote) = self
            .line(mark.line)
            .filter(|l| l.session == session && !data.binned.contains(&l.id))
            .and_then(|l| mark.excerpt(l))
        else {
            return;
        };
        let text = field(mark.note.as_deref().unwrap_or_default(), cx);
        window.focus(&text.focus_handle(cx), cx);
        self.error = None;
        self.menu = None;
        self.dialog = Some(Dialog::HighlightNote {
            campaign,
            session,
            id,
            text,
            quote,
        });
        cx.notify();
    }

    pub(super) fn save_note(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::HighlightNote {
            campaign,
            session,
            id,
            text,
            ..
        }) = &self.dialog
        else {
            return;
        };
        if self.active != Some(*campaign) {
            return;
        }
        let (session, id) = (*session, *id);
        let Some(library) = self.library() else {
            return;
        };
        let result = library.note_highlight(session, id, text.read(cx).as_str());
        if self.result(result, cx).is_some() {
            self.highlight_view.collapsed.remove(&(session, id));
            self.dialog = None;
            self.reload(cx);
        }
    }

    pub(super) fn highlights_page(&self, cx: &Context<Self>) -> Div {
        let mut entries = vec![];
        if let Some(data) = &self.transcript {
            let sessions: BTreeMap<_, _> = data.sessions.iter().map(|s| (s.id, s)).collect();
            entries.extend(data.highlights.iter().filter_map(|(session, mark)| {
                let line = data.lines.get(*self.timeline.by_id.get(&mark.line)?)?;
                if line.session != *session || data.binned.contains(&line.id) {
                    return None;
                }
                Some(Entry {
                    line,
                    mark,
                    quote: mark.excerpt(line)?,
                    session: sessions.get(session)?,
                    speaker: line.speaker.to_lowercase(),
                })
            }));
        }
        self.highlight_view.order(&mut entries);
        let notes: Vec<_> = entries
            .iter()
            .filter(|e| e.mark.note.is_some())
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
        div().flex().flex_col().gap_2().child(header).children(
            entries
                .into_iter()
                .map(|entry| self.highlight_card(entry, cx)),
        )
    }

    fn highlight_card(&self, entry: Entry<'_>, cx: &Context<Self>) -> Stateful<Div> {
        let Entry {
            line,
            mark,
            quote,
            session: source,
            ..
        } = entry;
        let (session, id) = (line.session, mark.id);
        let key = (session, id);
        let opened = !self.highlight_view.collapsed.contains(&key);
        let ink = ink(mark.colour);
        let help = tr("Double-click to edit the highlight note");
        let mut caption = format!("{} · {}", line.speaker, store::clock(line.time));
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
            .bg(ink.alpha(0.14))
            .px_3()
            .py_2()
            .focusable()
            .tab_stop(true)
            .role(Role::Button)
            .aria_label(help)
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
                    .when(mark.note.is_some(), |row| {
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
                    .child(label(caption).flex_1().min_w_0().truncate())
                    .child(
                        self.picker(
                            Menu::NoteColour(session, id),
                            control(SharedString::from(format!("note-{id}")))
                                .p_1()
                                .bg(gpui::transparent_black())
                                .aria_label(tr("Highlight colour"))
                                .tooltip(|_, cx| {
                                    cx.new(|_| ReferenceTooltip(tr("Highlight colour").into()))
                                        .into()
                                })
                                .child(glyph("note.svg", 16., QUILL).text_color(ink)),
                            cx,
                        ),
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
                                v.reload(cx);
                            }
                        })),
                    ),
            )
            .child(
                div()
                    .id(SharedString::from(format!("quote-{id}")))
                    .text_color(readable_ink(ink))
                    .whitespace_normal()
                    .child(quote)
                    .tooltip(move |_, cx| cx.new(|_| ReferenceTooltip(help.into())).into()),
            )
            .when_some(mark.note.as_ref().filter(|_| opened), |card, note| {
                card.child(div().flex_none().h(px(1.)).bg(ink.alpha(0.45)).my_1())
                    .child(
                        div()
                            .whitespace_normal()
                            .text_color(color(TEXT))
                            .child(note.clone()),
                    )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grouping_orders_sessions_before_timestamps_and_reverses_consistently() {
        let sessions = [1_u128, 2].map(|n| store::Session {
            id: Uuid::from_u128(n),
            start: n as f64,
            latest: 5.,
            merged_name: None,
            custom_name: None,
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
            location: 0,
            length: 1,
        });
        let mut entries: Vec<_> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| Entry {
                line,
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
                assert_eq!(
                    entries.iter().map(|e| e.line.time).collect::<Vec<_>>(),
                    wanted
                );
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
