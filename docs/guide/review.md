# Review Queue and Rewhisper

Open **Review Queue** in Sessions to give the queue the main pane. Select an issue to check its context. Use **View in transcript** and the return bar to investigate a line without starting the review over.

[![Review Queue with the selected entry and the surrounding dialogue side by side.](../images/review.png)](../images/review.png)

**Review Queue.** Open the queue for the current session or All Sessions. Local language analysis flags likely transcription and attribution issues using the campaign roster, actor names, references and nearby dialogue. Automatic campaign term spelling checks may skip long words or stop offering suggestions after checking many candidates. A [session guest](campaigns.md#aliases-and-session-guests) is recognised for that recording only. Low confidence, overlap and other issues still appear. For a suggested campaign term, use **✓** to apply the displayed replacement or **×** to keep the original. Either choice marks the current version reviewed. Only accepting writes a text correction to JSONL. Other flags still need manual review. Double-click an entry to edit. Saved reviews leave the queue and advance playback when the top entry is resolved. Refresh to include new live entries. The queue and main player share the same recording and position. **Jump to** beside playback takes you to the corresponding entry.

## Exchange corrections offline

Two people with copies of the same session can review a line without a server. In the entry editor, change the text, speaker, actor or classification and choose **Save correction file…**. Close the editor without saving locally to leave your transcript unchanged. Use a new filename each time.

Send the `.pwq-change.json` file privately. It includes the proposed values in plain text, the entry and session IDs and a fingerprint of the original entry. It carries no audio. Anyone can create a proposal, so verify who sent it.

<!-- coderabbit-ai-generated:v1 -->

<!-- coderabbit-ai-generated-section:v1:2ea58ec33c23f9dad6dd95ad9944872555270871b42efb3dde640215a3a4b473 -->

In **Sessions → … → Review correction files**, choose up to 64 files. Listen to the entry and compare the current values with the proposed values. Turn off any fields you want to keep unchanged. For example, accept a corrected name while keeping the original wording. **Accept** records all selected fields in one undoable revision of that entry. If another file targets the same line, the first accepted change makes that earlier proposal stale. **Reject** skips it. Closing the review leaves the remaining files unapplied. If the campaign or archive folder changes, reopen the files to review them in the new location. A changed, missing or binned entry needs a fresh review. Unlock a completed session before applying changes.

<!-- /coderabbit-ai-generated:v1 -->

## Inspect confidence

Enable **… → Show confidence** in the transcript toolbar or **Settings → General → Accessibility → Show confidence**. The setting starts off. Older entries without word data have no score.

- A blue wavy underline marks a word below 65% in the transcript, queue or batch suggestion. Its colour adapts to the selected vision preset. Hover for the score and click to see alternatives recorded by the local decoder. Use **Edit manually…** if none fit. Some words are made from smaller tokens that cannot safely be exchanged on their own.
- Selecting an alternative in the transcript or Review Queue saves a correction. Undo and Redo preserve word timings. In a batch suggestion it changes only the draft until you accept it. The waveform word strip still seeks to the word when clicked.
- The Whisper percentage averages words that still have decoder scores. A corrected word no longer contributes. A high score can still accompany the wrong spelling or name.
- In the transcript or Review Queue, hover over the score for the counts of scored, uncertain and corrected words. Inspect the separate speaker and actor evidence, including up to five speakers by recorded activity time and the actor’s membership of the session cast. The roster, default actor and competing speaker durations can help explain a flag. Several voices in one phrase may indicate overlap or a rapid exchange. Hover over a reference chip to see whether a heading, identifier, broader section or ambiguous key matched. None of these signals changes the Whisper score.

## Prioritise the queue

Use **All issues** to narrow the list to low transcription confidence, speaker, actor, references, overlapping speech or wording and spelling. The low-confidence filter uses the entry average below 65%, so a single underlined word may appear outside that filter. One entry can have several issues.

Choose **Oldest first**, **Lowest confidence first** or **Highest confidence first**. Both confidence orders put unknown scores last. The remaining time estimate uses the visible entries’ audio durations plus five seconds each to decide. When the duration is missing, the estimate uses 0.4 seconds per word. Filtering hides other findings and leaves their review status unchanged.

## Review a batch

After recording, choose **Transcript actions (…) → Rewhisper session** for a specific session. For a smaller pass, use the ear in Multi-Select or beside a chapter or scene, or Shift-drag on the [waveform](playback.md#edit-on-the-waveform) and choose **Rewhisper range**. Hybrid begins the session pass automatically.

**Rewhisper range** uses the selected recording time down to whole milliseconds. If you select part of a line, only complete words inside that selection are eligible. A cut through a word moves the boundary inward. PWQ skips ambiguous or missing timings and reports the number of affected entries. Select the entire line or use its ear icon to review older untimed text. Partial reviews leave the surrounding words, their timings and the entry’s attribution in place. Review the whole proposed line before accepting it. Undo and Redo apply to accepted replacements.

The local pass skips manual inserts and edits, reviewed versions, merged groups, binned entries and Foundry events. **Cancel** stops the scan between clips.

- **Listen** with the play icon. For replacements, playback starts at the original entry or at the start of the reviewed portion. For recovered speech, playback starts near the detected voice in the gap. The displayed time follows the same position.
- **Correct a suggestion** by double-clicking the proposed text or focusing it with Tab and pressing Enter. The transcript editor lets you change the speaker, actor, classification and text together. Choose a speaker from the campaign roster or that session’s guest list and an actor from the campaign defaults or that session’s **Current Actors**, or choose **No actor**. **Suggest classification** uses the draft. Choose **Save suggestion** or use your configured Enter or Shift+Enter shortcut. The changes stay in the queue until you approve them.
- **Accept** updates only the proposed entry. **Review recovered speech** opens your saved draft for a final check. **Add Entry** inserts it at the recovered audio position. Cancelling either dialog keeps the last saved suggestion in the queue. Reject skips one proposal. The × dismisses all remaining suggestions.

PWQ saves pending suggestions privately in each session package and checks the original entries before restoring them. A suggestion with a changed source is skipped.

## Learn spellings for one campaign

Enable **Learn from corrections** in Campaign Settings. If you correct “Silver Shore” to “Silvershore” in two separate entries, the local Review Queue can suggest that spelling elsewhere. You still decide whether to change each line.

- To teach a pronunciation directly, enter what the transcript usually shows in **Heard as** and the spelling you want in **Preferred spelling**. For example, enter “Show Vahn” and “Siobhan”. Use up to three words on each side, press **+** and save the campaign. These pairs can produce review suggestions immediately. A dismissal removes the initial preference until independent edits support it or you forget the rule and add it again.
- The single-entry editor learns short spelling changes of up to three words. Each transcript entry contributes at most one example. Two explicit approvals in the local queue count as much as one independent edit. A dismissal offsets one edit. Competing replacements suspend suggestions for that spelling.
- The **Spelling score** ranks suggestions. It increases with supporting examples and decreases after dismissals. The queue gives extra weight to the session cast, actors and dialogue within a minute of the line, campaign terms and active references. A chapter or scene marker starts a new context for nearby dialogue. Actors assigned within that marked scene also help rank suggestions beyond the one-minute window. The score is separate from Whisper's audio confidence.
- Exact matches take priority. A close English sound-alike also needs support from nearby speech or a scene participant. An unfamiliar word alone is insufficient.

Expand **Learned spellings** to inspect the five columns. Hover over each indicator for its meaning. Lists longer than four rows scroll independently.

| Indicator | Meaning |
| --- | --- |
| Wand | Independent transcript corrections supporting this spelling |
| Accepted | Review Queue suggestions you approved for this spelling |
| Dismissed | Times you chose to keep the original wording |
| Status | Active spellings can generate suggestions. Inactive spellings need more evidence, have competing replacements or have learning turned off. Paused spellings retain their history. |
| Percentage | Spelling score based on support for the correction |

Pause a rule to keep its examples, resume it later, remove a pair or choose **Forget all**. Save the campaign to apply changes. Disabling learning keeps existing examples and stops collecting and suggesting learned spellings.

The local campaign file `learned-corrections.json` stores short spelling pairs and entry identifiers. Learning never trains Whisper or sends examples to a provider. Forgetting examples leaves previously approved transcript edits intact.

## Listen to one line again

Finish capture first. On a line with saved audio, choose the ear icon between Edit and Revision History. Rewhisper uses the mapped clip and up to one minute of unbinned dialogue on each side from the same session. The first pass uses audio alone. The next two can use context. If the second pass appears to repeat the supplied dialogue, the third checks the audio alone so the same prompt cannot supply two matching votes. It filters implausible outputs, prefers agreement and uses confidence to resolve disagreements.

Rewhisper automatically divides long entries into windows of at most 30 seconds, including during batch and Solo review. You receive one proposal for the whole entry, even if a merge removed its original word timings. If part of the recording is missing or a spoken window cannot be decoded reliably, Rewhisper skips the replacement to protect the original text.

A reliable replacement can update the entry. Use **Revision History** to check the change. For a continuous gap before the next entry, Power Word Quill checks up to eight seconds of mixed audio for speech locally. Only audio around detected speech goes to Whisper, without written context. Very quiet or brief replies can still be missed. Review the separate draft and assign its speaker before inserting it. For supported [in-person recordings](table.md), directional processing can help isolate the selected seat during overlap. It leaves playback audio unchanged.

## Review one imported speaker

For a session with [separate speaker tracks](playback.md), choose a speaker in **All tracks** and open **Transcript actions (…) → Rewhisper · Solo**. This reviews eligible Discord entries with that speaker label using only the chosen recording input. Silent sections, manual edits and reviewed lines are skipped. The original recording clock and any pause offsets are preserved. Each proposed change needs your approval.

Choose **Rewhisper session** instead to include other speakers and search for missed dialogue in gaps.

## Ask a model for a second opinion

Choose **Review session** in the queue. Check [provider scope, estimates and review batches](../assistant/overview.md) before sending anything. A suggested edit only changes the transcript when you accept it.

## Session statistics

Select one session, then choose **Transcript actions (…) → Session statistics**. Switch between **Speakers** and **Actors**. Bars show each person's share of all saved words, counted by splitting at whitespace. Unassigned speech appears in the total even if there is no actor. The report also counts classifications and lists Foundry events separately.

**Turn timing** groups adjacent or overlapping lines from the same speaker on the same recording into one turn. A split in the transcript therefore won’t add a turn. This view uses explicit recording positions and positive durations. It lists unidentified entries and missing timing separately. A merged session can reference several recordings, each with its own clock.

[![Turn timing with speech durations, starts during another person’s speech and possible cut-ins](../images/turn-timing.png)](../images/turn-timing.png)

**Starts during speech** counts turns that begin while another speaker is still talking. A **possible cut-in** is a more specific timing pattern. The first speaker has already spoken for at least 250 ms, both speak for at least 250 ms and the second continues for at least 250 ms after the first stops. This can also happen during a friendly exchange. Simultaneous starts have no direction. The timing estimate cannot establish intent or recover a voice that was never transcribed.

When a session includes recorded Foundry d20 faces, choose **D20 rolls** to compare the number of kept dice, their mean, natural ones and natural twenties. Matching Foundry display names share a row. A check with a 17 on the die and a +3 bonus counts as a 17. A discarded 20 adds nothing to the tally. Older events with totals alone cannot establish what the die showed.

Search filters do not affect this snapshot. It includes saved corrections and excludes binned entries. Reopen the report to refresh it. Speech time sums entries with known durations and can overlap. A dash means timing is unavailable. **Overlap** counts entries with multiple recorded speaker labels. It cannot establish who interrupted whom. Everything is calculated locally, even with the Assistant disabled.
