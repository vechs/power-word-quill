# Android ARM64 prototype

The experimental [Local Sync reader](../guide/local-sync.md) starts empty. Pair with a desktop to browse campaigns, follow a live session and save opened transcripts offline. Only one view is visible at a time. The reader uses the network and asks for camera permission when scanning a QR code. It has no audio capture or transcription pipeline. The [release workflow](release.md#android-signing) produces a signed ARM64 APK.

Choose **Open Knowledge on this phone** to write without pairing. The five [Knowledge views](../guide/knowledge.md#knowledge-on-android) share campaign rules with desktop. Open **PWQ Server** for a [shared journal](../server/readers.md#android) and [foreground playback](../server/readers.md#play-shared-audio) of published recordings.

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
```

## Sync architecture

The shared `quill_sync` crate separates the library interface from its desktop implementation in `crates/quill/src/sync_archive.rs`. The [PWQ Server reader](../server/readers.md) uses HTTPS and a revocable device token with separate encrypted storage. The following pairing protocol applies only to Local Sync. The desktop advertises `_pwq._tcp.local.` and the phone uses Android network service discovery. Only the invitation pins the server identity. An approved client reconnects with its own certificate over mutual TLS. The versioned WebSocket endpoint at `/v1` sends a catalogue and chunks of the selected transcript, followed by changes to that session. Android Keystore protects the key for local storage.

The phone stores private entries in a separate encrypted journal. Desktop and phone use the same collection and status definitions, calendar validation and wiki link parser in `quill_sync::knowledge`. Both clients and the server use `crates/quill_server/src/material_protocol.rs` for reactions and comment limits. Android includes the portable Foundry protocol and automatic sync planner directly from `quill_core` to keep desktop capture dependencies out of the APK.

## Device tests

Use a synthetic campaign. Check that an unapproved phone cannot see the catalogue, then approve it and follow an update. Test navigation from the drawer, long scrolling, sticky note colours and offline restart. Check revocation while connected and clear saved data with **Forget desktop**. Test the camera and discovery on a physical Wi-Fi network. The Android 15 emulator can exercise input and layout. Use a physical phone for frame timing, memory and thermal measurements. Compare idle and sustained scrolling separately.

Save a private entry, link it to a second one and inspect Board, Graph and Timeline. Check that Back protects a draft. Preview a copy in Transfer and discard it, then restart and check both originals. Switch campaigns and accounts to verify isolation. Check the reaction palette and replies on a private entry before testing a separate shared copy with a second account.

Verify the edit pencil for a completed server session as an editor, then as a player without edit permission. Test the four supported speech fields, a read-only Foundry row, a stale native callback, simultaneous saves, sign-out and offline recovery. The Android correction sheet takes labels from the desktop translation catalogues according to the device language.

On the server, publish a synthetic completed session with two WAV tracks. In the Android transcript, open **Audio**, switch tracks, play, pause, seek near the end and back, and interrupt playback with another audio app. Background the reader and verify that sound stops. Test replacing a track, losing access, signing out and opening a session with no audio. Verify that live sessions, offline copies and Local Sync have no **Audio** control.

On the Android 15 AOSP emulator, the light system theme can leave the three system navigation buttons hard to see. Gesture navigation or the dark system theme worked in testing.
