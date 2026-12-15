# Call Notes

Call Notes is a native macOS app for a live, searchable transcript of a Discord call. The Swift macOS interface handles capture and playback. The Rust backend handles speech segmentation, speaker durations, AIFF and WAV recording, campaign storage, feed I/O, and ZIP packaging. English Whisper runs locally through whisper.cpp, using Metal by default on Apple Silicon. To use the CPU instead, turn off **Use Metal GPU** in the capture options before starting.

## Use the app

1. Open **Call Notes.app** in `dist`. Join your call in the Discord desktop app and leave the participant list or call tiles visible.
2. Choose **Find Discord**. In **System Settings → Privacy & Security → Screen & System Audio Recording**, allow Call Notes to record both the screen and system audio. Quit and reopen Call Notes if macOS asks you to. This permission lets the app read the Discord window and capture its playback.
3. Choose the Discord window. Select or create a campaign from **Campaigns**, then select **Start transcript**. Allow **Microphone** when prompted. The microphone track uses the Mac's default input device, which you can select under **System Settings → Sound → Input**. Tell the other participants before transcribing and recording.
4. Keep Discord's voice roster or call tiles visible. Call Notes watches the selected Discord window and matches speaking indicators to visible display names automatically. The **Speakers** tab shows a preview. If automatic detection misses someone, drag a tight box around their avatar and ring while they are quiet, then verify the name and choose **Add**.
5. Search by words, speaker name, or article number. Hover over an article chip for an excerpt from the source. Click it to read the full article and, if cited, the specific subsection. Use the session picker to review older calls.

If you add a manual speaker box, redraw it when the Discord layout changes. Discord playback can contain multiple people speaking at once. Call Notes measures how long each recognized speaker was active in a phrase and assigns it to the speaker with the longest duration. It uses **Discord speaker** when there is no matching ring. It labels significant microphone speech **You** when Discord is quiet. During overlapping speech, the audio inputs are still transcribed separately. Headphones help keep call playback out of the microphone.

You can supply your own text-based reference PDF when building the app. Call Notes matches citations such as “Article 23.5,” “article sixty-four,” and distinctive article titles. It shows the entry's heading and an excerpt from the text. Importing a different text-based PDF replaces the active lookup library. Use headings such as `Article 23: Travel and Equipment Rules` in an imported PDF.

## Campaigns and storage

Use **Campaigns → New Campaign** to enter the campaign name and Discord server name. When a selected Discord window exposes a recognized server name, Call Notes selects its matching campaign. Pick the campaign manually when the server name is hidden or ambiguous. The selected campaign scopes the session picker, transcripts, actors and highlights.

Use the pencil beside the campaign or **Settings → Campaigns → Edit Campaign** to update a campaign. Add and remove **Channel Members** using their Discord display names. Call Notes uses the list to match live speaking indicators and populate the speaker picker.

**Settings → Transcripts** controls the root folder. The default on macOS is `~/Documents/Transcripts`, using the platform's Documents directory in the Rust backend. The app stores each campaign under its own folder. Public JSONL files are directly inside the campaign folder. Recordings and private archive data are in its `.callnotes` subfolder.

Existing Call Notes transcripts, recordings, binned entries, highlights and actors are copied into **Imported sessions**. The dash in the server field leaves automatic matching off. Set your own server in Campaign Settings to enable it. Existing campaigns keep their names and settings. The legacy source folders are retained as a migration backup. Discord window frames are processed in memory. The built app can transcribe offline.

## Ignore Discord speakers

Open **Call Notes → Settings** (Command–Comma), or choose **Preferences** from the transcript menu. Add the display name you use for the participant in **Speakers**. Names match in full, regardless of capitalization. The list persists between calls.

Keep the person’s Discord display name and speaking indicator visible. Phrases attributed only to ignored speakers are skipped. When an ignored speaker overlaps with another recognized speaker, Call Notes keeps the other speaker's transcript from the shared Discord audio. This applies to the transcript and live JSONL feed. Ignored names are also omitted from live Discord activity. The recording contains the full mixed audio.

**Skip unidentified Discord audio** is enabled by default while the ignore list contains names. It filters phrases that would otherwise appear as **Discord speaker**, including audio from an unidentified music bot. Keep names and speaking indicators visible for the people you want to transcribe, or turn off this setting to keep unidentified phrases.

## Highlights and playback

- **Highlight a passage.** Drag to select text within a transcript entry, right-click and choose **Highlight Selection**. Open the **Highlights** tab to revisit the entry or remove the highlight. Saved highlights appear in the Obsidian export.
- **Play a recording.** Choose a finished session in the session picker and use **Play recording**. Click a timestamp with a play icon to start at that transcript entry. Sessions recorded before this feature was added have transcript text available for reference.

Set the format for new recordings under **Settings → Audio**. The default is AIFF on macOS, with MP3 as the default for a future Windows or Linux client. Each session retains its own recording format. Call Notes ships an FFmpeg helper for encoding, merging audio and playing formats macOS cannot open directly. If a new recording cannot be converted, Call Notes keeps its WAV.

## Actors and transcript corrections

Add character names in **Actors**. Changing the actor from the main view applies it to the remaining entries in that speaker’s turn. The chevron beside a speaker name lets you reassign the whole turn. Double-click transcript text or use its pencil to edit the speaker, actor and text for that one entry. By default **Enter** saves and **Shift+Enter** inserts a newline. Swap these in Settings. The speaker name identifies the person whose voice was captured. The actor identifies the character they are playing.

## Live JSONL feed

Call Notes creates `<Transcript_Path>/<Campaign_Name>/<session-UUID>.jsonl` when a session starts. Use **Transcript actions → Show JSONL in Finder** to reveal the selected or active file. The feed is UTF-8 with one JSON object and a newline per record. Readers can open it simultaneously and process each complete line as it arrives.

```json
{"seq":1,"type":"speech","start_ms":12400,"end_ms":16100,"speaker":"Taylor","actor":null,"text":"When did you first see the lighthouse?"}
{"seq":2,"type":"correction","ref":1,"actor":"Marigold"}
{"seq":3,"type":"correction","ref":1,"text":"When did you see the lighthouse?"}
```

`seq` starts at 1 in each file and increases with every record. The capture start is time zero for `start_ms` and `end_ms`. Speech becomes eligible to append three seconds after it appears in Call Notes. A correction points to the original speech sequence in `ref` and contains the fields that changed. Only the single-entry Edit dialog can write a correction with more than one changed field. A correction waits for any earlier records to publish in sequence. Overlapping speech includes `speaker_durations_ms` in the original speech record, then emits a speaker correction for the longest observed duration. Clearing an actor emits `"actor":null`. Consumers should apply corrections in sequence. On merged entries, `recording_offset_ms` gives the playback position in the merged audio or, when `audio_session_id` is present, the named source session’s recording.

Editing an older session creates its feed on demand. For entries captured before durations were stored, the end and start timestamps are the same. The JSONL feed is a separate output file from the transcript archive managed by the Bin.

## Manage and export transcripts

Consecutive sequences from the same speaker share a panel. Each sequence keeps its timestamp, actor, edit button and Bin button. Use the Bin button at the far right to hide just that entry from Call Notes and Obsidian exports. Restore it from **Transcript Bin → Transcript entries**.

- **Move a session to the Bin.** Choose a finished session in the transcript picker, then select **Transcript actions → Move selected session to Bin**. Open the Bin using the trash icon by the Transcript heading and choose **Restore** to put a session back in the history. Binned sessions remain on disk in the archive’s `Bin` folder with their highlights and recording.
- **Merge sessions.** Choose **Merge** beside **Sessions**, name the new session and select at least two source sessions. Select **Merge audio** to join their recordings in capture order, with gaps between sessions removed. The new session keeps original entry timestamps and uses the latest original transcription date for sorting. It appears above regular sessions from that date. The originals stay in the campaign. A text-only merge can still play entries from their source recordings.
- **Export to Obsidian.** Choose a specific session or **All sessions**, then select **Transcript actions → Export to Obsidian**. Save the Markdown file in your Obsidian vault. The export includes every entry in the selected sessions, with timestamps, speaker names, audio sources, and links to cited article excerpts in the same note. The search field filters the view.
- **Export to ZIP.** Package a selected session or all sessions in the current campaign. Each session folder in the ZIP contains its Markdown, JSONL and associated recordings in their stored formats.

## Test the microphone by yourself

From **Capture options** (the ellipsis in the top bar), choose **Test microphone**. Speak for a few seconds and pause. Your words should appear under **You** using the same capture and transcription path as a Discord session. Test entries are saved in history, just like a call.

The microphone meter reports **Voice detected**, **Input is quiet**, or **No input received**. If the input stays quiet, check the active microphone and input level under **System Settings → Sound → Input**. If you change input devices, stop and restart the transcript so Call Notes opens the new default input.

## Build from source

Use an Apple Silicon Mac with macOS 15 or newer, Apple's Command Line Tools or Xcode with Swift 6, CMake 3.20 or newer, and a stable Rust toolchain. From this folder, run the following command. Omit the PDF argument to build without supplying a library, then use **Import PDF** from the Articles panel.

```sh
./scripts/build.sh "$HOME/Downloads/Example Handbook.pdf"
open "dist/Call Notes.app"
```

The script downloads and verifies the pinned whisper.cpp source, the English small quantized model and the source for the bundled FFmpeg audio helper on the first build. The model is about 190 MB. Building the helper requires `pkg-config`. Its source archives, build script and licenses are in `Call Notes.app/Contents/Resources/FFmpeg`. Set `CMAKE` to the executable path if CMake is installed outside your shell's PATH. The build is ad hoc signed for local use.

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

The Rust crate uses the platform Documents location and has no dependency on Apple frameworks in its default configuration. Run `cargo test --manifest-path Backend/Cargo.toml` for the portable backend tests. The macOS build enables the Whisper adapter and links whisper.cpp with Metal. A Windows or Linux client would supply its own desktop and audio capture, recording playback, and platform build of whisper.cpp.
