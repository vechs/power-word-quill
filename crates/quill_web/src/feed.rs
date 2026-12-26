//! Replay the public feed, without requiring a native filesystem or SQLite.
use super::search::{Fields, Search};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

pub(super) const TAGS: [&str; 6] = ["ic", "ooc", "narration", "rules", "table", "unclassified"];
const MAX_BYTES: usize = 32 << 20;

#[derive(Default)]
pub(super) struct Feed {
    pub original: String,
    pub rows: Vec<Entry>,
    pub search: Search,
    last: u64,
    pending_snapshot: bool,
}

pub(super) struct Entry {
    seq: u64,
    pub speaker: String,
    pub actor: String,
    pub text: String,
    pub tag: usize,
    pub elapsed: u64,
    pub playback: Option<u64>,
    pub external_audio: bool,
    pub event: bool,
    pub uncertain: Vec<Uncertain>,
    pub text_edited: bool,
    pub fields: Fields,
    merged: Vec<u64>,
}

#[derive(Clone)]
pub(super) struct Uncertain {
    pub range: Range<usize>,
    pub confidence: f64,
    pub alternatives: Vec<String>,
}

fn string(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

// Offsets into the exact text, including multibyte names and original whitespace.
// Drop stale alignments rather than decorating unrelated words.
fn uncertain(text: &str, words: &Value) -> Option<Vec<Uncertain>> {
    let mut ranges = Vec::new();
    let mut tail = text;
    for word in words.as_array()? {
        tail = tail.trim_start();
        let token = word["text"].as_str().filter(|s| !s.is_empty())?;
        let rest = tail.strip_prefix(token)?;
        if word["corrected"] != true
            && let Some(confidence) = word["confidence"].as_f64()
            && (0.0..0.65).contains(&confidence)
        {
            ranges.push(Uncertain {
                range: text.len() - tail.len()..text.len() - rest.len(),
                confidence,
                alternatives: word["alternatives"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(string)
                    .filter(|s| !s.trim().is_empty())
                    .take(10)
                    .collect(),
            });
        }
        tail = rest;
    }
    tail.trim().is_empty().then_some(ranges)
}

impl Entry {
    fn new(seq: u64, record: &Value, parent: Option<&Self>) -> Option<Self> {
        let event = record["type"] == "foundry";
        let src = if event { &record["foundry"] } else { record };
        let elapsed = record["start_ms"]
            .as_u64()
            .or_else(|| parent.map(|p| p.elapsed))?;
        let mut row = Self {
            seq,
            speaker: if event {
                string(&src["user"]).unwrap_or_else(|| "Foundry".into())
            } else {
                string(&src["speaker"])?
            },
            actor: string(&src["token"]).unwrap_or_default(),
            text: string(&src["text"]).or_else(|| string(&src["kind"]))?,
            tag: 5,
            elapsed,
            playback: parent.map_or(Some(elapsed), |p| p.playback),
            external_audio: record["audio_session_id"].is_string()
                || parent.is_some_and(|p| p.external_audio),
            event,
            uncertain: Vec::new(),
            text_edited: false,
            fields: Fields::new(record),
            merged: Vec::new(),
        };
        row.patch(record)?;
        row.fields.revised = false;
        Some(row)
    }

    fn patch(&mut self, record: &Value) -> Option<()> {
        if let Some(start) = record["timeline_ms"].as_u64() {
            self.elapsed = start;
        }
        if let Some(offset) = record.get("recording_offset_ms") {
            self.playback = offset.as_u64();
        }
        if self.event {
            return Some(());
        }
        if let Some(text) = record.get("text") {
            let next = text.as_str()?;
            if self.text != next {
                self.uncertain.clear();
                self.text_edited = true;
                self.fields.mean = None;
                self.fields.revised = true;
                next.clone_into(&mut self.text);
            }
        }
        if let Some(speaker) = record.get("speaker") {
            self.fields.revised |= self.speaker != speaker.as_str()?;
            speaker.as_str()?.clone_into(&mut self.speaker);
        }
        if let Some(actor) = record.get("actor") {
            let next = if actor.is_null() {
                String::new()
            } else {
                string(actor)?
            };
            self.fields.revised |= self.actor != next;
            self.actor = next;
        }
        if let Some(tag) = record.get("tag") {
            self.tag = TAGS.iter().position(|name| tag == name)?;
        }
        if let Some(words) = record.get("words") {
            self.uncertain = uncertain(&self.text, words).unwrap_or_default();
            self.fields.words(words);
        }
        if let Some(refs) = record.get("merged_refs") {
            self.merged = refs
                .as_array()?
                .iter()
                .map(Value::as_u64)
                .collect::<Option<_>>()?;
        }
        Some(())
    }
}

impl Feed {
    // Work in the filtered order, including manual insertions. An elapsed
    // timestamp describes the displayed clock, not the recording offset.
    pub(super) fn target(&self, matches: &[usize], input: &str) -> Option<usize> {
        let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
        let component = |s: &str| -> Option<u64> {
            (s.len() == 2 && digits(s)).then_some(())?;
            s.parse().ok().filter(|n| *n < 60)
        };
        let input = input.trim();
        let Some((head, tail)) = input.split_once(':') else {
            digits(input).then_some(())?;
            let index = input.parse::<usize>().ok()?.checked_sub(1)?;
            return (index < matches.len()).then_some(index);
        };
        digits(head).then_some(())?;
        let first = head.parse::<u64>().ok()?;
        let seconds = if let Some((minutes, seconds)) = tail.split_once(':') {
            first
                .checked_mul(3600)?
                .checked_add(component(minutes)? * 60)?
                .checked_add(component(seconds)?)?
        } else {
            first.checked_mul(60)?.checked_add(component(tail)?)?
        };
        matches
            .iter()
            .enumerate()
            .min_by_key(|&(_, &index)| {
                let displayed = self.rows[index].elapsed / 1000;
                (displayed.abs_diff(seconds), displayed)
            })
            .map(|(position, _)| position)
    }

    pub fn parse(original: String) -> Option<Self> {
        if original.len() > MAX_BYTES || !original.ends_with('\n') {
            return None;
        }
        let mut by_seq = HashMap::<u64, usize>::new();
        let mut manual = HashMap::new();
        let mut rows = Vec::<Option<Entry>>::new();
        let mut children = Vec::<Vec<usize>>::new();
        let mut roots = Vec::new();
        let mut last = 0;
        for line in original.lines() {
            let record: Value = serde_json::from_str(line).ok()?;
            last += 1;
            if record["seq"].as_u64()? != last {
                return None;
            }
            let index = rows.len();
            let parent = match record["type"].as_str()? {
                "speech" | "foundry" => {
                    roots.push(index);
                    None
                }
                "correction" if record.get("manual").is_some() => {
                    let after = record["after"].as_u64()?;
                    let anchor = *match record["after_type"].as_str()? {
                        "seq" => by_seq.get(&after)?,
                        "manual" => manual.get(&after)?,
                        _ => return None,
                    };
                    if manual.insert(record["manual"].as_u64()?, index).is_some() {
                        return None;
                    }
                    children[anchor].push(index);
                    rows[anchor].as_ref()
                }
                "correction" => {
                    let target = *by_seq.get(&record["ref"].as_u64()?)?;
                    let row = rows[target].as_mut()?;
                    if row.event {
                        return None;
                    }
                    row.patch(&record)?;
                    continue;
                }
                _ => return None,
            };
            let row = Entry::new(last, &record, parent)?;
            by_seq.insert(last, index);
            rows.push(Some(row));
            children.push(Vec::new());
        }
        // Inserts appear directly after their anchor (newest sibling first).
        // Use an explicit stack even for deeply nested manual edits.
        let hidden: HashSet<_> = rows
            .iter()
            .flatten()
            .flat_map(|r| r.merged.iter().copied())
            .collect();
        let mut visible = Vec::new();
        roots.reverse();
        while let Some(i) = roots.pop() {
            let row = rows[i].take()?;
            if !hidden.contains(&row.seq) {
                visible.push(row);
            }
            roots.append(&mut children[i]);
        }
        if visible.is_empty() {
            return None;
        }
        Some(Self {
            original,
            rows: visible,
            last,
            pending_snapshot: false,
            search: Search::default(),
        })
    }

    // Hosted rows have already been replayed and ordered on the desktop. Their
    // sequence numbers also identify tracks and word data, even under a filter.
    pub fn begin_snapshot(text: &str) -> Option<Self> {
        let mut feed = Self {
            pending_snapshot: true,
            ..Self::default()
        };
        feed.append_snapshot(text)?;
        Some(feed)
    }

    pub fn append_snapshot(&mut self, text: &str) -> Option<()> {
        if !self.pending_snapshot
            || self.last != self.rows.len() as u64
            || self.original.len().checked_add(text.len())? > MAX_BYTES
            || !text.ends_with('\n')
        {
            return None;
        }
        // Publish a whole batch or leave the current view untouched.
        let mut batch = Vec::new();
        let mut seq = self.last;
        for line in text.lines() {
            let record: Value = serde_json::from_str(line).ok()?;
            seq += 1;
            if record["seq"].as_u64()? != seq
                || !matches!(record["type"].as_str()?, "speech" | "foundry")
                || record.get("merged_refs").is_some()
                || record.get("words").is_some()
            {
                return None;
            }
            batch.push(Entry::new(seq, &record, None)?);
        }
        self.rows.append(&mut batch);
        self.original.push_str(text);
        self.last = seq;
        Some(())
    }

    // Fold sparse word records into the initial speech rows, before any user
    // corrections. Save copy must reopen with the same timings and alternatives.
    pub fn attach_confidence(&mut self, text: &str) -> Option<()> {
        if !self.pending_snapshot
            || text.len() > MAX_BYTES
            || (!text.is_empty() && !text.ends_with('\n'))
        {
            return None;
        }
        if text.is_empty() {
            self.pending_snapshot = false;
            return Some(());
        }
        let mut original = self.original.split_inclusive('\n');
        let mut copy = Vec::with_capacity((self.original.len() + text.len()).min(MAX_BYTES));
        let mut updates = Vec::new();
        let mut next = 0;
        for line in text.lines() {
            let mut metadata: Value = serde_json::from_str(line).ok()?;
            let index = usize::try_from(metadata["seq"].as_u64()?)
                .ok()?
                .checked_sub(1)?;
            let row = self.rows.get(index)?;
            if index < next || row.event {
                return None;
            }
            for _ in next..index {
                copy.extend_from_slice(original.next()?.as_bytes());
            }
            next = index + 1;
            let mut record: Value = serde_json::from_str(original.next()?).ok()?;
            let words = metadata.get_mut("words")?.take();
            for word in words.as_array()? {
                let score = word.get("confidence")?;
                if (!score.is_null() && !(0.0..=1.0).contains(&score.as_f64()?))
                    || word.get("corrected").is_some_and(|flag| !flag.is_boolean())
                {
                    return None;
                }
            }
            let ranges = uncertain(record["text"].as_str()?, &words)?;
            if !row.text_edited {
                let mut fields = Fields::new(&record);
                if fields.mean.is_none() {
                    fields.words(&words);
                }
                updates.push((index, ranges, fields.mean));
            }
            record["words"] = words;
            serde_json::to_writer(&mut copy, &record).ok()?;
            copy.push(b'\n');
            if copy.len() > MAX_BYTES {
                return None;
            }
        }
        for line in original {
            if copy.len() + line.len() > MAX_BYTES {
                return None;
            }
            copy.extend_from_slice(line.as_bytes());
        }
        self.original = String::from_utf8(copy).ok()?;
        for (index, ranges, mean) in updates {
            self.rows[index].uncertain = ranges;
            self.rows[index].fields.mean = mean;
        }
        self.pending_snapshot = false;
        Some(())
    }

    pub fn edit(
        &mut self,
        index: usize,
        speaker: &str,
        actor: &str,
        text: &str,
        tag: &str,
    ) -> Option<bool> {
        let row = self.rows.get_mut(index)?;
        let (speaker, actor, text) = (speaker.trim(), actor.trim(), text.trim());
        if row.event || speaker.is_empty() || text.is_empty() || !TAGS.contains(&tag) {
            return None;
        }
        let mut patch = json!({});
        if speaker != row.speaker {
            patch["speaker"] = json!(speaker);
        }
        if actor != row.actor {
            patch["actor"] = json!((!actor.is_empty()).then_some(actor));
        }
        if text != row.text {
            patch["text"] = json!(text);
        }
        if tag != TAGS[row.tag] {
            patch["tag"] = json!(tag);
        }
        if patch.as_object()?.is_empty() {
            return Some(false);
        }
        patch["type"] = json!("correction");
        patch["ref"] = json!(row.seq);
        patch["seq"] = json!(self.last + 1);
        let encoded = patch.to_string();
        if self.original.len() + encoded.len() + 1 > MAX_BYTES {
            return None;
        }
        row.patch(&patch)?;
        self.last += 1;
        self.original.push_str(&encoded);
        self.original.push('\n');
        Some(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::query::Query;
    const BASE: &str = concat!(
        r#"{"seq":1,"type":"speech","start_ms":8000,"recording_offset_ms":2200,"speaker":"Sam","text":"Élan  here","actor":"Mara","words":[{"text":"Élan","confidence":0.3,"alternatives":["Elin"]},{"text":"here","confidence":0.9}]}"#,
        "\n",
        r#"{"seq":2,"type":"speech","start_ms":8500,"speaker":"Taylor","text":"Then."}"#,
        "\n"
    );

    const FIRST: &str = concat!(
        r#"{"seq":1,"type":"speech","start_ms":8000,"recording_offset_ms":2200,"speaker":"Sam","text":"Élan  here","actor":"Mara","tag":"ic"}"#,
        "\n"
    );
    const MORE: &str = concat!(
        r#"{"seq":2,"type":"foundry","start_ms":8800,"foundry":{"user":"Sam","text":"Round 1"}}"#,
        "\n",
        r#"{"seq":3,"type":"speech","start_ms":9000,"audio_session_id":"external","speaker":"Sam","text":"Then.","tag":"ic"}"#,
        "\n"
    );
    const WORDS: &str = concat!(
        r#"{"seq":1,"words":[{"text":"Élan","confidence":0.3,"alternatives":["Elin"],"start_ms":40,"end_ms":170},{"text":"here","confidence":0.2,"corrected":true}]}"#,
        "\n",
        r#"{"seq":3,"words":[{"text":"Then.","confidence":0.4}]}"#,
        "\n"
    );

    #[test]
    fn jumps_use_matching_positions_and_the_display_clock_even_out_of_order() {
        let mut feed = Feed::begin_snapshot(FIRST).expect("first rows");
        feed.append_snapshot(MORE).expect("remaining rows");
        feed.rows[1].elapsed = 7_200_540;
        feed.rows[2].elapsed = 6000;
        let visible = &[1, 2];
        assert_eq!(feed.target(visible, " 1 "), Some(0));
        assert_eq!(feed.target(visible, "2"), Some(1));
        assert_eq!(feed.target(visible, "120:00"), Some(0));
        assert_eq!(feed.target(visible, "2:00:00"), Some(0));
        assert_eq!(feed.target(visible, "00:08"), Some(1));
        assert_eq!(feed.target(&[0, 2], "0:07"), Some(1));
        assert_eq!(feed.target(&[0, 2], "0:08"), Some(0));
        assert_eq!(feed.target(&[], "1:30"), None);
        for bad in [
            "",
            "0",
            "3",
            "-1",
            "2:1",
            "0:60",
            "1:60:00",
            ":20",
            "1:+5",
            "1:00:03:00",
            "18446744073709551615:00",
        ] {
            assert_eq!(feed.target(visible, bad), None, "{bad}");
        }
    }

    #[test]
    fn streaming_keeps_filtered_positions_and_rejects_partial_batches() {
        let mut feed = Feed::begin_snapshot(FIRST).expect("first rows");
        let mut matches: Vec<_> = feed
            .matching(0, &Query::compile("sam").expect("query"), "ic")
            .collect();
        assert_eq!(matches, [0]);
        assert!(feed.append_snapshot(MORE.trim_end()).is_none());
        assert!(
            feed.append_snapshot(&MORE.replace("\"seq\":3", "\"seq\":4"))
                .is_none()
        );
        assert!(
            feed.append_snapshot("{\"type\":\"correction\",\"seq\":2,\"ref\":1}\n")
                .is_none()
        );
        assert_eq!(feed.original, FIRST);
        let from = feed.rows.len();
        assert_eq!(from, 1);
        feed.append_snapshot(MORE).expect("next batch");
        matches.extend(feed.matching(from, &Query::compile("sam").expect("query"), "ic"));
        assert_eq!(matches, [0, 2]);
        assert_eq!(
            feed.matching(0, &Query::compile("round").expect("query"), "")
                .collect::<Vec<_>>(),
            [1]
        );
        assert_eq!(feed.rows[0].playback, Some(2200));
        assert!(feed.rows[2].external_audio);
        assert_eq!(feed.original, format!("{FIRST}{MORE}"));
        assert!(Feed::begin_snapshot(BASE).is_none());
        let mut local = Feed::parse(FIRST.into()).expect("local");
        assert!(local.append_snapshot(MORE).is_none());
        assert!(local.attach_confidence(WORDS).is_none());
    }

    #[test]
    fn sparse_words_reopen_with_timing_and_respect_edits_before_and_after_loading() {
        let mut feed = Feed::begin_snapshot(&format!("{FIRST}{MORE}")).expect("snapshot");
        assert_eq!(feed.edit(0, "Leo", "", "Élan  here", "ooc"), Some(true));
        assert_eq!(feed.edit(2, "Sam", "", "Now.", "ic"), Some(true));
        assert!(feed.append_snapshot(MORE).is_none());
        feed.attach_confidence(WORDS).expect("aligned records");
        assert!(feed.attach_confidence(WORDS).is_none());
        assert_eq!(feed.rows[0].fields.mean, Some(0.3));
        assert_eq!(feed.rows[2].fields.mean, None);
        assert_eq!(feed.rows[0].uncertain.len(), 1);
        assert!(feed.rows[2].uncertain.is_empty());
        let saved: Value = serde_json::from_str(feed.original.lines().next().expect("first"))
            .expect("saved words");
        assert_eq!(saved["words"][0]["start_ms"], 40);
        let reopened = Feed::parse(feed.original.clone()).expect("saved copy");
        assert_eq!(reopened.rows[0].speaker, "Leo");
        assert_eq!(reopened.rows[0].uncertain[0].alternatives, ["Elin"]);
        assert_eq!(reopened.rows[0].uncertain[0].range, 0.."Élan".len());
        assert_eq!(reopened.rows[2].text, "Now.");
        assert!(reopened.rows[2].uncertain.is_empty());
        assert_eq!(feed.edit(0, "Leo", "", "Elin here", "ooc"), Some(true));
        assert!(feed.rows[0].uncertain.is_empty());
        let reopened = Feed::parse(feed.original).expect("edited copy");
        assert!(reopened.rows[0].uncertain.is_empty());
    }

    #[test]
    fn unknown_scores_do_not_hide_neighbouring_words_or_count_as_zero() {
        let mut feed = Feed::begin_snapshot(FIRST).expect("snapshot");
        let data = concat!(
            r#"{"seq":1,"words":[{"text":"Élan","confidence":0.3},{"text":"here","confidence":null}]}"#,
            "\n"
        );
        feed.attach_confidence(data).expect("partial scores");
        assert_eq!(feed.rows[0].uncertain.len(), 1);
        assert_eq!(feed.rows[0].fields.mean, Some(0.3));
        let reopened = Feed::parse(feed.original).expect("reopen");
        assert_eq!(reopened.rows[0].fields.mean, Some(0.3));
    }

    #[test]
    fn invalid_words_leave_the_snapshot_available_for_retry_or_download() {
        let input = format!("{FIRST}{MORE}");
        let mut feed = Feed::begin_snapshot(&input).expect("snapshot");
        for bad in [
            WORDS.trim_end().to_owned(),
            WORDS.replace("Then.", "Wrong"),
            WORDS.replace("0.4", "1.1"),
            WORDS.replace("\"seq\":3", "\"seq\":1"),
            WORDS.replace("\"seq\":3", "\"seq\":2"),
            WORDS.replace("\"seq\":3", "\"seq\":4"),
        ] {
            assert!(feed.attach_confidence(&bad).is_none());
            assert!(feed.rows[0].uncertain.is_empty());
            assert_eq!(feed.original, input);
        }
        feed.attach_confidence(WORDS).expect("retry");
        assert_eq!(feed.rows[2].uncertain[0].confidence, 0.4);
    }

    #[test]
    fn snapshot_and_enriched_copy_share_the_local_file_limit() {
        let mut feed = Feed::begin_snapshot(&format!("{FIRST}{MORE}")).expect("snapshot");
        // Pad a row without confidence data, keeping the JSONL well formed.
        feed.original.pop();
        feed.original.extend(std::iter::repeat_n(
            ' ',
            MAX_BYTES - feed.original.len() - 1,
        ));
        feed.original.push('\n');
        assert!(
            feed.append_snapshot(&FIRST.replace("\"seq\":1", "\"seq\":4"))
                .is_none()
        );
        assert!(
            feed.attach_confidence(WORDS.split_inclusive('\n').next().expect("first"))
                .is_none()
        );
        assert_eq!(feed.original.len(), MAX_BYTES);
        assert!(feed.rows[0].uncertain.is_empty());
    }

    #[test]
    fn edits_preserve_original_data_and_offsets() {
        let mut feed = Feed::parse(BASE.into()).expect("feed");
        let first = &feed.rows[0];
        assert_eq!(&first.text[first.uncertain[0].range.clone()], "Élan");
        assert_eq!(first.uncertain[0].alternatives, ["Elin"]);
        assert_eq!(first.uncertain[0].confidence, 0.3);
        assert_eq!(first.playback, Some(2200));
        assert_eq!(
            feed.matching(0, &Query::compile("mara").expect("query"), "unclassified")
                .next(),
            Some(0)
        );
        assert_eq!(feed.edit(0, "Sam", "", "Elin here", "ic"), Some(true));
        assert_eq!(feed.edit(0, "Sam", "", "Elin here", "ic"), Some(false));
        assert!(feed.original.starts_with(BASE));
        let loaded = Feed::parse(feed.original).expect("reopen");
        assert_eq!(loaded.rows[0].actor, "");
        assert_eq!(loaded.rows[0].playback, Some(2200));
        assert_eq!(
            loaded
                .matching(0, &Query::compile("elin").expect("query"), "ic")
                .next(),
            Some(0)
        );
        assert!(loaded.rows[0].uncertain.is_empty());
    }

    #[test]
    fn anchors_merges_events_and_invalid_input() {
        let records = [
            json!({"seq":3,"type":"correction","manual":1,"after":1,"after_type":"seq","speaker":"A","text":"First"}),
            json!({"seq":4,"type":"correction","manual":2,"after":1,"after_type":"manual","speaker":"B","text":"Nested"}),
            json!({"seq":5,"type":"correction","ref":1,"merged_refs":[2],"text":"Joined"}),
            json!({"seq":6,"type":"foundry","start_ms":8900,"foundry":{"user":"Reader","text":"Round 1"}}),
        ];
        let mut input = BASE.to_owned();
        for record in records {
            input.push_str(&format!("{record}\n"));
        }
        let mut feed = Feed::parse(input.clone()).expect("nested");
        assert_eq!(
            feed.rows
                .iter()
                .map(|r| r.text.as_str())
                .collect::<Vec<_>>(),
            ["Joined", "First", "Nested", "Round 1"]
        );
        assert_eq!(feed.rows[2].playback, Some(2200));
        assert_eq!(feed.edit(3, "A", "", "No", "ic"), None);
        assert!(Feed::parse(input.trim_end().into()).is_none());
        assert!(Feed::parse(input.replace("\"ref\":1", "\"ref\":127")).is_none());
        assert!(Feed::parse(input.replace("\"after\":1", "\"after\":127")).is_none());
    }
}
