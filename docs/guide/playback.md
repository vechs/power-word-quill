# Playback and recording recovery

- **Play a recording.** Choose a finished session in the session picker and use **Play recording**. Click a timestamp with a play icon to start at that transcript entry. Sessions recorded before this feature was added have transcript text available for reference.
  Space toggles playback, Left and Right skip backward and forward (10 and 30 seconds by default, configurable in Settings), and Shift–Left or Shift–Right jumps between entries. All Sessions shows local date separators. Saved recordings remain playable during a new call.
- **Playback speed.** Use **−** and **+** on the player or press `[` and `]` for 0.25× through 8×. Click the speed or press `=` for 1×. The player and Review Queue share the rate until you quit. Seeking uses recording time at every speed. Playback preserves pitch and leaves recording, transcription and export unchanged. Linux and Windows need FFmpeg with the `atempo` filter.

## Listen to individual sources

New Discord sessions save two synchronized lossless WAV tracks, **Mic** and **Discord**. Microphone-only sessions save just **Mic**. The Discord track includes everyone on the call. Playback combines the tracks in memory. Adjust or mute each source independently in the main player or Review Queue. Click a source name to mute it or drag its slider. With a slider focused, arrows adjust volume by five percentage points and Home/End set the minimum or maximum. Rewhisper can isolate a source and check both sources for missed dialogue.

**All Sessions** initially loads the latest finished recording. Older recordings play without conversion. **Mixed recording** indicates an older mix or a merge that includes mixed-only audio.

## Recover after an interruption

**Long sessions and recovery.** The recorder checkpoints five-minute segments on one continuous timeline. Stop joins them into one file per source, verifies the files and removes the segments. After an interruption, reopen the campaign to recover saved audio in the background. A few seconds of buffered audio and pending Whisper work can be lost. Recovery leaves the transcript intact and never resumes capture automatically. If recovery fails, keep the session folder intact, check free space and reopen the campaign to retry.

Allow about **230 MB per hour** for both sources or **115 MB per hour** for microphone only (16 kHz, 16-bit). Joining needs temporary space for another copy. For 12 hours of Discord audio, plan for at least **5.6 GB** free before starting, plus room for other work. The finished tracks occupy about **2.8 GB**. Low-space warnings estimate remaining recording time including finalization. If Whisper falls behind, queued phrases can temporarily use additional disk space and stopping can take longer while they finish.

Use [Review Queue](review.md) to check uncertain passages. The [audio settings](settings.md) control skip intervals and the [portable ZIP mix](library.md).
