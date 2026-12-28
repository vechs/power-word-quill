//! Single-window GPUI application. Browser-native file, media and editing
//! controls call the exported functions without sending session data off device.
use super::feed::{Entry, Feed, TAGS};
use super::query::Query;
use gpui::{prelude::*, *};
use quill_design::{Glyph, original_gold};
use std::{borrow::Cow, cell::OnceCell};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    fn pwq_ready(ok: bool);
    fn pwq_play(ms: f64, external: bool, position: usize);
    fn pwq_editor(index: usize, speaker: &str, actor: &str, text: &str, tag: &str, hint: &str);
    fn pwq_translate(key: &str) -> String;
}

/// Resolve the DOM shell and GPUI canvas from the same design tokens.
#[wasm_bindgen]
pub fn reader_colours() -> String {
    original_gold(false).css_variables()
}

const NAMES: [&str; 6] = [
    "In Character",
    "Out of Character",
    "Narration",
    "Rules",
    "Table Talk",
    "Unclassified",
];

struct WordHint(String);
impl Render for WordHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .p_2()
            .rounded_md()
            .bg(rgb(original_gold(false).paper))
            .text_color(rgb(original_gold(false).text))
            .child(self.0.clone())
    }
}

struct Reader {
    feed: Feed,
    matches: Vec<usize>,
    list: ListState,
    confidence: bool,
    query: Query,
    tag: String,
}

thread_local! {
    static READER: OnceCell<(AsyncApp, Entity<Reader>)> = const { OnceCell::new() };
}

#[wasm_bindgen(start)]
fn start() {
    gpui_platform::web_init();
    gpui_platform::single_threaded_web()
        .with_assets(quill_ui::Assets)
        .run(|cx| {
            // Cosmic Text in the browser has no access to installed fonts.
            if cx
                .text_system()
                .add_fonts(vec![
                    Cow::Borrowed(include_bytes!(
                        "../../../vendor/gpui/assets/fonts/ibm-plex-sans/IBMPlexSans-Regular.ttf"
                    )),
                    Cow::Borrowed(include_bytes!(
                        "../../../vendor/gpui/assets/fonts/ibm-plex-sans/IBMPlexSans-SemiBold.ttf"
                    )),
                ])
                .is_err()
            {
                pwq_ready(false);
                return;
            }
            let opening = cx.open_window(WindowOptions::default(), |_, cx| {
                let reader = cx.new(|_| Reader {
                    feed: Feed::default(),
                    matches: Vec::new(),
                    list: ListState::new(0, ListAlignment::Top, px(300.)),
                    confidence: false,
                    query: Query::default(),
                    tag: String::new(),
                });
                READER.with(|slot| {
                    slot.get_or_init(|| (cx.to_async(), reader.clone()));
                });
                reader
            });
            cx.spawn(async move |_| pwq_ready(opening.await.is_ok()))
                .detach();
        });
}

fn update<R>(f: impl FnOnce(&mut Reader, &mut Context<Reader>) -> R) -> Result<R, JsError> {
    READER.with(|slot| {
        let (app, reader) = slot.get().ok_or_else(|| JsError::new("Not ready"))?;
        Ok(app.update(|cx| reader.update(cx, f)))
    })
}

/// Replay a complete local file, returning its visible row count.
///
/// # Errors
/// Rejects invalid or oversized files and calls before the reader is ready.
#[wasm_bindgen]
pub fn open_session(text: String) -> Result<usize, JsError> {
    open(Feed::parse(text))
}

/// Open the first batch of complete hosted rows, returning the number loaded.
///
/// # Errors
/// Rejects invalid or oversized batches and calls before the reader is ready.
#[wasm_bindgen]
pub fn begin_session(text: &str, title: &str, references: bool) -> Result<usize, JsError> {
    open(Feed::begin_snapshot(text).map(|mut feed| {
        title.clone_into(&mut feed.search.title);
        feed.search.references = references;
        feed
    }))
}

fn open(feed: Option<Feed>) -> Result<usize, JsError> {
    let feed = feed.ok_or_else(|| JsError::new("Invalid session"))?;
    update(|reader, cx| {
        reader.feed = feed;
        reader.matches.clear();
        reader.filter(Query::default(), "", cx)
    })
}

/// Append complete hosted rows and return the cumulative filtered count.
///
/// # Errors
/// Rejects invalid, out-of-sequence or oversized data, and calls without an
/// open, unedited snapshot that can receive more rows.
#[wasm_bindgen]
pub fn append_session(text: &str) -> Result<usize, JsError> {
    update(|reader, cx| {
        let from = reader.feed.rows.len();
        reader.feed.append_snapshot(text)?;
        let previous = reader.matches.len();
        reader
            .matches
            .extend(reader.feed.matching(from, &reader.query, &reader.tag));
        let count = reader.matches.len();
        if count > previous {
            reader.list.splice(previous..previous, count - previous);
            cx.notify();
        }
        Some(count)
    })?
    .ok_or_else(|| JsError::new("Invalid session"))
}

/// Count loaded rows independently of the current filter.
///
/// # Errors
/// Fails before the reader is ready.
#[wasm_bindgen]
pub fn total_rows() -> Result<usize, JsError> {
    update(|reader, _| reader.feed.rows.len())
}

/// Attach the complete sparse word file to the current hosted session once.
///
/// # Errors
/// Rejects invalid or oversized data and calls without a pending snapshot.
#[wasm_bindgen]
pub fn attach_confidence(text: &str) -> Result<(), JsError> {
    update(|reader, cx| {
        reader.feed.attach_confidence(text)?;
        cx.notify();
        Some(())
    })?
    .ok_or_else(|| JsError::new("Invalid confidence data"))
}

// Return only fixed diagnostics or the two required data files. The query
// never leaves this tab, including when the reader was opened over the LAN.
#[wasm_bindgen]
pub fn search_plan(input: &str, hosted: bool) -> Result<String, JsError> {
    update(|reader, _| {
        match reader.feed.requirements(input, hosted) {
            Ok((annotations, flags)) => {
                serde_json::json!({"annotations": annotations, "flags": flags})
            }
            Err(key) => serde_json::json!({"error": key}),
        }
        .to_string()
    })
}

#[wasm_bindgen]
pub fn attach_search(text: &str, flags: bool) -> Result<(), JsError> {
    update(|reader, _| {
        reader
            .feed
            .search
            .attach(text, reader.feed.rows.len(), flags)
    })?
    .ok_or_else(|| JsError::new("Invalid search data"))
}

#[wasm_bindgen]
pub fn search_values(field: &str) -> Result<String, JsError> {
    update(|reader, _| serde_json::json!(reader.feed.suggestions(field)).to_string())
}

#[wasm_bindgen]
pub fn jump_result(previous: i32, direction: i32) -> Result<i32, JsError> {
    update(|reader, cx| {
        let count = reader.matches.len() as i32;
        if count == 0 {
            return -1;
        }
        let index = if previous < 0 && direction < 0 {
            count - 1
        } else {
            (previous + direction.signum()).rem_euclid(count)
        };
        reader.list.scroll_to(ListOffset {
            item_ix: index as usize,
            offset_in_item: px(0.),
        });
        cx.notify();
        index
    })
}

// Resolve a one-based result number or displayed timestamp without
// serialising the matching set or loading the intervening pages.
#[wasm_bindgen]
pub fn text_target(input: &str) -> Result<i32, JsError> {
    update(|reader, _| {
        reader
            .feed
            .target(&reader.matches, input)
            .map_or(-1, |position| position as i32)
    })
}

// Expose only one page in the current filtered order. Keep entry indices
// distinct from result positions so a filtered edit updates the correct row.
#[wasm_bindgen]
pub fn text_page(position: usize) -> Result<String, JsError> {
    const PAGE: usize = 25;
    update(|reader, _| {
        let total = reader.matches.len();
        let start = position.min(total.saturating_sub(1)) / PAGE * PAGE;
        let rows = reader.matches[start..]
            .iter()
            .take(PAGE)
            .map(|&index| {
                let row = &reader.feed.rows[index];
                let mut bytes = 0;
                let mut utf16 = 0;
                let words: Vec<_> = row
                    .uncertain
                    .iter()
                    .filter(|_| reader.confidence && !row.event)
                    .map(|word| {
                        // Advance once through the text. JavaScript selection
                        // offsets use UTF-16 even for supplementary characters.
                        let start =
                            utf16 + row.text[bytes..word.range.start].encode_utf16().count();
                        bytes = word.range.end;
                        utf16 = start + row.text[word.range.clone()].encode_utf16().count();
                        serde_json::json!({
                            "start": start, "end": utf16, "confidence": word.confidence,
                            "alternatives": word.alternatives,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "index": index, "speaker": row.speaker, "actor": row.actor,
                    "tag": TAGS[row.tag], "text": row.text, "event": row.event,
                    "playback": row.playback, "external": row.external_audio,
                    "clock": clock(row.elapsed), "words": words,
                })
            })
            .collect::<Vec<_>>();
        serde_json::json!({"total":total, "start":start, "rows":rows}).to_string()
    })
}

fn clock(elapsed: u64) -> String {
    let time = elapsed / 1000;
    format!("{:02}:{:02}:{:02}", time / 3600, time / 60 % 60, time % 60)
}

/// Update the view and return the number of matching rows.
///
/// # Errors
/// Fails before the reader is ready.
#[wasm_bindgen]
pub fn filter(query: &str, tag: &str, confidence: bool) -> Result<usize, JsError> {
    let query = Query::compile(query).map_err(|_| JsError::new("Invalid filter"))?;
    update(|reader, cx| {
        reader.confidence = confidence;
        reader.filter(query, tag, cx)
    })
}

#[wasm_bindgen]
pub fn edit(
    index: usize,
    speaker: &str,
    actor: &str,
    text: &str,
    tag: &str,
) -> Result<bool, JsError> {
    update(|reader, _| reader.feed.edit(index, speaker, actor, text, tag))?
        .ok_or_else(|| JsError::new("Invalid edit"))
}

#[wasm_bindgen]
pub fn save_copy() -> Result<String, JsError> {
    update(|reader, _| reader.feed.original.clone())
}

impl Reader {
    fn filter(&mut self, query: Query, tag: &str, cx: &mut Context<Self>) -> usize {
        self.query = query;
        tag.clone_into(&mut self.tag);
        let matches: Vec<_> = self.feed.matching(0, &self.query, tag).collect();
        if matches == self.matches {
            self.list.remeasure();
        } else {
            self.matches = matches;
            self.list.reset(self.matches.len());
        }
        cx.notify();
        self.matches.len()
    }

    fn row(&self, index: usize) -> AnyElement {
        let p = original_gold(false);
        let inks = [0xff888d, 0xffd458, 0x50d597, 0x84c5ff, 0xcaa4ff, p.text];
        let position = self.matches[index];
        let entry = &self.feed.rows[position];
        let Entry {
            speaker,
            actor,
            tag,
            ..
        } = entry;
        let grouped = |other: &usize| {
            let row = &self.feed.rows[*other];
            position.abs_diff(*other) == 1
                && !row.event
                && !entry.event
                && row.speaker == *speaker
                && row.actor == *actor
        };
        let first = index == 0 || !grouped(&self.matches[index - 1]);
        let last = !self.matches.get(index + 1).is_some_and(grouped);
        let clock = clock(entry.elapsed);
        let offset = entry.playback;
        let external = entry.external_audio;
        let text = StyledText::new(entry.text.clone()).with_highlights(
            entry
                .uncertain
                .iter()
                .filter(|_| self.confidence)
                .map(|word| {
                    (
                        word.range.clone(),
                        HighlightStyle {
                            underline: Some(UnderlineStyle {
                                thickness: px(1.5),
                                color: Some(rgb(inks[3]).into()),
                                wavy: true,
                            }),
                            ..Default::default()
                        },
                    )
                }),
        );
        let text = if self.confidence && !entry.uncertain.is_empty() {
            let words = entry.uncertain.clone();
            let ranges = words.iter().map(|w| w.range.clone()).collect();
            let (speaker, actor, transcript, tag) =
                (speaker.clone(), actor.clone(), entry.text.clone(), *tag);
            let hints = words
                .iter()
                .map(|w| (w.range.clone(), w.confidence, !w.alternatives.is_empty()))
                .collect::<Vec<_>>();
            InteractiveText::new(("words", position), text)
                .tooltip(move |at, _, cx| {
                    let (_, score, choices) =
                        hints.iter().find(|(range, _, _)| range.contains(&at))?;
                    let hint = pwq_translate(if *choices {
                        "Click for decoder alternatives."
                    } else {
                        "No alternatives recorded. Click to edit."
                    });
                    Some(
                        cx.new(|_| WordHint(format!("Whisper {:.0}% · {hint}", score * 100.)))
                            .into(),
                    )
                })
                .on_click(ranges, move |i, _, _| {
                    let word = &words[i];
                    // JS text control selections use UTF-16 code units.
                    let hint = serde_json::json!({
                        "start": transcript[..word.range.start].encode_utf16().count(),
                        "end": transcript[..word.range.end].encode_utf16().count(),
                        "confidence": word.confidence, "alternatives": word.alternatives,
                    })
                    .to_string();
                    pwq_editor(position, &speaker, &actor, &transcript, TAGS[tag], &hint);
                })
                .into_any_element()
        } else {
            text.into_any_element()
        };
        let stamp = div().text_color(rgb(p.accent)).child(clock);
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .text_sm()
            .child(match offset {
                Some(ms) => stamp
                    .id(("play", position))
                    .cursor_pointer()
                    .hover(|s| s.underline())
                    .on_click(move |_, _, _| pwq_play(ms as f64, external, position))
                    .into_any_element(),
                None => stamp.into_any_element(),
            })
            .when(!actor.is_empty(), |h| {
                h.child(div().flex_1().truncate().child(actor.clone()))
            })
            .when(actor.is_empty(), |h| h.child(div().flex_1()))
            .when(!entry.event, |h| {
                h.child(
                    div()
                        .text_color(rgb(inks[*tag]))
                        .child(pwq_translate(NAMES[*tag])),
                )
                .child(
                    quill_ui::Controls::new(p, 1.)
                        .tinted_icon_button(
                            ("edit", position),
                            pwq_translate("Edit"),
                            Glyph::Edit.path(),
                            p.accent,
                        )
                        .tooltip(|_, cx| cx.new(|_| WordHint(pwq_translate("Edit"))).into())
                        .on_click({
                            let (speaker, actor, transcript, tag) =
                                (speaker.clone(), actor.clone(), entry.text.clone(), *tag);
                            move |_, _, _| {
                                pwq_editor(position, &speaker, &actor, &transcript, TAGS[tag], "")
                            }
                        }),
                )
            });
        div()
            .w_full()
            .px_4()
            .when(first, |v| v.pt_3())
            .child(
                div()
                    .px_4()
                    .py_2()
                    .bg(rgb(p.panel))
                    .border_color(rgb(p.border))
                    .border_b_1()
                    .border_x_1()
                    .when(last, |v| v.rounded_b_lg())
                    .when(first, |v| {
                        v.rounded_t_lg().border_t_1().child(
                            div()
                                .pb_1()
                                .text_color(rgb(p.accent))
                                .font_weight(FontWeight::BOLD)
                                .child(speaker.clone()),
                        )
                    })
                    .child(header)
                    .child(div().pt_1().whitespace_normal().child(text)),
            )
            .into_any_element()
    }
}

impl Render for Reader {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let root = div()
            .size_full()
            .bg(rgb(original_gold(false).paper))
            .text_color(rgb(original_gold(false).text))
            .font_family("IBM Plex Sans");
        if self.matches.is_empty() {
            root.flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(pwq_translate(if self.feed.rows.is_empty() {
                    "Open a session JSONL file to read and edit it locally."
                } else {
                    "No matches"
                }))
        } else {
            root.child(
                list(self.list.clone(), move |index, _, cx| {
                    view.read(cx).row(index)
                })
                .size_full(),
            )
        }
    }
}
