//! A cut changes the transcript's view of a recording, never the audio itself.
use super::*;
use quill_core::timing::Word;

fn invalid_cut() -> io::Error {
    io::Error::other(crate::i18n::tr(
        "Choose a point inside a recorded speech entry.",
    ))
}

fn millis(seconds: f64) -> u64 {
    (seconds * 1000.).round() as u64
}

// Word times refer to the original clip. Keep them only when they still
// describe the same text. A trim can put a word entirely outside the clip.
fn rebase(words: &[Word], by: i64, length: u64) -> Vec<Word> {
    let mut words = words.to_vec();
    for word in &mut words {
        word.start_ms = word.start_ms.saturating_add_signed(by).min(length);
        word.end_ms = word.end_ms.saturating_add_signed(by).min(length);
        if word.end_ms <= word.start_ms {
            return vec![];
        }
    }
    words
}

fn split_text(line: &Line, at: u64, duration: u64) -> (usize, usize) {
    let parts: Vec<_> = line.text.split_whitespace().collect();
    let timed = parts
        .iter()
        .copied()
        .eq(line.words.iter().map(|w| w.text.as_str()));
    let count = parts.len();
    // Never cut through a UTF-8 character or invent dialogue. On an untimed
    // legacy row use the nearest proportional word boundary.
    let index = if count < 2 {
        usize::from(count == 1 && at >= duration / 2)
    } else if timed {
        (1..count)
            .min_by_key(|&i| {
                u64::midpoint(line.words[i - 1].end_ms, line.words[i].start_ms).abs_diff(at)
            })
            .unwrap_or(1)
    } else {
        ((at as f64 / duration as f64 * count as f64).round() as usize).clamp(1, count - 1)
    };
    let byte = parts.get(index).map_or(line.text.len(), |part| {
        part.as_ptr() as usize - line.text.as_ptr() as usize
    });
    (byte, if timed { index } else { 0 })
}

fn move_highlights(notes: &mut Vec<Highlight>, old: &Line, left: &Line, right: &Line, cut: usize) {
    let mut extra = vec![];
    for note in notes.iter_mut().filter(|n| n.line == old.id) {
        let Some(range) = note.bytes(old) else {
            continue;
        };
        if range.end <= cut {
            continue;
        }
        let mut tail = note.clone();
        let start = range.start.max(cut);
        let quote = &old.text[start..range.end];
        tail.line = right.id;
        tail.location = old.text[cut..start].encode_utf16().count();
        tail.length = quote.encode_utf16().count();
        tail.quote = Some(quote.to_owned());
        if range.start >= left.text.len() {
            *note = tail;
        } else {
            let first = &left.text[range.start..];
            note.length = first.encode_utf16().count();
            note.quote = Some(first.to_owned());
            tail.id = Uuid::new_v4();
            extra.push(tail);
        }
    }
    notes.extend(extra);
}

impl Library {
    // Absolute recording seconds, including for text-only merges. Wall time
    // follows the change by the same delta, preserving the pause mapping.
    pub fn edit_clip(
        &self,
        original: &Line,
        offset: f64,
        start: f64,
        end: f64,
        split_end: Option<f64>,
    ) -> StorageResult<(Uuid, Revision)> {
        let split = split_end.is_some();
        let (offset, start, end) = (millis(offset), millis(start), millis(end));
        if original.foundry.is_some() || start >= end || (split && start != offset) {
            return Err(invalid_cut().into());
        }
        let duration = original
            .duration_ms
            .filter(|&n| n > 0)
            .or_else(|| split_end.map(|t| millis(t).saturating_sub(offset)));
        if split_end.is_some_and(|limit| end >= millis(limit))
            || (split && duration.is_none_or(|n| n <= end - start))
        {
            return Err(invalid_cut().into());
        }
        let original = &*self.timed_line(original)?;
        let session = original.session;
        let package = self.package(session)?;
        let mut feed = Feed::open(self, session)?;
        // Verify the public prefix before appending either half.
        feed.cursor = Some(feed.read_cursor()?);
        if feed.contains(original.id) {
            // A second writer may have changed this clip since mouse-down.
            let latest = |key: &str| {
                feed.entries
                    .iter()
                    .rev()
                    .filter(|e| e.line_id == original.id)
                    .find_map(|e| e.record.get(key))
            };
            let last_duration = feed
                .entries
                .iter()
                .rev()
                .filter(|e| e.line_id == original.id)
                .find(|e| {
                    e.record.get("duration_ms").is_some() || e.record.get("merged_refs").is_some()
                })
                .and_then(|e| {
                    e.record
                        .get("duration_ms")
                        .or_else(|| e.record.get("merged_duration_ms"))
                });
            if last_duration.is_some_and(|v| v.as_u64() != original.duration_ms)
                || latest("text").is_some_and(|t| *t != original.text)
                || latest("speaker").is_some_and(|s| *s != original.speaker)
                || latest("tag").is_some_and(|tag| *tag != original.tag)
                || latest("actor").is_some_and(|a| a.as_str() != original.actor.as_deref())
                || latest("recording_offset_ms")
                    .and_then(Value::as_u64)
                    .is_some_and(|t| t != offset)
                || read::<BTreeSet<Uuid>>(&package.join("binned-entries.json"))?
                    .is_some_and(|ids| ids.contains(&original.id))
            {
                return Err(io::Error::other(crate::i18n::tr(
                    "This entry changed. Reopen its history.",
                ))
                .into());
            }
        } else {
            feed.speech(original, now())?;
        }
        let mut left = original.clone();
        let length = end - start;
        left.duration_ms = Some(length);
        left.recording_offset = Some(start as f64 / 1000.);
        let delta = start as i64 - offset as i64;
        left.time += delta as f64 / 1000.;
        let mut right = None;
        let mut highlights = None;
        if split {
            let remaining = duration
                .and_then(|n| n.checked_sub(length))
                .filter(|v| *v > 0)
                .ok_or_else(invalid_cut)?;
            let (cut, index) = split_text(original, length, length + remaining);
            left.text = original.text[..cut].trim_end().to_string();
            left.words = rebase(&original.words[..index], 0, length);
            let mut tail = original.clone();
            tail.id = Uuid::new_v4();
            tail.time += length as f64 / 1000.;
            tail.duration_ms = Some(remaining);
            tail.recording_offset = Some(end as f64 / 1000.);
            tail.text = original.text[cut..].to_owned();
            tail.words = if index == 0 && !left.text.is_empty() {
                vec![]
            } else {
                rebase(&original.words[index..], -(length as i64), remaining)
            };
            tail.original_text = None;
            tail.origin_line_id = None;
            tail.absorbed_ids.clear();
            tail.speaker_durations_ms = None;
            let file = package.join("highlights.json");
            if let Some(mut notes) = read::<Vec<Highlight>>(&file)? {
                move_highlights(&mut notes, original, &left, &tail, cut);
                highlights = Some((file, notes));
            }
            right = Some(tail);
        } else {
            left.words = rebase(&original.words, -delta, length);
        }
        let mut patch = json!({
            "recording_offset_ms":start, "duration_ms":length,
            "timeline_ms":millis(left.time-left.session_start),
            "edit_source":if split {"Split"} else {"Trim"},
            "words":left.words
        });
        let revision = feed.revision(session, left.id)?;
        let mut target = left.id;
        if let Some(tail) = right {
            target = tail.id;
            patch["text"] = json!(left.text);
            // Write both records in one journal append before exposing either
            // to readers. A manual child can itself be a future split anchor.
            let seq = feed.entries.len() + 1;
            let mut child = feed.insertion(&tail, left.id, now(), seq + 1)?;
            child.record["edit_source"] = json!("Split");
            child.record["duration_ms"] = json!(tail.duration_ms);
            child.record["timeline_ms"] = json!(millis(tail.time - tail.session_start));
            patch["type"] = json!("correction");
            patch["seq"] = json!(seq);
            patch["ref"] = json!(feed.references[&left.id]);
            let parent = JournalEntry {
                line_id: left.id,
                line: None,
                record: patch,
                edit_group: None,
                publish_at: now(),
            };
            let mut bytes = encoded(&parent)?;
            bytes.extend(encoded(&child)?);
            archive::append(&feed.journal, &bytes, true)?;
            feed.entries.extend([parent, child]);
        } else {
            feed.correct(left.id, patch)?;
        }
        if let Some((file, notes)) = highlights {
            write(&file, &notes)?;
        }
        feed.publish_due(now())?;
        Ok((target, revision))
    }
}
