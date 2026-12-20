# Call Notes

Call Notes provides live, searchable Discord transcripts on macOS and Linux. The apps share a Rust backend for speech segmentation, speaker durations, audio mixing, campaign storage, JSONL feeds, and ZIP packaging. macOS uses Swift and Metal. The Linux desktop uses GPUI Community Edition and runs on Wayland.

## Use the app

1. Open **Call Notes.app** in `dist`. Join your call in the Discord desktop app and leave the participant list or call tiles visible.
2. Select or create a campaign from **Campaigns** and click **Capture**. On macOS 15.2 or later, pick the Discord call window, the Discord app, or the display that contains it if prompted. The arrow beside Capture opens additional source and capture options. Window capture lets other apps cover Discord while Call Notes continues to see the voice roster. Leave the Discord call window restored because macOS pauses its video frames when it is minimized. Display mode filters the selected display to Discord and uses **Screen & System Audio Recording** permission. On macOS 15.0 and 15.1, use **Find Discord** in the capture menu and grant that permission in **System Settings → Privacy & Security**. Quit and reopen Call Notes if macOS asks you to.
3. Allow **Microphone** when prompted. On Linux, select **Start transcript** after your source is shared. The microphone track uses the default input device, which you can select under **System Settings → Sound → Input** on macOS. Tell the other participants before transcribing and recording.
4. Keep the voice roster or call tiles open in Discord. Call Notes matches speaking indicators to the display names in the captured frames. The **Speakers** tab shows a preview. If automatic detection misses someone, drag a tight box around their avatar and ring while they are quiet, then verify the name and choose **Add**.
5. Search by words, speaker name, or reference. Hover over a reference chip for an excerpt. Click it to read the section. Use the session picker to review older calls.

If you add a manual speaker box, redraw it when the Discord layout changes. Discord playback can contain multiple people speaking at once. Call Notes measures how long each recognized speaker was active in a phrase and assigns it to the speaker with the longest duration. It uses **Discord speaker** when there is no matching ring. It labels significant microphone speech **You** when Discord is quiet. During overlapping speech, the audio inputs are still transcribed separately. Headphones help keep call playback out of the microphone.

In **Reference**, import a text-based PDF, DOCX or Markdown document into the active campaign. Expand each document to browse its headings and subsections. The transcript links to matching headings, numbered citations, and quoted definitions.

## Campaigns and storage

Use **Campaigns → New Campaign** to enter the campaign name and Discord server name. When a selected Discord window exposes a recognized server name, Call Notes selects its matching campaign. Pick the campaign manually when the server name is hidden or ambiguous. The selected campaign scopes the session picker, transcripts, actors and highlights.

Use the pencil beside the campaign or **Settings → Campaigns → Edit Campaign** to update a campaign. Add and remove **Channel Members** using their Discord display names. Call Notes uses the list to match live speaking indicators and populate the speaker picker. Set a member’s **Default Actor** to fill in the actor when their Discord speech is transcribed.

**Settings → Transcripts** controls the root folder. The default on macOS is `~/Documents/Transcripts`, using the platform's Documents directory in the Rust backend. The app stores each campaign under its own folder. Public JSONL files are directly inside the campaign folder. Recordings and private archive data are in its `.callnotes` subfolder.

Existing Call Notes transcripts, recordings, binned entries, highlights and actors are copied into **Imported sessions**. The dash in the server field leaves automatic matching off. Set your own server in Campaign Settings to enable it. Existing campaigns keep their names and settings. The legacy source folders are retained as a migration backup. Discord window frames are processed in memory. The built app can transcribe offline.

## Ignore Discord speakers

Open **Call Notes → Settings** (Command–Comma), or choose **Preferences** from the transcript menu. Add the display name you use for the participant in **Speakers**. Names match in full, regardless of capitalization. The list persists between calls.

Keep the person’s Discord display name and speaking indicator visible. Phrases attributed only to ignored speakers are skipped. When an ignored speaker overlaps with another recognized speaker, Call Notes keeps the other speaker's transcript from the shared Discord audio. This applies to the transcript and live JSONL feed. Ignored names are also omitted from live Discord activity. The recording contains the full mixed audio.

**Skip unidentified Discord audio** is enabled by default while the ignore list contains names. It filters phrases that would otherwise appear as **Discord speaker**, including audio from an unidentified music bot. Keep names and speaking indicators visible for the people you want to transcribe, or turn off this setting to keep unidentified phrases.

## Highlights and playback

- **Highlight a passage.** Drag to select text within a transcript entry, right-click and choose **Highlight Selection**. Open the **Highlights** tab to revisit the entry or remove the highlight. Saved highlights appear in the Obsidian export.
- **Play a recording.** Choose a finished session in the session picker and use **Play recording**. Click a timestamp with a play icon to start at that transcript entry. Sessions recorded before this feature was added have transcript text available for reference.
  Space toggles playback, Left and Right skip backward and forward (10 and 30 seconds by default, configurable in Settings), and Shift–Left or Shift–Right jumps between entries. All Sessions shows local date separators. Saved recordings remain playable during a new call.
- **Review Queue.** Open the queue for the current session or All Sessions. Local language analysis flags likely transcription and attribution issues using the campaign roster, actor names, references and nearby dialogue. Review the reasons and double-click an entry to edit. Saved reviews leave the queue and advance playback when the top entry is resolved. Refresh to include new live entries.

Set the format for new recordings in Settings. The default is AIFF on macOS and MP3 on Linux. Each session retains its own recording format. Call Notes ships an FFmpeg helper for encoding, merging, and playing recordings. If a new recording cannot be converted, Call Notes keeps its WAV.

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

Manual entries append a `correction` with a new `seq`, a per-session `manual` number, and an `after` reference. Use `after_type: "seq"` for an original speech sequence and `after_type: "manual"` for an earlier manual entry. Render the new row directly after its target. A later edit to that row uses `ref` pointing to the manual insertion's `seq`. Existing speech sequence numbers and recording offsets keep their original values.

## Manage and export transcripts

Consecutive sequences from the same speaker and actor share a panel. Speaker corrections can join adjacent matching panels. Each sequence keeps its timestamp, actor, edit button and Bin button. Use the Bin button at the far right to hide just that entry from Call Notes and Obsidian exports. Restore it from **Transcript Bin → Transcript entries**.

- **Move a session to the Bin.** Choose a finished session in the transcript picker, then select **Transcript actions → Move selected session to Bin**. Open the Bin using the trash icon by the Transcript heading and choose **Restore** to put a session back in the history. Binned sessions remain on disk in the archive’s `Bin` folder with their highlights and recording.
- **Merge sessions.** Choose **Merge** beside **Sessions**, name the new session and select at least two source sessions. Select **Merge audio** to join their recordings in capture order, with gaps between sessions removed. The new session keeps original entry timestamps and uses the latest original transcription date for sorting. It appears above regular sessions from that date. The originals stay in the campaign. A text-only merge can still play entries from their source recordings.
- **Export to Obsidian.** Choose a specific session or **All sessions**, then select **Transcript actions → Export to Obsidian**. Save the Markdown file in your Obsidian vault. The export includes every entry in the selected sessions, with timestamps, speaker names, audio sources, and links to cited reference excerpts in the same note. The search field filters the view.
- **Export to ZIP.** Package a selected session or all sessions in the current campaign. Each session folder in the ZIP contains its Markdown, JSONL and associated recordings in their stored formats.

## Test the microphone by yourself

From **Capture options** (the ellipsis in the top bar), choose **Test microphone**. Speak for a few seconds and pause. Your words should appear under **You** using the same capture and transcription path as a Discord session. Test entries are saved in history, just like a call.

The microphone meter reports **Voice detected**, **Input is quiet**, or **No input received**. If the input stays quiet, check the active microphone and input level under **System Settings → Sound → Input**. If you change input devices, stop and restart the transcript so Call Notes opens the new default input.

## Build from source

Use an Apple Silicon Mac with macOS 15 or newer, Apple's Command Line Tools or Xcode with Swift 6, CMake 3.20 or newer, and a stable Rust toolchain. Run the build from this folder. Import documents from **Reference** after opening the app.

```sh
./scripts/build.sh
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

The Rust crate uses the platform Documents location and has no dependency on Apple frameworks in its default configuration. Run `cargo test --manifest-path Backend/Cargo.toml` for the portable backend tests. The macOS build enables the Whisper adapter and links whisper.cpp with Metal.

### Linux Wayland desktop

Unpack the amd64 archive and run `./call-notes-desktop` from a Wayland session on a glibc distribution. On NixOS, use `./run-nixos.sh` or `bash ./run-nixos.sh` to launch with the Bash you already have. Keep the archive's directory structure intact. The desktop session supplies the GPU driver, screen-sharing portal, and PipeWire services. The app uses the standard PipeWire commands `pw-record`, `pw-dump`, and `pw-play` for audio. On distributions that split these utilities into a separate package, install that package if the commands are missing.

1. Create or choose a campaign and enter the Discord server name and exact display names of the channel members.
2. Select **Discord source** and choose the Discord window or the display that shows the voice roster. Keep the speaker rings and names visible. App capture can find Discord and Vesktop audio streams through PipeWire.
3. Choose **Start transcription**. For a solo check, choose **Transcribe microphone only** in **Discord source**, speak, and pause. With Discord quiet, the transcript uses **You**.
4. Open a saved session to search, double-click and edit sequences, highlight selected passages, or play recordings at the transcript timestamps. Use **Export** for Obsidian Markdown, ZIP, or the selected session's JSONL path.

The amd64 distribution includes the English Whisper model, CPU and Vulkan inference, FFmpeg, and local speaker-name OCR. In **Settings**, use **Auto** to select acceleration or **CPU** to bypass GPU inference. CUDA and ROCm require a Whisper adapter built with the corresponding toolkit. Importing a text-based PDF uses `pdftotext` from Poppler.

The desktop source manifest is `Linux/Desktop/Cargo.toml`. Set `CALL_NOTES_WHISPER_LIB_DIR` to the directory containing the Linux `libCallWhisper.so` built from `Native/CMakeLists.txt`. Then run `bash Linux/Desktop/build-portable-amd64.sh /path/to/static-libraries` with the amd64 archives for xkbcommon, Fontconfig, FreeType, Expat, libpng, bzip2, Brotli and zlib. The script accepts the Cargo target linker and sysroot configuration of an existing cross-toolchain. Build the optional development screen-reader fallback with GStreamer PipeWire support or compile `Linux/Desktop/pipewire-frames.c` against `libpipewire-0.3` and place it beside the desktop binary as `call-notes-pipewire-frames`. The release includes the native reader.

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
