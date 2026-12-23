# Power Word Quill

Power Word Quill is a local, searchable record of Discord calls and in-person games. Version 0.5.2 uses one Rust desktop for Apple Silicon macOS, Linux Wayland and Windows 11. It uses [upstream GPUI](vendor/README.md) and GPUI Kit with the existing Rust backend and campaign archives. The native Mac media and capture helpers still use Swift.

| Desktop target | Window rendering | Capture and speaker detection |
| --- | --- | --- |
| macOS 15+, Apple Silicon | Metal | ScreenCaptureKit, AVFoundation and Vision |
| Linux amd64 and arm64, Wayland | Vulkan preferred, EGL fallback | Desktop portal, PipeWire and Tesseract |
| Windows 11 amd64 and arm64, experimental | Direct3D 11 | Discord window capture, WASAPI process loopback and Tesseract |

Both Windows architectures support LLVM-MinGW builds from macOS or Linux and a separate MSVC build on Windows. Test Discord capture and playback on a physical Windows computer before relying on them for a call. Graphics rendering and Whisper acceleration are separate settings. See [building](#build), [Linux runtime packages](#linux-wayland-desktop) and [NixOS](#nixos).

**Trying a new build safely.** GPUI reads campaigns from the normal transcript root. Close other copies before writing to the same campaign. The Mac desktop keeps its settings separate from the retired SwiftUI app. To test with an empty library and skip legacy migration, set `CALL_NOTES_PREVIEW_HOME` to a new directory before launching the executable. Import a ZIP there to try an existing campaign without changing the original.

## Use the app

1. Open **Power Word Quill.app** on macOS or run **power-word-quill** on Linux or Windows. On Mac, allow the microphone when prompted. Launching the app leaves both the microphone and screen streams closed.
2. Join your Discord call, tell participants before recording, choose or create a campaign and click **Capture**. On macOS 15.2 or later, choose a single Discord window or the Discord app in the system picker. The preview reads speaking indicators without recording audio. On Wayland, pick a window or display through the desktop portal. On Windows the preview finds the largest restored Discord desktop window automatically. Keep the roster or voice tiles visible in that window. A minimized window may stop providing frames. On Windows, a hardware-accelerated Discord window may return blank frames.
3. Choose **Start transcript** once the source is ready. The app waits for a microphone buffer and, on Mac, confirmation that the Discord audio stream started before it saves a session. Silence is fine. **Settings → Audio** offers input and playback devices, ZIP mix format, skip intervals, Whisper acceleration and a model file picker. Discord keeps its own output routing. The arrow next to Capture also offers microphone-only recording, which works without screen access.
4. The header opens the assistant on the left. With it closed, the right-hand panel shows **References**, **Highlights**, **Actors** or **Chapters** alongside the transcript.
5. Search by words, speaker name, or reference. Hover over a reference chip for an excerpt. Click it to read the section. Use the session picker to review older calls.

**Pause** takes a break without ending the session. Power Word Quill omits the break from both the recording and the transcript. **Resume** continues the same recording. Transcript clocks reflect the time of day, and playback skips the break. A phrase captured just before pausing may still finish transcribing.

**Mac sharing.** On macOS 15.2 or later, the picker grants access to your selection. Power Word Quill does not request system-wide screen access or offer an entire display. A covered window can still provide speaker activity. Cancelling creates no session. **Start transcript** enables Discord audio on the same stream. Stopping transcription returns to the silent preview. To end the preview, open the arrow beside **Start transcript** and choose **Stop sharing**. The next share opens the picker again.

On macOS 15.0 and 15.1, use **Find Discord**. This older path needs **Screen & System Audio Recording** permission to locate a restored Discord window. Microphone-only transcription works on all supported macOS versions without a share. If microphone permission is missing, open **System Settings → Privacy & Security → Microphone**, allow Power Word Quill and return to the app or click **Recheck**.

If a selected device disappears, follow the device prompt to choose another one or reconnect it. Power Word Quill tries to open the microphone again and checks for audio buffers. On macOS, check **System Settings → Privacy & Security → Microphone** if permission is unavailable. Microphone recovery leaves Discord capture running.

Discord playback can contain multiple people speaking at once. Power Word Quill measures how long each recognized speaker was active in a phrase and assigns it to the speaker with the longest duration. It uses **Discord speaker** when there is no matching ring. It labels significant microphone speech **You** when Discord is quiet. During overlapping speech, the audio inputs are still transcribed separately. Headphones help keep call playback out of the microphone.

The sidebar contains **References**, **Highlights**, **Actors** and **Chapters**. Speaker identification continues automatically.

In **References**, import a text-based PDF, DOCX or Markdown document into the active campaign. Expand each document to browse its headings and subsections. The transcript shows matching headings, numbered citations and quoted definitions as rounded chips. Hover to preview the source. Click a heading or a transcript citation to read the article in the References sidebar. Use the back arrow or press **Backspace** to return to the expanded list. Backspace still edits the search field while it has focus. Double-click the document name to rename it. At the right of the document, click **ACTIVE** to switch it to **INACTIVE** and exclude it from matching, review and assistant retrieval. Click again to restore it. You can still read the document while it is off.

### In-person tables with the XVF3800 (experimental)

This mode uses a single four-microphone array without Discord or screen sharing. Tell everyone before the sound checks and recording. Add the players as channel members of the active campaign.

The reSpeaker XVF3800 with XIAO ESP32-S3 [ships in I²S mode](https://wiki.seeedstudio.com/respeaker_xvf3800_xiao_getting_started/). Connect the array’s USB port to the computer with **six-channel 16 kHz USB firmware** and [route channels 3–6 to raw microphones 0–3](https://github.com/respeaker/reSpeaker_XVF3800_USB_4MIC_ARRAY/blob/master/python_control/readme.md). Check that the OS exposes six discrete channels. On Linux use a multichannel PipeWire source without remixing. On Windows use a six-channel 16 kHz shared-mode endpoint. PWQ does not flash firmware, configure the array or receive wireless audio.

1. Open **Capture ▾ → In-person table** while screen sharing is off. Use the microphone dropdown at the top to choose the array. A new layout starts with your preferred input. Saving the layout remembers the array for this campaign and leaves **Settings → Audio** unchanged. Choose a shape or click **Draw** and mark the corners in order. The default rectangle represents a 340 × 170 cm tabletop inside a 600 × 300 cm room.
2. Choose **Edit dimensions** to enter table width and depth, room width and depth, and grid spacing (initially 50 cm). **Settings → General → Localization → Measurement units** defaults to metric. Hover over the label for its in-person use. Imperial accepts inches or feet and inches such as `8' 6"`. **Apply dimensions** rescales the outline and refreshes the heatmap. The room grows to fit a larger table if you leave its size unchanged. Existing seats, the microphone and obstacles keep their distances from each other.
3. Use **+** and **−** to zoom. Select **Pan** and drag the grid even at 100%. **Reset Zoom** recentres the room at 100%. **Snap to grid** shows the grid and previews the nearest intersection when placing an item. Apply changes in **Edit dimensions** to use the new grid for future placements and moves. Existing positions stay put. To mark a laptop, GM screen or other obstacle, choose **Exclude area** and drag a rectangle or select opposite corners. **Undo area** removes the last one.
4. **Optimise Placements** suggests a seat for every campaign member and moves **M**, the microphone, to a clear spot. It tries several seating arrangements around the outline, keeping seat centres at least 55 cm apart and directions at least 12° apart. Use **Undo** and **Redo** while editing to step through layout changes, including automatic placement, drawing and calibration. If no arrangement fits, the draft stays unchanged. You can also use **Add seat**, assign names by number and **Move** individual seats. With the map focused, use arrows to move, Shift+arrows for fine adjustments when snapping is off, and Enter to place.
5. With at least two seats, **Heatmap** compares microphone positions across the tabletop, normally every 10 cm. Green is better, red is worse. The ring marks the best clear position found, measured from the upper left of the room. The estimate favours distinct directions, balanced distances and a shorter distance to the farthest player. It cannot predict echoes or acoustic shadows. Choose **Use best position** after manual changes, or **Move mic** to match the real array. **Save layout** keeps the campaign plan without starting a session.
6. Arrange the physical seats and array to match the plan. Use **Calibrate** to have each person speak alone from their seat for three seconds. Recalibrate after moving seats, moving or rotating the array, or changing channel routing. **Start transcript** saves the plan and starts local capture. Changing input devices requires stopping the session.

Calibration keeps relative arrival times and signal level. It discards the sound-check audio and does not train on voices. The live beam follows confident directions. Unknown voices may appear as **Microphone**. Two simultaneous directions can trigger a recording health marker and a Review Queue entry. For a missed or misattributed voice, assign the intended speaker to the entry and run **Rewhisper**. It attenuates the other direction only for detected overlap. The original playback audio stays intact. Similar directions, three or more voices and reverberation can defeat separation.

The private session file `recording.spatial` holds seat names, delays and four-channel audio for detected overlap only (about 7.7 MB per minute of overlap). It and the device-local `room-layout.json` stay out of ZIPs. Imported and audio-merged sessions use normal microphone playback and Rewhisper. Text-only merges can still use the original recording’s directional data while it is retained.

### Language and accessibility

In **Settings → General → Localization**, choose English, Deutsch, Français, Español, 简体中文, 日本語 or 한국어 and save. The language changes interface labels, tooltips and common messages locally. Campaign content, imported reference excerpts and recordings keep their original language. Speech recognition still expects English. The bundled model is `small.en` and the decoder requests English even with a custom model.

Use **Accessibility** in the same tab for high contrast in light or dark mode, reduced motion and persistent notices. Use **−** and **+** to preview transcript and Review Queue text at 75% to 200% in 5% steps. Save to keep the size or cancel to restore it. The system's reduced motion preference at launch also applies. Disabling high contrast restores your chosen theme.

The six translations are AI drafts. To improve one, edit its UTF-8 JSON file in [crates/quill/locales](crates/quill/locales). Change only the values. Preserve the English keys and all placeholders. Named placeholders such as `{speaker}` can move within the sentence. Keep anonymous `{}` placeholders in order. Missing strings fall back to English. Run `cargo test --locked -p power-word-quill i18n` and rebuild to see changes.

### Appearance and window controls

The toolbar places the campaign picker and its attached edit pencil between Settings and the light/dark switch, followed by Capture. The edit pencil is disabled until a campaign is selected. **Follow live** beside Review Queue starts on. A broadcast icon means the view follows new speech. Turn it off to read older entries without stopping capture. The switch shows a plain thumb while off.

Open **Settings → Theme**. The toolbar switch and appearance buttons put **Light** on the left and **Dark** (the default) on the right. Choose an appearance and a colour card to preview the whole window. **Save changes** remembers both choices on this device. **Cancel** restores the previous appearance. The sun or moon switch beside the campaign changes modes immediately within the same theme.

Choose **Custom** beside **Solarized** and **Everforest** to edit **Background**, **Text**, **D20** and **Quill**. Enter six HEX digits with or without a leading `#` (for example, `#91DFBA`). Each complete colour updates the preview. **Light** and **Dark** each have four independent values. **Reset** restores just the displayed mode. Saving checks both modes and takes you to any invalid field.

The app uses these colours to build a palette of 15 roles, including surfaces, borders, selection and highlights. The D20 and quill colours also supply the primary and secondary accents. The logo keeps the exact colours you choose for those two parts. The app adjusts surfaces and text for readability, so some displayed colours may differ from the values you enter.

The eleven original themes are **Original Gold** (the default), **Moonmint**, **Gilded Grove**, **Frost Rune**, **Starweaver**, **Phoenix Down**, **Verdant Seal**, **Royal Script**, **Dragonblood**, **Deepwater** and **Iron Gall**. There are also light and dark variations inspired by [Catppuccin](https://catppuccin.com/palette/), [Dracula](https://draculatheme.com/spec), [Gruvbox](https://github.com/morhetz/gruvbox), [Tokyo Night](https://github.com/folke/tokyonight.nvim), [Solarized](https://ethanschoonover.com/solarized/) and [Everforest](https://github.com/sainnhe/everforest). Small text and controls use contrast-adjusted colours. The launcher keeps the gold icon. The 48 px Raven appears inside the Assistant panel.

Drag the top strip beside the window controls to move the window. Double-clicking that strip uses your desktop’s window behaviour. The toolbar beneath it stays interactive. macOS keeps its native traffic lights. Windows has minimize, maximize or restore, and close controls on the right. On Wayland, the app requests client-side decorations, follows the desktop's button layout when available and leaves tiled edges to the compositor. Right-click the top strip on Windows or Wayland for the system menu where supported.

### Recording health and Obsidian hints

During capture, watch for warnings about missing microphone buffers, stale Discord frames, visible remote activity without audio, or transcription delays and failures. Choose a session and open **Transcript actions (…) → Recording health** to inspect its markers. Once recording finishes, use a marker to listen from just before the event. A warning points to a possible gap. It cannot recover audio that never reached the recorder.

Set **Obsidian Vault** in **New Campaign** or use the pencil beside the campaign name to open **Campaign Settings**. To edit an inactive campaign, use **Settings → General → Edit campaign…**. Click **Choose folder…** under **Obsidian Vault** or enter an absolute path. The choice takes effect when you save the campaign. Each campaign starts with no vault. Whisper hints, live session notes and the References tab share that campaign’s choice on this device. Use a separate vault for each campaign so their references and session filenames stay independent. Whisper refreshes its name hints at the start of a session. Power Word Quill reads Markdown filenames and simple frontmatter fields (`name`, `title`, `alias`, `aliases`) locally. When recent unprompted speech matches a distinctive word, Whisper can use up to three related names in the next phrase. Disconnect the folder to stop using it for future sessions. Whisper reads metadata only. It skips hidden folders, generated output and symlinks, and runs no Dataview queries. The vault stays local. Names transcribed into dialogue can be shared like any other transcript text.

## Campaigns and storage

Use **Campaigns → New Campaign** to enter the campaign name and Discord server name. When a selected Discord window exposes a recognized server name, Power Word Quill selects its matching campaign. Pick the campaign manually when the server name is hidden or ambiguous. The selected campaign scopes the session picker, transcripts, actors and highlights.

Use the pencil beside the campaign or **Settings → General → Edit campaign…** to update a campaign. Use the **Speaker** column to manage Discord display names. Check **GM** beside a speaker to designate the game master. Checking another speaker moves the selection. Uncheck the current GM to leave the role empty. Power Word Quill uses the list to match live speaking indicators and populate the speaker picker. Set a member’s **Default Actor** to fill in the actor when their Discord speech is transcribed.

With a member list, automatic detection only assigns names from that list. Add guests before the call. Sharing a covered window can still provide frames with clipped labels or badges next to a speaking ring. If the name cannot be matched, the entry uses **Discord speaker** or is skipped under **Skip unidentified Discord audio**. Without a roster, macOS can use the name read from the screen directly.

In **Settings → General → Transcript folder**, use **Choose folder…** or enter an absolute path. **Save changes** moves the campaign folders. Cancel leaves them in place. The default is a `Transcripts` folder inside your system’s Documents directory, usually `~/Documents/Transcripts` on macOS. The app stores each campaign under its own folder. Public JSONL files are directly inside the campaign folder. Recordings and private archive data are in its `.callnotes` subfolder.

Legacy transcripts, recordings, binned entries, highlights and actors are copied into **Imported sessions**. The dash in the server field leaves automatic matching off. Set your own server in Campaign Settings to enable it. Existing campaigns keep their names and settings. The legacy source folders are retained as a migration backup. Discord window frames are processed in memory. The built app can transcribe offline.

## Foundry VTT 14

Foundry is optional. You can record Discord without it. The [companion project](https://github.com/vechs/power-word-quill-connector#readme) includes **PW: Quill (Connector)** for Foundry and **PW: Quill (Relay)** for the server. The module ID is `power-word-quill-connector`. The GM connects the roster, each player shares eligible events from their own browser, and the Power Word Quill user decides when to record those events.

### Pair once

These steps describe module v0.2.4. Check the installed version in Foundry Setup. The stable link always serves the latest published release.

1. **Host.** Run one relay per Foundry instance. Set the exact browser origin and give each world its own GM key in `relay/config.yaml`. The [Compose setup for Caddy](https://github.com/vechs/power-word-quill-connector#run-with-compose-and-existing-caddy) uses `ghcr.io/vechs/call-notes-relay` on Linux AMD64 or ARM64, mounts the config read-only and publishes a loopback port. Set `foundry_url` to an address reachable from the relay. The default `http://localhost:30000` works only when Foundry shares its network namespace. The relay checks reachability when the GM connects. Events arrive over WebSockets.
2. **GM.** In Foundry Setup, choose **Add-on Modules → Install Module** and paste the [stable manifest URL](https://github.com/vechs/power-word-quill-connector/releases/latest/download/module.json). Enable **PW: Quill (Connector)** in the world. In **Configure Settings → PW: Quill (Connector) → Configure relay**, enter the public HTTPS relay URL and that world's GM key. Choose **Save and connect**.
3. **Player.** In Power Word Quill, click **Register FoundryVTT** just below the vault in Campaign settings. After registration this button reads **Edit FoundryVTT**. Enter the same trusted HTTPS base URL without `/v1/events`, copy the generated player token and save the campaign. In your Foundry account, open **Configure relay**, verify the address, paste the player token and choose **Save and connect**. No GM approval is needed.

### Record a session

With connector **v0.2.3** or later, the active GM and registered players reconnect when they enter the world in the same browser profile. Either can join first. Keep both Foundry sessions open. **Connected · waiting for the recorder** means the player is ready.

Start the transcript and select **Connect Foundry** in Power Word Quill for each session. **Disconnect Foundry** leaves voice capture running. Pausing skips tabletop events during the break. Temporary interruptions show a reason and a retry delay. Choose **Cancel Foundry retry** to stop attempts, or **Retry Foundry** after resolving a blocking error. The relay has no history to replay after a pause or disconnection. See the [connection diagnostics](https://github.com/vechs/power-word-quill-connector#connection-status-and-authentication-limits).

**Upgrades.** Version 0.2.4 changes the Foundry module ID. If upgrading from 0.2.3 or earlier, disable the previous module in each world and install the new connector using the stable manifest above. Enable it, pair the GM and players once in each browser profile, and check event filters. Existing campaign tokens and relay protocol 1 remain compatible. Subsequent updates use Foundry’s update button.

### Control what gets recorded

**Event filters.** In the player’s Foundry settings, **Save filters** controls which public events leave the browser. Use **Campaign Settings → Edit FoundryVTT → Events to record** to further restrict events recorded on this device. All 12 categories start enabled. Reconnect after changing desktop filters. Previously recorded events remain unchanged.

**Encounters on supported systems.** Blue timeline flags mark encounter starts and ends, rounds and visible player turns. They have playback waypoints and use the same read-only Foundry feed as dice rolls. They never create chapters. Only encounters with a visible player-owned character are eligible. The module omits hidden and NPC turns.

**Visibility.** Only the player’s own module sends their eligible public events. The module checks [message and content visibility](https://foundryvtt.com/api/v14/classes/foundry.documents.ChatMessage.html) before sending. It skips whispers, blind or GM-only rolls, hidden speakers, NPC statistics, unknown rich cards and raw HTML. Private rolls produce no marker. Public text, dice and supported system actions appear as distinct read-only timeline entries. When the connector identifies a Hero Point reroll, it has its own label and event kind. Ordinary rerolls remain distinct. As with speech, public text can include spoilers if a participant types them.

**Corrections.** When Power Word Quill first generates session notes, it looks for likely character or user name misspellings and misheard Hero Point phrases within 20 seconds of public events. Open the **Assistant** to accept or reject suggestions. This offline pass needs no provider key. Optional Review Queue requests can include nearby public event excerpts as evidence. Events cannot be edited as speech, merged into dialogue or targeted by an assistant correction. Their timestamps and public descriptions travel with Markdown, Obsidian notes and session ZIP files.

**Credentials.** Power Word Quill stores the URL, player token and event exclusions in the owner-only file `<campaign>/.callnotes/.foundry.json`. The public relay URL is a Foundry world setting. The player’s User document holds a verifier. The module saves the key in a hidden client setting for this browser profile, world, user and role. Use separate trusted profiles for GM and player. A hidden setting is accessible to scripts on the same Foundry site.

When **Saved in this browser** appears, leave the key blank to reuse it. A new profile or cleared site data requires pairing again. Changing relay addresses requires a new key. To revoke registration, choose **Disconnect and forget** in Foundry. Removing the desktop registration alone leaves the Foundry registration in place. The JSONL feed and ZIP exclude the registration file.

## Ignore Discord speakers

In **Settings → Discord**, enter the participant’s Discord display name and press **Enter** or click **+**. Save your changes. Names match in full, regardless of capitalization. The list persists between calls.

Keep the person’s Discord display name and speaking indicator visible. Phrases attributed only to ignored speakers are skipped. When an ignored speaker overlaps with another recognized speaker, Power Word Quill keeps the other speaker's transcript from the shared Discord audio. This applies to the transcript and live JSONL feed. Ignored names are also omitted from live Discord activity. The Discord track and exported mix still include ignored speakers.

**Skip unidentified Discord audio** is enabled by default while the ignore list contains names. It filters phrases that would otherwise appear as **Discord speaker**, including audio from an unidentified music bot. Keep names and speaking indicators visible for the people you want to transcribe, or turn off this setting to keep unidentified phrases.

## Keyboard shortcuts and search

**Settings → Hotkeys** lets you reassign 23 workspace, navigation and playback commands. Choose a key button and press the new combination. Escape cancels recording the shortcut. Check any conflict warning, then choose **Save changes**. One custom shortcut replaces all aliases for that command. Use **Reset** on a changed command or **Reset all** to restore defaults. Tab navigation, text editing and selection commands stay contextual. The table below shows defaults.

Open **Keyboard shortcuts** and type part of a command or key name to filter the list. The guide shows the current playback intervals and the configured transcript submit key. **Escape** returns to the previous view. Linux and Windows keep **?** available while typing in a text field.

| Action | macOS | Linux and Windows |
| --- | --- | --- |
| Keyboard shortcuts | ⌘/ or F1 | Shift+/ or Ctrl+/ or F1 |
| Find | ⌘F | Ctrl+F |
| Find and Replace | ⌘⇧F or ⌘⌥F | Ctrl+Shift+F or Ctrl+H |
| Next / previous match | ⌘G / ⌘⇧G | Ctrl+G / Ctrl+Shift+G |
| Scroll a page | Page Up / Down or Fn+↑ / ↓ | Page Up / Down |
| First / last entry | Home / End or ⌘↑ / ↓ | Home / End or Ctrl+Home / End |
| Settings | ⌘, | Ctrl+, |
| Review Queue | ⌘⇧R | Ctrl+Shift+R |
| Toggle Follow live | ⌘⇧L | Ctrl+Shift+L |
| Jump to playback position | ⌘⇧J | Ctrl+Shift+J |
| Toggle Assistant | ⌘⇧A | Ctrl+Shift+A |
| Start Multi-Select | ⌘⇧M | Ctrl+Shift+M |
| Highlight selected transcript text | H | H |
| Undo a table edit | ⌘Z | Ctrl+Z |
| Redo a table edit | ⌘⇧Z | Ctrl+Shift+Z or Ctrl+Y |
| Slow down / speed up | `[` / `]` | `[` / `]` |
| Normal speed | `=` | `=` |

**Find** selects the live transcript search field. It filters dialogue, speakers and references without changing any entries. Use **Enter** or **Shift+Enter** in a search field to step through matches. **F3** and **Shift+F3** also work. Page and boundary keys scroll the transcript or the open Review Queue. Navigating the transcript this way turns off Follow live.

**Find and Replace** opens a separate dialog with a copy of the current query. It searches editable dialogue across the selected session or **All Sessions** in the current campaign, independently of the live filter. Matching is literal and ignores case unless you enable **Match case**. Check the before and after preview, then replace one occurrence or confirm **Replace All** for the displayed entry count. Binned entries and Foundry events are excluded. Each changed entry gets one text correction in JSONL, with bulk changes grouped by session for undo.

Use **Tab** and **Shift+Tab** to move between controls. In a dialog these keys stay inside the dialog. Enter or Space activates a focused button.

**Messages** appear in a banner in the workspace, Review Queue or current dialog. Select **×** on the right to dismiss a message without closing the dialog or discarding your edits. Success notices clear automatically after about eight seconds unless **Keep notices visible** is on. Dismissing a warning leaves the underlying problem unchanged. For example, an edited generated note remains protected from overwrites.

Open a dropdown with a click, Enter, Space or an up/down arrow. You can also type directly on a focused dropdown. In an actor dropdown, type any part of a name to hide non-matches. Names beginning with the search text appear first. The filter stays active while the dropdown is open. Use **Backspace** to shorten it. Other dropdowns jump to a name when you type its first letters within 800 ms of each other. Press **Enter** to apply the highlighted option. Selecting an actor in the transcript returns focus to the workspace, so **Space** resumes or pauses playback. **Escape** cancels. Use arrows, Home, End or Page Up/Down for longer menus. In Sessions, Right and Left move between a finished session and its Bin action.

## Highlights and playback

- **Highlight a passage.** Select text within a transcript entry and press **H**, or right-click and choose **Highlight Selection**. In **Highlights**, select the sticky note to open a 5×2 colour grid. Click a swatch or use the arrow keys and Enter. **Reset** restores the theme’s quill colour. The passage and its card share the tint. Double-click a highlight to add or edit a note. Save an empty note to remove it. The chevron hides the note below the divider and keeps the quote visible. Notes and colours travel with ZIP exports. Markdown exports include the notes beneath their quotes.
- **Organise highlights.** Use **Sort By** to group by session, speaker or colour. Within a group, entries follow session and timestamp order. Click the adjacent arrow to reverse the order. **Collapse All** and **Expand All** act on the notes in Highlights, documents in References, the current cast in Current Actors, or the catalogue groups in All Actors.
- **Play a recording.** Choose a finished session in the session picker and use **Play recording**. Click a timestamp with a play icon to start at that transcript entry. Sessions recorded before this feature was added have transcript text available for reference.
  Space toggles playback, Left and Right skip backward and forward (10 and 30 seconds by default, configurable in Settings), and Shift–Left or Shift–Right jumps between entries. All Sessions shows local date separators. Saved recordings remain playable during a new call.
- **Playback speed.** Use **−** and **+** on the player or press `[` and `]` for 0.25× through 8×. Click the speed or press `=` for 1×. The player and Review Queue share the rate until you quit. Seeking uses recording time at every speed. Playback preserves pitch and leaves recording, transcription and export unchanged. Linux and Windows need FFmpeg with the `atempo` filter.
- **Review Queue.** Open the queue for the current session or All Sessions. Local language analysis flags likely transcription and attribution issues using the campaign roster, actor names, references and nearby dialogue. For a suggested campaign term, use **✓** to apply the displayed replacement or **×** to keep the original. Either choice marks the current version reviewed. Only accepting writes a text correction to JSONL. Other flags still need manual review. Double-click an entry to edit. Saved reviews leave the queue and advance playback when the top entry is resolved. Refresh to include new live entries. The queue and main player share the same recording and position. **Jump to** beside playback takes you to the corresponding entry.

New Discord sessions save two synchronized lossless WAV tracks, **Mic** and **Discord**. Microphone-only sessions save just **Mic**. The Discord track includes everyone on the call. Playback combines the tracks in memory. Adjust or mute each source independently in the main player or Review Queue. Click a source name to mute it or drag its slider. With a slider focused, arrows adjust volume by five percentage points and Home/End set the minimum or maximum. Rewhisper can isolate a source and check both sources for missed dialogue.

**All Sessions** initially loads the latest finished recording. Older recordings play without conversion. **Mixed recording** indicates an older mix or a merge that includes mixed-only audio.

**Long sessions and recovery.** The recorder checkpoints five-minute segments on one continuous timeline. Stop joins them into one file per source, verifies the files and removes the segments. After an interruption, reopen the campaign to recover saved audio in the background. A few seconds of buffered audio and pending Whisper work can be lost. Recovery leaves the transcript intact and never resumes capture automatically. If recovery fails, keep the session folder intact, check free space and reopen the campaign to retry.

Allow about **230 MB per hour** for both sources or **115 MB per hour** for microphone only (16 kHz, 16-bit). Joining needs temporary space for another copy. For 12 hours of Discord audio, plan for at least **5.6 GB** free before starting, plus room for other work. The finished tracks occupy about **2.8 GB**. Low-space warnings estimate remaining recording time including finalization. If Whisper falls behind, queued phrases can temporarily use additional disk space and stopping can take longer while they finish.

**Settings → Audio → ZIP mix format** sets the portable mix format for new sessions. The default is AIFF on macOS and MP3 elsewhere. Power Word Quill generates the mix during ZIP export, independently of playback volume. If encoding is unavailable, the ZIP includes a WAV mix. Export needs temporary disk space on the destination volume. macOS bundles FFmpeg. Linux and Windows use the FFmpeg installation described below.

## Actors and transcript corrections

**Actors** has two lists. **Current Actors** is the cast of a single session. A new session inherits the previous session’s cast. Remove an actor here to take them out of the scene. In **All Actors**, the **+** adds an actor. Click the folder icon beside it to name a new group and press **Enter** to create it. Assign actors to groups and use **Import** to bring someone into the selected session. Current cast members are hidden from the groups and Ungrouped until you dismiss them from the cast. They return to their previous group. **All sessions** shows the full catalogue. Removing a mistaken actor from All Actors removes them from session casts while preserving past dialogue and configured member defaults.

Click **Current Actors**, any group name, or **Ungrouped** to collapse or expand just that list. Counts stay visible when collapsed. Import keeps the actor in the catalogue. Moving an actor between groups or removing them from the cast closes the gap immediately.

Transcript actor dropdowns show only **Current Actors** for that entry’s session, even in **All sessions** and the Review Queue. To add a missing choice, select its session and import the actor from **All Actors**. Multi-Select offers actors shared by every selected session. **No actor** clears an assignment. An earlier assignment stays visible if the actor has since left the cast.

Changing the actor from the main view applies it to the remaining entries in that speaker’s turn. The chevron beside a speaker name lets you reassign the whole turn. Double-click transcript text or use its pencil to edit the speaker, actor and text for that one entry. By default **Enter** saves and **Shift+Enter** inserts a newline. Swap these in Settings. The speaker name identifies the person whose voice was captured. The actor identifies the character they are playing.

Shift-click an entry, hold its text for half a second or choose **Transcript actions (…) → Multi-Select**. The menu starts with the first visible entry. Speaker and actor menus stay available for ordinary edits outside Multi-Select. Click to set a new anchor, Control-click to toggle individual rows, Shift-click to select a range, or use Shift and the arrow keys to extend the selection. The transcript keeps its speaker groups. A single outline surrounds each run of selected entries. The toolbar below playback lets you assign a speaker or actor, or move the selection to the Bin. Each changed entry gets its own correction. Leave Multi-Select to restore the usual playback shortcuts.

### Merge transcript entries and undo changes

In **Multi-Select**, select two or more consecutive entries and choose **Merge**. They must share a session, speaker, actor and source recording. A search cannot hide intervening speech to make a selection contiguous. The first entry keeps its timestamp and playback position. Power Word Quill joins fragments locally, smoothing spaces and punctuation at the boundaries. For example, “Tickets.”, “and...” and “confirmations that we printed for the trip.” become “Tickets and confirmations that we printed for the trip.” Double-click to refine the result.

Open **Revision History** on the resulting entry and choose **Undo** to bring the fragments back. You can also redo the change or restore a specific saved version. For grouped speaker and actor changes, **Undo group** applies within the session and checks for later edits first. History reflects the versions saved in the session journal.

## Chapters and session notes

1. Select a session and open **Chapters**. Use **Add** or mark an entry directly. Use the bookmark beside playback on the row.
2. Choose chapter or scene and enter a title. Markers appear in transcript order. Use scenes for events within a chapter. Select a marker to jump, or use the edit and remove controls. A marker follows its entry through transcript merges and undo. Session merges copy the markers onto the new timeline.
3. When recording ends, Power Word Quill automatically selects representative excerpts across the session and identifies possible **NPCs**, **Lore** and **Quests** from dialogue. This works offline without a model download. Each finding points back to the source. These are drafts and can miss context or misclassify characters.
4. Generate notes for older sessions or refresh them after edits and binning. Old results are hidden when the visible dialogue changes. Generating notes leaves transcript text and JSONL untouched. Chapter markers and session notes travel with the session in a ZIP.

### Obsidian campaign vault

Saving a blank vault in **Campaign Settings → Obsidian Vault** creates these folders. Obsidian’s own hidden settings can already be present. An existing vault with other content skips the template. Recording still creates the two session directories as needed. Existing vaults with the earlier folder name keep using their original paths, tags and embeds. There is no need to move or rename notes.

```text
Power Word Quill/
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

- `Player Notes/Sessions/Session 001 - 2026-12-03.md` is yours. It starts with YAML frontmatter, the embedded summary, a link to the full transcript, a horizontal rule and a **Player notes** heading. Power Word Quill never rewrites an existing player file. You can add your own properties and keep typing while the summary refreshes.
- `Power Word Quill/Sessions/Session 001 - 2026-12-03.md` is managed by Power Word Quill. It contains the summary, NPCs, lore, quests, chapters, transcript, cited references and a link back to the player note. Its frontmatter includes the session UUID, campaign, alias, UTC start, actors, speakers and tag. Timestamps link to the supporting transcript blocks. Keep your own edits on the player page. Power Word Quill refuses to replace unrelated files or a manually changed generated page.

In Obsidian’s Reading view or Live Preview, the player page uses a [native note embed](https://help.obsidian.md/embeds) such as `![[Power Word Quill/Sessions/Session 001 - 2026-12-03#Session summary]]`. Invisible HTML comments delimit the embed in the Markdown source. The next top-level heading keeps the transcript out of the embed. No plugin is required. Even if an editor saves an older copy of the player file, that copy contains only a link to the latest summary.

During capture the generated page refreshes about once a minute using offline excerpts. Recording never starts an LLM. After recording drains, Power Word Quill refreshes the page with the final dialogue and matches related vault notes by unambiguous names and aliases. Generating new notes from **Chapters**, including with a local model, also updates the linked page. To publish an older session or retry a failed write, select that session, generate current notes and choose **Chapters → Publish to Obsidian**. If Power Word Quill reports a conflict, preserve your edits by moving the conflicting generated file aside before retrying.

The filename uses the session’s local start date and reverse position in the full campaign picker at first publication, starting at `001`. This number is independent of JSONL sequences. Later imports, merges and renames leave published filenames and links in place. Moving a session to the Bin leaves both pages in place. When you empty the Bin, you can [keep, archive or delete the paired notes](#obsidian-notes-when-emptying-the-bin). **Transcript actions → Export to Obsidian Markdown** saves a standalone copy without updating either linked note.

**Sync references.** Put Markdown (`.md` or `.markdown`), PDF or DOCX files under `Power Word Quill/References/` or the corresponding `Call Notes/References/` folder in a legacy vault. The active campaign checks for changes about every five seconds. Each readable file becomes a separate document in **References**. PDF extraction uses PDFKit on macOS and Poppler’s `pdftotext` on Linux and Windows. Updating a file at the same path retains its display name and active status. Removing a file or disconnecting the vault removes its linked copy from the active library. Manual imports are independent. Source files are never changed. Extracted documents behave like other references, including in ZIP transfers and the context available to enabled assistant tools. The vault path stays on this device.

### Optional local model

Use automatic offline excerpts during play to keep memory use low. For local Ask, Review Queue and session notes, start a server on `127.0.0.1`, choose it under **Settings → Assistant**, enter its model ID and save. Each server has its own **Local model port**. Changing this field tells Power Word Quill where to connect. Configure the server itself to listen on the same port.

| Provider | Default port | Setup |
| --- | ---: | --- |
| [Ollama](https://docs.ollama.com/faq) | `11434` | Install a local model with `ollama pull qwen3:1.7b`. Choose `qwen3:1.7b` in the app. |
| [llama.cpp](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md) | `8080` | Start `llama-server` with your GGUF model. Use its model ID or the alias you set with `--alias`. |
| [vLLM](https://docs.vllm.ai/en/latest/serving/online_serving/) | `8000` | For example, run `vllm serve Qwen/Qwen3-1.7B --host 127.0.0.1` and use `Qwen/Qwen3-1.7B`. |

Use a trusted local server. Power Word Quill sends no provider key, bypasses proxies and follows no redirects for local inference. It checks Ollama for local GGUF weights or matches the model ID against `/v1/models` on llama.cpp and vLLM before sending dialogue. If the server or model lacks tool calling, set **Tool calls per question** to **0**.

Local inference shares memory and GPU resources with Whisper. The Ollama adapter requests one inference at a time, two CPU threads, a 4,096-token context, up to 768 output tokens, thinking off and immediate unloading. Local reviews batch up to 12 entries. When capture is idle, **Chapters** offers generation with the selected local model, defaulting to Ollama when Assistant uses a cloud provider. Long sessions use a sample of relevant excerpts. Check the linked evidence before relying on the results.

## Optional AI assistant

Local transcription, search and **Review Queue** work without an API key. Use the gear in the left **Assistant** panel or open **Settings → Assistant** to choose a provider and model or type a model ID. The panel shows the current sharing scope. In a question, **Enter** starts a new line. Click **Ask**, press **Command+Enter** on macOS or **Ctrl+Enter** on Linux and Windows to send. You can select answer text and expand the list of tools used. The cloud provider adapters use [OpenAI Responses](https://developers.openai.com/api/docs/guides/text), [Gemini’s OpenAI-compatible endpoint](https://ai.google.dev/gemini-api/docs/openai), [Claude Messages](https://platform.claude.com/docs/en/api/messages/create) or [Grok Chat Completions](https://docs.grok.com/developers/rest-api-reference/inference/chat-completions).

- GPUI uses macOS Keychain, the Linux desktop keyring or Windows Credential Manager. For a cloud provider, unlock the credential store, copy the API key, choose **Store key from clipboard** and clear the clipboard and any clipboard history. Use **Forget key** to remove the saved credential. Key changes take effect immediately, even if you cancel Settings. Keys are separate per provider.
- **Ask** sends your question, campaign and cast information, and relevant text from the selected session or All Sessions to the chosen provider. The initial request includes up to 350 selected entries with nearby dialogue. Settings can add up to 45 entries from other sessions and 10 active reference excerpts. Each question stands alone. Audio and captured frames stay local. The OpenAI adapter sets `store` to false. Check the provider’s [data controls](https://developers.openai.com/api/docs/guides/your-data) before sharing sensitive material.
- **Ask can use local tools automatically.** Cloud providers use your saved key. Local servers work without one. You can leave the Local MCP server off. A tool-capable model can list sessions, request further pages of dialogue, check the roster and cast, search active references and propose text corrections. Power Word Quill runs the tools locally and sends results back to the model. The panel shows tool activity during the question and lists calls with the answer.
- **Sharing scope** applies to every lookup. With a session selected, enable **Include other sessions** to allow more of the same campaign. **All Sessions** already includes the full campaign. Only **Include active references** enables reference search. Binned entries and inactive references are excluded. For example, select All Sessions and ask “When did the party first hear about the treaty? Cite the session and speaker.”
- **Tool calls per question** defaults to 8 and accepts 0–32. Each follow-up can incur additional API charges. Calls in parallel count separately. The Assistant can send up to 512 KiB of additional tool results in one question. At the limit the model gets a final chance to answer without more calls. Choose **Stop after this request** to prevent further calls. Set the limit to **0** for a single request, including when using a model without tool support.
- For an optional model review, open **Review Queue** and choose **Review session** between Refresh and Close. With All Sessions selected, choose **Review all sessions**. Check the flagged entry count, add optional instructions and confirm. Only entries still flagged in that queue are review targets. Saving a manual review before a later batch starts skips that entry. An empty queue makes no requests.
- Each cloud review request covers up to 80 queued entries plus up to four neighbouring queue entries on each side for context. If enabled, a batch can include up to 45 matching excerpts from other sessions and 10 active reference excerpts. Only share content you have permission to send. **Stop after this batch** keeps suggestions already received. Choose **View in Assistant** to review the proposed edits. Running the AI alone leaves the queue intact.
- Completed batches are remembered across restarts. A repeat review skips unchanged entries unless you enable the rerun option. Changes to nearby context, instructions, sharing settings, provider or model can make an entry eligible again. Pending suggestions only last while the app is open. Rerun unchanged entries if you need fresh proposals.
- Choose **Estimate** to preview the review workload locally. Manage spending limits with the provider that issued your API key. After an OpenAI review the Assistant shows reported token totals, including cache and reasoning details when available.
- Compare each original and proposed text with its reason. Accept to apply a normal text correction or reject to leave the entry alone. An edit made since the suggestion arrived prevents stale approval. Unresolved suggestions are held in memory until you quit.

### Local MCP tools

The HTTP server is for external gateways and clients. It exposes the same Rust tools as the built-in Assistant. Its bearer token stays separate from provider API keys and is never included in the built-in Assistant’s requests. An external client has campaign-wide access regardless of the Assistant’s session and reference preferences.

The [Streamable HTTP](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports) server is off by default and works independently of provider keys. Select a campaign and open **Settings → Assistant → Local MCP server**. Leave the port at **8800** or enter another available port, then choose **Start server**. The endpoint and **Copy bearer token** appear immediately. Configure your client with the displayed URL (default `http://127.0.0.1:8800/mcp`) and `Authorization: Bearer <token>`. Keep this token private. An authenticated client can read the entire active campaign’s non-binned dialogue, roster and active reference excerpts. It can forward data to its own model. Switching campaigns or restarting rotates the token. **Stop server** revokes the token and keeps the port for next time. Start and Stop take effect immediately and are remembered across launches. Use **Save changes** to change a running server’s port. Saving `0` disables it and restores the suggested port of 8800. Previously saved ports are preserved. Choose different ports when running MCP and local inference together.

The server accepts stateless JSON-RPC POST requests with `Content-Type: application/json` and `Accept: application/json, text/event-stream`. It replies with JSON or acknowledges notifications with HTTP 202. There is no standalone GET stream. For a whole session, ask the client to use `list_sessions`, `campaign_context` and `read_session` with a session UUID. Pass each `nextOffset` back as `offset` until null. Use `search_references` for relevant context. The `suggest_corrections` tool takes a session UUID and up to 150 suggestions per call. Each contains `line` (entry UUID), `before` (exact current text), `after` and `reason`. These proposals require the same approval in the Assistant panel.

## Live JSONL feed

Power Word Quill creates `<Transcript_Path>/<Campaign_Name>/<session-UUID>.jsonl` when a session starts. Use **Transcript actions → Show JSONL in Finder** to reveal the selected or active file. The feed is UTF-8 with one JSON object and a newline per record. Readers can open it simultaneously and process each complete line as it arrives.

```json
{"seq":1,"type":"speech","start_ms":12400,"end_ms":16100,"speaker":"Taylor","actor":null,"text":"When did you first see the lighthouse?"}
{"seq":2,"type":"correction","ref":1,"actor":"Marigold"}
{"seq":3,"type":"correction","ref":1,"text":"When did you see the lighthouse?"}
```

`seq` starts at 1 in each file and increases with every record. The capture start is time zero for `start_ms` and `end_ms`. Speech becomes eligible to append three seconds after it appears in Power Word Quill. A correction points to the original speech sequence in `ref` and contains the fields that changed. The single-entry editor and a revision restore can change multiple fields together. A correction waits for any earlier records to publish in sequence. Overlapping speech includes `speaker_durations_ms` in the original speech record, then emits a speaker correction for the longest observed duration. Clearing an actor emits `"actor":null`. Consumers should apply corrections in sequence. After a pause, use `recording_offset_ms` rather than elapsed wall time for playback. On merged entries, `recording_offset_ms` gives the playback position in the merged audio or, when `audio_session_id` is present, the named source session’s recording.

A Foundry event uses the next sequence and one point in time. Encounter markers use `foundry.kind` values `encounter_start`, `round`, `turn` and `encounter_end`. The nested `token` is the visible tabletop character name. It is unrelated to authentication. Consumers can anchor a manual insert after a Foundry sequence. Corrections cannot change the event.

```json
{"seq":4,"type":"foundry","start_ms":23500,"recording_offset_ms":19500,"foundry":{"id":"msg17","kind":"hero_point","user":"Taylor","token":"Marigold","text":"Reroll with Hero Point · 17","total":17}}
```

A transcript merge appends one correction to the first entry with the joined text, `merged_refs` (the other entries’ original sequence numbers) and `merged_duration_ms`. Keep the original entries for replay. Apply manual insertions before hiding merged children. Each new list replaces the previous list for that anchor. An empty list restores the original timing and releases its children. Corrections can include an `edit_source` label.

Editing an older session creates its feed on demand. For entries captured before durations were stored, the end and start timestamps are the same. The JSONL feed is a separate output file from the transcript archive managed by the Bin.

Manual entries append a `correction` with a new `seq`, a per-session `manual` number, and an `after` reference. Use `after_type: "seq"` for an original speech or Foundry sequence and `after_type: "manual"` for an earlier manual entry. Render the new row directly after its target. A later edit to that row uses `ref` pointing to the manual insertion's `seq`. Existing speech sequence numbers and recording offsets keep their original values.

## Manage, export and import transcripts

Consecutive sequences from the same speaker and actor share a panel. Speaker corrections can join adjacent matching panels. Each sequence keeps its timestamp, actor, edit, Rewhisper, revision history and Bin controls. Use the Bin button at the far right to hide just that entry from Power Word Quill and Obsidian exports. Open **Bin** and choose **Restore entry** to bring it back.

- **Rename a session.** Select a session, then click the **Rename session** pencil beside the session picker. Clear the name and save to restore the original date or merge title. Names follow sessions through the Bin and ZIP transfers. Changing a name keeps the session ID, JSONL filename, sort order and playback positions intact.
- **Move a session to the Bin.** Use the bin icon beside a finished session in the session picker. Check the session name and confirm **Move to Bin**, or cancel with **Escape**. Open **Bin** on the transcript toolbar and choose **Restore session** to put a session back in the history. Binning an entire session immediately withdraws its public JSONL. The Bin keeps its exact bytes, highlights, notes and recording until you restore or empty it. Restore puts the file back and resumes publication. Binning individual entries preserves the public feed.
- **Empty the Bin.** Confirming **Empty** permanently removes all binned entries and sessions in this campaign from Power Word Quill. For individual entries, published JSONL and the underlying recording remain intact. Their words can still appear in the complete JSONL included in ZIP exports. For whole sessions the feed and session files are deleted. Audio still used by a surviving text-only merge is kept. This action cannot be undone.
- **Merge sessions.** Choose **Merge** beside **Sessions**, name the new session and select at least two source sessions. Select **Merge audio** to join their recordings in capture order, with gaps between sessions removed. The new session keeps original entry timestamps and uses the latest original transcription date for sorting. It appears above regular sessions from that date. The originals stay in the campaign. Merging separate tracks preserves both sources, with silence on Discord during microphone-only sections. Merging only microphone recordings keeps just the microphone. Including an older mixed-only source produces a mixed-only recording. A text-only merge can still play entries from their source recordings.
- **Export to Obsidian Markdown.** Choose a specific session or **All sessions**, then select **Transcript actions → Export to Obsidian Markdown**. Save the Markdown file in your Obsidian vault. The export includes every entry in the selected sessions, with timestamps, speaker names, audio sources, and links to cited reference excerpts in the same note. The search field filters the view.

### Obsidian notes when emptying the Bin

In the GPUI desktop, open **Bin → Empty** in a campaign with a linked vault. Choose an action for each whole session before confirming **Permanently empty bin**. Individual transcript entries never trigger a note action. **Cancel** leaves everything in place.

| Choice | Effect on that session’s notes |
| --- | --- |
| **Keep** (default) | Leave both notes where they are, even if the vault is offline. |
| **Archive** | Move matching notes to `Archived/` at the vault root as `generated-<session-uuid>.md` and `player-<session-uuid>.md`. |
| **Delete** | Permanently remove both matching notes, including your own writing in Player Notes. |

Power Word Quill checks the session UUID in Markdown frontmatter under `Power Word Quill/Sessions/`, the legacy `Call Notes/Sessions/` and `Player Notes/Sessions/`. Files without a matching ID stay in place. Duplicate matches or an existing archive destination stop the operation. Choose **Keep** or resolve the conflict and retry. Archive preserves the file contents exactly, so embedded links to the old locations may need updating. The vault index skips `Archived/`.

### Transfer sessions between computers

1. Finish recording and let pending JSONL writes complete. Choose one session or **All sessions** in the campaign.
2. Open **Transcript actions (…)** beside **Follow live**. Choose **Export to ZIP**.
3. Send the intact ZIP to the other computer. In the same menu on that computer, choose **Import from ZIP** and select the file. No existing campaign is required.

Power Word Quill opens a new campaign under the configured transcript folder. If the name is taken, the new copy gets a suffix such as ` (2)`. Importing again keeps both copies, including edits made on the destination computer.

To listen without Power Word Quill, unzip the archive and open the mixed recording in the session’s audio folder. When available, the same folder contains `recording.microphone.wav` and `recording.discord.wav` for independent playback or editing. Both tracks start on the same timeline. Import restores the source tracks and omits the temporary export mix. Previously saved mixes are preserved. Capture warnings, vault paths and AI spending and progress records stay on the original computer.

New ZIPs include per-session Markdown and JSONL, original recordings and a versioned `call-notes.json` index. The index preserves chapters, scenes, generated notes, session names, dates, speakers, actors, highlights, review status, manual insertions, corrections and playback positions. Text-only merges carry their source recordings without adding the source sessions to the picker. The receiving computer displays timestamps in its local time zone.

**Before sharing**, remember that even a single-session ZIP includes the campaign roster, actor groups, full extracted reference text (including inactive documents), session notes, recordings and published JSONL history. Hidden or permanently removed entries can still appear in that history or audio. API keys, assistant conversations, device preferences and unrelated sessions are excluded.

Older ZIPs can restore speech, edits and available audio from their JSONL and recording files. They lack the index. Power Word Quill uses the ZIP modification time as the session start and infers speakers and actors from the feed. Original dates, hidden-entry status, highlights, campaign settings and some merged playback mappings cannot be recovered reliably. Re-export from the original computer for a complete transfer.

## Test the microphone by yourself

From the arrow beside **Capture**, choose **Transcribe microphone only**. Speak for a few seconds and pause. Your words should appear under **You** using the same capture and transcription path as a Discord session. Test entries are saved in history, just like a call.

The status bar reports **Voice detected**, **Quiet** or **Waiting**. If the input stays quiet, check the active microphone and input level under **System Settings → Sound → Input**. Check the selected input in Power Word Quill Settings if a reconnected microphone remains quiet.

## Release archives

Use the ZIP or tarball for your operating system and CPU. The five packages share the GPUI interface. Windows support remains experimental. Each archive includes the English Whisper model and a matching `.sha256` file is provided separately. On macOS or Linux, keep the two downloads together and run `shasum -a 256 -c <archive>.sha256`. In Windows PowerShell use `Get-FileHash <archive>.zip -Algorithm SHA256` and compare the result with the checksum file. Extract the entire archive.

- **macOS arm64** includes FFmpeg. Automated builds are ad hoc signed and have no Apple notarization. See [Mac signing](#mac-signing) for local development builds and permissions.
- **Linux amd64 and arm64** require a Wayland desktop and the [Linux runtime dependencies](#linux-wayland-desktop).
- **Windows amd64 and arm64** require the [Windows runtime tools](#windows-preview).

### Windows preview

Extract the ZIP with `CallWhisper.dll` and `models/` beside the executable. Install FFmpeg, Tesseract with English data and Poppler’s `pdftotext` on PATH. MSVC builds also need the matching Visual C++ runtime. Allow desktop microphone access. Discord audio stays scoped to its process tree even if capture fails.

### GitHub Actions

**Desktop checks** runs on every pull request and again on pushes to `main`, including merges. One Ubuntu job checks version metadata, shell scripts, host routing, release rules and Rust formatting. It runs locked `cargo check` with default features and Clippy with all features across the three Rust crates, including tests and examples. Correctness and suspicious-code lints fail the job. These checks can compile dependencies, build scripts and procedural macros. They skip application linking, packaging and release uploads.

**Desktop release** runs on creation of a numeric `X.Y.Z` tag. After merging, fetch the current branch and tag the commit to publish. For example, to release the latest `main` as `0.5.3` if that version is unused, run

```sh
git fetch origin main
git tag -a 0.5.3 origin/main -m "Power Word Quill 0.5.3"
git push origin refs/tags/0.5.3
```

Lightweight and annotated tags work. The tagged commit must be reachable from `origin/main`. CI uses the tag to set the shared app and core version, root lockfile, Mac app version and Windows resources in each disposable build checkout. No extra PR or version commit is required. Local builds keep the checked-in version. Moving or deleting a tag starts no builds. To retry a failed release, rerun the original **Desktop release** workflow.

Each build runs on a [GitHub-hosted runner](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) matching the target OS and CPU.

| Target | Runner | Native checks |
| --- | --- | --- |
| macOS ARM64 | `macos-26` | Rust suites, recorded microphone, code signatures, FFmpeg playback |
| Linux AMD64 | `ubuntu-24.04` | PipeWire frame reader, ELF architecture and dependencies |
| Linux ARM64 | `ubuntu-24.04-arm` | PipeWire frame reader, ELF architecture and dependencies |
| Windows AMD64 | `windows-2025` | MSVC executable, version resources and Whisper DLL interface |
| Windows ARM64 | `windows-11-arm` | MSVC executable, version resources and Whisper DLL interface |

Each runner verifies its archive and starts the unpacked app with `--version` before uploading the archive and its `.sha256` file. This checks the native loader without opening a window or requesting capture permissions. A separate Ubuntu job downloads all five artifacts and verifies their checksums together.

CI caches verified Whisper downloads, native libraries, Linux SDK downloads and compiled Cargo dependencies. Each target reports cache hits. To bypass cache reads and writes, set the Actions repository variable `PWQ_CLEAN_BUILD` to `true` before rerunning the workflow and remove it afterwards. Incremental compilation is enabled only for tests. Local cross-build commands remain available.

After tests and all five checksum checks pass, the publish job verifies that the tag is unchanged and the commit is still on `main` before creating a GitHub Release with the five archives and five SHA-256 files. Existing releases are skipped. The Foundry connector and relay have separate workflows.

## Source layout

| Path | Responsibility |
| --- | --- |
| [crates/quill](crates/quill) | Shared GPUI app, media pipeline, platform bindings, assets and translations |
| [crates/quill_core](crates/quill_core) | Portable transcription, campaign storage, review and integrations |
| [crates/wayland](crates/wayland) | Linux screen sharing through the desktop portal and its command-line probe |
| [platform/macos](platform/macos) | Swift capture and media helpers and app metadata |
| [platform/linux/pipewire](platform/linux/pipewire) | PipeWire frame reader used with the Wayland portal |
| [platform/windows](platform/windows) | Windows executable icon and version resources for MSVC and LLVM-MinGW |
| [adapters/whisper](adapters/whisper) | Shared C++ bridge to whisper.cpp and its CMake project |
| [tests](tests) | Build, microphone and Foundry integration checks |

The desktop package is `power-word-quill`. Its portable library is `quill_core`, which also provides the `quill-migrate` utility for legacy archives. The `quill-wayland` probe and the `quill-pipewire-frames` helper run separately from the desktop. Existing settings, campaign catalogues, keyring entries, ZIP archives and relay connections keep their original identifiers for compatibility.

The three crates share a [Cargo workspace](Cargo.toml) and one [lockfile](Cargo.lock). The desktop and core inherit the workspace version. The Wayland probe keeps its own version. Windows capture and playback live in [windows_media.rs](crates/quill/src/windows_media.rs). The pinned [GPUI source](vendor/README.md) remains a separate workspace with its own upstream lockfile.

## Build

Run these Bash commands at the repository root. Use a path without spaces on macOS and Linux. The first build downloads the pinned dependencies and English Whisper model. Optimized archives and SHA-256 checksums go to `dist/`.

| Host | `./scripts/build.sh` | `./scripts/build.sh all` |
| --- | --- | --- |
| Apple Silicon Mac | macOS arm64 | All five targets |
| Linux or WSL 2 | Linux for the current CPU | Linux and Windows, both CPUs |
| Windows 11 with Git Bash or MSYS2 MinGW64 | Windows for the shell’s CPU | Windows, both CPUs |

For one specific package use `./scripts/build.sh <target>` with `macos-arm64`, `linux-amd64`, `linux-arm64`, `windows-amd64` or `windows-arm64`. For example, `./scripts/build.sh windows-amd64` builds the x64 Windows ZIP from any host above.

Use Rust 1.100.0 with Cargo and Python 3. Rustup reads [rust-toolchain.toml](rust-toolchain.toml) automatically in this checkout and installs the pinned compiler, rustfmt and Clippy. The Nix shells use the same toolchain file.

**macOS** requires Xcode or Command Line Tools with Swift and the macOS 15.2+ SDK for capture, media and signing. With Homebrew, run `brew install cmake pkg-config ninja shaderc`. The root [flake.nix](flake.nix) also provides a native Mac shell and a `cross` shell with the Linux and Windows targets.

```sh
nix develop . --command ./scripts/build.sh macos-arm64
nix develop .#cross --command ./scripts/build.sh all
```

**Linux or WSL 2** uses a glibc distribution and downloads Zig and LLVM-MinGW as needed. In WSL, clone under your Linux home directory. On Debian 13, install these build tools. [NixOS](#nixos) also supports `nix build .`.

```sh
sudo apt-get update
sudo apt-get install build-essential binutils pkg-config cmake ninja-build glslc curl ca-certificates git python3 xz-utils zip unzip perl
./scripts/build.sh
```

**Windows** uses PowerShell, CMake, `python` on PATH, Visual Studio C++ Build Tools for the target CPUs and the Windows SDK with `rc.exe` and `fxc.exe`. For ARM64, install the Visual Studio C++ Clang tools and MSBuild support for LLVM (ClangCL) to build the portable Whisper DLL. Git Bash and MSYS2 load MSVC automatically. For both targets run the following, or use Developer PowerShell directly with `./scripts/build-windows.ps1 -Arch amd64` or `-Arch arm64`.

```sh
rustup target add x86_64-pc-windows-msvc aarch64-pc-windows-msvc
./scripts/build.sh all
```

Use `BUILD_JOBS=1 ./scripts/build.sh` on small VMs. After building all five targets on a Mac, run `bash tests/build/check.sh` to verify the archives.

## Mac signing

The GPUI app uses the bundle identifier `local.powerwordquill`. The GPUI build has a dedicated path at `dist/macos-arm64/Power Word Quill.app` because macOS can associate an earlier preview's path with its retired identity. After upgrading, open the app from the new folder and approve its microphone permission if prompted. Keep one installed copy so macOS can find the correct app for **Quit & Reopen**. Archive old builds as ZIP files. Even a renamed folder can still contain a macOS app bundle.

macOS uses the app's [code identity](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/) to recognize permission grants across builds. With ad hoc signing that identity can change each time the binary changes, even in the same folder.

For local development, create an **Apple Development** certificate once in **Xcode → Settings → Apple Accounts → Manage Certificates → +**. The build automatically uses a single valid Apple Development identity to sign the app and its nested code. If several are available, select one consistently by the 40-character fingerprint printed by the first command below.

```sh
security find-identity -v -p codesigning
export PWQ_SIGN_IDENTITY="REPLACE_WITH_CERTIFICATE_FINGERPRINT"
./scripts/build.sh macos-arm64
```

Quit the app before replacing a local build. After an ad hoc rebuild, macOS may ask again for microphone access. On macOS 15.2 or later, use **Capture** to authorize a fresh selection. There is no need to remove or re-add a screen privacy entry. The app never resets privacy settings.

With no development identity, a fresh build falls back to ad hoc signing with a warning. An invalid explicit fingerprint stops the build. To deliberately use ad hoc signing, set `PWQ_SIGN_IDENTITY=-`.

Launch with `open "dist/macos-arm64/Power Word Quill.app"`. For an isolated library, run `CALL_NOTES_PREVIEW_HOME="$PWD/.build/preview" "dist/macos-arm64/Power Word Quill.app/Contents/MacOS/PowerWordQuill"`. FFmpeg source and notices are under `Contents/Resources/FFmpeg`.

## Verify the microphone pipeline with recorded speech

After building `macos-arm64`, run these checks in the same shell. They use recorded speech, the Swift audio normalizer, the desktop's Rust speech gate and the packaged Whisper adapter. They require no microphone access or Discord call.

```sh
bash tests/microphone/check.sh
bash tests/microphone/check.sh --metal
```

## Portability

The default backend build uses the platform Documents directory and requires neither Apple frameworks nor a Whisper installation. The macOS release links whisper.cpp with Metal.

Run checks from the repository root. On macOS and Linux, include the Wayland probe with `--workspace`. On Windows omit `--workspace` to check the desktop and core only. Use `cargo test --locked -p quill_core` to test the core on its own.

```sh
cargo fmt --all -- --check
cargo check --locked --workspace --all-targets
cargo clippy --locked --workspace --all-targets --all-features --no-deps
cargo doc --locked --workspace --all-features --no-deps
cargo test --locked --workspace
```

The documentation check validates links in the workspace APIs. The standalone PipeWire reader is built separately on Linux.

The default suites skip the disk-intensive 12-hour recording test and two integration tests that open local sockets. Run the accelerated recording check with `cargo test --locked -p quill_core twelve_hour_dual_capture -- --ignored` with at least 6 GB of temporary space. The [contributor guide](AGENTS.md#building-and-checking-changes) covers the MCP test and the [Foundry section](AGENTS.md#foundry-vtt-14) covers the optional relay fixture. After building all five targets on Apple Silicon, run `bash tests/build/check.sh` to inspect the packages. Test live capture, playback and permissions on the destination OS before relying on a build for a session.

### Linux Wayland desktop

Use an amd64 or arm64 glibc desktop with a Wayland session. Discord itself can use XWayland. The app uses shared system libraries and tools. The archive contains the application, `libCallWhisper.so`, the English model, the PipeWire frame reader and notices. Keep the extracted directory together. No private system loader or launcher is needed.

| Function | Host runtime dependencies |
| --- | --- |
| Startup and keyboard | glibc 2.28 or newer, Wayland client and cursor, libxkbcommon, XKB data, compose locale data, Fontconfig, FreeType and installed fonts |
| GPU | Vulkan loader (`libvulkan.so.1`) and a working vendor driver/ICD, plus Wayland EGL and libEGL for the GL fallback. The packaged Whisper adapter loads Vulkan even with CPU inference selected. |
| Screen and audio | User D-Bus session, xdg-desktop-portal with the compositor's ScreenCast backend, PipeWire library and services, a session manager such as WirePlumber, `pw-dump`, `pw-record` and `pw-play` |
| Media and references | FFmpeg with MP3 and Vorbis encoders, Tesseract with English language data, Poppler utilities (`pdftotext`) |
| Optional cloud assistant | A desktop Secret Service, such as an unlocked GNOME Keyring |

For example, on Debian 13 with GNOME, install these packages alongside the appropriate GPU driver. On arm64, replace `amd64` with `arm64` in the archive and directory names below. Substitute your compositor's portal backend on other desktops. A tiling compositor may also require a separate file chooser portal.

```sh
sudo apt install libwayland-client0 libwayland-cursor0 libwayland-egl1 libegl1 libvulkan1 \
  libxkbcommon0 xkb-data libx11-data libfontconfig1 libfreetype6 fonts-dejavu-core \
  dbus-user-session xdg-desktop-portal xdg-desktop-portal-gnome \
  libpipewire-0.3-0t64 pipewire pipewire-bin wireplumber \
  ffmpeg tesseract-ocr tesseract-ocr-eng poppler-utils
sha256sum -c power-word-quill-linux-amd64.tar.gz.sha256
tar -xzf power-word-quill-linux-amd64.tar.gz
cd power-word-quill-linux-amd64
./power-word-quill
```

If a library cannot load, check `ldd ./power-word-quill` and `ldd ./tools/quill-pipewire-frames`. Some libraries, including Wayland, load on demand. Confirm that `WAYLAND_DISPLAY` is set, `pw-dump` works and your desktop's portal offers screen sharing. Development builds without the native frame reader can use GStreamer's `gst-launch-1.0`, PipeWire plugin and base video plugins.

### NixOS

Use the source checkout on x86-64 or AArch64 NixOS with flakes enabled. The pinned [flake](flake.nix) builds a native package and wraps the application with its library paths, model and tools. It includes the frame helper and makes the host GPU drivers at `/run/opengl-driver/lib` available to GPUI and Whisper.

The flake supplies AWS-LC for both `nix build` and `nix develop`. No system-wide AWS-LC installation or `OPENSSL_DIR` setting is needed.

```sh
nix run .
# Or build once and launch from the result
nix build .
./result/bin/power-word-quill
# For development
nix develop
cargo test --locked -p power-word-quill
```

The running desktop still provides the Wayland socket, fonts, GPU driver, D-Bus session, PipeWire, WirePlumber and a portal backend matching the compositor. Enable `hardware.graphics`, `services.pipewire` and `xdg.portal` in the NixOS configuration if the desktop module hasn't already enabled them. GNOME normally supplies its own portal. On a tiling desktop configure the backend for the actual compositor. If it only advertises display capture, select the screen with the Discord roster visible.

#### Stylix

To use your existing [Stylix palette](https://nix-community.github.io/stylix/configuration.html), add this flake as an input named `quill` (for example, `inputs.quill.url = "git+file:///absolute/path/to/power-word-quill";`). Include the module alongside Stylix in your NixOS configuration.

```nix
# In the modules list passed to nixpkgs.lib.nixosSystem
modules = [
  stylix.nixosModules.stylix
  quill.nixosModules.default
  {
    stylix.enable = true;
    programs.power-word-quill.enable = true;
  }
];
```

For Home Manager, use `quill.homeManagerModules.default` with your Home Manager Stylix configuration instead. Rebuild and restart the installed program. **Stylix** appears beside the mode controls in **Settings → Theme** and is the initial choice if you have no saved theme. An explicit theme choice takes precedence. The app uses the supplied background, text, error and accent colours and derives a complementary light or dark mode. Set `programs.power-word-quill.useStylix = false;` to opt out. Standalone `nix run .` uses the built-in palettes.

### Capture and inference probes

- **Whisper acceleration.** `Auto` uses the GPU devices that the compiled Whisper backend and installed driver can expose. It tries discrete GPUs before integrated GPUs, prefers a vendor-specific backend over Vulkan within each class, and falls back to CPU. Explicit CPU, Metal, CUDA, ROCm and Vulkan selections use their requested backend.
- **Discord window or display.** Choose the Discord window if your portal supports window sharing. If sharing a display, choose the one that shows Discord and keep the voice roster or call tiles visible. Other apps can overlap the Discord window as long as they leave the speaking indicators and names visible. Speaker detection uses those pixels. Microphone and Discord playback capture are separate from screen sharing.

Run the screen picker probe from the Wayland session with Cargo. It checks that the portal can open a PipeWire video stream and then closes the session.

```sh
cargo run --locked -p quill-wayland -- --list
cargo run --locked -p quill-wayland -- --window
cargo run --locked -p quill-wayland -- --display
```

On Linux, the Whisper probe builds with Vulkan by default. It requires Cargo, CMake, a C/C++ toolchain and the Vulkan development tools, including `glslc`. Set `CALL_NOTES_WHISPER_BUILD=cpu` for a CPU-only build. A CUDA build for the GTX 1080 Ti requires a Pascal-compatible CUDA 12 toolchain with `CUDAARCHS=61`. A ROCm build for the RX 9070 XT requires a compatible HIP toolchain for `gfx1201`. Intel integrated graphics use the Vulkan build with the Mesa Intel driver when supported by the installed stack.

```sh
bash scripts/probe-whisper.sh --list
CALL_NOTES_WHISPER_BUILD=cuda CUDAARCHS=61 bash scripts/probe-whisper.sh --list
CALL_NOTES_WHISPER_BUILD=rocm bash scripts/probe-whisper.sh --list
```

To try automatic selection during inference, use the same build profile and supply a Whisper model and mono 16 kHz `f32le` audio. The probe reports the selected backend alongside the transcript.

```sh
ffmpeg -i sample.wav -ac 1 -ar 16000 -f f32le /tmp/quill-probe.f32le
bash scripts/probe-whisper.sh auto /path/to/model.bin /tmp/quill-probe.f32le
```
