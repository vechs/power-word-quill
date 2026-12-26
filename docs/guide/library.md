# Manage, merge and transfer sessions

## Session actions

- **Rename a session.** Select a session, then click the **Rename session** pencil beside the session picker. Clear the name and save to restore the original date or merge title. Names follow sessions through the Bin and ZIP transfers. Changing a name keeps the session ID, JSONL filename, sort order and playback positions intact.
- **Move a session to the Bin.** Use the bin icon beside a finished session in the session picker. Check the session name and confirm **Move to Bin**, or cancel with **Escape**. Open **Bin** on the transcript toolbar and choose **Restore session** to put a session back in the history. Binning an entire session immediately withdraws its public JSONL. The Bin keeps its exact bytes, highlights, notes and recording until you restore or empty it. Restore puts the file back and resumes publication. Binning individual entries preserves the public feed.
- **Empty the Bin.** Confirming **Empty** permanently removes all binned entries and sessions in this campaign from Power Word Quill. For individual entries, published JSONL and the underlying recording remain intact. Their words can still appear in the complete JSONL included in ZIP exports. For whole sessions the feed and session files are deleted. Audio still used by a surviving text-only merge is kept. This action cannot be undone.
- **Merge sessions.** Choose **Merge** beside **Sessions**, name the new session and select at least two source sessions. Select **Merge audio** to join their recordings in capture order, with gaps between sessions removed. The new session keeps original entry timestamps and uses the latest original transcription date for sorting. It appears above regular sessions from that date. The originals stay in the campaign. Merging separate tracks preserves both sources, with silence on Discord during microphone-only sections. Merging only microphone recordings keeps just the microphone. Including an older mixed-only source produces a mixed-only recording. A text-only merge can still play entries from their source recordings.

## Export transcripts and audio

Choose a session or **All sessions**. Open **Export** (the up arrow between **…** and **Bin**) and choose a format. Standard transcript exports include the current text of all non-binned entries in that scope, even if you have a search open. Clear the search to check what you’re sharing.

| Choose | What you get |
| --- | --- |
| **Open in Browser** | [Review one finished session in a browser](#share-one-session-in-a-browser), with optional audio. |
| **Export to ZIP** | A [transfer archive](#transfer-sessions-between-computers) with session data, history and available recordings. |
| [**Export to File**](#export-to-file) | A transcript in Markdown, plain text, CSV, PDF or standalone HTML. |
| [**Export to Subtitle**](#export-to-subtitle) | **SRT (.srt)** or **WebVTT (.vtt)** subtitles with speaker names. |
| [**Export Audio**](#export-audio) | A mixed WAV of the full recording, selected clips, a named chapter or a copy with a muted range. |

**Before sharing audio**, finish recording and let pending writes complete. Binning transcript entries leaves the original sound intact. Audio exports can include hidden conversations or other voices speaking at the same time.

### Export to File

- **Markdown (.md)** includes timestamps, speakers, highlights and linked reference excerpts. Save it anywhere, including a vault, independently of Curate.
- **Plain text (.txt)** gives you a readable transcript with session headings.
- **CSV (.csv)** includes session, entry and recording IDs, timestamps, playback offsets and durations in milliseconds, sources, speakers, actors, tags and dialogue. The file uses UTF-8 and prefixes potential spreadsheet formulas with an apostrophe.
- **PDF (.pdf)** creates a paginated, searchable transcript. For uncommon scripts, install an embeddable font that covers the characters before exporting. If a character is missing or the script needs complex text shaping, try HTML instead.
- **HTML transcript** and **HTML transcript with audio** create searchable offline pages. Recipients can open the saved file after you close Power Word Quill.

An HTML page with audio contains the complete referenced recordings as embedded MP3s. For long campaigns, export one session at a time to keep the page within browser memory limits.

#### Review a copy before sharing

Choose **Export to File → Player copy (.txt)** to include speaker and actor labels, or **Public copy (.txt)** to replace speaker labels with numbers and omit actor labels. Each public copy starts its own numbering. Both include only the current dialogue. They leave out binned entries, Foundry events, timestamps, IDs, notes, highlights, references, edit history and audio.

1. Finish recording. Choose one session to include its whole transcript, or Shift-click to select specific entries. In **All sessions** a selection is required. Search filters alone do not limit the copy.
2. Review each page and edit the text directly. **Check for names and secrets in the dialogue itself.** Numbered labels alone cannot anonymise spoken details. Use **Previous** to revisit a page.
3. Choose **Save copy** on the final page and pick a new filename. Nothing is uploaded. Your original stays unchanged. If the included text changes while you review, reopen the preview before saving.

### Export to Subtitle

Both formats follow the recording clock so pauses don’t move the cues. **All sessions** and text-only merges produce a ZIP with separate subtitle files for the source recordings. For older entries with no duration, cues last until the next cue or up to three seconds.

### Export Audio

- **Full recording** uses one session. Select a specific session in the picker first.
- **Selected clips** uses entries selected with Shift-click, or a selected segment in the waveform when no entries are selected. One clip produces a WAV. Multiple clips produce a ZIP of individual WAVs. For older entries without a duration, clips run up to five seconds or until the next entry from that source.
- **Mute range in copy (.wav)** silences one interval across all voices in a finished session. Shift-drag on the waveform, choose the export, check the start and end times, then choose **Save copy** and a new filename. The WAV keeps the original timing. Everything outside the interval remains audible, including binned dialogue. Listen to the saved copy before sharing. This requires a session with its own recording. For a text-only merge, select a source session.
- Choose a **Chapter** by name to start at its marker and stop at the next chapter or the recording’s end. Scenes don’t interrupt chapters. Add chapter markers under **Curate**.

## Obsidian notes when emptying the Bin

In the GPUI desktop, open **Bin → Empty** in a campaign with a linked vault. Choose an action for each whole session before confirming **Permanently empty bin**. Individual transcript entries never trigger a note action. Shared subject pages under Generated stay in place. **Cancel** leaves everything in place.

| Choice | Effect on that session’s notes |
| --- | --- |
| **Keep** (default) | Leave both notes where they are, even if the vault is offline. |
| **Archive** | Move matching notes to `Archived/` at the vault root as `generated-<session-uuid>.md` and `player-<session-uuid>.md`. |
| **Delete** | Permanently remove both matching notes, including your own writing in Player Notes. |

Power Word Quill checks the session UUID in Markdown frontmatter under `Power Word Quill/Sessions/`, the legacy `Call Notes/Sessions/` and `Player Notes/Sessions/`. Files without a matching ID stay in place. Duplicate matches or an existing archive destination stop the operation. Choose **Keep** or resolve the conflict and retry. Archive preserves the file contents exactly, so embedded links to the old locations may need updating. The vault index skips `Archived/`.

## Share one session in a browser

1. Select one finished session. Choose **Export → Open in Browser → Transcript only** to open it on this computer. Choose **Transcript with audio** if you want clickable timestamps with playback. The browser opens immediately. You can read the first entries and play shared audio while the rest loads. Current recordings stream on demand. Older recordings may need time to decode on the first play.
2. To share with other devices, choose **Open in Browser → Local network** and select a transcript option there. Click **Copy link** and send it privately. Keep PWQ running with that session selected. **Open in Browser** reopens the same link.
3. Use the [browser editor](../development/browser.md) for [Advanced Search](search.md#search-in-a-browser), confidence and editing. Editing unlocks when the full transcript arrives. Keep the share running for searches, the first edit, **Confidence** and **Save copy**. Saving downloads an independent JSONL file with your edits and available word timings. If timing data is unavailable, you can choose to save without it.
4. Click **Stop sharing** to revoke the link. Starting a new share, switching sessions or campaigns, or closing PWQ also stops the server. Recipients can still have loaded or downloaded copies.

The editor shows a snapshot of the session when sharing began. It includes current entries and excludes the Bin and previous revisions. Search filters do not restrict it. Restart sharing to reflect subsequent changes. The transcript limit is 32 MiB. Audio streams separately and includes complete referenced recordings, including speech that you hid in the transcript.

!!! warning "Use a trusted network"
    Local network sharing uses unencrypted HTTP. Anyone who obtains the link and can reach this computer can access the session. Use it only on a trusted private network. Avoid public Wi-Fi and port forwarding. VPNs, firewalls and Wi-Fi client isolation can prevent another device from connecting.

## Transfer sessions between computers

1. Finish recording and let pending JSONL writes complete. Choose one session or **All sessions** in the campaign.
2. Choose **Export → Export to ZIP**.
3. Send the intact ZIP to the other computer. On that computer, choose **Transcript actions (…) → Import from ZIP** and select the file. No existing campaign is required.

Power Word Quill opens a new campaign under the configured transcript folder. If the name is taken, the new copy gets a suffix such as ` (2)`. Importing again keeps both copies, including edits made on the destination computer.

To listen without Power Word Quill, unzip the archive and open the mixed recording in the session’s audio folder. When available, the same folder contains `recording.microphone.wav` and `recording.discord.wav` for independent playback or editing. Both tracks start on the same timeline. Import restores the source tracks and omits the temporary export mix. Previously saved mixes are preserved. Capture warnings, vault paths and AI spending and progress records stay on the original computer.

New ZIPs include per-session Markdown and JSONL, original recordings and a versioned `call-notes.json` index. The index preserves chapters, scenes, legacy notes, session names, dates, speakers, actors, highlights, review status, manual insertions, corrections and playback positions. Text-only merges carry their source recordings without adding the source sessions to the picker. The receiving computer displays timestamps in its local time zone.

**Before sharing**, remember that even a single-session ZIP includes the campaign roster, actor groups, full extracted reference text (including inactive documents), legacy session notes, recordings and published JSONL history. Hidden or permanently removed entries can still appear in that history or audio. API keys, assistant conversations, device preferences and unrelated sessions are excluded.

Older ZIPs can restore speech, edits and available audio from their JSONL and recording files. They lack the index. Power Word Quill uses the ZIP modification time as the session start and infers speakers and actors from the feed. Original dates, hidden-entry status, highlights, campaign settings and some merged playback mappings cannot be recovered reliably. Re-export from the original computer for a complete transfer.

[How corrections appear in JSONL](../reference/feed.md) · [What a ZIP can reveal](../reference/privacy.md)
