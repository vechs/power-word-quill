# Manage, merge and transfer sessions

## Session actions

- **Rename a session.** Select a session, then click the **Rename session** pencil beside the session picker. Clear the name and save to restore the original date or merge title. Names follow sessions through the Bin and ZIP transfers. Changing a name keeps the session ID, JSONL filename, sort order and playback positions intact.
- **Move a session to the Bin.** Use the bin icon beside a finished session in the session picker. Check the session name and confirm **Move to Bin**, or cancel with **Escape**. Open **Bin** on the transcript toolbar and choose **Restore session** to put a session back in the history. Binning an entire session immediately withdraws its public JSONL. The Bin keeps its exact bytes, highlights, notes and recording until you restore or empty it. Restore puts the file back and resumes publication. Binning individual entries preserves the public feed.
- **Empty the Bin.** Confirming **Empty** permanently removes all binned entries and sessions in this campaign from Power Word Quill. For individual entries, published JSONL and the underlying recording remain intact. Their words can still appear in the complete JSONL included in ZIP exports. For whole sessions the feed and session files are deleted. Audio still used by a surviving text-only merge is kept. This action cannot be undone.
- **Merge sessions.** Choose **Merge** beside **Sessions**, name the new session and select at least two source sessions. Select **Merge audio** to join their recordings in capture order, with gaps between sessions removed. The new session keeps original entry timestamps and uses the latest original transcription date for sorting. It appears above regular sessions from that date. The originals stay in the campaign. Merging separate tracks preserves both sources, with silence on Discord during microphone-only sections. Merging only microphone recordings keeps just the microphone. Including an older mixed-only source produces a mixed-only recording. A text-only merge can still play entries from their source recordings.
- **Export to Obsidian Markdown.** Choose a specific session or **All sessions**, then select **Transcript actions → Export to Obsidian Markdown**. Save the Markdown file in your Obsidian vault. The export includes every entry in the selected sessions, with timestamps, speaker names, audio sources, and links to cited reference excerpts in the same note. The search field filters the view.

## Obsidian notes when emptying the Bin

In the GPUI desktop, open **Bin → Empty** in a campaign with a linked vault. Choose an action for each whole session before confirming **Permanently empty bin**. Individual transcript entries never trigger a note action. Shared subject pages under Generated stay in place. **Cancel** leaves everything in place.

| Choice | Effect on that session’s notes |
| --- | --- |
| **Keep** (default) | Leave both notes where they are, even if the vault is offline. |
| **Archive** | Move matching notes to `Archived/` at the vault root as `generated-<session-uuid>.md` and `player-<session-uuid>.md`. |
| **Delete** | Permanently remove both matching notes, including your own writing in Player Notes. |

Power Word Quill checks the session UUID in Markdown frontmatter under `Power Word Quill/Sessions/`, the legacy `Call Notes/Sessions/` and `Player Notes/Sessions/`. Files without a matching ID stay in place. Duplicate matches or an existing archive destination stop the operation. Choose **Keep** or resolve the conflict and retry. Archive preserves the file contents exactly, so embedded links to the old locations may need updating. The vault index skips `Archived/`.

## Transfer sessions between computers

1. Finish recording and let pending JSONL writes complete. Choose one session or **All sessions** in the campaign.
2. Open **Transcript actions (…)** beside **Follow live**. Choose **Export to ZIP**.
3. Send the intact ZIP to the other computer. In the same menu on that computer, choose **Import from ZIP** and select the file. No existing campaign is required.

Power Word Quill opens a new campaign under the configured transcript folder. If the name is taken, the new copy gets a suffix such as ` (2)`. Importing again keeps both copies, including edits made on the destination computer.

To listen without Power Word Quill, unzip the archive and open the mixed recording in the session’s audio folder. When available, the same folder contains `recording.microphone.wav` and `recording.discord.wav` for independent playback or editing. Both tracks start on the same timeline. Import restores the source tracks and omits the temporary export mix. Previously saved mixes are preserved. Capture warnings, vault paths and AI spending and progress records stay on the original computer.

New ZIPs include per-session Markdown and JSONL, original recordings and a versioned `call-notes.json` index. The index preserves chapters, scenes, legacy notes, session names, dates, speakers, actors, highlights, review status, manual insertions, corrections and playback positions. Text-only merges carry their source recordings without adding the source sessions to the picker. The receiving computer displays timestamps in its local time zone.

**Before sharing**, remember that even a single-session ZIP includes the campaign roster, actor groups, full extracted reference text (including inactive documents), legacy session notes, recordings and published JSONL history. Hidden or permanently removed entries can still appear in that history or audio. API keys, assistant conversations, device preferences and unrelated sessions are excluded.

Older ZIPs can restore speech, edits and available audio from their JSONL and recording files. They lack the index. Power Word Quill uses the ZIP modification time as the session start and infers speakers and actors from the feed. Original dates, hidden-entry status, highlights, campaign settings and some merged playback mappings cannot be recovered reliably. Re-export from the original computer for a complete transfer.

[How corrections appear in JSONL](../reference/feed.md) · [What a ZIP can reveal](../reference/privacy.md)
