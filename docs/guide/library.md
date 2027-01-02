# Manage, merge and transfer sessions

## Session actions

- **Rename a session.** Select a session, then click the **Rename session** pencil beside the session picker. Clear the name and save to restore the original date or merge title. Names follow sessions through the Bin and ZIP transfers. Changing a name keeps the session ID, JSONL filename, sort order and playback positions intact.
- **Move a session to the Bin.** Use the bin icon beside a finished session in the session picker. Check the session name and confirm **Move to Bin**, or cancel with **Escape**. Open **Bin** on the transcript toolbar and choose **Restore session** to put a session back in the history. Binning an entire session immediately withdraws its public JSONL. The Bin keeps its exact bytes, highlights, notes and recording until you restore or empty it. Restore puts the file back and resumes publication. Binning individual entries preserves the public feed.
- **Empty the Bin.** Confirming **Empty** permanently removes all binned entries and sessions in this campaign from Power Word Quill. For individual entries, published JSONL and the underlying recording remain intact. Their words can still appear in the complete JSONL included in ZIP exports. For whole sessions the feed and session files are deleted. Audio still used by a surviving text-only merge is kept. This action cannot be undone.
- **Merge sessions.** Choose **Merge** beside **Sessions**, name the new session and select at least two source sessions. Select **Merge audio** to join their recordings in capture order, with gaps between sessions removed. The new session keeps original entry timestamps and uses the latest original transcription date for sorting. It appears above regular sessions from that date. The originals stay in the campaign. Merging separate tracks preserves both sources, with silence on Discord during microphone-only sections. Merging only microphone recordings keeps just the microphone. Including an older mixed-only source produces a mixed-only recording. A text-only merge can still play entries from their source recordings.

## Import an existing recording

Use **Transcript actions (…) → Import recording** to add a historical game to the selected campaign. Only use recordings you have permission to import. Check [who can read the campaign](../reference/privacy.md) first. Existing Local Sync and PWQ Server links can include the new session.

1. Add the people you want to identify to the [campaign roster](campaigns.md). Finish any recording or pending saves.
2. Select one or more WAV, FLAC, MP3, AIFF, M4A, MP4, MKV or WebM files with up to 16 audio streams in total. For an authorised [Craig ZIP](#import-a-craig-recording), use its separate import action. Use [Import from ZIP](#transfer-sessions-between-computers) for Power Word Quill transfer archives.
3. Enter the session name and **local start** in 24-hour time, for example `2025-04-21 19:30`. An empty name uses the date. You can include seconds and milliseconds. If daylight saving repeats the local hour, specify the UTC offset too, for example `2025-11-02 01:30:15.125 -04:00`.
4. Use **Preview 10 s** to hear the beginning of a stream. Check filenames and track labels before choosing speakers. These are hints only. Power Word Quill never assigns identities from file metadata.
5. Choose **Shared mix** for one combined recording, or assign each isolated track to a different speaker or [session guest](campaigns.md#aliases-and-session-guests). The first stream starts as a mix and the rest start skipped. For OBS with a combined track and two individual tracks, choose **Skip track** on the combined track and assign the two individuals. Stereo channels inside a stream are combined to mono.
6. Check each offset in milliseconds. Streams in a file start relative to its first audio stream. Separate files start together. Set `250` to delay a track by a quarter of a second or `-250` to trim that much from its start. The range is one hour either way.
7. Choose **Preview aligned mix · 10 s** to hear the included streams together at their adjusted times. To check a later cue, enter whole seconds in **Preview from (s)**, up to 86400. Seeking late in a long recording can take time. **Stop** cancels the preview. **Preview 10 s** uses that same starting time on the individual source, ignoring any trim or delay.
8. Choose **Import recording**. Local English Whisper uses the primary model and Discord input processing. **Cancel** stops the job before publication. For a long game, allow space for the temporary recording and the final tracks.

Check the **Preview peak** for each track and the aligned mix. The value covers just the preview window. **Silent preview** means the samples are silent. **Outside preview window** means the track has no samples there. Try a different time or check the offset. **Full scale** means the source or mix reached its maximum level. **Mix clips** means the combined signal exceeded the available range before playback. Check for duplicate sources and lower loud inputs in a separate copy if necessary. Previewing leaves every file unchanged.

Each successful import creates a new session. It preserves the original files and existing history. Power Word Quill keeps the selected audio at 16 kHz, excludes video and skipped tracks, and creates a public JSONL feed when it transcribes speech. Named tracks use roster defaults and stay available locally for isolated Rewhisper. The **Discord** playback channel carries the entire imported mix. The microphone lane is silent.

Ignored speakers are unavailable for assignment. A shared mix has no speaker identification. If **Skip unidentified Discord audio** is on and your ignore list is nonempty, the app keeps that mix as audio only. Skipping a stream cannot remove a voice heard on another stream. The normal ZIP includes the combined audio and omits private speaker tracks.

The Mac app includes FFmpeg and FFprobe. Install both on Linux and Windows. Codec support depends on the installation. If a file cannot be read, try converting a copy to WAV first.

### Transcribe saved speaker tracks

After [recovering a microphone room](../server/desktop.md) or importing isolated inputs, select the finished session and choose **Transcript actions (…) → Transcribe speaker tracks…**. This creates a fresh transcript from up to 16 independent tracks. For corrections to existing lines, use [Rewhisper](review.md) instead.

1. Name the new session. Check consent and your campaign's sharing choices. Each selected input includes its **entire** recording, including speech moved to the Bin. Linked campaigns may sync the result.
2. Every input starts skipped. Use **Preview from (s)** to reach a late arrival and **Preview 10 s** to identify each voice. Two inputs with the same label have different numbers.
3. Assign a different roster speaker or session guest to each input you want. Leave all others skipped. Check **Preview aligned mix · 10 s**, then choose **Import recording**.

The new session starts at the original recording time and retains any silence before a speaker joined. Only selected inputs contribute to the new mix. Existing audio, edits, highlights and transcript history stay in the original session.

### Import a Craig recording

Obtain everyone’s permission before recording and importing. Download a [Craig multitrack export](https://craig.chat/get-started/) from the authorised recording owner. Select the destination campaign, then **Transcript actions (…) → Import Craig ZIP…**. Choose the original local ZIP containing numbered FLAC or WAV files. This workflow uses no Discord login, bot token or download URL.

All tracks start skipped. Check the local start time and preview each track before including it. **Use match** proposes a roster speaker from the [local ID or alias](campaigns.md#aliases-and-session-guests). Check the identity before using it, since another person could have edited the archive. Assign a different speaker manually, choose **Session guest**, or keep **Skip track** to leave a stream out. Choose **Import recording** to create the new session. Linked campaigns may sync the result.

To reuse an assignment in this campaign, verify the numeric ID with the speaker and select **Remember Discord ID on this device** beside that track. The choice starts off and clears when you change the assignment. Only a successful import can save the checked IDs. The option appears for an unclaimed account and an existing speaker without a linked account. Conflicting names, duplicate accounts, ignored names, bots, unknown users and session guests are ineligible. To remove or change a saved ID, edit that speaker’s [campaign aliases](campaigns.md#aliases-and-session-guests). The ID stays local unless you separately [review and approve an identity upload](../server/desktop.md#private-sync-choices). The next import still needs review.

Power Word Quill pairs the numbered audio files with the JSON header in `raw.dat`, or with the ordered names in `info.txt` if the raw file is absent. It reads the recorded start when available and converts it to local time with milliseconds and the UTC offset for that date. It ignores notes and the remaining binary content in `raw.dat`. If two metadata entries claim the same track number, obtain a fresh export. Power Word Quill stops the import to avoid misidentifying the participant. A ZIP may contain up to 64 entries, with up to 16 FLAC or WAV tracks totalling 16 GiB. Allow space for a temporary copy of the tracks as well as the new recording. For other formats, convert a copy to separate aligned files and use **Import recording**.

### Lock a finished session

Select a session, wait for recording and saving to finish, then choose **… → Lock session**. A padlock replaces the rename pencil. Click it or choose **… → Unlock session** to edit again. You can still search, play, export and read the session while it is locked.

The local lock protects transcript and waveform edits, review status, highlights, chapters, cast membership, renaming and deletion. Bulk edits that include locked sessions stop before applying changes. Unlock a session with binned entries before emptying the Bin. You can still combine sessions into a separate copy.

The lock stays on this computer. It does not restrict access to the files, change server permissions or lock exported copies. Other users may still propose changes on the server. Unlock the session to accept them into your local archive.

### Review storage and back up a session

Open **… → Storage Manager** to see the current campaign’s sessions, largest first. **Total** includes the local package and public feed. **Audio** and **Preview** are portions of that total. Sizes reflect file lengths, so available disk space may differ. The Bin, audio retained for merged sessions and SQLite search index are listed separately. Campaign-wide notes, models and vaults are outside these totals.

[![Storage Manager listing The Silent Beacon and its storage totals](../images/session-storage.png)](../images/session-storage.png)

Expand a session name to see each audio source, any isolated tracks, spatial audio, recording checkpoints, pending jobs and other files. Short track IDs distinguish isolated inputs with the same speaker name. **Pending work** counts the space used by Deferred packets and Rewhisper drafts, including sessions still waiting for their first line. The size next to each category is the combined size of its files. These details are read-only.

For scheduled backups of the entire transcript library, see [encrypted incremental backups](../reference/storage.md#scheduled-incremental-backups).

- **Clear previews** asks for confirmation and removes only recognised waveform PNGs that match their recordings. They regenerate when you next load the waveform. Unknown files, audio, interrupted captures and the search index remain untouched.
- **Retry recovery** retries local recovery for an interrupted recording, including captures without transcript entries. Finish recording first. If recovery fails, keep the original session folder and its recording segments.
- **Back up ZIP** creates a [transfer archive](#transfer-sessions-between-computers) for one session, including private history, campaign references and available recordings. Choose a new filename on a private disk. PWQ checks the session ID and reads every ZIP member to verify its checksum before saving. Existing files are never replaced. You can [encrypt an offline copy](../server/privacy.md#encrypt-a-session-copy-offline) before moving it to separate storage.
- Restore with **… → Import from ZIP**. For a complete machine backup, also keep a separate copy of your transcript root and any linked vaults. Transfer archives omit local locks, private spatial tracks and machine settings.

## Export transcripts and audio

Choose a session or **All sessions**. Open **Export** (the up arrow between **…** and **Bin**) and choose a format. Standard transcript exports include the current text of all non-binned entries in that scope, even if you have a search open. Clear the search to check what you’re sharing.

**Review export** appears for a transfer ZIP, an HTML page with audio and standard exports that go beyond an active filter, selection or waveform mute. Check the campaign and session before choosing **Choose export file…**. To share less, switch to **Player copy…** or **Public copy…** for a reviewed text handout. If you have marked audio intervals, **Review muted ranges** lets you create a separate muted copy. **Selected clips** uses selected passages directly unless waveform ranges or mutes need review.

Save standard exports outside PWQ session packages and the hidden `.callnotes` folder. Standard exports cannot target a JSONL feed or the campaign catalogue. To replace an earlier export, choose a regular file with the matching extension. Reviewed handouts and muted copies always require a new filename.

| Choose | What you get |
| --- | --- |
| **Open in Browser** | [Review one finished session in a browser](#share-one-session-in-a-browser), with optional audio. |
| **Export to ZIP** | A [transfer archive](#transfer-sessions-between-computers) with session data, history and available recordings. |
| [**Export to File**](#export-to-file) | A transcript in Markdown, plain text, CSV, PDF or standalone HTML. |
| [**Export to Subtitle**](#export-to-subtitle) | **SRT (.srt)** or **WebVTT (.vtt)** subtitles with speaker names. |
| [**Export Audio**](#export-audio) | Full recording, selected clips, chapters, a WAV or offline HTML player with muted ranges, or one complete speaker WAV when available. |

**Before sharing audio**, finish recording and let pending writes complete. Binning transcript entries leaves the original sound intact. Audio exports can include hidden conversations or other voices speaking at the same time.

### Export to File

- **Markdown (.md)** includes timestamps, speakers, highlights and linked reference excerpts. Save it anywhere, including a vault, independently of Curate.
- **Plain text (.txt)** gives you a readable transcript with session headings.
- **CSV (.csv)** includes session, entry and recording IDs, timestamps, playback offsets and durations in milliseconds, sources, speakers, actors, tags and dialogue. The file uses UTF-8 and prefixes potential spreadsheet formulas with an apostrophe.
- **PDF (.pdf)** creates a paginated, searchable transcript. For uncommon scripts, install an embeddable font that covers the characters before exporting. If a character is missing or the script needs complex text shaping, try HTML instead.
- **HTML transcript** and **HTML transcript with audio** create searchable offline pages. Recipients can open the saved file after you close Power Word Quill.

An HTML page with audio contains the complete referenced recordings as embedded MP3s. For long campaigns, export one session at a time to keep the page within browser memory limits.

#### Review a copy before sharing

Choose **Export to File → Player copy…** to include speaker and actor labels, or **Public copy…** to replace speaker labels with numbers and omit actor labels. Each public copy starts its own numbering. Both include only the current dialogue. They leave out binned entries, Foundry events, timestamps, IDs, notes, highlights, references, edit history and audio.

1. Finish recording. Choose one session to include its whole transcript, or Shift-click to select specific entries. In **All sessions** a selection is required. Search filters alone do not limit the copy.
2. Review each page and edit the text directly. **Check for names and secrets in the dialogue itself.** Numbered labels alone cannot anonymise spoken details. Use **Previous** to revisit a page.
3. At the top of any page choose **Text**, **Markdown**, **CSV**, **PDF** or **HTML**. On the final page choose **Save copy** and pick a new filename outside the session folders. Reviewed and muted copies cannot replace an existing file or create a transcript feed. Nothing is uploaded. Your original stays unchanged. If the included text changes while you review, reopen the preview before saving.

When you choose **Next**, save or share, PWQ checks the current page on your computer. This includes anything you typed or pasted. If it finds a likely link, email address, file path or credential, remove it or choose **Keep these details** and continue. A change to that page requires another check. This reminder cannot catch every private detail. It never reads your clipboard in the background.

In a **Public copy**, **Mask names on page** shows the number of exact speaker and actor names found in that page’s dialogue. Select it to replace those mentions with `[•••]` in the preview. **Undo name masks** restores that page until you edit it or change pages. After an edit choose **Check names on page** to scan the new wording. This works for reviewed file and browser copies.

The check runs locally against visible speaker and actor labels in the sessions you selected, ignoring letter case. If one selected line names a player who spoke earlier in the same session, the check can catch that name without including the earlier line. It skips the Bin, Foundry events and other sessions. It can miss nicknames, spelling changes, names joined to other words and people who have no visible label in those sessions. It may match ordinary words such as *River*. Very large name lists require manual review. Always read the result before sharing.

All five formats contain only the text you approved. Markdown treats the dialogue as a literal block. CSV has one text column and a row for each line, with spreadsheet formulas escaped. HTML is a static page, so use your browser’s Find command to search. PDF uses the same font support as a full transcript.

### Export to Subtitle

Choose **SRT** or **WebVTT** for a full export. Both formats follow the recording clock so pauses don’t move the cues. **All sessions** and text-only merges produce a ZIP with separate subtitle files for the source recordings. For older entries with no duration, cues last until the next cue or up to three seconds.

To share fewer lines, choose **Export to Subtitle → Player copy…** or **Public copy…**. [Review the dialogue and speaker labels](#review-a-copy-before-sharing) for one recording at a time. You can Shift-click to limit the selection. Keep the bracketed number and recording time at the start of each line, such as `[2 00:00:03.125]`. Edit the words or delete the entire line. Later cues keep their original times. Choose **SRT** or **WebVTT** at the top of any page. If a cue number or time changes, restore its bracketed label or delete the line before continuing. These files include relative timings and the reviewed words. They contain no recording or session identifiers.

[Public subtitle review with numbered speakers, relative cue times and WebVTT selected (archived 0.6.6 view)](https://github.com/vechs/power-word-quill/blob/a55b253b249b16adca64dc5d656671114303d1af/docs/images/reviewed-subtitles.png)

### Export Audio

- **Full recording** uses one session. Select a specific session in the picker first.
- **Speaker track (.wav)** appears when a single finished session has private speaker tracks. Choose a name and review the warning, then **Save copy** to a new file. It copies that entire input at its original saved level, including silence, binned speech and any other voices on that input. Player mutes, the solo selector and waveform ranges have no effect. Other exports continue to use the usual mix.
- **Selected clips** uses entries selected with Shift-click, or a selected segment in the waveform when no entries are selected. One clip produces a WAV. Multiple clips produce a ZIP of individual WAVs. For older entries without a duration, clips run up to five seconds or until the next entry from that source.
- **Mute range in copy** silences all voices during [one or more intervals](#mute-ranges-in-a-copy) while preserving the original timing.
- Choose a **Chapter** by name to start at its marker and stop at the next chapter or the recording’s end. Scenes don’t interrupt chapters. Add chapter markers under **Curate**.

#### Mute ranges in a copy

1. Open a finished session with its own recording. For a text-only merge, open the source session. Shift-drag on the waveform to mark the first interval.
2. Click the muted speaker on the waveform or choose **Export Audio → Mute range in copy**. Review the start and end times.
3. To silence more than one interval, choose **Add another range**. Markers on the waveform show staged intervals. Shift-drag to select another interval and click **Review muted ranges** to include it. Repeat as needed.
4. Check the full list. Touching or overlapping intervals appear as one range. Click **×** beside an interval to remove it from the list. Choose **Save copy** and a new filename for a WAV.
5. For an offline audio player instead, select **HTML** after reviewing the ranges and choose **Save audio in HTML**. Open the file in a browser with JavaScript enabled. The page contains a lossless copy of the muted WAV with no transcript, speaker labels or campaign details. Anyone with the file can extract that audio. Long recordings can make very large HTML files. Use the WAV for lower memory use.
6. To check the muted audio locally, choose **Open in Browser → Open muted recording**. A temporary audio player opens after the copy finishes rendering. Check the beginning and end of every silent range.
7. To share that audio, choose **Review muted ranges → Local network → Share muted audio** on a [trusted network](#share-one-session-in-a-browser). Choose **Copy link** in the sharing banner. Anyone with the link can download the full processed WAV. The player serves only this audio, without the transcript, source tracks or session metadata. **Stop sharing** closes the link. Starting another mute review also closes any previous share.

**Only the rendered copy is muted.** Playback, the original recording and other exports still contain these voices. Every format includes everything outside the listed ranges, even binned dialogue. The browser player keeps your ranges staged for another review. Switching sessions, saving a file successfully or clicking **×** beside **Review muted ranges** clears the staged list.

## Obsidian notes when emptying the Bin

In the GPUI desktop, open **Bin → Empty** in a campaign with a linked vault. Choose an action for each whole session before confirming **Permanently empty bin**. Individual transcript entries never trigger a note action. Shared subject pages under Generated stay in place. **Cancel** leaves everything in place.

| Choice | Effect on that session’s notes |
| --- | --- |
| **Keep** (default) | Leave both notes where they are, even if the vault is offline. |
| **Archive** | Move matching notes to `Archived/` at the vault root as `generated-<session-uuid>.md` and `player-<session-uuid>.md`. |
| **Delete** | Permanently remove both matching notes, including your own writing in Player Notes. |

Power Word Quill checks the session UUID in Markdown frontmatter under `Power Word Quill/Sessions/`, the legacy `Call Notes/Sessions/` and `Player Notes/Sessions/`. Files without a matching ID stay in place. Duplicate matches or an existing archive destination stop the operation. Choose **Keep** or resolve the conflict and retry. Archive preserves the file contents exactly, so embedded links to the old locations may need updating. The vault index skips `Archived/`.

## Share one session in a browser

For a **read-only handout**, choose **Open in Browser → Player copy…** or **Public copy…**. Choose **Local network** first if others will read it. Opening a limited preview stops any earlier share. [Review every page](#review-a-copy-before-sharing) and click **Open in Browser** on the final page for this computer, or **Share on local network** to allow other devices. Only the reviewed text appears at the new link. The page has no editor, search metadata or recordings. Use your browser’s Find command to search it. **Copy link** and **Stop sharing** work as below.

For the **full browser editor** follow these steps.

1. Select one finished session. Choose **Export → Open in Browser → Transcript only** to open it on this computer. Choose **Transcript with audio** if you want clickable timestamps with playback. If a search or selection is active, confirm **Open full session** first. The same warning appears for an audio share with a waveform selection or pending mute ranges. You can read the first entries and play shared audio while the rest loads. Current recordings stream on demand. Older recordings may need time to decode on the first play.
2. To share with other devices, choose **Open in Browser → Local network** and select a transcript option there. Check the session title and the information included, then choose **Share full session**. You can switch to a reviewed player or public copy in the same dialog. The sharing banner shows the active audience and whether audio is included. Click **Copy link** and send it privately. Keep PWQ running with that session selected. **Open in Browser** reopens the same link.
3. Use the [browser editor](../development/browser.md) for [Advanced Search](search.md#search-in-a-browser), confidence and editing. Editing unlocks when the full transcript arrives. Keep the share running for searches, the first edit, **Confidence** and **Save copy**. Saving downloads an independent JSONL file with your edits and available word timings. If timing data is unavailable, you can choose to save without it.
4. Click **Stop sharing** to revoke the link. Starting a new share or recording, switching sessions or campaigns, or closing PWQ also stops the server. Recipients can still have loaded or downloaded copies.

The editor shows a snapshot of the session when sharing began. It includes current entries and excludes the Bin and previous revisions. Search filters and selected rows do not restrict it. Browser search can show matching titles and headings from active references. The document bodies stay on your computer. PWQ checks for changes when the browser requests session data. If it detects a change to the transcript, chapter markers, highlights, active reference library, Bin or requested recording, the entire editor link expires and ongoing transfers stop. Restoring an earlier version does not reactivate that link. Review your changes and open a new link to resume sharing. Stop sharing before making sensitive edits because recipients may already have downloaded or buffered data. The transcript limit is 32 MiB. Audio streams separately and includes complete referenced recordings, including speech that you hid in the transcript. Waveform mutes apply only to copies you explicitly render with those ranges.

!!! warning "Use a trusted network"
    Local network sharing uses unencrypted HTTP. Anyone who obtains the link and can reach this computer can access the session. Use it only on a trusted private network. Avoid public Wi-Fi and port forwarding. VPNs, firewalls and Wi-Fi client isolation can prevent another device from connecting.

## Transfer sessions between computers

**Keep the archive private.** The Markdown transcript omits local marks and private notes, but the ZIP index retains them for restoration. It also preserves hidden entries and revisions. For sharing, use a [reviewed copy](#review-a-copy-before-sharing).

1. Finish recording and let pending JSONL writes complete. Choose one session or **All sessions** in the campaign.
2. Choose **Export → Export to ZIP**.
3. Send the intact ZIP to the other computer. On that computer, choose **Transcript actions (…) → Import from ZIP** and select the file. No existing campaign is required.

<!-- coderabbit-ai-generated:v1 -->

<!-- coderabbit-ai-generated-section:v1:02b7c429cdc38a9c04cc65dd6abe822f7ad4a5c596fba4e8bc515435e3cb9618 -->

Power Word Quill opens a new campaign under the configured transcript folder. If the name is taken, the new copy gets a suffix such as ` (2)`. Importing again keeps both copies, including edits made on the destination computer. For ZIPs with recordings, the transcript volume must have room for the expanded audio plus a 64 MiB reserve. If free space drops too low during extraction, import stops and removes the staged copy.

<!-- /coderabbit-ai-generated:v1 -->

To listen without Power Word Quill, unzip the archive and open the mixed recording in the session’s audio folder. When available, the same folder contains `recording.microphone.wav` and `recording.discord.wav` for independent playback or editing. Both tracks start on the same timeline. Import restores the source tracks and omits the temporary export mix. Previously saved mixes are preserved. Capture warnings, vault paths and AI spending and progress records stay on the original computer.

New ZIPs include per-session Markdown and JSONL, original recordings and a versioned `call-notes.json` index. The index preserves chapters, scenes, legacy notes, session names, dates, speakers, actors, highlights, review status, manual insertions, corrections and playback positions. Text-only merges carry their source recordings without adding the source sessions to the picker. The receiving computer displays timestamps in its local time zone.

**Before sharing**, remember that even a single-session ZIP includes the campaign roster, actor groups, full extracted reference text (including inactive documents), legacy session notes, recordings and published JSONL history. Hidden or permanently removed entries can still appear in that history or audio. API keys, assistant conversations, device preferences and unrelated sessions are excluded.

Older ZIPs can restore speech, edits and available audio from their JSONL and recording files. They lack the index. Power Word Quill uses the ZIP modification time as the session start and infers speakers and actors from the feed. Original dates, hidden-entry status, highlights, campaign settings and some merged playback mappings cannot be recovered reliably. Re-export from the original computer for a complete transfer.

[How corrections appear in JSONL](../reference/feed.md) · [What a ZIP can reveal](../reference/privacy.md)

### Migrate several campaign ZIPs

Use the [source build](../development/build.md) for the `quill-migrate` command. Choose **one transfer ZIP per campaign**. Export **All sessions** together if a campaign spans several sessions. Start with an existing private parent directory and a new, unused folder name. The command preserves indexed campaign and session UUIDs. Keep the result separate from another live copy with the same identities.

From the repository root, check the batch first. Replace the synthetic paths with your own.

```sh
cargo run --locked -p quill_core --bin quill-migrate -- --check-zips "New library" "Coast.zip" "Highlands.zip"
```

The check restores the full batch to temporary storage beside the destination, checks the ZIP members and removes the temporary copy. Allow room for the restored library and at least 64 MiB of spare space. It reports counts and expanded ZIP bytes. Inspect any legacy archive warning. Those ZIPs lack original campaign IDs and use inferred dates.

To install, run the same command with `--import-zips`. It repeats validation and publishes the new folder only when every archive succeeds.

```sh
cargo run --locked -p quill_core --bin quill-migrate -- --import-zips "New library" "Coast.zip" "Highlands.zip"
```

The batch accepts up to 64 regular ZIP files, 32,768 members and 128 GiB of uncompressed data in total. A linked input file, repeated campaign or session ID, unsafe member or existing destination stops the migration. Distinct campaigns with matching names get numbered folder names. A failure identifies the archive by its position in the command. The original ZIPs and current desktop settings stay unchanged. Protect the new folder like a full transfer archive, including recordings, private highlights and published history.
