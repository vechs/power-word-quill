# Android ARM64 prototype

The experimental [Local Sync reader](../guide/local-sync.md) starts empty. Pair with a desktop to browse campaigns, follow a live session and save opened transcripts offline. Only one view is visible at a time. The reader uses the network and asks for camera permission when scanning a QR code. It has no audio capture or transcription pipeline. The [release workflow](release.md#android-signing) produces a signed ARM64 APK.

See the [iOS reader and mobile store options](ios.md) for the separate simulator prototype and Google Play considerations.

The [shared UI experiment](shared-ui.md) exercises a touch-sized Kit picker in the colour vision settings.

Choose **Open Knowledge on this phone** to write without pairing. The [Knowledge views](../guide/knowledge.md#knowledge-on-android) share campaign rules with desktop. Open **PWQ Server** for a [shared journal](../server/readers.md#android) and [foreground playback](../server/readers.md#play-shared-audio) of published recordings.

## Navigate the library

Use **Sessions**, **Notebook** and **Knowledge** to switch within a campaign. From another screen these destinations appear in the drawer. **Sessions** returns to your open transcript while it remains available in the same campaign. Tap the chevron beside the session title to pick a different session. Use the adjacent search and review controls to find dialogue or review an entry. The personal library has no Sessions tab.

Open **Notebook** for notes and shared handouts. Choose **Handouts** to see only handouts available to you. A server copy shows its audience when known. From **Knowledge**, tap the sparkle to open **Prepare**. Use **+** there to create a private plan in Notebook. Set a date with a UTC offset and add objectives and attendees in the template. Tap a private checkbox in Prepare to change it. Shared notes tagged `prep` have a read-only checklist here. Open the note for the full text. Returning from Notebook restores Prepare or the previous Knowledge view, including the selected Graph entry if still available.

Open the avatar for **PWQ Server** or **Sign in**. Use the drawer for **Local Sync** and **Settings**. A connected account with a known server address can open **Campaign transfers** from PWQ Server. Workspace owners can also open **Workspace settings**. The campaign owner's pencil opens character levels with a link to full campaign settings. These management links open the server in a browser and carry no session credentials. Sign in there if needed and check the active workspace and campaign before making changes.

## Explore Knowledge on a phone

Choose **Open Knowledge on this phone** to try a private journal. Use **+ New entry** to record an event, give it a date and link it to people or places. Tap the current collection or status to open its choices. Selecting a value or pressing Back closes them. Notebook entries have no status picker. The **Save entry** button stays at the bottom while the form scrolls. To abandon changes, tap the bin and confirm **Discard draft**. Back cancels the confirmation. Return from the source picker before saving. Tap a title in **Graph** to follow a connection. **Transfer** lets you review a copy before saving it.

On narrow and landscape screens, scroll down to move the tabs out of the reading area. Scroll back to the top to switch views. The header identifies the visible library as **On this phone**, **Paired desktop** or **PWQ Server**. You can keep the desktop paired while writing in the private phone journal. The menu shows the workspace name. In Knowledge, **Private on this device** identifies local entries even in a server campaign. **Server copy** identifies entries published to that server.

These screenshots show eight fictional entries on an Android 15 ARM64 emulator. Tap any screenshot to see it at full size.

| Journal | Board | Graph |
| --- | --- | --- |
| [![Private journal listing a quest, a character, an item and a location](../images/android-journal.png)](../images/android-journal.png) | [![Board grouping entries by status, with Captain Lark and Glass Harbour under Confirmed](../images/android-board.png)](../images/android-board.png) | [![A Light at Dusk points to a captain and a lantern](../images/android-graph.png)](../images/android-graph.png) |

| Timeline | Transfer | Entry and discussion |
| --- | --- | --- |
| [![Timeline starting with Glass Harbour and the captain’s return](../images/android-timeline.png)](../images/android-timeline.png) | [![Preview of a quest being copied to Notebook](../images/android-transfer.png)](../images/android-transfer.png) | [![Links to Captain Lark and the storm lantern above a private comment about the harbour log](../images/android-entry.png)](../images/android-entry.png) |

Tap the campaign name to browse the active library. **Personal** opens the phone journal. When connected to PWQ Server, **Switch workspace** lists the other workspaces for the signed-in user. Selecting one checks current access and opens its campaigns. Downloads, edits and colour choices stay separate for each workspace. Signing out clears server downloads across all workspaces. Resume paused sync before changing workspaces.

The centre cloud pauses or resumes server campaign sync. Without a selected server campaign it opens connection settings. While a campaign is online, its owner can tap the pencil to [edit character levels](../server/readers.md#android). Open the left drawer for **Settings**. On wider phones, tap the sun or moon to change appearance. On narrow displays open Settings for the same control. Android scrolls one continuous transcript without browser page breaks.

The private discussion shown here stays on the phone. To collaborate, sign in to [PWQ Server](../server/readers.md#knowledge-and-offline-access) and open the shared copy.

### Review shared Notebook changes

Select **Review & history** on a server copy you wrote. Compare the wording and choose the fields to publish. In the example below, the author selected the body and kept the original title. **Apply selected** opens a confirmation before publishing. In the discussion, the recipient chip identifies who will be mentioned in the next comment or reply. Tap **×** to remove that selection.

| Review one suggestion | Follow a discussion |
| --- | --- |
| [![Android word comparison with the proposed text selected and the original title retained](../images/android-peer-comparison.png)](../images/android-peer-comparison.png) | [![Android discussion with Finch selected for a mention and a reply button under the question about the east pier](../images/android-discussion.png)](../images/android-discussion.png) |

These two emulator captures use an in-memory example of a server response. They show the [Android review controls](../server/readers.md#suggest-changes-and-review-history-on-android) without a real account or campaign.

## Foundry on Android

In **Knowledge → Transfer**, select **VTT** as the source. **Use campaign VTT** looks up the current server campaign's visible relay. Review the address and enter a separate Foundry token before connecting. You can also enter the relay address manually. Searching by journal title finds its visible pages. Open one to move between pages in Foundry order. A change in permissions clears the open page. For large live directories, **Next directory page** replaces the visible world or compendium entries and **Start over** returns to the first page. Search covers the current directory page. Use **Previous page** and **Next page** inside a compendium book. A large book sent one page at a time cannot be imported as a complete journal.

For an Owlbear Rodeo campaign, the campaign owner can instead use **Paste selection** to preview up to 100 plain character labels copied from the PWQ Owlbear extension. Clear the preview or leave Transfer to discard it. This preview does not subscribe to a scene, publish labels or create documents.

Select an online server campaign, then open **Campaign wizard** from the drawer. The wizard checks the campaign owner’s current device session and campaign access. You can prepare drafts without a live relay. Choose the game system, create or edit an item, monster or encounter, then save. For Pathfinder 2e you can also browse templates and evaluate an encounter. Choose a saved draft and **Copy via Transfer** to review a compatible campaign before confirming the copy.

Save before leaving the wizard or putting the phone in the background. Unsaved edits stay in memory only. If a connection fails during a change, reopen the wizard and check the saved drafts before repeating the change. When connected as the owner, use **Campaign wizard in browser** for the live Foundry catalogue, review and publishing. Save or finish any current edit first. Check that the browser has the same workspace and campaign shown below the button. The browser uses its own sign-in. Use the browser for MCP credentials as well.

## Reading and accessibility

Use **Settings** to adjust reading size, live following and sticky note colours. Text zoom applies to the transcript, annotations and journal body. The colour vision options include numbered swatches. Open a sticky note by tapping it in the transcript or holding it in **Highlights**. A short tap in **Highlights** jumps to the source passage. A colour selected on the first sheet stays on the phone. For a writable highlight, open **Edit entry · Server copy** and confirm the separate change to share it.

Check [Review session](../guide/local-sync.md#review-session-on-android) on a synthetic transcript. Combine a speaker with `tag:(ic rules) has:highlight`, open a match and press Back. Correct a matching row and verify the count and jump target update. Check **Clear search** independently of **Clear filters**. Switch campaigns with the keyboard open and verify the old query cannot return. On a fresh server transcript, compare **Source** with `source:speaker`. Reopen the saved copy offline and verify that unsupported source expressions, including negations, show **Search unavailable**.

The Knowledge bar uses the same five symbols as the desktop. The active tab shows its name. TalkBack can announce every destination. Use the magnifying glass to search and the plus to create a journal entry.

Press Android **Back** after changing settings to return to your previous view. Following a highlight from Knowledge also retains the route back through Highlights to Knowledge. This history contains only page names and resets when you switch libraries.

With an Android accessibility service, check that the journal heading, entry text and comments can be read. Transcript rows should identify speaker, time, actor and classification when available. Each pencil button identifies the speaker and time. Check the labelled zoom buttons and swatch numbers without relying on colour. Inspect only synthetic content with automated accessibility tools. An accessibility tree check does not replace testing gestures with TalkBack.

## Why recording stays on desktop

Use desktop capture to record Discord. Follow the attributed transcript on Android over Local Sync, or play completed tracks that the author has shared through PWQ Server. Startup and playback need no microphone or screen capture permission. The optional camera is for scanning a QR code. Android's document picker grants access to the chosen illustration without a general gallery permission.

Three independent issues prevent reliable Discord recording on the companion.

- [Android playback capture](https://developer.android.com/media/platform/av-capture) requires recording permission, user approval, the same user profile and a source that allows capture. Eligible audio usages are media, games and unknown. A stream marked for voice communication is outside that set. The platform can filter by app UID and usage but cannot identify individual Discord participants.
- [Android microphone sharing](https://developer.android.com/media/platform/sharing-audio-input) can deliver silence to an ordinary app while another app is taking input. An open microphone handle cannot prove that PWQ received the local speaker.
- [Media projection](https://developer.android.com/media/grow/media-projection) requires fresh consent each session and a foreground service for apps targeting Android 14 or later. Visible names alone provide no evidence for a hidden player. [Discord speaking updates](https://docs.discord.com/developers/topics/voice-connections) belong to a connected voice client and carry the stream identifier separately from the audio Android plays.

Revisit capture if an authorised source can provide both the audio and time-aligned speaker identity. Test simultaneous speakers, hidden tiles, route changes and revocation with synthetic fixtures first. Keep unknown speakers unidentified and stop if capture permission is withdrawn.

## Install a release

Download `power-word-quill-android-arm64.apk` and its `.sha256` file from [GitHub Releases](https://github.com/vechs/power-word-quill/releases). Check the digest before installing. On macOS or Linux use `shasum -a 256 -c power-word-quill-android-arm64.apk.sha256`. Transfer the APK to your phone and open it, or run `adb install -r power-word-quill-android-arm64.apk`.

**Switching from a local prototype** requires uninstalling the debug-signed app because its signing key differs. This clears offline data, phone-only changes and pairing credentials. Check your desktop or server copies first, then pair or sign in again. Later releases signed with the same key can update in place.

## Build and install

Use a Mac or x86-64 Linux host with Rust 1.100.0, Git, Python 3, zip, a JDK (17 or newer) and the Android SDK command-line tools. Set `ANDROID_HOME` to the SDK directory and `JAVA_HOME` to the JDK. Run these commands from the repository root.

```sh
rustup target add aarch64-linux-android
"$ANDROID_HOME/cmdline-tools/latest/bin/sdkmanager" \
  "platforms;android-35" "build-tools;35.0.0" "ndk;28.2.13676358" "platform-tools"
./scripts/build.sh android-arm64
```

If your NDK or build tools are installed separately, set `ANDROID_NDK_HOME` to the NDK r28c directory and `ANDROID_BUILD_TOOLS` to the directory containing `aapt2`. The build verifies the pinned ZXing Core download for on-device QR decoding. The script builds optimized Rust code, packages the Java bridge and dependency notices, checks alignment and signs the APK with a local debug key. Keep `.build/android/prototype-debug.p12` private. Removing it changes the signing identity on the next build and requires uninstalling the previous prototype before reinstalling.

Connect an ARM64 device with USB debugging enabled or boot an ARM64 Android emulator. The manifest targets API 35 with a minimum of 26. The renderer also needs a compatible graphics driver.

```sh
adb="$ANDROID_HOME/platform-tools/adb"
"$adb" install -r dist/android-arm64/PowerWordQuill-prototype.apk
"$adb" shell am start -n local.powerwordquill.prototype/dev.gpui.mobile.QuillActivity
```

## Development and testing

`crates/quill_mobile` has a separate Cargo workspace and lockfile. Its pinned [gpui-mobile](https://github.com/itsbalamurali/gpui-mobile/tree/a6d4262a4d2b5cb75faf609b9e325e4df08f78c4) uses the published GPUI 0.3.0 platform interface, which differs from the vendored desktop revision. Keep the Android bridge and Rust dependency at the same revision.

```sh
cargo test --locked --manifest-path crates/quill_mobile/Cargo.toml
cargo test --locked -p quill_sync --features server-client
python3 -m unittest discover -s tests/android
```

## Measuring reader performance

Run the synthetic reader benchmark twice on the same host and profile. Compare the JSON lines by task, row count and percentile. The benchmark applies 40 corrections before the visible row, appends 40 new rows and jumps to 40 positions. It checks that the list length and reading position remain correct.

```sh
cargo test --locked --manifest-path crates/quill_mobile/Cargo.toml mobile_reader_benchmark -- --ignored --nocapture
python3 -B -m unittest discover -s tests/android
```

The Rust timings measure GPUI list updates on the host. They exclude preparing and dropping the snapshots, network activity, layout and GPU rendering. Add `--release` before `mobile_reader_benchmark` to compare optimised builds.

For device measurements, put PWQ in the foreground on a synthetic session. Keep the same device, screen refresh setting and build profile between runs. Use the serial shown by `adb devices`. Leave the phone still for the first command, then scroll continuously through the same transcript for the second.

```sh
python3 tests/android/performance.py --serial SERIAL --scenario idle
python3 tests/android/performance.py --serial SERIAL --scenario scroll
```

To check text entry, start from the Journal list and run with `--scenario typing`. Open **Search** in the first six seconds, then type synthetic text at the prompt and leave the field open. This measures the additional native dialog layer. It cannot measure keystroke latency or keyboard redraws. The script refuses ambiguous layers and never generates input.

The script recognises a native activity layer or a SurfaceView, including Android 15 layer names. It uses read-only ADB diagnostics for 15 seconds plus sampling overhead. It reports process memory (PSS in KiB) and intervals between native surface presentations. A long gap while idle can mean that no redraw was needed. The script reports unavailable metrics as `null` when Android does not expose timing data or PWQ has multiple matching surfaces. No screenshots, text or device identifiers appear in the report.

## Preview Android drafts

**Edit body** opens a secure Android editor. Hold a toolbar glyph for its name. Swipe the toolbar for undo and redo. **Task** cycles a selected line through pending, completed and plain text. Confirming the field returns to a formatted draft. The preview uses the journal reader’s headings, emphasis, lists, tasks, callouts and page controls. Draft links never open another entry or fetch images. Illustrated server revisions keep their numbered placement review. Only **Save entry** saves a private draft. **Discard** asks for confirmation.

## Check the saved server picker

On a fresh QuillSynthetic emulator, open **PWQ Server → Connect to server → Self-hosted**. Save a named test URL with a path, such as `https://table.example.org/game`. Reopen the app. Verify the original preset is still selected, the named address appears below the divider and only the custom row has a bin. Remove that entry and verify the presets remain. Use the synthetic server tests in `quill_sync` to check successful login, offline restart and sign-out separately.

## Test Android accessibility actions

Use a disposable English Android 15 ARM64 emulator named `QuillSynthetic` with no account, paired device or real data. Install the local debug APK built in this checkout and keep text zoom at 100%. Open **Knowledge on this phone** and create a single private entry titled **A Light at Dusk** with **Captain Lark raises the lantern.** in its body. Leave Android unlocked. Run from the repository root with the emulator serial and the same Android and Java tools as the debug build.

```sh
bash tests/android/accessibility.sh emulator-5554
```

The test installs a temporary instrumentation APK signed with your local debug key. It starts PWQ, uses Android accessibility actions to open the journal entry, checks the content, changes text zoom in Settings, returns it to 100% and checks that Back returns to the entry. It opens a template and a Quest outline, verifies the draft text and discards each without saving. The title test confirms an edit with Enter and cancels a second edit. After each secure dialog closes and the reader regains focus, the test samples the returned draft frame in memory and rejects a blank screen. It never saves an image. Android 11 and later keep the secure editor attached until the keyboard has closed, with a bounded wait for keyboards that omit the animation callback. The outline button announces the active collection. Wait for **Insert outline · Quest** after changing collections so a delayed tap cannot target the previous outline. It checks the native Markdown tools with Unicode selections, multiple paragraphs, undo, redo and an inline image marker. It also feeds five synthetic silent WAV tracks through the installed Android player. It checks accessible seeking, switching on the same room clock, a shorter take, a different room, a standalone track and access revocation during playback. The decoder uses memory only. The final check attaches and detaches UIAutomator three times and verifies the same reader process survives. Android 10 and later can check whether GPUI’s parent view already has a delegate before installing the late-event guard. This test needs no account or microphone. It removes its own instrumentation package on exit. The reader and its synthetic journal remain installed. The check refuses physical devices, other emulator names and an existing instrumentation package. It cannot run against release builds.

## Sync architecture

The shared `quill_sync` crate separates the library interface from its desktop implementation in `crates/quill/src/sync_archive.rs`. The [PWQ Server reader](../server/readers.md) uses HTTPS and a revocable device token with separate encrypted storage. The following pairing protocol applies only to Local Sync. The desktop advertises `_pwq._tcp.local.` and the phone uses Android network service discovery. Only the invitation pins the server identity. The host allows ten seconds from TCP acceptance to complete TLS and the WebSocket upgrade and, for a new reader, submit a valid pairing request. The invitation still sets the window for desktop approval. An approved client reconnects with its own certificate over mutual TLS. The versioned WebSocket endpoint at `/v1` sends a catalogue and chunks of the selected transcript, followed by changes to that session. Android Keystore protects the key for local storage.

The phone stores private entries in a separate encrypted journal. **Link private copy** reserves a new server note UUID there before each initial send. Keep the binding scoped to the origin, workspace, user, campaign and original entry. A retry after a lost response requires explicit review and the same server UUID. Accept a completed write only at the expected revision with the exact title and body digest. The [Only Me workflow](../server/readers.md#knowledge-and-offline-access) uses the guarded private-sync route and never includes private journal metadata.

Use the shared three-way comparison on separate title and body digests. Keep both phone fields selected until the reader chooses a replacement. Confirming a comparison requires a fresh server read with `private_pull`, the original account and role, an unchanged private revision and matching content. Drop pending confirmations on cancellation or scope changes. Never save server text as the comparison baseline.

Exercise the encrypted binding and stale confirmation tests in the mobile workspace and the loopback HTTPS route fixture in `quill_sync`. Use synthetic notes to test cancellation, account changes, lost responses, later server edits and attachment or permission changes before enabling any additional fields.

Desktop and phone use the same collection and status definitions, calendar validation and wiki link parser in `quill_sync::knowledge`. Both clients and the server use `crates/quill_server/src/material_protocol.rs` for reactions and comment limits. Android includes the portable Foundry protocol and automatic sync planner directly from `quill_core` to keep desktop capture dependencies out of the APK.

## Device tests

Use a synthetic campaign. Check that an unapproved phone cannot see the catalogue, then approve it and follow an update. Test navigation from the drawer, long scrolling, sticky note colours and offline restart. Check revocation while connected and clear saved data with **Forget desktop**. Test the camera and discovery on a physical Wi-Fi network. The Android 15 emulator can exercise input and layout. Use a physical phone for frame timing, memory and thermal measurements. Compare idle and sustained scrolling separately.

Save a private entry, link it to a second one and inspect Board, Graph and Timeline. Check that Back protects a draft. Preview a copy in Transfer and discard it, then restart and check both originals. Switch campaigns and accounts to verify isolation. Check the reaction palette and replies on a private entry before testing a separate shared copy with a second account.

Verify the edit pencil for a completed server session as an editor, then as a player without edit permission. Test the four supported speech fields, a read-only Foundry row, a stale native callback, simultaneous saves, sign-out and offline recovery. The Android correction sheet takes labels from the desktop translation catalogues according to the device language.

On the server, publish a synthetic completed session with two WAV tracks. In the Android transcript, open **Audio**, switch tracks, play, pause, seek near the end and back, and interrupt playback with another audio app. Background the reader and verify that sound stops. Test replacing a track, losing access, signing out and opening a session with no audio. Verify that live sessions, offline copies and Local Sync have no **Audio** control.

On the Android 15 AOSP emulator, the light system theme can leave the three system navigation buttons hard to see. Gesture navigation or the dark system theme worked in testing.
