//! A fixed-size presentation window over the authorised, ordered transcript.
//! Filtering preserves source indices for edits, playback and navigation.
use super::*;
use quill_design::{
    Glyph,
    transcript::{TranscriptRow, tag_index, visible_spans},
};
use std::ops::Range;

pub(super) const PAGE: usize = 64;
// Overlap half a window so a variable-height row stays mounted logically
// while the host replaces offscreen controls in either direction.
pub(super) const STRIDE: usize = PAGE / 2;

fn speech(line: &Value) -> TranscriptRow<'_> {
    TranscriptRow {
        speaker: s(line, "speaker"),
        actor: line["actor"].as_str().filter(|v| !v.is_empty()),
        event: foundry(line),
        tag: s(line, "tag"),
    }
}

// Server anchors are UTF-16 units. Only a unique literal excerpt may be
// inferred for a legacy note with no anchor. Never guess after a bad offset.
fn span(body: &str, note: &Value) -> Option<Range<usize>> {
    if note.get("start").is_none() && note.get("end").is_none() {
        let quote = s(note, "text");
        if quote.trim().is_empty() {
            return None;
        }
        let start = body.find(quote)?;
        return (body.rfind(quote)? == start).then_some(start..start + quote.len());
    }
    let byte = |units: u64| {
        let mut utf16 = 0;
        for (i, c) in body.char_indices() {
            if units == utf16 {
                return Some(i);
            }
            if units < utf16 {
                return None;
            }
            utf16 += c.len_utf16() as u64;
        }
        (utf16 == units).then_some(body.len())
    };
    let from = byte(note["start"].as_u64()?)?;
    let to = byte(note["end"].as_u64()?)?;
    (from < to).then_some(from..to)
}

fn dialogue_text(line: &Value) -> Node {
    let body = s(line, "text");
    let spans = visible_spans(
        arr(line, "notes")
            .iter()
            .filter_map(|n| Some((span(body, n)?, n["colour"].as_u64().unwrap_or(0))))
            .collect(),
    );
    if spans.is_empty() {
        return text("p", body);
    }
    let mut offset = 0;
    let mut paragraph = node("p");
    for (range, colour) in spans {
        if offset < range.start {
            paragraph
                .children
                .push(text("text", &body[offset..range.start]));
        }
        offset = range.end;
        paragraph.children.push(
            text("mark", &body[range])
                .class("sticky")
                .value(colour.to_string()),
        );
    }
    if offset < body.len() {
        paragraph.children.push(text("text", &body[offset..]));
    }
    paragraph
}

fn tag_rail(index: usize, tag: &str, editable: bool) -> Node {
    let selected = tag_index(tag);
    let tabs = TAGS
        .iter()
        .enumerate()
        .map(|(i, &(code, label))| {
            let tab = if editable {
                command(label, format!("s:classify:{index}:{i}"))
            } else {
                caption("span", label)
            };
            tab.class(if selected == i {
                "tag-tab active"
            } else {
                "tag-tab"
            })
            .value(code)
            .checked(selected == i)
        })
        .collect();
    group("tag-rail", tabs)
}

impl State {
    pub(crate) fn page(&self) -> usize {
        self.feed_start / PAGE
    }
}

impl App {
    // Server edits always pass through the existing, version-bound review.
    // In the disposable tour a visible turn can be changed immediately.
    pub(super) fn classify_turn(&mut self, index: usize, which: Option<usize>) {
        let Some(&(tag, _)) = which.and_then(|i| TAGS.get(i)) else {
            return;
        };
        if !self.can_edit_session() || self.tab != "Transcript" || !self.modal.is_empty() {
            return;
        }
        let lines = dialogue::turn(arr(&self.transcript, "lines"), index, false);
        let (changes, inverse) = dialogue::changes(lines, "tag", tag);
        if changes.is_empty() {
            return;
        }
        self.open_session("s:confirm");
        self.sessions.previous = inverse;
        self.sessions.changes = changes;
        if self.demo && self.sessions.query.is_empty() {
            self.edit_save();
        }
    }

    // A jump may precede the asynchronous transcript load. Only resolve it
    // against the new session and do not re-scroll on subsequent repaints.
    pub(crate) fn resolve_feed_jump(&mut self) {
        if self.sessions.jump.is_empty()
            || self.tab != "Transcript"
            || !self.transcript["lines"].is_array()
        {
            return;
        }
        let target = std::mem::take(&mut self.sessions.jump);
        if let Some(offset) = arr(&self.transcript, "lines")
            .iter()
            .position(|line| line["id"] == target)
        {
            self.sessions.query.clear();
            self.sessions.find = Default::default();
            self.sessions.feed_start = offset / PAGE * PAGE;
            self.sessions.focus_offset = Some(offset);
        }
    }

    fn links(&self, line: &Value) -> impl Iterator<Item = &Value> {
        self.items.iter().filter(move |item| {
            item["kind"] == "knowledge"
                && item["session"] == self.transcript["id"]
                && item["source_version"] == self.transcript["version"]
                && item["line"] == line["id"]
        })
    }

    pub(super) fn matching(&self, line: &Value, events: bool, query: &str, links: bool) -> bool {
        let details = if foundry(line) {
            let kind = event_kind(line);
            if events && !self.sessions.kind.is_empty() && kind != self.sessions.kind {
                return false;
            }
            kind
        } else if events {
            return false;
        } else {
            classification(s(line, "tag"))
        };
        query.is_empty()
            || ["speaker", "actor", "text", "tag", "time"]
                .iter()
                .map(|key| s(line, key))
                .chain([details])
                .any(|v| v.to_lowercase().contains(query))
            || (foundry(line) && dialogue::result(&line["event_details"]).contains(query))
            || (links
                && self
                    .links(line)
                    .any(|v| s(v, "title").to_lowercase().contains(query)))
    }

    pub(super) fn feed(&self, panel: &mut Vec<Node>, events: bool) {
        let lines = arr(&self.transcript, "lines");
        let links = events && self.can_copy_session();
        let query = self.sessions.query.trim();
        let mut find = if !events && !query.is_empty() {
            match advanced::Find::compile(self) {
                Ok(find) => Some(find),
                Err(message) => {
                    panel.push(caption("p", message));
                    return;
                }
            }
        } else {
            None
        };
        let event_query = if events {
            query.to_lowercase()
        } else {
            String::new()
        };
        // The common case needs no index allocation, even for a deep jump.
        let matches = (events || !query.is_empty()).then(|| {
            lines
                .iter()
                .enumerate()
                .filter_map(|(i, line)| {
                    let matched = match &mut find {
                        Some(q) => q.matches(line, |term| self.matching(line, false, term, false)),
                        None => self.matching(line, events, &event_query, links),
                    };
                    matched.then_some(i)
                })
                .collect::<Vec<_>>()
        });
        let count = matches.as_ref().map_or(lines.len(), Vec::len);
        if count == 0 {
            panel.push(caption("p", "No matching lines."));
            return;
        }
        let source = |offset: usize| matches.as_ref().map_or(offset, |v| v[offset]);
        let continuous = self.compact && !events;
        let step = if continuous { STRIDE } else { PAGE };
        let start = self.sessions.feed_start.min(count - 1) / step * step;
        let end = (start + PAGE).min(count);
        let navigation = || {
            let page = start / PAGE;
            row(vec![
                command(
                    "Previous page",
                    format!("s:page:{}", page.saturating_sub(1)),
                )
                .disabled(page == 0)
                .glyph("previous"),
                text("small", format!("{}–{end} / {count}", start + 1)),
                command("Next page", format!("s:page:{}", page + 1))
                    .disabled(end == count)
                    .glyph("next"),
            ])
        };
        if continuous && start > 0 {
            panel.push(
                command("Previous", format!("s:earlier:{}", start - STRIDE))
                    .class("feed-edge feed-earlier")
                    .glyph(Glyph::ChevronsUp.path()),
            );
        } else if !continuous && count > PAGE {
            panel.push(navigation());
        } else if !query.is_empty() || events {
            panel.push(if count == 1 {
                caption("small", "1 matching entry")
            } else {
                text("small", format!("{count} matching entries"))
            });
        }
        if let Some(day) = self.transcript["recording_date"]
            .as_str()
            .filter(|s| !s.is_empty())
        {
            panel.push(text("small", day).class("recording-day"));
        }
        let prefs = accounts::preferences::decode(&self.profile);
        let can_hear = self.can_hear_session();
        let paused = self.campaign_paused();
        let can_edit = self.can_edit_session() && (!paused || self.offline_editable());
        let notes = !paused && self.can_copy_session() && self.role() != "viewer";
        let mut previous = None;
        for offset in start..end {
            let i = source(offset);
            let line = &lines[i];
            let current = speech(line);
            let is_event = current.event;
            let marker = line["marker"].as_str().filter(|s| !s.trim().is_empty());
            if marker.is_some() {
                previous = None;
            }
            let continuation =
                previous.is_some_and(|(prior, row)| i == prior + 1 && current.continues(row));
            let mut head = vec![];
            let time = s(line, "time");
            let editable = !is_event && can_edit;
            let expanded = self.sessions.expanded_notes.contains(s(line, "id"));
            if is_event {
                if let Some(marker) = marker {
                    panel.push(text("h3", marker).class("line-marker"));
                }
                let kind = event_kind(line);
                let label = if kind == "Foundry VTT" {
                    kind.to_owned()
                } else {
                    format!("Foundry VTT · {kind}")
                };
                head.push(
                    text("strong", label)
                        .class("roll-label")
                        .glyph(Glyph::D20.path()),
                );
            } else {
                let mut heading = vec![];
                if !continuation {
                    heading.push(text("strong", current.speaker).class("speaker-name"));
                    if let Some(marker) = marker {
                        heading.push(text("span", marker).class("chapter-label"));
                    }
                }
                if !continuation
                    || previous
                        .is_some_and(|(_, prior)| tag_index(current.tag) != tag_index(prior.tag))
                {
                    heading.push(
                        caption("small", classification(current.tag))
                            .class("classification")
                            .value(current.tag),
                    );
                }
                if !heading.is_empty() {
                    head.push(group("row turn-heading", heading));
                }
                let source = s(line, "source");
                let glyph = match source {
                    "Microphone" => Some(Glyph::Mic),
                    "Discord" | "Speaker" => Some(Glyph::Headphones),
                    _ => None,
                };
                if let Some(icon) = glyph {
                    head.push(
                        node("span")
                            .class("line-source")
                            .glyph(icon.path())
                            .hint(source),
                    );
                }
            }
            if can_hear && line["recording_offset_ms"].is_u64() {
                head.push(
                    button(time, format!("s:cue:{i}"))
                        .class("cue")
                        .hint("Play recording"),
                );
            } else {
                head.push(text("timestamp", time));
            }
            if is_event {
                head.push(text("small", who(line)));
                let result = dialogue::result(&line["event_details"]);
                if !result.is_empty() && !s(line, "text").ends_with(&result) {
                    head.push(text("strong", result).class("roll-result"));
                }
            }
            head.push(node("div").class("spacer"));
            if !is_event && let Some(actor) = current.actor {
                head.push(text("span", actor).class("line-actor"));
            }
            previous = Some((i, current));
            if editable {
                head.push(
                    command("Edit", format!("s:edit:{i}"))
                        .glyph("edit")
                        .class("line-action line-edit"),
                );
                if !self.demo {
                    head.push(
                        command("Cascade…", format!("s:cascade:{i}"))
                            .glyph(Glyph::ExpandVertical.path())
                            .class("line-action"),
                    );
                }
                head.push(
                    command("Highlight", format!("s:highlight:{i}"))
                        .glyph("highlight")
                        .class("line-action"),
                );
            }
            if !self.demo && !events && can_edit && !paused {
                head.push(
                    command("Marker", format!("s:marker:{i}"))
                        .glyph("bookmark")
                        .class("line-action"),
                );
            }
            if !arr(line, "notes").is_empty() {
                head.push(
                    command(
                        if expanded {
                            "Hide highlights"
                        } else {
                            "Show highlights"
                        },
                        format!("s:notes:{i}"),
                    )
                    .class("line-action")
                    .glyph(Glyph::Bookmark.path())
                    .checked(expanded),
                );
            }
            if events {
                head.push(command("Open in transcript", format!("s:jump:{i}")));
            }
            if notes {
                head.push(
                    command("Add note", format!("s:note:{i}"))
                        .glyph("note")
                        .class("line-action"),
                );
            }
            if links {
                for link in self.links(line) {
                    head.push(button(
                        s(link, "title"),
                        format!("s:link:{}", s(link, "id")),
                    ));
                }
            }
            let mut card = node("article")
                .key(format!("line-{}", s(line, "id")))
                .class(if is_event {
                    "roll"
                } else if continuation {
                    "speech continuation"
                } else {
                    "speech"
                })
                .hint(who(line))
                .child(group("row line-meta", head))
                .child(dialogue_text(line).class("dialogue-text"));
            if prefs.confidence
                && !is_event
                && let Some(score) = line["confidence"]
                    .as_f64()
                    .filter(|n| (0.0..=1.0).contains(n))
            {
                card.children
                    .push(text("small", format!("{:.0}% confidence", score * 100.)));
            }
            card.focused = self.sessions.focus_offset == Some(offset);
            if !is_event {
                card.children.push(tag_rail(i, current.tag, editable));
            }
            for (j, note) in arr(line, "notes").iter().enumerate().filter(|_| expanded) {
                let colour = note["colour"].as_u64().unwrap_or(0);
                let mut controls = vec![
                    text("mark", s(note, "text"))
                        .class("sticky")
                        .value(colour.to_string()),
                    if colour == 0 {
                        caption("small", "Theme")
                    } else {
                        text("small", format!("#{colour}"))
                    },
                ];
                if let Some(comment) = note["note"].as_str() {
                    controls.push(text("small", comment));
                }
                if editable {
                    controls.push(
                        command("Edit highlight", format!("s:highlight:{i}:{j}"))
                            .glyph("edit")
                            .class("line-action"),
                    );
                }
                if notes {
                    controls.push(
                        command("Note from highlight", format!("s:note:{i}:{j}"))
                            .glyph("note")
                            .class("line-action"),
                    );
                }
                card = card.child(row(controls));
            }
            if continuation && let Some(turn) = panel.last_mut() {
                turn.children.push(card);
            } else if is_event {
                panel.push(card);
            } else {
                panel.push(group("turn", vec![card]));
            }
        }
        if continuous && end < count {
            panel.push(
                command("Show more", format!("s:later:{}", start + STRIDE))
                    .class("feed-edge feed-later")
                    .glyph(Glyph::ChevronsDown.path()),
            );
        } else if !continuous && count > PAGE {
            panel.push(navigation());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highlights_follow_utf16_anchors_and_never_split_an_emoji() {
        let body = "A🌊 bell rings";
        assert_eq!(span(body, &json!({"start":1,"end":3})), Some(1..5));
        assert_eq!(span(body, &json!({"start":2,"end":3})), None);
        assert_eq!(span(body, &json!({"start":2,"text":"bell"})), None);
        assert_eq!(span(body, &json!({"text":"bell"})), Some(6..10));
        assert_eq!(span("bell bell", &json!({"text":"bell"})), None);
        let line = json!({"text":body,"notes":[
            {"start":1,"end":8,"colour":3,"text":"clue"},
            {"text":"bell","colour":7}]});
        let result = dialogue_text(&line);
        assert_eq!(
            result
                .children
                .iter()
                .map(|n| n.text.as_str())
                .collect::<String>(),
            body
        );
        assert_eq!(result.children[1].value, "3");
        assert_eq!(result.children[2].value, "7");
        assert_eq!(result.children[2].text, "bell");
    }

    fn feed(root: &Node) -> &Node {
        root.children
            .iter()
            .find(|n| n.has("session-feed"))
            .unwrap_or(root)
    }

    fn count(n: &Node, kind: &str) -> usize {
        usize::from(n.kind == kind) + n.children.iter().map(|c| count(c, kind)).sum::<usize>()
    }

    fn app() -> App {
        App {
            demo: true,
            workspace: json!({"role":"editor"}),
            tab: "Transcript".into(),
            ..App::default()
        }
    }

    #[test]
    fn quick_classification_stops_at_a_marker_and_preserves_server_review() {
        let mut app = app();
        app.demo = false;
        app.transcript = json!({"version":3,"lines":[
            {"id":"a","speaker":"Guide","tag":"ic"},
            {"id":"b","speaker":"Guide","tag":"table"},
            {"id":"c","speaker":"Guide","marker":"Next chapter","tag":"rules"},
            {"id":"d","source":"Foundry"}
        ]});
        app.sessions_action("s:classify:3:0", "");
        app.sessions_action("s:classify:0:9", "");
        assert!(app.modal.is_empty());
        app.sessions_action("s:classify:0:2", "");
        assert_eq!(app.modal, "s:confirm");
        assert_eq!(app.sessions.revision, json!(3));
        assert_eq!(
            app.sessions.changes,
            vec![
                json!({"id":"a","tag":"narration"}),
                json!({"id":"b","tag":"narration"})
            ]
        );
        assert_eq!(app.sessions.previous[1]["tag"], "table");
        app.close();
        app.selected = json!({"access":{"edit":false}});
        app.sessions_action("s:classify:0:2", "");
        assert!(app.modal.is_empty());
    }

    #[test]
    fn deep_links_render_one_page_of_a_four_hour_session() {
        let lines = (0..4800).map(|i| json!({"speaker":"Guide","id":i.to_string(),"text":"A bell rings","start_ms":3000*i})).collect::<Vec<_>>();
        let mut app = app();
        app.sessions.jump = "4729".into();
        app.resolve_feed_jump();
        assert_eq!(app.sessions.jump, "4729");
        app.transcript = json!({"lines":lines});
        app.resolve_feed_jump();
        assert!(app.sessions.jump.is_empty());
        let view = app.sessions_view();
        assert_eq!(count(&view, "article"), PAGE);
        let turn = feed(&view)
            .children
            .iter()
            .find(|n| n.has("turn"))
            .expect("speech panel");
        let target = turn
            .children
            .iter()
            .find(|n| n.focused)
            .expect("jump target");
        assert_eq!(target.key, "line-4729");
        assert!(
            target.children[0]
                .children
                .iter()
                .any(|n| n.action == "s:edit:4729")
        );
        app.sessions_action("s:page:74", "");
        assert_eq!(count(&app.sessions_view(), "article"), PAGE);
        app.sessions_action("s:page:0", "");
        assert_eq!(app.sessions.focus_offset, Some(0));
        app.sessions_action("s:search", "absent");
        assert_eq!(count(&app.sessions_view(), "article"), 0);
    }

    #[test]
    fn phone_window_tracks_source_rows_in_both_directions_and_after_filtering() {
        let mut app = app();
        app.compact = true;
        let lines = (0..2564).map(|i| json!({
            "id":i.to_string(), "text":"A bell rings", "speaker":if i%2==0 { "Alex" } else { "Sam" }
        })).collect::<Vec<_>>();
        app.transcript = json!({"lines":lines});
        app.sessions_action("s:search", "speaker:Sam");
        for (action, start, focus) in [
            ("s:later:32", 32, 64),
            ("s:later:64", 64, 96),
            ("s:earlier:32", 32, 63),
            ("s:earlier:0", 0, 31),
        ] {
            app.sessions_action(action, "keyboard");
            let view = app.sessions_view();
            assert_eq!(count(&view, "article"), PAGE);
            let entries = feed(&view)
                .children
                .iter()
                .filter(|n| n.has("turn"))
                .flat_map(|turn| &turn.children)
                .collect::<Vec<_>>();
            assert_eq!(entries[0].key, format!("line-{}", start * 2 + 1));
            assert_eq!(
                entries[focus - start].key,
                format!("line-{}", focus * 2 + 1)
            );
            assert!(entries[focus - start].focused);
            assert!(
                !feed(&view)
                    .children
                    .iter()
                    .any(|n| n.action.starts_with("s:page:"))
            );
        }
        app.sessions_action("s:later:32", "");
        assert_eq!(app.sessions.focus_offset, None);
        app.sessions_action("s:search", "");
        assert_eq!(app.sessions.feed_start, 0);
        app.sessions.jump = "2563".into();
        app.resolve_feed_jump();
        let view = app.sessions_view();
        assert_eq!(count(&view, "article"), 4);
        assert!(!feed(&view).children.iter().any(|n| n.has("feed-later")));
    }

    #[test]
    fn filters_preserve_speaker_breaks_event_permissions_and_changed_status() {
        let mut app = app();
        app.transcript = json!({"lines":[
            {"speaker":"A","id":"a","text":"Here","tag":"ic"},
            {"speaker":"A","id":"b","text":"Here","tag":"ic"},
            {"speaker":"A","id":"c","text":"Here","tag":"rules"},
            {"speaker":"B","id":"d","text":"Away","tag":"ic"},
            {"speaker":"A","id":"e","text":"Here","tag":"ic"},
            {"speaker":"A","id":"f","text":"Here","source":"Foundry"}
        ]});
        app.sessions_action("s:search", "here");
        let view = app.sessions_view();
        assert_eq!(count(&view, "article"), 5);
        let turns = feed(&view)
            .children
            .iter()
            .filter(|n| n.has("turn"))
            .collect::<Vec<_>>();
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].children.len(), 3);
        assert_eq!(count(turns[0], "small"), 2);
        let event = feed(&view)
            .children
            .iter()
            .find(|n| n.has("roll"))
            .expect("event");
        assert_eq!(event.children[0].children[0].glyph, Glyph::D20.path());
        assert!(
            !event.children[0]
                .children
                .iter()
                .any(|n| n.action.starts_with("s:edit"))
        );
        app.selected = json!({"access":{"copy":false,"edit":false}});
        // The read-only toolbar can open Session tools and Review. The feed
        // itself must never expose editing or copying actions.
        assert_eq!(count(feed(&app.sessions_view()), "button"), 0);
    }
}
