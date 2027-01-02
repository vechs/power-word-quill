#!/bin/bash
set -euo pipefail
# The app, Whisper and FFmpeg target macOS 15 explicitly. Keep Rust's own
# deployment target for host proc macros loaded by rustc during compilation.
unset MACOSX_DEPLOYMENT_TARGET
build="$PWD/.build"
desktop_target=$(bash scripts/desktop-target.sh)
upstream="$WHISPER_SOURCE"
source platform/macos/distribution.sh
distribution=${PWQ_DISTRIBUTE:-0}
case "$distribution" in
    0|1) ;;
    *) echo 'PWQ_DISTRIBUTE must be 0 or 1.' >&2; exit 1 ;;
esac
mkdir -p "$build"
stage=$(mktemp -d "$build/mac-archive.XXXXXX")
trap 'rm -rf "$stage"' EXIT

# Keep a stable path distinct from the preview's retired bundle identity.
app="$PWQ_DESKTOP_DIST/macos-arm64/Power Word Quill.app"

# macOS remembers privacy grants by code identity. Ad hoc signing ties them
# to one binary hash. Never guess between teams or use a distribution key
# automatically. Resolve explicit certificates before changing the bundle.
identity=${PWQ_SIGN_IDENTITY:-}
if [[ "$identity" != - ]]; then
    identities=$(/usr/bin/security find-identity -v -p codesigning)
    if [[ -z "$identity" ]]; then
        identity=$(awk '/"Apple Development: / { print $2 }' <<< "$identities")
        if [[ "$identity" == *$'\n'* ]]; then
            echo "Multiple Apple Development certificates. Set PWQ_SIGN_IDENTITY to the desired fingerprint or - for ad hoc." >&2
            exit 1
        fi
        if [[ -z "$identity" && -d "$app" ]] && codesign -dv "$app" 2>&1 | grep -q '^Signature size='; then
            echo "No Apple Development certificate available. Set PWQ_SIGN_IDENTITY to preserve the existing app's signing identity or - to replace it with an ad hoc build." >&2
            exit 1
        fi
        identity=${identity:--}
    elif ! awk -v requested="$identity" 'length($2)==40 && toupper($2)==toupper(requested) { found=1 } END { exit !found }' <<< "$identities"; then
        echo "Invalid PWQ_SIGN_IDENTITY. Use a fingerprint listed by security find-identity -v -p codesigning." >&2
        exit 1
    fi
fi
destination="$PWQ_DESKTOP_DIST"
if [[ "$distribution" == 1 ]]; then
    pwq_check_distribution "$identity" "${identities:-}"
    app="$stage/Power Word Quill.app"
    destination="$PWD/dist/notarized"
fi
if [[ "$identity" == - ]]; then
    echo "Ad hoc signing. macOS may forget permissions after rebuilds. See README.md for Apple Development signing." >&2
fi

bash scripts/build-mac-whisper.sh
export CALL_NOTES_WHISPER_LIB_DIR="$build/whisper-adapter"
MACOSX_DEPLOYMENT_TARGET=15.0 "$CARGO" build --profile "$PWQ_DESKTOP_PROFILE" --locked --features live-whisper \
    -p power-word-quill --target-dir "$desktop_target"
mkdir -p "$app/Contents/"{MacOS,Frameworks,Resources}
bash scripts/build-ffmpeg.sh "$app"
cp platform/macos/Info.plist "$app/Contents/"
cp crates/quill/assets/PowerWordQuill.icns "$app/Contents/Resources/"
cp "$build/whisper-adapter/libCallWhisper.dylib" "$app/Contents/Frameworks/"
cp "$upstream/LICENSE" "$app/Contents/Resources/Whisper-LICENSE.txt"
python3 scripts/package-rust-licenses.py "$app/Contents/Resources/Licenses" aarch64-apple-darwin
python3 scripts/whisper-models.py --stage "$build" "$app/Contents/Resources"
rm -f -- "$app/Contents/Resources/Codex.pdf" "$app/Contents/MacOS/call-notes-media"

cp vendor/gpui/LICENSE-APACHE "$app/Contents/Resources/Licenses/GPUI.txt"
cp "$desktop_target/$PWQ_DESKTOP_PROFILE/power-word-quill" "$app/Contents/MacOS/PowerWordQuill"
swiftc -parse-as-library -O -whole-module-optimization -module-cache-path "$build/swift" -target arm64-apple-macosx15.0 \
    platform/macos/MacMedia.swift platform/macos/AudioNormalizer.swift platform/macos/Playback.swift -o "$app/Contents/MacOS/power-word-quill-media"
pwq_sign_bundle "$app" "$identity" "$distribution"
if [[ "$distribution" == 1 ]]; then
    pwq_notarize_bundle "$app" "$stage"
else
    echo "Built $app"
fi
name=power-word-quill-macos-arm64.zip
/usr/bin/ditto -c -k --norsrc --keepParent "$app" "$stage/$name"
(cd "$stage" && shasum -a 256 "$name" > "$name.sha256")
mkdir -p "$destination"
mv "$stage/$name" "$stage/$name.sha256" "$destination/"
echo "Built $destination/$name and its SHA-256 checksum"
