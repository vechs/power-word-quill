# Call Notes

Call Notes provides live, searchable Discord transcripts on macOS and Linux. The apps share a Rust backend for speech segmentation, speaker durations, audio mixing, campaign storage, JSONL feeds, and ZIP packaging. macOS uses Swift and Metal. The Linux desktop uses GPUI Community Edition and runs on Wayland.

## Use the app

1. Open **Call Notes.app** in `dist`. Join your call in the Discord desktop app and leave the participant list or call tiles visible.
2. Select or create a campaign from **Campaigns** and click **Capture**. On macOS 15.2 or later, pick the Discord call window, the Discord app, or the display that contains it if prompted. The arrow beside Capture opens additional source and capture options. Window capture lets other apps cover Discord while Call Notes continues to see the voice roster. Leave the Discord call window restored because macOS pauses its video frames when it is minimized. Display mode filters the selected display to Discord and uses **Screen & System Audio Recording** permission. On macOS 15.0 and 15.1, use **Find Discord** in the capture menu and grant that permission in **System Settings → Privacy & Security**. Quit and reopen Call Notes if macOS asks you to.
3. Allow **Microphone** when prompted. On Linux, select **Start transcript** after your source is shared. In **Settings** choose the microphone input and Call Notes playback output, or leave each on the system default. Discord keeps its own audio routing. Tell the other participants before transcribing and recording.
4. Keep the voice roster or call tiles open in Discord. Call Notes matches speaking indicators to the display names in the captured frames. On macOS, open **Discord speaker preview** from the capture menu during a call. If automatic detection misses someone, drag a tight box around their avatar and ring while they are quiet, then verify the name and choose **Add**.
5. Search by words, speaker name, or reference. Hover over a reference chip for an excerpt. Click it to read the section. Use the session picker to review older calls.

**Pause** takes a break without ending the session. Call Notes omits the break from both the recording and the transcript. **Resume** continues the same recording. Transcript clocks reflect the time of day, and playback skips the break. A phrase captured just before pausing may still finish transcribing.

If a selected device disappears, follow the device prompt to choose another one or reconnect it. Call Notes tries to open the microphone again and checks for audio buffers. On macOS, check **System Settings → Privacy & Security → Microphone** if permission is unavailable. Microphone recovery leaves Discord capture running.

If you add a manual speaker box, redraw it when the Discord layout changes. Discord playback can contain multiple people speaking at once. Call Notes measures how long each recognized speaker was active in a phrase and assigns it to the speaker with the longest duration. It uses **Discord speaker** when there is no matching ring. It labels significant microphone speech **You** when Discord is quiet. During overlapping speech, the audio inputs are still transcribed separately. Headphones help keep call playback out of the microphone.

Use the sun or moon switch next to the campaign to change between light and dark appearance. Call Notes remembers the choice. The sidebar contains **References**, **Highlights**, **Actors** and **Chapters**. Speaker identification continues automatically.

In **References**, import a text-based PDF, DOCX or Markdown document into the active campaign. Expand each document to browse its headings and subsections. The transcript links to matching headings, numbered citations, and quoted definitions. Double-click the document name to rename it. Click **ACTIVE** to switch it to **INACTIVE** and exclude it from matching, review and assistant retrieval. Click again to restore it. You can still read the document while it is off.

### Recording health and Obsidian hints

During capture, watch for warnings about missing microphone buffers, stale Discord frames, visible remote activity without audio, or transcription delays and failures. Choose a session and open **Transcript actions (…) → Recording health** to inspect its markers. Once recording finishes, use a marker to listen from just before the event. A warning points to a possible gap. It cannot recover audio that never reached the recorder.

Set **Obsidian Vault** in **New Campaign** or use the pencil beside the campaign name to open **Campaign Settings**. To edit an inactive campaign, choose it under **Settings → Campaigns** on macOS or **Settings → Campaign settings** on Linux. Choose a folder on macOS or enter an absolute path on Linux, then save. Each campaign starts with no vault. Whisper hints, live session notes and the References tab share that campaign’s choice on this device. Use a separate vault for each campaign so their references and session filenames stay independent. Whisper refreshes its name hints at the start of a session. Call Notes reads Markdown filenames and simple frontmatter fields (`name`, `title`, `alias`, `aliases`) locally. When recent unprompted speech matches a distinctive word, Whisper can use up to three related names in the next phrase. Disconnect the folder to stop using it for future sessions. Whisper reads metadata only. It skips hidden folders, generated output and symlinks, and runs no Dataview queries. The vault stays local. Names transcribed into dialogue can be shared like any other transcript text.

## Campaigns and storage

Use **Campaigns → New Campaign** to enter the campaign name and Discord server name. When a selected Discord window exposes a recognized server name, Call Notes selects its matching campaign. Pick the campaign manually when the server name is hidden or ambiguous. The selected campaign scopes the session picker, transcripts, actors and highlights.

Use the pencil beside the campaign or **Settings → Campaigns → Edit Campaign** to update a campaign. Add and remove **Channel Members** using their Discord display names. Call Notes uses the list to match live speaking indicators and populate the speaker picker. Set a member’s **Default Actor** to fill in the actor when their Discord speech is transcribed.

With a member list, automatic detection only assigns names from that list. Add guests before the call. Sharing a covered window can still provide frames with clipped labels or badges next to a speaking ring. If the name cannot be matched, the entry uses **Discord speaker** or is skipped under **Skip unidentified Discord audio**. Without a roster, macOS can use the name read from the screen directly.

**Settings → Transcripts** controls the root folder. The default on macOS is `~/Documents/Transcripts`, using the platform's Documents directory in the Rust backend. The app stores each campaign under its own folder. Public JSONL files are directly inside the campaign folder. Recordings and private archive data are in its `.callnotes` subfolder.

Existing Call Notes transcripts, recordings, binned entries, highlights and actors are copied into **Imported sessions**. The dash in the server field leaves automatic matching off. Set your own server in Campaign Settings to enable it. Existing campaigns keep their names and settings. The legacy source folders are retained as a migration backup. Discord window frames are processed in memory. The built app can transcribe offline.

## Foundry VTT 14

Foundry is optional. You can record Discord without it. The [Call Notes Connector](https://github.com/vechs/call-notes-connector#readme) is a separate project with a Foundry module and a relay. The GM connects the roster, each player shares eligible events from their own browser, and the Call Notes user decides when to record those events.

### Pair once

These steps describe module v0.2.3. In v0.2.2 the pairing button is labelled **Connect**. Check the installed version in Foundry Setup. The stable link always serves the latest published release.

1. **Host.** Run one relay per Foundry instance. Set the exact browser origin and give each world its own GM key in `relay/config.yaml`. The [Compose setup for Caddy](https://github.com/vechs/call-notes-connector#run-with-compose-and-existing-caddy) uses `ghcr.io/vechs/call-notes-relay` on Linux AMD64 or ARM64, mounts the config read-only and publishes a loopback port. Set `foundry_url` to an address reachable from the relay. The default `http://localhost:30000` works only when Foundry shares its network namespace. The relay checks reachability when the GM connects. Events arrive over WebSockets.
2. **GM.** In Foundry Setup, choose **Add-on Modules → Install Module** and paste the [stable manifest URL](https://github.com/vechs/call-notes-connector/releases/latest/download/module.json). Enable **Call Notes Connector** in the world. In **Configure Settings → Call Notes Connector → Configure relay**, enter the public HTTPS relay URL and that world's GM key. Choose **Save and connect**.
3. **Player.** In Call Notes, choose **Campaign Settings → Register FoundryVTT**. Enter the same trusted HTTPS base URL without `/v1/events`, copy the generated player token and save the campaign. In your Foundry account, open **Configure relay**, verify the address, paste the player token and choose **Save and connect**. No GM approval is needed.

### Record a session

With connector **v0.2.3** or later, the active GM and registered players reconnect when they enter the world in the same browser profile. Either can join first. Keep both Foundry sessions open. **Connected · waiting for the recorder** means the player is ready.

Start the transcript and select **Connect Foundry** in Call Notes for each session. **Disconnect Foundry** leaves voice capture running. Pausing skips tabletop events during the break. Temporary interruptions show a reason and a retry delay. Choose **Cancel Foundry retry** to stop attempts, or **Retry Foundry** after resolving a blocking error. The relay has no history to replay after a pause or disconnection. See the [connection diagnostics](https://github.com/vechs/call-notes-connector#connection-status-and-authentication-limits).

**Upgrades.** The module, relay and desktop must support protocol 1. Foundry’s update button follows the stable manifest for published releases. Starting with v0.2.3, the module migrates saved `call-notes-connector` connections in the same profile. If upgrading from the older `call-notes` module ID, disable the old copy and pair once under the new name.

### Control what gets recorded

**Event filters.** In the player’s Foundry settings, **Save filters** controls which public events leave the browser. Use **Campaign Settings → Edit FoundryVTT → Events to record** to further restrict events recorded on this device. All 12 categories start enabled. Reconnect after changing desktop filters. Previously recorded events remain unchanged.

**Encounters on supported systems.** Blue timeline flags mark encounter starts and ends, rounds and visible player turns. They have playback waypoints and use the same read-only Foundry feed as dice rolls. They never create chapters. Only encounters with a visible player-owned character are eligible. The module omits hidden and NPC turns.

**Visibility.** Only the player’s own module sends their eligible public events. The module checks [message and content visibility](https://foundryvtt.com/api/v14/classes/foundry.documents.ChatMessage.html) before sending. It skips whispers, blind or GM-only rolls, hidden speakers, NPC statistics, unknown rich cards and raw HTML. Private rolls produce no marker. Public text, dice and supported system actions appear as distinct read-only timeline entries. When the connector identifies a Hero Point reroll, it has its own label and event kind. Ordinary rerolls remain distinct. As with speech, public text can include spoilers if a participant types them.

**Corrections.** When Call Notes first generates session notes, it looks for likely character or user name misspellings and misheard Hero Point phrases within 20 seconds of public events. Open the **Assistant** to accept or reject suggestions. This offline pass needs no provider key. Optional Review Queue requests can include nearby public event excerpts as evidence. Events cannot be edited as speech, merged into dialogue or targeted by an assistant correction. Their timestamps and public descriptions travel with Markdown, Obsidian notes and session ZIP files.

**Credentials.** Call Notes stores the URL, player token and event exclusions in the owner-only file `<campaign>/.callnotes/.foundry.json`. The public relay URL is a Foundry world setting. The player’s User document holds a verifier. The module saves the key in a hidden client setting for this browser profile, world, user and role. Use separate trusted profiles for GM and player. A hidden setting is accessible to scripts on the same Foundry site.

When **Saved in this browser** appears, leave the key blank to reuse it. A new profile or cleared site data requires pairing again. Changing relay addresses requires a new key. To revoke registration, choose **Disconnect and forget** in Foundry. Removing the desktop registration alone leaves the Foundry registration in place. The JSONL feed and ZIP exclude the registration file.

## Ignore Discord speakers

Open **Call Notes → Settings** (Command–Comma), or choose **Preferences** from the transcript menu. Add the display name you use for the participant in **Speakers**. Names match in full, regardless of capitalization. The list persists between calls.

Keep the person’s Discord display name and speaking indicator visible. Phrases attributed only to ignored speakers are skipped. When an ignored speaker overlaps with another recognized speaker, Call Notes keeps the other speaker's transcript from the shared Discord audio. This applies to the transcript and live JSONL feed. Ignored names are also omitted from live Discord activity. The Discord track and the mix still include ignored speakers.

**Skip unidentified Discord audio** is enabled by default while the ignore list contains names. It filters phrases that would otherwise appear as **Discord speaker**, including audio from an unidentified music bot. Keep names and speaking indicators visible for the people you want to transcribe, or turn off this setting to keep unidentified phrases.

## Highlights and playback

- **Highlight a passage.** Drag to select text within a transcript entry, right-click and choose **Highlight Selection**. Open the **Highlights** tab to revisit the entry or remove the highlight. Saved highlights appear in the Obsidian export.
- **Play a recording.** Choose a finished session in the session picker and use **Play recording**. Click a timestamp with a play icon to start at that transcript entry. Sessions recorded before this feature was added have transcript text available for reference.
  Space toggles playback, Left and Right skip backward and forward (10 and 30 seconds by default, configurable in Settings), and Shift–Left or Shift–Right jumps between entries. All Sessions shows local date separators. Saved recordings remain playable during a new call.
- **Review Queue.** Open the queue for the current session or All Sessions. Local language analysis flags likely transcription and attribution issues using the campaign roster, actor names, references and nearby dialogue. Review the reasons and double-click an entry to edit. Saved reviews leave the queue and advance playback when the top entry is resolved. Refresh to include new live entries. The queue and main player share the same recording and position. **Jump to** beside playback takes you to the corresponding entry.

New sessions save a ready-to-play mix and two synchronized mono WAVs, **Mic** and **Discord**. The Discord track contains everyone on the call together. Adjust each source’s volume or mute it during playback. The controls leave the recordings and exported mix unchanged. Rewhisper can use the relevant source for an entry and falls back to the mix when needed. Older mixed-only recordings still play.

The two lossless tracks add about 230 MB per hour combined (16 kHz, 16-bit). Set the format for the mix in Settings. The default is AIFF on macOS and MP3 on Linux. Each session retains its own recording format. Call Notes ships an FFmpeg helper for encoding, merging, and playing recordings. If a new recording cannot be converted, Call Notes keeps its WAV.

## Actors and transcript corrections

**Actors** has two lists. **Current Actors** is the cast of a single session. A new session inherits the previous session’s cast. Remove an actor here to take them out of the scene. In **All Actors**, create named groups, assign actors to them and use **Import** to bring someone back into the selected session. Removing a mistaken actor from All Actors removes them from session casts while preserving past dialogue and configured member defaults.

Click **Current Actors**, any group name, or **Ungrouped** to collapse or expand just that list. Counts stay visible when collapsed. Import keeps the actor in the catalogue. Moving an actor between groups or removing them from the cast closes the gap immediately.

Changing the actor from the main view applies it to the remaining entries in that speaker’s turn. The chevron beside a speaker name lets you reassign the whole turn. Double-click transcript text or use its pencil to edit the speaker, actor and text for that one entry. By default **Enter** saves and **Shift+Enter** inserts a newline. Swap these in Settings. The speaker name identifies the person whose voice was captured. The actor identifies the character they are playing.

Hold the transcript text for half a second or choose **Transcript actions (…) → Multi-Select**. The menu starts with the first visible entry. Speaker and actor menus stay available for ordinary edits outside Multi-Select. Click to set a new anchor, Control-click to toggle individual rows, Shift-click to select a range, or use Shift and the arrow keys to extend the selection. The highlighted rows are the ones affected. The toolbar below playback lets you assign a speaker or actor, or move the selection to the Bin. Each changed entry gets its own correction. Leave Multi-Select to restore the usual playback shortcuts.

### Merge transcript entries and undo changes

In **Multi-Select**, select two or more consecutive entries and choose **Merge**. They must share a session, speaker, actor and source recording. A search cannot hide intervening speech to make a selection contiguous. The first entry keeps its timestamp and playback position. Call Notes joins fragments locally, smoothing spaces and punctuation at the boundaries. For example, “Tickets.”, “and...” and “confirmations that we printed for the trip.” become “Tickets and confirmations that we printed for the trip.” Double-click to refine the result.

Open **Revision History** on the resulting entry and choose **Undo** to bring the fragments back. You can also redo the change or restore a specific saved version. For grouped speaker and actor changes, **Undo group** applies within the session and checks for later edits first. History reflects the versions saved in the session journal.

## Chapters and session notes

1. Select a session and open **Chapters**. Use **Add** or mark an entry directly. On macOS right-click the text and choose **Start Chapter or Scene**. On Linux use the bookmark beside playback on the row.
2. Choose chapter or scene and enter a title. Markers appear in transcript order. Use scenes for events within a chapter. Select a marker to jump, or use the edit and remove controls. A marker follows its entry through transcript merges and undo. Session merges copy the markers onto the new timeline.
3. When recording ends, Call Notes automatically selects representative excerpts across the session and identifies possible **NPCs**, **Lore** and **Quests** from dialogue. This works offline without a model download. Each finding points back to the source. These are drafts and can miss context or misclassify characters.
4. Generate notes for older sessions or refresh them after edits and binning. Old results are hidden when the visible dialogue changes. Generating notes leaves transcript text and JSONL untouched. Chapter markers and session notes travel with the session in a ZIP.

### Obsidian campaign vault

Saving a blank vault in **Campaign Settings → Obsidian Vault** creates these folders. Obsidian’s own hidden settings can already be present. An existing vault with other content skips the template. Recording still creates the two session directories as needed.

```text
Call Notes/
  Sessions/
  Transcripts/
  Highlights/
  References/
  Generated/
    NPCs/
    Locations/
    Factions/
    Quests/
    Lore/
  Pending Changes/
Player Notes/
  Sessions/
System/
  Items/
  Creatures/
  Spells/
Characters/
Maps/
Attachments/
```

**Write in Player Notes.** Starting a recording creates two linked files before the first transcript entry. For example, a campaign’s first session on December 3 would create both of these files.

- `Player Notes/Sessions/Session 001 - 2026-12-03.md` is yours. It starts with YAML frontmatter, the embedded summary, a link to the full transcript, a horizontal rule and a **Player notes** heading. Call Notes never rewrites an existing player file. You can add your own properties and keep typing while the summary refreshes.
- `Call Notes/Sessions/Session 001 - 2026-12-03.md` is managed by Call Notes. It contains the summary, NPCs, lore, quests, chapters, transcript, cited references and a link back to the player note. Its frontmatter includes the session UUID, campaign, alias, UTC start, actors, speakers and tag. Timestamps link to the supporting transcript blocks. Keep your own edits on the player page. Call Notes refuses to replace unrelated files or a manually changed generated page.

In Obsidian’s Reading view or Live Preview, the player page uses a [native note embed](https://help.obsidian.md/embeds) such as `![[Call Notes/Sessions/Session 001 - 2026-12-03#Session summary]]`. Invisible HTML comments delimit the embed in the Markdown source. The next top-level heading keeps the transcript out of the embed. No plugin is required. Even if an editor saves an older copy of the player file, that copy contains only a link to the latest summary.

During capture the generated page refreshes about once a minute using offline excerpts. Recording never starts an LLM. After recording drains, Call Notes refreshes the page with the final dialogue and matches related vault notes by unambiguous names and aliases. Generating new notes from **Chapters**, including with local Ollama, also updates the linked page. To publish an older session or retry a failed write, generate current notes and use **Export to Obsidian** on macOS or **Publish to Obsidian** on Linux. If Call Notes reports a conflict, preserve your edits by moving the conflicting generated file aside before retrying.

The filename uses the session’s local start date and reverse position in the full campaign picker at first publication, starting at `001`. This number is independent of JSONL sequences. Later imports, merges and renames leave published filenames and links in place. Binning does not delete vault pages. **Transcript actions → Export to Obsidian** remains a separate standalone Markdown export.

**Sync references.** Put Markdown (`.md` or `.markdown`), PDF or DOCX files anywhere under `Call Notes/References/`. The active campaign checks for changes about every five seconds. Each readable file becomes a separate document in **References**. PDF extraction uses PDFKit on macOS and Poppler’s `pdftotext` on Linux. Updating a file at the same path retains its display name and active status. Removing a file or disconnecting the vault removes its linked copy from the active library. Manual imports are independent. Source files are never changed. Extracted documents behave like other references, including in ZIP transfers and the context available to enabled assistant tools. The vault path stays on this device.

### Optional local model

For low overhead during play, use the automatic offline excerpts. For a generated summary after capture, install and run [Ollama](https://ollama.com/download), then download a local model once with `ollama pull qwen3:1.7b`. Choose **Ollama · local** in Assistant settings for Ask and Review, or choose the Ollama generation action in **Chapters** when capture is idle. No provider key is needed. The default [Qwen3 1.7B](https://ollama.com/library/qwen3:1.7b) download is about 1.4 GB. The 0.6B and 4B presets offer smaller and larger alternatives. Model size on disk understates runtime memory use.

Call Notes sends local requests only to `127.0.0.1:11434` and checks that the model is installed locally. It requests one inference at a time, two CPU threads, a 4,096-token context, up to 768 output tokens, thinking off and immediate unloading after each response. Ollama can still use GPU and memory while responding. For long sessions the generated notes use a sample of relevant excerpts. Local reviews batch up to 12 entries. Use the linked evidence to check the model’s output before relying on it.

## Optional AI assistant

Local transcription, search and **Review Queue** work without an API key. To use the left **Assistant** panel, open **Settings**, select a provider and model or type a model ID. The cloud provider adapters use [OpenAI Responses](https://developers.openai.com/api/docs/guides/text), [Gemini’s OpenAI-compatible endpoint](https://ai.google.dev/gemini-api/docs/openai) or [Claude Messages](https://platform.claude.com/docs/en/api/messages/create).

- For a cloud provider on macOS, enter an API key and choose **Save to Keychain**. On Linux, unlock the desktop keyring, copy the API key, choose **Store key from clipboard** and clear the clipboard and any clipboard history. Use **Forget key** to remove the saved credential. Keys are separate per provider.
- **Ask** sends your question, campaign and cast information, and relevant text from the selected session or All Sessions to the chosen provider. The initial request includes up to 350 selected entries with nearby dialogue. Settings can add up to 45 entries from other sessions and 10 active reference excerpts. Each question stands alone. Audio and captured frames stay local. The OpenAI adapter sets `store` to false. Check the provider’s [data controls](https://developers.openai.com/api/docs/guides/your-data) before sharing sensitive material.
- **Ask can use local tools automatically.** Cloud providers use your saved key. Ollama works without one. You can leave the Local MCP server off. A tool-capable model can list sessions, request further pages of dialogue, check the roster and cast, search active references and propose text corrections. Call Notes runs the tools locally and sends results back to the model. The panel shows tool activity during the question and lists calls with the answer.
- **Sharing scope** applies to every lookup. With a session selected, enable **Include other sessions** to allow more of the same campaign. **All Sessions** already includes the full campaign. Only **Include active references** enables reference search. Binned entries and inactive references are excluded. For example, select All Sessions and ask “When did the party first hear about the treaty? Cite the session and speaker.”
- **Tool calls per question** defaults to 8 and accepts 0–32. Each follow-up can incur additional API charges. Calls in parallel count separately. The Assistant can send up to 512 KiB of additional tool results in one question. At the limit the model gets a final chance to answer without more calls. Choose **Stop after this request** to prevent further calls. Set the limit to **0** for a single request, including when using a model without tool support.
- For an optional model review, open **Review Queue** and choose **Review session** between Refresh and Close. With All Sessions selected, choose **Review all sessions**. Check the flagged entry count, add optional instructions and confirm. Only entries still flagged in that queue are review targets. Saving a manual review before a later batch starts skips that entry. An empty queue makes no requests.
- Each cloud review request covers up to 80 queued entries plus up to four neighbouring queue entries on each side for context. If enabled, a batch can include up to 45 matching excerpts from other sessions and 10 active reference excerpts. Only share content you have permission to send. **Stop after this batch** keeps suggestions already received. Choose **View in Assistant** to review the proposed edits. Running the AI alone leaves the queue intact.
- Completed batches are remembered across restarts. A repeat review skips unchanged entries unless you enable the rerun option. Changes to nearby context, instructions, sharing settings, provider or model can make an entry eligible again. Pending suggestions only last while the app is open. Rerun unchanged entries if you need fresh proposals.
- Preview the estimated work before sending. On Linux choose **Estimate**. For GPT-6.2 Sol, Settings offers per-review and per-campaign monthly spending limits in USD. Zero disables a limit. Usage is tracked locally by UTC month. The app checks remaining funds before each batch and limits output. Estimates can differ from billing, especially if a request fails without usage details. These controls cover Sol reviews only. Ask and other models are outside this budget.
- After an OpenAI review, the Assistant shows reported token totals across responses, including cache and reasoning details when available. For `gpt-6.2-sol` with usage for every response, it also estimates the [Standard cost](https://developers.openai.com/api/docs/models/gpt-6.2-sol) using the default 30-minute cache rate. Unclassified input uses the regular rate. Your provider's bill may differ. This adds no API calls.
- Compare each original and proposed text with its reason. Accept to apply a normal text correction or reject to leave the entry alone. An edit made since the suggestion arrived prevents stale approval. Unresolved suggestions are held in memory until you quit.

### Local MCP tools

The HTTP server is for external gateways and clients. It exposes the same Rust tools as the built-in Assistant. Its bearer token stays separate from provider API keys and is never included in the built-in Assistant’s requests. An external client has campaign-wide access regardless of the Assistant’s session and reference preferences.

The [Streamable HTTP](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) server is off by default and works independently of provider keys. Select a campaign and set a loopback port in Settings. On macOS click **Enable**. On Linux save a nonzero port and reopen Settings. Use **Copy bearer token** and configure the client with `http://127.0.0.1:<port>/mcp` and `Authorization: Bearer <token>`. Keep this token private. An authenticated client can read the entire active campaign’s non-binned dialogue, roster and active reference excerpts. It can forward data to its own model. Switching campaigns or restarting rotates the token. To disable the listener, click **Stop** on macOS or save port `0` on Linux.

The server accepts stateless JSON-RPC POST requests with `Content-Type: application/json` and `Accept: application/json, text/event-stream`. It replies with JSON or acknowledges notifications with HTTP 202. There is no standalone GET stream. For a whole session, ask the client to use `list_sessions`, `campaign_context` and `read_session` with a session UUID. Pass each `nextOffset` back as `offset` until null. Use `search_references` for relevant context. The `suggest_corrections` tool takes a session UUID and up to 150 suggestions per call. Each contains `line` (entry UUID), `before` (exact current text), `after` and `reason`. These proposals require the same approval in the Assistant panel.

## Live JSONL feed

Call Notes creates `<Transcript_Path>/<Campaign_Name>/<session-UUID>.jsonl` when a session starts. Use **Transcript actions → Show JSONL in Finder** to reveal the selected or active file. The feed is UTF-8 with one JSON object and a newline per record. Readers can open it simultaneously and process each complete line as it arrives.

```json
{"seq":1,"type":"speech","start_ms":12400,"end_ms":16100,"speaker":"Taylor","actor":null,"text":"When did you first see the lighthouse?"}
{"seq":2,"type":"correction","ref":1,"actor":"Marigold"}
{"seq":3,"type":"correction","ref":1,"text":"When did you see the lighthouse?"}
```

`seq` starts at 1 in each file and increases with every record. The capture start is time zero for `start_ms` and `end_ms`. Speech becomes eligible to append three seconds after it appears in Call Notes. A correction points to the original speech sequence in `ref` and contains the fields that changed. The single-entry editor and a revision restore can change multiple fields together. A correction waits for any earlier records to publish in sequence. Overlapping speech includes `speaker_durations_ms` in the original speech record, then emits a speaker correction for the longest observed duration. Clearing an actor emits `"actor":null`. Consumers should apply corrections in sequence. After a pause, use `recording_offset_ms` rather than elapsed wall time for playback. On merged entries, `recording_offset_ms` gives the playback position in the merged audio or, when `audio_session_id` is present, the named source session’s recording.

A Foundry event uses the next sequence and one point in time. Encounter markers use `foundry.kind` values `encounter_start`, `round`, `turn` and `encounter_end`. The nested `token` is the visible tabletop character name. It is unrelated to authentication. Consumers can anchor a manual insert after a Foundry sequence. Corrections cannot change the event.

```json
{"seq":4,"type":"foundry","start_ms":23500,"recording_offset_ms":19500,"foundry":{"id":"msg17","kind":"hero_point","user":"Taylor","token":"Marigold","text":"Reroll with Hero Point · 17","total":17}}
```

A transcript merge appends one correction to the first entry with the joined text, `merged_refs` (the other entries’ original sequence numbers) and `merged_duration_ms`. Keep the original entries for replay. Apply manual insertions before hiding merged children. Each new list replaces the previous list for that anchor. An empty list restores the original timing and releases its children. Corrections can include an `edit_source` label.

Editing an older session creates its feed on demand. For entries captured before durations were stored, the end and start timestamps are the same. The JSONL feed is a separate output file from the transcript archive managed by the Bin.

Manual entries append a `correction` with a new `seq`, a per-session `manual` number, and an `after` reference. Use `after_type: "seq"` for an original speech or Foundry sequence and `after_type: "manual"` for an earlier manual entry. Render the new row directly after its target. A later edit to that row uses `ref` pointing to the manual insertion's `seq`. Existing speech sequence numbers and recording offsets keep their original values.

## Manage, export and import transcripts

Consecutive sequences from the same speaker and actor share a panel. Speaker corrections can join adjacent matching panels. Each sequence keeps its timestamp, actor, edit, Rewhisper, revision history and Bin controls. Use the Bin button at the far right to hide just that entry from Call Notes and Obsidian exports. Restore it from **Transcript Bin → Transcript entries**.

- **Rename a session.** Select a session, then click the pencil beside the session picker on macOS or **Rename** on Linux. Clear the name and save to restore the original date or merge title. Names follow sessions through the Bin and ZIP transfers. Changing a name keeps the session ID, JSONL filename, sort order and playback positions intact.
- **Move a session to the Bin.** Choose a finished session in the transcript picker, then select **Transcript actions → Move selected session to Bin**. Open the Bin using the trash icon by the Transcript heading and choose **Restore** to put a session back in the history. Binning an entire session immediately withdraws its public JSONL. The Bin keeps its exact bytes, highlights, notes and recording until you restore or empty it. Restore puts the file back and resumes publication. Binning individual entries preserves the public feed.
- **Empty the Bin.** Confirming **Empty** permanently removes all binned entries and sessions in this campaign from Call Notes. For individual entries, published JSONL and the underlying recording remain intact. Their words can still appear in the complete JSONL included in ZIP exports. For whole sessions the feed and session files are deleted. Audio still used by a surviving text-only merge is kept. This action cannot be undone.
- **Merge sessions.** Choose **Merge** beside **Sessions**, name the new session and select at least two source sessions. Select **Merge audio** to join their recordings in capture order, with gaps between sessions removed. The new session keeps original entry timestamps and uses the latest original transcription date for sorting. It appears above regular sessions from that date. The originals stay in the campaign. If every source has both isolated tracks, the merged recording retains both. Including an older mixed-only source produces a mixed-only recording. A text-only merge can still play entries from their source recordings.
- **Export to Obsidian.** Choose a specific session or **All sessions**, then select **Transcript actions → Export to Obsidian**. Save the Markdown file in your Obsidian vault. The export includes every entry in the selected sessions, with timestamps, speaker names, audio sources, and links to cited reference excerpts in the same note. The search field filters the view.

### Transfer sessions between computers

1. Finish recording and let pending JSONL writes complete. Choose one session or **All sessions** in the campaign.
2. Open **Transcript actions (…)** beside the Transcript heading on macOS or beside Merge on Linux. Choose **Export to ZIP**.
3. Send the intact ZIP to the other computer. In the same menu on that computer, choose **Import from ZIP** and select the file. No existing campaign is required.

Call Notes opens a new campaign under the configured transcript folder. If the name is taken, the new copy gets a suffix such as ` (2)`. Importing again keeps both copies, including edits made on the destination computer.

To listen without Call Notes, unzip the archive and open the mixed recording in the session’s audio folder. When available, the same folder contains `recording.microphone.wav` and `recording.discord.wav` for independent playback or editing. Both tracks start on the same timeline. Capture warnings, vault paths and AI spending and progress records stay on the original computer.

New ZIPs include per-session Markdown and JSONL, original recordings and a versioned `call-notes.json` index. The index preserves chapters, scenes, generated notes, session names, dates, speakers, actors, highlights, review status, manual insertions, corrections and playback positions. Text-only merges carry their source recordings without adding the source sessions to the picker. The receiving computer displays timestamps in its local time zone.

**Before sharing**, remember that even a single-session ZIP includes the campaign roster, actor groups, full extracted reference text (including inactive documents), session notes, recordings and published JSONL history. Hidden or permanently removed entries can still appear in that history or audio. API keys, assistant conversations, device preferences and unrelated sessions are excluded.

Older Call Notes ZIPs can restore speech, edits and available audio from their JSONL and recording files. They lack the index. Call Notes uses the ZIP modification time as the session start and infers speakers and actors from the feed. Original dates, hidden-entry status, highlights, campaign settings and some merged playback mappings cannot be recovered reliably. Re-export from the original computer for a complete transfer.

## Test the microphone by yourself

From the arrow beside **Capture**, choose **Test microphone** on macOS or **Transcribe microphone only** on Linux. Speak for a few seconds and pause. Your words should appear under **You** using the same capture and transcription path as a Discord session. Test entries are saved in history, just like a call.

The microphone meter reports **Voice detected**, **Input is quiet**, or **No input received**. If the input stays quiet, check the active microphone and input level under **System Settings → Sound → Input**. Check the selected input in Call Notes Settings if a reconnected microphone remains quiet.

## Build from source

### Choose an app architecture

Run these commands from the repository root in a native arm64 shell on an Apple Silicon Mac. Both releases build on the Mac, including the x86-64 Linux package. You can start with a fresh clone and empty `.build/` and `dist/` directories.

| Command | Release in `dist/` | Whisper acceleration |
| --- | --- | --- |
| `./scripts/build.sh macos-arm64` | `Call Notes.app` for macOS 15 or newer | Metal, CPU |
| `./scripts/build.sh linux-amd64` | `call-notes-linux-amd64.tar.gz` and its `.sha256` file for x86-64 Wayland desktops with glibc 2.28 or newer | Vulkan, CPU |
| `./scripts/build.sh all` | Both releases, macOS first | Same as the individual builds |

Running `./scripts/build.sh` without an argument still builds the Mac app. Use `./scripts/build.sh --help` for the target list.

### Prepare the Mac

Use a checkout path without whitespace because FFmpeg splits the compiler flags it receives. Install Apple's Command Line Tools or Xcode with Swift 6, Python 3, and Rust with Cargo. Rust 1.95.0 is the tested toolchain for both releases. Linux builds require Rust 1.95 or newer.

| Target | Additional host tools |
| --- | --- |
| macOS | CMake 3.20 or newer and `pkg-config` |
| Linux or both | CMake 3.22.1 or newer, `pkg-config`, Meson, Ninja, GNU Bison 3 or newer and `glslc` from Shaderc |

On a Mac with Nix and flakes enabled, the script asks Nix for missing tools in the table using binary packages. This leaves the system profile unchanged. With Homebrew you can install them ahead of time.

```sh
brew install cmake pkg-config
# Also needed for linux-amd64 and all
brew install meson ninja bison shaderc
```

For Linux, the script uses the installed `x86_64-unknown-linux-gnu` standard library when available. With Rust 1.95.0 it can also download a verified copy into the project. On other supported Rust versions, install the target for your active toolchain first.

```sh
rustup target add x86_64-unknown-linux-gnu
```

The first build needs network access. Cargo uses the committed lockfiles. The scripts verify the source archives and models against SHA-256 digests, including whisper.cpp, the English model (about 190 MB) and FFmpeg. The Linux build also prepares Zig, target libraries and headers, the PipeWire frame reader, Wayland and graphics libraries, and Tesseract with English OCR data. No Linux VM or prebuilt Call Notes package is required. Subsequent builds reuse downloads and compiled dependencies in `.build/`. Set `BUILD_JOBS=4` to reduce compiler parallelism or set `CMAKE` and `CARGO` to custom executable paths.

### Check and run a release

After building both releases, `bash Tests/Build/check.sh` verifies the Mac signature, binary architectures, Linux archive checksum, bundled tools and shared model. You can also check either release separately.

```sh
# The Mac build signs and verifies the app locally.
codesign --verify --deep --strict "dist/Call Notes.app"
open "dist/Call Notes.app"

# Check the Linux download before extracting it.
(cd dist && shasum -a 256 -c call-notes-linux-amd64.tar.gz.sha256)
```

The Mac signature is ad hoc. The FFmpeg sources, scripts and notices are in `Call Notes.app/Contents/Resources/FFmpeg`. For Linux, transfer the archive and checksum together. On the destination machine run `sha256sum -c call-notes-linux-amd64.tar.gz.sha256`, then `tar -xzf call-notes-linux-amd64.tar.gz` and `cd call-notes-linux-amd64`. See [Linux Wayland desktop](#linux-wayland-desktop) for launch instructions and runtime requirements.

- [Apple ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos)
- [whisper.cpp](https://github.com/ggml-org/whisper.cpp)

## Verify the microphone pipeline with recorded speech

After building, run this regression check from the source folder. It exercises the capture buffer formats, quiet-speech detection, and Whisper using fixture audio. Add `--metal` to the last command to run Whisper on the GPU.

```sh
swiftc -O -swift-version 6 -module-cache-path .build/swift \
  -import-objc-header Native/CallNotesBridge.h -L .build/rust/release -lcall_notes_backend \
  -L .build/native -lCallWhisper -framework Security -framework CoreFoundation \
  -Xlinker -rpath -Xlinker "$PWD/.build/native" \
  Sources/Audio.swift Tests/Microphone/main.swift -o .build/test-microphone
.build/test-microphone
```


## Portability

The Rust crate uses the platform Documents location and has no dependency on Apple frameworks in its default configuration. Run `cargo test --manifest-path Backend/Cargo.toml` for the portable backend tests. The macOS build enables the Whisper adapter and links whisper.cpp with Metal.

### Linux Wayland desktop

Unpack the amd64 archive and run `./call-notes-desktop` from a Wayland session on a glibc distribution. On NixOS, use `./run-nixos.sh` or `bash ./run-nixos.sh` to launch with the Bash you already have. Keep the archive's directory structure intact. The desktop session supplies the GPU driver, screen-sharing portal, and PipeWire services. The app uses the standard PipeWire commands `pw-record`, `pw-dump`, and `pw-play` for audio. On distributions that split these utilities into a separate package, install that package if the commands are missing.

1. Create or choose a campaign and enter the Discord server name and exact display names of the channel members.
2. Select **Capture** and choose the Discord window or the display that shows the voice roster. Keep the speaker rings and names visible. App capture can find Discord and Vesktop audio streams through PipeWire.
3. Choose **Start transcript**. For a solo check, choose **Transcribe microphone only** from the arrow beside **Capture**, speak, and pause. With Discord quiet, the transcript uses **You**.
4. Open a saved session to search, double-click and edit sequences, highlight selected passages, or play recordings at the transcript timestamps. Use **Transcript actions (…)** for Obsidian Markdown, ZIP transfers, or the selected session's JSONL path.

The amd64 distribution includes the English Whisper model, CPU and Vulkan inference, FFmpeg, and local speaker-name OCR. In **Settings**, use **Auto** to select acceleration or **CPU** to bypass GPU inference. CUDA and ROCm require a Whisper adapter built with the corresponding toolkit. Importing a text-based PDF uses `pdftotext` from Poppler.

For a complete release from Apple Silicon, use [the architecture build commands](#choose-an-app-architecture). The following lower-level commands are for development with a separately configured Linux toolchain. Set `CALL_NOTES_WHISPER_LIB_DIR` to the directory containing the Linux `libCallWhisper.so` built from `Native/CMakeLists.txt`. Then run `bash Linux/Desktop/build-portable-amd64.sh /path/to/static-libraries` with the amd64 archives for xkbcommon, Fontconfig, FreeType, Expat, libpng, bzip2, Brotli and zlib. Build the Rust frame reader with `bash Linux/Desktop/build-frames.sh /path/to/package/tools`. This uses pkg-config and libpipewire-0.3 development headers for the C shim. For cross-compilation, set `CC`, `RUST_TARGET`, `RUST_SYSROOT`, `PIPEWIRE_CFLAGS` and `PIPEWIRE_LIBS`. The development fallback uses GStreamer PipeWire. Refresh crate notices when packaging manually.

```sh
cargo metadata --locked --manifest-path Linux/Desktop/Cargo.toml --features live-whisper \
  --filter-platform x86_64-unknown-linux-gnu --format-version 1 | \
  python3 scripts/package-rust-licenses.py /path/to/package/licenses
```

- **Whisper acceleration.** `Auto` uses the GPU devices that the compiled Whisper backend and installed driver can expose. It tries discrete GPUs before integrated GPUs, prefers a vendor-specific backend over Vulkan within each class, and falls back to CPU. Explicit CPU, Metal, CUDA, ROCm and Vulkan selections use their requested backend.
- **Discord window or display.** Choose the Discord window if your portal supports window sharing. If sharing a display, choose the one that shows Discord and keep the voice roster or call tiles visible. Other apps can overlap the Discord window as long as they leave the speaking indicators and names visible. Speaker detection uses those pixels. Microphone and Discord playback capture are separate from screen sharing.

Run the screen picker probe from the Wayland session with Cargo. It checks that the portal can open a PipeWire video stream and then closes the session.

```sh
cargo run --locked --manifest-path Linux/Cargo.toml -- --list
cargo run --locked --manifest-path Linux/Cargo.toml -- --window
cargo run --locked --manifest-path Linux/Cargo.toml -- --display
```

On Linux, the Whisper probe builds with Vulkan by default. It requires Cargo, CMake, a C/C++ toolchain and the Vulkan development tools, including `glslc`. Set `CALL_NOTES_WHISPER_BUILD=cpu` for a CPU-only build. A CUDA build for the GTX 1080 Ti requires a Pascal-compatible CUDA 12 toolchain with `CUDAARCHS=61`. A ROCm build for the RX 9070 XT requires a compatible HIP toolchain for `gfx1201`. Intel integrated graphics use the Vulkan build with the Mesa Intel driver when supported by the installed stack.

```sh
bash scripts/probe-whisper.sh --list
CALL_NOTES_WHISPER_BUILD=cuda CUDAARCHS=61 bash scripts/probe-whisper.sh --list
CALL_NOTES_WHISPER_BUILD=rocm bash scripts/probe-whisper.sh --list
```

To try automatic selection during inference, use the same build profile and supply a Whisper model and mono 16 kHz `f32le` audio. The probe reports the selected backend alongside the transcript.

```sh
ffmpeg -i sample.wav -ac 1 -ar 16000 -f f32le /tmp/call-notes-probe.f32le
bash scripts/probe-whisper.sh auto /path/to/model.bin /tmp/call-notes-probe.f32le
```
