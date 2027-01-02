# Playback and recording recovery

- **Play a recording.** Choose a finished session in the session picker and use **Play recording**. Click a timestamp with a play icon to start at that transcript entry. Sessions recorded before this feature was added have transcript text available for reference.
  Space toggles playback, Left and Right skip backward and forward (10 and 30 seconds by default, configurable in Settings), and Shift–Left or Shift–Right jumps between entries. All Sessions shows local date separators. Saved recordings remain playable during a new call.
- **Playback speed.** Use **−** and **+** on the player or press `[` and `]` for 0.25× through 8×. Click the speed or press `=` for 1×. The player and Review Queue share the rate until you quit. Seeking uses recording time at every speed. Playback preserves pitch and leaves recording, transcription and export unchanged. Linux and Windows need FFmpeg with the `atempo` filter.

## Edit on the waveform

For a recording shared through PWQ Server, see [the browser player and its range controls](../server/readers.md#browser-playback).

Choose a finished recording. The narrow overview spans the whole recording. Hover to open the detail view, then click the pin icon to keep it open. Press **J** to reveal the transcript at the current playback position. On split recordings the microphone is above Discord. Older mixed recordings have one lane.

The first time you open a recording, Power Word Quill scans its audio and saves a small `waveform.png` in the [session package](../reference/storage.md#session-packages). When you return, the overview shows that preview while the detailed waveform loads. You can seek immediately. The app rebuilds missing or damaged previews and refreshes them when the recording changes.

- Click or drag the playhead to seek. Scroll up over the waveform to zoom in or down to zoom out. The **−** and **+** buttons also adjust zoom. Hold **Shift** and scroll to scrub left or right. The transcript jumps when scrolling stops. Set **Settings → Audio → Playback → Waveform scroll delay** from 100 to 2,000 ms. The default is 500 ms.
- Click a word to listen from its estimated start. Hover for its times and Whisper confidence. A coloured underline flags estimates below 65%. Confidence is a model estimate, not a guarantee. Older or manually edited lines may have no word alignment.
- Click inside a speech clip and press **S** or click the scissors. The right half becomes a separate entry. Press **E** to edit it or double-click a clip. Drag either bright edge of the active clip to adjust its start or end. These actions leave the audio files intact. See [editing](editing.md#split-a-line).
- Shift-drag to select a range. Press **M** or use the merge icon to join compatible clips that overlap the selection on either track. The merge includes whole entries. [Undo and redo](editing.md#merge-transcript-entries-and-undo-changes) also work for splits and edge trims. Choose **Loop** to repeat it or **Rewhisper range** to [review the selected audio](review.md#review-a-batch) after capture. Click elsewhere on the waveform to clear the range.

## Listen to individual sources

New Discord sessions save two synchronized lossless WAV tracks, **Mic** and **Discord**. Microphone-only sessions save just **Mic**. The Discord track includes everyone on the call. Playback combines the tracks in memory. Adjust or mute each source independently in the main player or Review Queue. Click a source name to mute it or drag its slider. With a slider focused, arrows adjust volume by five percentage points and Home/End set the minimum or maximum. Rewhisper can isolate a source and check both sources for missed dialogue.

For [imported speaker tracks](library.md#import-an-existing-recording), open **All tracks** next to the gain controls in the main player or Review Queue. Choose a speaker to listen to just that input. **Discord** controls its volume and mute. Switching tracks preserves playback time and speed. Choose **All tracks** again to hear the full mix. The waveform continues to show the shared recording. Two inputs with the same name in a merge have separate numbers.

Ordinary Rewhisper automatically uses a unique, available speaker track for that line and checks the mix for gaps. To review a single input, select it in **All tracks** and then choose **Transcript actions (…) → Rewhisper · Solo**. Review each suggestion before accepting it. [Export one speaker WAV](library.md#export-audio) separately if needed. Standard Discord screen sharing still supplies one remote audio stream.

**All Sessions** initially loads the latest finished recording. Older recordings play without conversion. **Mixed recording** indicates an older mix or a merge that includes mixed-only audio.

## Recover after an interruption

**Long sessions and recovery.** The recorder checkpoints five-minute segments on one continuous timeline. Stop joins them into one file per source, verifies the files and removes the segments. After an interruption, reopen the campaign to recover saved audio in the background. A few seconds of buffered audio, unfinished phrases and pending Live transcription can be lost. Recovery leaves the transcript intact and never resumes capture automatically. If recovery fails, keep the session folder intact, check free space and reopen the campaign to retry.

Once audio recovery finishes, open **Transcript actions (…)** in the campaign. Two actions are available while recording and other transcription jobs are stopped.

- **Resume Deferred transcription** processes saved phrases in unlocked original sessions with available recordings. It uses the current local Whisper settings and the speaker evidence, GM actor and pause timing saved with each phrase. Already published lines keep their edits. Failed decodes can be retried. If a saved packet is damaged or has an ambiguous sequence number, PWQ keeps the affected files, processes verified phrases in order and warns you. Check your session backup before retrying. This action can append speech to the live JSONL feed.
- **Restore Rewhisper suggestions** brings completed drafts back for review. An accepted, rejected or dismissed suggestion is removed. Restore skips locked sessions and suggestions whose source entries have changed. It never accepts a suggestion for you. Start another Rewhisper pass for entries that had not yet been processed.

The session package holds private audio packets in `deferred/` until each phrase is transcribed or identified as blank. Private Rewhisper drafts live in `rewhisper-drafts/`. Both take local space and stay outside ZIP exports. Keep enough space for the recording and pending work.

Allow about **230 MB per hour** for both sources or **115 MB per hour** for microphone only (16 kHz, 16-bit). Joining needs temporary space for another copy. For 12 hours of Discord audio, plan for at least **5.6 GB** free before starting, plus room for other work. The finished tracks occupy about **2.8 GB**. Low-space warnings estimate remaining recording time including finalization. If Whisper falls behind, queued phrases can temporarily use additional disk space and stopping can take longer while they finish.

Use [Review Queue](review.md) to check uncertain passages. The [audio settings](settings.md) control skip intervals and the [portable ZIP mix](library.md).
