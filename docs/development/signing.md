# Signing on macOS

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
