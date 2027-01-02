# Record a session

[Create a campaign](campaigns.md) before the first recording. For a shared microphone array, follow the [in-person setup](table.md).

## Choose when to transcribe

Set **Settings → Audio → Whisper → Transcription** and save before recording.

| Mode | During the session | After Stop |
| --- | --- | --- |
| Live (default) | Whisper transcribes as people speak. | Remaining phrases finish decoding. |
| Deferred | Speech and speaker information queue locally. Whisper stays unloaded. | Recording finishes first, then Whisper processes the queue. Keep the app open until it finishes. |
| Hybrid | You get the live transcript and can edit it. | After a successful stop, [batch Rewhisper](review.md#review-a-batch) proposes changes for approval. |

All three use the bundled English model by default. Deferred can help if games and voice chat already occupy the GPU. The speech queue needs extra disk space. After an interruption, [recover the recording and resume saved Deferred phrases](playback.md#recover-after-an-interruption). Times in the transcript and JSONL refer to when people spoke, including in Deferred mode.

## How phrases are detected

Each input has its own local speech detector. Power Word Quill checks audio level and uses Earshot to pick up softer speech and brief replies. A normal pause of half a second ends a phrase. After five seconds, a shorter breath can end it too. Continuous speech can run to seven seconds before the app cuts the phrase for transcription. These decisions leave the saved recording unchanged.

## Sound Check

Tell everyone before testing. Open the arrow beside **Capture** or **Start transcript** and choose **Sound Check**. You can check the microphone before choosing a campaign.

1. Check the selected microphone and, on Mac, the permission status. Choose **Test microphone · 3 s** and speak normally. Progress counts audio received. Choose **Cancel** to discard a test in progress without leaving the panel. On Linux and Windows this also tests access to the input. Choose **Listen to test** to hear it through the playback device selected in **Settings → Audio**. **Voice detected** shows how much of your sample passed the speech detector at the current sensitivity. When microphone filters are enabled, compare **Listen with filters** and the **Filtered** peak with the original. This preview processes the three seconds as one phrase and leaves out echo suppression because Discord audio is unavailable before recording. A dash means no samples have arrived. A silent sample reads −∞ dBFS. If the peak reaches 0 dBFS, reduce the input level and try again.
2. To check Discord, close the panel, choose **Capture** and share a source. Reopen **Sound Check** and ask someone to speak with their name and ring visible. The preview stays silent. After **Start transcript**, choose **Sound Check** in the status bar for separate microphone and Discord peak meters from the recording. Each input also shows **Voice detected** or **Quiet** based on recent speech detector activity. A solo test has one meter. [Table recording](table.md#check-the-array-while-recording) also shows four raw USB channels alongside the steered microphone signal. **Highest peak** holds each input’s loudest reading while the panel is open so a brief full-scale signal stays visible. Choose **Reset peaks** after adjusting a level. **No buffers** shows seconds without new data and clears when input resumes. A silent buffer still counts as input. Idle Discord sources may send nothing while nobody is speaking. The peak display resets during a pause and leaves recording health markers intact.
3. Check the local Whisper filename and available acceleration options. Quill checks file access, preset size and available drivers. Loading the model during transcription still depends on available memory. Use **Settings → Audio** to switch devices, models or acceleration.
4. Compare the free space and estimated recording hours for Discord or microphone only with your planned session. The estimate reserves space for finalizing the tracks and for the speech queue in Deferred mode. **Foundry** shows the campaign’s local registration. Connect separately during recording to receive events.

Choose **Try microphone settings…** after a test to compare sensitivity, noise reduction, high-pass filtering, automatic gain and normalization. Choose **Compare** to process the same sample again. Compare the detected voice durations and choose **Listen to preview** to hear the result alongside **Listen to test** and, if available, **Listen with filters**. Sensitivity changes detection only and can leave playback sounding identical. Listen for missed quiet speech and background sounds. More detected audio can also mean more noise.

These controls affect only the preview. **Discard preview** returns to the original test. To keep a change, update **Settings → Audio** or edit a [session template](settings.md#session-templates).

The microphone test stays in memory. Testing again, **Recheck**, changing campaigns or leaving Sound Check discards it. No test session, transcript or feed is created. For a saved test that includes transcription, use the solo option below.

## Make a solo test

From the arrow beside **Capture**, choose **Transcribe microphone only**. Speak for a few seconds and pause. Your words should appear under **You** using the same capture and transcription path as a Discord session. Test entries are saved in history, just like a call.

The status bar reports **Voice detected**, **Quiet** or **Waiting**. If the input stays quiet, check the active microphone and input level under **System Settings → Sound → Input**. Check the selected input in Power Word Quill Settings if a reconnected microphone remains quiet.

## Capture Discord

1. Open **Power Word Quill.app** on macOS or run **power-word-quill** on Linux or Windows. On Mac, allow the microphone when prompted. Launching the app leaves both the microphone and screen streams closed.
2. Join your Discord call, tell participants before recording, choose or create a campaign and click **Capture**. On macOS 15.2 or later, choose a single Discord window or the Discord app in the system picker. The preview reads speaking indicators without recording audio. On Wayland, pick a window or display through the desktop portal. On Windows the preview finds the largest restored Discord desktop window automatically. Keep the roster or voice tiles visible in that window. A minimized window may stop providing frames. On Windows, a hardware-accelerated Discord window may return blank frames.
3. Choose **Start transcript** once the source is ready. The app waits for a microphone buffer and, on Mac, confirmation that the Discord audio stream started before it saves a session. Silence is fine. **Settings → Audio** offers input and playback devices, ZIP mix format, skip intervals, Whisper acceleration and separate [Whisper and Rewhisper model pickers](settings.md#whisper-models). Discord keeps its own output routing. The arrow next to Capture also offers microphone-only recording, which works without screen access.
4. The header opens the assistant on the right. With it closed, the right-hand panel shows **References**, **Highlights**, **Actors** or **Curate** alongside the transcript.
5. Search by words, speaker name, or reference. Hover over a reference chip for an excerpt. Click it to read the section. Use the session picker to review older calls.

## Follow, pause and finish

**Follow live** starts on. The radio icon shows that new lines will scroll into view. Switch it off to read an earlier passage while recording continues. Switch it back on to catch up.

**Pause** takes a break without ending the session. Power Word Quill omits the break from both the recording and the transcript. **Resume** continues the same recording. Transcript clocks reflect the time of day, and playback skips the break. A phrase captured just before pausing may still finish transcribing.

Choose **Stop recording** and allow **Finishing…** to complete. The app joins and verifies the audio tracks. Choose the saved session to [listen back](playback.md) or [review flagged entries](review.md).

## Quick markers

While recording, open the bookmark beside the timer and choose **Mark scene**, **Highlight** or **Review later**. [Global shortcuts](shortcuts.md#global-shortcuts-during-recording) also work while another application has focus. Markers use the live recording clock even when you are browsing older history or waiting for Deferred transcription. Pauses add no time, and marking is disabled during a pause.

After recording, select the original session and open **Transcript actions (…) → Quick markers**. Choose a time to hear the lead-in. These are private audio bookmarks. They leave chapters, text highlights, Review Queue decisions and exports unchanged.

### Share one marker

Quick markers stay on this device by default. After the finished session has synced, open its **Quick markers** list. The cloud upload icon appears beside eligible markers on a connected campaign. It requires a single speech line with an explicit recording offset and duration covering the bookmark. Overlaps, silence, merged passages and highlight bookmarks do not qualify.

Choose the icon to check access and preview the destination, session revision and matching line. **Mark scene** can create a chapter or a scene. **Review later** can create a review flag. Choose **Confirm** beside the intended type to publish its label and recording time at that line. Anyone with access to the session can see it. **Back** returns without sharing.

Existing markers, assignments and resolutions stay intact. If access or the transcript changes, reopen the marker list after sync. If a connection drops while sharing, check the server before trying again.

## Sharing and input changes

**Mac sharing.** On macOS 15.2 or later, the picker grants access to your selection. Power Word Quill does not request system-wide screen access or offer an entire display. A covered window can still provide speaker activity. Cancelling creates no session. **Start transcript** enables Discord audio on the same stream. Stopping transcription returns to the silent preview. To end the preview, open the arrow beside **Start transcript** and choose **Stop sharing**. The next share opens the picker again.

On macOS 15.0 and 15.1, use **Find Discord**. This older path needs **Screen & System Audio Recording** permission to locate a restored Discord window. Microphone-only transcription works on all supported macOS versions without a share. If microphone permission is missing, open **System Settings → Privacy & Security → Microphone**, allow Power Word Quill and return to the app or click **Recheck**.

If a selected device disappears, follow the device prompt to choose another one or reconnect it. Power Word Quill tries to open the microphone again and checks for audio buffers. On macOS, check **System Settings → Privacy & Security → Microphone** if permission is unavailable. Microphone recovery leaves Discord capture running. Only fresh buffers from the replacement microphone clear the warning. After a gap of at least half a second in incoming audio, speech resumes as a separate phrase on the original recording clock.

During capture, watch for warnings about missing microphone buffers, stale Discord frames, visible remote activity without audio, or transcription delays and failures. Choose a session and open **Transcript actions (…) → Recording health** to inspect its markers. Once recording finishes, use a marker to listen from just before the event. A warning points to a possible gap. It cannot recover audio that never reached the recorder.

## Identify speakers

Discord playback can contain multiple people speaking at once. Power Word Quill measures how long each recognized speaker was active in a phrase and assigns it to the speaker with the longest duration. It uses **Discord speaker** when there is no matching ring. It labels significant microphone speech **You** when Discord is quiet. During overlapping speech, the audio inputs are still transcribed separately. Headphones help keep call playback out of the microphone.

With a roster, only recognized campaign names are assigned automatically. If the wrong person wins a turn, [change the speaker](editing.md) or correct one entry with its pencil.

## Ignore a Discord participant

In **Settings → Discord**, enter the participant’s Discord display name and press **Enter** or click **+**. Save your changes. Names match in full, regardless of capitalization. The list persists between calls.

Keep the person’s Discord display name and speaking indicator visible. Phrases attributed only to ignored speakers are skipped. When an ignored speaker overlaps with another recognized speaker, Power Word Quill keeps the other speaker's transcript from the shared Discord audio. This applies to the transcript and live JSONL feed. Ignored names are also omitted from live Discord activity. The Discord track and exported mix still include ignored speakers.

**Skip unidentified Discord audio** is enabled by default while the ignore list contains names. It filters phrases that would otherwise appear as **Discord speaker**, including audio from an unidentified music bot. Keep names and speaking indicators visible for the people you want to transcribe, or turn off this setting to keep unidentified phrases.

[Set up the roster](campaigns.md) · [Replay and recover recordings](playback.md) · [Diagnose capture problems](../troubleshooting.md)
