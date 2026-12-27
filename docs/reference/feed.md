# Read the live JSONL feed

Power Word Quill creates `<Transcript_Path>/<Campaign_Name>/<session-UUID>.jsonl` when a session starts. Use **Transcript actions → Show JSONL in Finder** to reveal the selected or active file. The feed is UTF-8 with one JSON object and a newline per record. Readers can open it simultaneously and process each complete line as it arrives.

When you reopen a campaign, PWQ checks for missing or interrupted feeds in the background. Recovery preserves an existing matching prefix and finishes a partial last record only when its bytes agree with the journal. A conflicting feed stays untouched. If recovery reports a conflict, back up both files before investigating. Live publication continues independently while earlier sessions recover.

If the system clock moved backwards, a saved record may still be scheduled for the future. PWQ publishes the eligible prefix and holds the rest in order until that time. You can quit during an extended delay. Reopening the campaign resumes recovery from its journal.

## Speech and corrections

```json
{"seq":1,"type":"speech","start_ms":12400,"end_ms":16100,"speaker":"Taylor","actor":null,"text":"When did you first see the lighthouse?"}
{"seq":2,"type":"correction","ref":1,"actor":"Marigold"}
{"seq":3,"type":"correction","ref":1,"text":"When did you see the lighthouse?"}
```

`seq` starts at 1 in each file and increases with every record. The capture start is time zero for `start_ms` and `end_ms`. Speech becomes eligible to append three seconds after it appears in Power Word Quill.

A correction points to the original speech sequence in `ref` and contains the fields that changed. The single-entry editor and a revision restore can change multiple fields together. A correction waits for any earlier records to publish in sequence. Overlapping speech includes `speaker_durations_ms` in the original speech record, then emits a speaker correction for the longest observed duration. Clearing an actor emits `"actor":null`. Consumers should apply corrections in sequence.

The optional speech or manual insertion field `tag` is one of `ic`, `ooc`, `narration`, `rules`, `table` or `unclassified`. A missing initial value means `unclassified`. Keep the existing value if a correction omits it. For example, `{"seq":4,"type":"correction","ref":1,"tag":"ic"}` classifies the first line. A cascading change appends a separate correction for each changed entry.

After a pause, use `recording_offset_ms` rather than elapsed wall time for playback. On merged entries, `recording_offset_ms` gives the playback position in the merged audio or, when `audio_session_id` is present, the named source session’s recording.

## Word timing and waveform edits

An optional `words` array carries `text`, `start_ms`, `end_ms` and `confidence` (0–1) for each word. Optional `alternatives` contains decoder candidates for that word, including punctuation. A word marked `corrected: true` retains the original confidence for provenance. Omit it from current confidence calculations. A selected replacement retains timing and clears that word’s choices. Older entries can omit both fields. Nested word times are relative to the entry. Add the recording offset to seek. Clear previous alignment on text changes without replacement words or when `words` is empty.

A trim appends a correction. A split appends a correction for the left portion and a manual insertion for the right. In both cases `timeline_ms` is elapsed time from session start, `duration_ms` is clip length, and `recording_offset_ms` is playback time. Apply these fields when present. Existing sequence numbers never move. For example, splitting the revised line above after 1.6 seconds could produce the following pair in a session with no pauses.

```jsonl
{"seq":4,"type":"correction","ref":1,"edit_source":"Split","text":"When did you","timeline_ms":12400,"duration_ms":1600,"recording_offset_ms":12400,"words":[]}
{"seq":5,"type":"correction","manual":1,"after_type":"seq","after":1,"edit_source":"Split","speaker":"Taylor","actor":"Marigold","text":"see the lighthouse?","timeline_ms":14000,"duration_ms":2100,"recording_offset_ms":14000}
```

Deferred mode publishes speech after capture using the original timestamps. Hybrid publishes live. Unaccepted second-pass suggestions produce no records.

## Foundry events

A Foundry event uses the next sequence and one point in time. Encounter markers use `foundry.kind` values `encounter_start`, `round`, `turn` and `encounter_end`. The nested `token` is the visible tabletop character name. It is unrelated to authentication. Consumers can anchor a manual insert after a Foundry sequence. Corrections cannot change the event.

When a public roll has one kept d20, `foundry.d20` is its face and `foundry.total` is the reported result. The optional `foundry.dieStyle` stores the die’s surface (`body`), optional digit (`label`) and optional `edge` as packed 24-bit RGB integers. See [event colours](../foundry/events.md).

```json
{"seq":4,"type":"foundry","start_ms":23500,"recording_offset_ms":19500,"foundry":{"id":"msg17","kind":"hero_point","user":"Taylor","token":"Marigold","text":"Reroll with Hero Point · 17","total":17}}
```

## Merges and manual entries

<!-- coderabbit-ai-generated:v1 -->

<!-- coderabbit-ai-generated-section:v1:52a82070ee5384650776fd6cc0a2f96c79218141da2258518f94acb096347dfc -->

A transcript merge appends one correction to the first entry with the joined text, `merged_refs` (the other entries’ original sequence numbers) and `merged_duration_ms`. Keep the original entries for replay. Apply manual insertions before hiding merged children. Each new list replaces the previous list for that anchor. An empty list restores the original timing and releases its children. Corrections can include an `edit_source` label. Nested merges are supported, but after applying all corrections each fragment can belong directly to only one merge. ZIP import and archive replay reject conflicting active groups.

<!-- /coderabbit-ai-generated:v1 -->

Editing an older session creates its feed on demand. For entries captured before durations were stored, the end and start timestamps are the same. The JSONL feed is a separate output file from the transcript archive managed by the Bin.

Manual entries append a `correction` with a new `seq`, a per-session `manual` number, and an `after` reference. Use `after_type: "seq"` for an original speech or Foundry sequence and `after_type: "manual"` for an earlier manual entry. Render the new row directly after its target. A later edit to that row uses `ref` pointing to the manual insertion's `seq`. Existing speech sequence numbers and recording offsets keep their original values.

## Replay a feed safely

1. Keep a cursor per session. Decode complete newline-terminated objects. Wait for the next read if the final line is incomplete.
2. Index original entries by sequence. Apply a correction only to the fields it contains. An explicit null actor clears the actor. A correction that omits the actor leaves it alone.
3. Track manual numbers separately. Insert a manual entry at its anchor in the displayed list, even though it was published later. Ignore hidden merge children when displaying the list.
4. Seek using the source recording ID and explicit recording offset when present. Breaks make wall time diverge from playback time.
5. Treat the feed as output. Editing it externally can prevent subsequent publication. [Binning a whole session](../guide/library.md) can withdraw the file. Individual entry removal leaves published history intact.

For example, append these records to the sample above. Sequence 5 appears after speech 1. Sequence 6 follows manual entry 1, and sequence 7 edits sequence 5 in place.

```jsonl
{"seq":5,"type":"correction","manual":1,"after_type":"seq","after":1,"speaker":"Discord speaker","actor":null,"text":""}
{"seq":6,"type":"correction","manual":2,"after_type":"manual","after":1,"speaker":"Sam","actor":"Finch","text":"At the pier."}
{"seq":7,"type":"correction","ref":5,"speaker":"Alex","text":"Where did you find it?"}
```
