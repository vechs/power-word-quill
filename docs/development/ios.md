# iOS reader prototype

The experimental iPhone and iPad reader shows PWQ Server transcripts. UIKit handles secure input and app lifecycle. The Rust view uses the [mobile GPUI workspace](android.md) and shares the transcript headings, accessible row descriptions, classifications, colours and list controls with Android. The first build targets an Apple Silicon simulator. No installable iOS release is published.

## Build a simulator app

Use full Xcode with the iOS platform and an iOS 17 or later simulator, plus the [mobile Rust toolchain](android.md#build-and-install). Start a disposable Apple Silicon simulator with no personal data. Run from the repository root.

```sh
rustup target add aarch64-apple-ios-sim
bash scripts/build-ios.sh
xcrun simctl list devices booted
xcrun simctl install "$SIMULATOR_UDID" target/ios/QuillReader.app
xcrun simctl launch "$SIMULATOR_UDID" dev.pwq.reader.prototype
```

Set `SIMULATOR_UDID` to the identifier of that simulator before the last two commands. The build links an ARM64 simulator static library from the locked mobile workspace and signs locally with an ad hoc signature. A simulator app cannot be installed on an iPhone. This target is separate from the release workflows.

## Read an authorised session

1. Use a disposable HTTPS PWQ Server with synthetic sessions and a dedicated [device token](../server/signin.md). Choose **Sign in**. Check the server address, including any base path, and enter the token in its own field.
2. Select a workspace, then a campaign’s session. Each row shows the speaker, time, text and any character or classification. **Refresh** retrieves a new snapshot, including during a live session. The app checks workspace membership and catalogue access on every session open and refresh.
3. **Sign out** drops the credential on this device. Leaving the foreground also clears the reader. A request already sent may complete, but its result cannot restore a previous account. Revoke the disposable credential under **Security → Devices** on the server after testing.

The app keeps no offline cache. It uses the server's device catalogue, so browser-only sessions are unavailable. There is no automatic live subscription, audio playback, editing, Local Sync, Knowledge library, microphone or camera access in this prototype. The native controls currently use English.

## Verify before wider testing

```sh
cargo test --locked -p quill_sync --features server-client foreground
cargo test --locked --manifest-path crates/quill_mobile/Cargo.toml --lib
```

The host tests cover synthetic HTTPS access, revocation, transcript identity, revisions and stale responses. Also exercise the actual simulator build. Check portrait and landscape, scrolling a long session, VoiceOver, empty catalogues, a revoked session, a server behind a prefix and changing accounts during a request. Confirm that a background snapshot hides the previous transcript and that reopening requires signing in again. Host tests cannot establish native rendering or accessibility support.

## Distribution options

**Apple.** Keep simulator testing separate from distribution. For a public App Store release, choose who owns the app and enrol in the [Apple Developer Program](https://developer.apple.com/programs/enroll/). Apple lists US$99 per membership year with regional pricing and possible waivers. Before inviting testers, set up a stable bundle identifier, a device build, signing and provisioning, privacy information, screenshots and a synthetic review account. Upload a build to App Store Connect for [TestFlight](https://developer.apple.com/testflight/). Start internally, then allow time for beta review before external testing. A production submission requires a separate App Store review.

**Google Play.** The current [Android release](android.md#install-a-release) is a standalone APK. [Play Console registration](https://support.google.com/googleplay/android-developer/answer/6112435?hl=en) has a one-time US$25 fee. For a new listing, add an [Android App Bundle](https://developer.android.com/guide/app-bundle) build and plan [Play App Signing](https://developer.android.com/studio/publish/app-signing) with a separate upload key. Decide whether to preserve the installed app’s signing identity for cross-channel updates or use a separate application ID. Verify upgrades on disposable devices before offering a store build. Keep release credentials isolated from normal builds. Complete the store privacy and access disclosures, then start with internal testing. [Personal accounts created after 13 November 2023](https://support.google.com/googleplay/android-developer/answer/14151465?hl=en) need at least 12 testers continuously opted into a closed test for 14 days before applying for production access.

Neither path is enabled by the simulator build. Keep the existing Android download available while assessing these options.
