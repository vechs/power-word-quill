# Call Notes

Call Notes is a native macOS app for a live, searchable transcript of a Discord call. It runs English Whisper locally with whisper.cpp, using Metal by default on Apple Silicon. To use the CPU instead, turn off **Use Metal GPU** in the capture options before starting.

## Use the app

1. Open **Call Notes.app** in `dist`. Join your call in the Discord desktop app and leave the participant list or call tiles visible.
2. Choose **Find Discord**. In **System Settings → Privacy & Security → Screen & System Audio Recording**, allow Call Notes to record both the screen and system audio. Quit and reopen Call Notes if macOS asks you to. This permission lets the app read the Discord window and capture its playback.
3. Choose the Discord window and select **Start transcript**. Allow **Microphone** when prompted. The microphone track uses the Mac's default input device, which you can select under **System Settings → Sound → Input**. Tell the other participants before transcribing and recording.
4. Keep Discord's voice roster or call tiles visible. Call Notes watches the selected Discord window and matches speaking indicators to visible display names automatically. The **Speakers** tab shows a preview. If automatic detection misses someone, drag a tight box around their avatar and ring while they are quiet, then verify the name and choose **Add**.
5. Search by words, speaker name, or article number. Hover over an article chip for an excerpt from the source. Click it to read the full article and, if cited, the specific subsection. Use the session picker to review older calls.

If you add a manual speaker box, redraw it when the Discord layout changes. Discord playback can contain multiple people speaking at once. Call Notes can show multiple possible speakers for a phrase, or **Discord speaker** when there is no matching ring. It labels significant microphone speech **Nettle** when Discord is quiet. During overlapping speech, the audio inputs are still transcribed separately. Headphones help keep call playback out of the microphone.

The supplied *Raduemian Codex of Law* is bundled in the build from this workspace. Call Notes matches citations such as “Article 23.5,” “article sixty-four,” and distinctive article titles. It shows the entry's heading and an excerpt from the text. Importing a different text-based PDF replaces the active lookup library. Use headings such as `Article 23: False Declaration and Concealment` in an imported PDF.

Transcripts and recordings are saved locally under `~/Library/Application Support/Call Notes/`. Each new session has a folder with its transcript and a mixed `.wav` recording. Discord window frames are processed in memory. The built app can transcribe offline.

## Ignore Discord speakers

Open **Call Notes → Settings** (Command–Comma), or choose **Preferences** from the transcript menu. Add the display name you use for the participant in **Speakers**. Names match in full, regardless of capitalization. The list persists between calls.

Keep the person’s Discord display name and speaking indicator visible. Phrases attributed only to ignored speakers are skipped. When an ignored speaker overlaps with another recognized speaker, Call Notes keeps the other speaker's transcript from the shared Discord audio. This applies to the transcript and live JSONL feed. The WAV is the full mixed recording.

**Skip unidentified Discord audio** is enabled by default while the ignore list contains names. It filters phrases that would otherwise appear as **Discord speaker**, including audio from an unidentified music bot. Keep names and speaking indicators visible for the people you want to transcribe, or turn off this setting to keep unidentified phrases.

## Highlights and playback

- **Highlight a passage.** Drag to select text within a transcript entry, right-click and choose **Highlight Selection**. Open the **Highlights** tab to revisit the entry or remove the highlight. Saved highlights appear in the Obsidian export.
- **Play a recording.** Choose a finished session in the session picker and use **Play recording**. Click a timestamp with a play icon to start at that transcript entry. Sessions recorded before this feature was added have transcript text available for reference.

## Actors and transcript corrections

Add character names in **Actors**. The menu on the right of each entry assigns a character for that line. The pencil beside it edits the text while capture continues. Select **Done** or press **Shift+Enter** to save. The speaker name identifies the person whose voice was captured. The actor identifies the character they are playing.

## Live JSONL feed

Call Notes creates `~/Transcript/<session-UUID>.jsonl` when a session starts. Use **Transcript actions → Show JSONL in Finder** to reveal the selected or active file. The feed is UTF-8 with one JSON object and a newline per record. Readers can open it simultaneously and process each complete line as it arrives.

```json
{"seq":1,"type":"speech","start_ms":12400,"end_ms":16100,"speaker":"Archie","actor":null,"text":"When did you first learn that severance would kill them?"}
{"seq":2,"type":"correction","ref":1,"actor":"Kelemvor"}
{"seq":3,"type":"correction","ref":1,"text":"When did you learn that severance would kill them?"}
```

`seq` starts at 1 in each file and increases with every record. The capture start is time zero for `start_ms` and `end_ms`. Speech becomes eligible to append three seconds after it appears in Call Notes. An edit appends one correction with the original speech sequence in `ref` and exactly one changed field. A correction waits for any earlier records to publish in sequence. Clearing an actor emits `"actor":null`. Consumers should apply corrections in sequence and use timestamps for audio alignment.

Editing an older session creates its feed on demand. For entries captured before durations were stored, the end and start timestamps are the same. The JSONL feed is a separate output file from the transcript archive managed by the Bin.

## Manage and export transcripts

Consecutive sequences from the same speaker share a panel. Each sequence keeps its timestamp, actor, edit button and Bin button. Use the Bin button at the far right to hide just that entry from Call Notes and Obsidian exports. Restore it from **Transcript Bin → Transcript entries**.

- **Move a session to the Bin.** Choose a finished session in the transcript picker, then select **Transcript actions → Move selected session to Bin**. Open the Bin using the trash icon by the Transcript heading and choose **Restore** to put a session back in the history. Binned sessions remain on disk in the archive’s `Bin` folder with their highlights and recording.
- **Export to Obsidian.** Choose a specific session or **All sessions**, then select **Transcript actions → Export to Obsidian**. Save the Markdown file in your Obsidian vault. The export includes every entry in the selected sessions, with timestamps, speaker names, audio sources, and links to cited article excerpts in the same note. The search field filters the view.

## Test the microphone by yourself

From **Capture options** (the ellipsis in the top bar), choose **Test microphone**. Speak for a few seconds and pause. Your words should appear under **Nettle** using the same capture and transcription path as a Discord session. Test entries are saved in history, just like a call.

The microphone meter reports **Voice detected**, **Input is quiet**, or **No input received**. If the input stays quiet, check the active microphone and input level under **System Settings → Sound → Input**. If you change input devices, stop and restart the transcript so Call Notes opens the new default input.

## Build from source

Use an Apple Silicon Mac with macOS 15 or newer, Apple's Command Line Tools or Xcode with Swift 6, and CMake 3.20 or newer. From this folder, run the following command. Omit the PDF argument to build without supplying a library, then use **Import PDF** from the Articles panel.

```sh
./scripts/build.sh "$HOME/Downloads/The Boss Hog Challenge.pdf"
open "dist/Call Notes.app"
```

The script downloads and verifies the pinned whisper.cpp source and the English small quantized model on the first build. The model is about 190 MB. Set `CMAKE` to the executable path if CMake is installed outside your shell's PATH. The build is ad hoc signed for local use.

- [Apple ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos)
- [whisper.cpp](https://github.com/ggml-org/whisper.cpp)

## Verify the microphone pipeline with recorded speech

After building, run this regression check from the source folder. It exercises the capture buffer formats, quiet-speech detection, and Whisper using fixture audio. Add `--metal` to the last command to run Whisper on the GPU.

```sh
swiftc -O -swift-version 6 -module-cache-path .build/swift \
  -import-objc-header Native/CallWhisper.h -L .build/native -lCallWhisper \
  -Xlinker -rpath -Xlinker "$PWD/.build/native" \
  Sources/Audio.swift Tests/Microphone/main.swift -o .build/test-microphone
.build/test-microphone
```
