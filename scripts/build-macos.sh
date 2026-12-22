#!/bin/bash
set -euo pipefail
# The app, Whisper and FFmpeg target macOS 15 explicitly. Keep Rust's own
# deployment target for host proc macros loaded by rustc during compilation.
unset MACOSX_DEPLOYMENT_TARGET
build="$PWD/.build"
upstream="$WHISPER_SOURCE"
model="$WHISPER_MODEL"

# Keep a stable path distinct from the preview's retired bundle identity.
app="$PWD/dist/macos-arm64/Power Word Quill.app"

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
if [[ "$identity" == - ]]; then
    echo "Ad hoc signing. macOS may forget permissions after rebuilds. See README.md for Apple Development signing." >&2
fi

"$CMAKE" -S Native -B "$build/native" -DWHISPER_SOURCE="$upstream" \
    -DCMAKE_C_FLAGS_RELEASE="-O3 -DNDEBUG -mcpu=apple-m1" \
    -DCMAKE_CXX_FLAGS_RELEASE="-O3 -DNDEBUG -mcpu=apple-m1" \
    -DCMAKE_INTERPROCEDURAL_OPTIMIZATION_RELEASE=ON \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=15.0
"$CMAKE" --build "$build/native" --parallel "${BUILD_JOBS:-8}"

export CALL_NOTES_WHISPER_LIB_DIR="$build/native"
MACOSX_DEPLOYMENT_TARGET=15.0 "$CARGO" build --release --locked --features live-whisper \
    --manifest-path Desktop/Cargo.toml --target-dir "$build/gpui-mac"
mkdir -p "$app/Contents/"{MacOS,Frameworks,Resources}
bash scripts/build-ffmpeg.sh "$app"
cp Native/Info.plist "$app/Contents/"
cp Desktop/assets/PowerWordQuill.icns "$app/Contents/Resources/"
cp "$build/native/libCallWhisper.dylib" "$app/Contents/Frameworks/"
cp "$upstream/LICENSE" "$app/Contents/Resources/Whisper-LICENSE.txt"
"$CARGO" metadata --locked --manifest-path Desktop/Cargo.toml --features live-whisper \
    --filter-platform aarch64-apple-darwin --format-version 1 |
    python3 scripts/package-rust-licenses.py "$app/Contents/Resources/Licenses"
if [[ ! -f "$app/Contents/Resources/ggml-small.en-q5_1.bin" ]] ||
    ! cmp -s "$model" "$app/Contents/Resources/ggml-small.en-q5_1.bin"; then
    cp "$model" "$app/Contents/Resources/"
fi
rm -f -- "$app/Contents/Resources/Codex.pdf" "$app/Contents/MacOS/call-notes-media"

cp vendor/gpui/LICENSE-APACHE "$app/Contents/Resources/Licenses/GPUI.txt"
cp "$build/gpui-mac/release/power-word-quill" "$app/Contents/MacOS/PowerWordQuill"
swiftc -parse-as-library -O -whole-module-optimization -module-cache-path "$build/swift" -target arm64-apple-macosx15.0 \
    Native/MacMedia.swift Native/AudioNormalizer.swift -o "$app/Contents/MacOS/power-word-quill-media"
codesign --force --sign "$identity" --identifier local.powerwordquill.media "$app/Contents/MacOS/power-word-quill-media"
codesign --force --sign "$identity" "$app/Contents/MacOS/ffmpeg"
codesign --force --sign "$identity" "$app/Contents/Frameworks/libCallWhisper.dylib"
codesign --force --sign "$identity" "$app"
codesign --verify --deep --strict "$app"
echo "Built $app"
name=power-word-quill-macos-arm64.zip
stage=$(mktemp -d "$build/mac-archive.XXXXXX")
trap 'rm -rf "$stage"' EXIT
/usr/bin/ditto -c -k --sequesterRsrc --keepParent "$app" "$stage/$name"
(cd "$stage" && shasum -a 256 "$name" > "$name.sha256")
mv "$stage/$name" "$stage/$name.sha256" dist/
echo "Built $PWD/dist/$name and its SHA-256 checksum"
