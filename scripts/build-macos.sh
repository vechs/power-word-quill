#!/bin/bash
set -euo pipefail
# The app, Whisper and FFmpeg target macOS 15 explicitly. Keep Rust's own
# deployment target for host proc macros loaded by rustc during compilation.
unset MACOSX_DEPLOYMENT_TARGET
build="$PWD/.build"
upstream="$WHISPER_SOURCE"
model="$WHISPER_MODEL"

"$CMAKE" -S Native -B "$build/native" -DWHISPER_SOURCE="$upstream" \
    -DCMAKE_C_FLAGS_RELEASE="-O3 -DNDEBUG -mcpu=apple-m1" \
    -DCMAKE_CXX_FLAGS_RELEASE="-O3 -DNDEBUG -mcpu=apple-m1" \
    -DCMAKE_INTERPROCEDURAL_OPTIMIZATION_RELEASE=ON \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=15.0
"$CMAKE" --build "$build/native" --parallel "${BUILD_JOBS:-8}"

if [[ "${1:-}" == macos-swift ]]; then
    app="$PWD/dist/Power Word Quill Classic.app"
    manifest=Backend/Cargo.toml
    features=whisper
    CFLAGS_aarch64_apple_darwin="${CFLAGS_aarch64_apple_darwin:-${CFLAGS:-}} -mmacosx-version-min=15.0" \
        "$CARGO" build --release --locked --features "$features" --manifest-path "$manifest" --target-dir "$build/rust"
else
    app="$PWD/dist/Power Word Quill.app"
    manifest=Desktop/Cargo.toml
    features=live-whisper
    export CALL_NOTES_WHISPER_LIB_DIR="$build/native"
    MACOSX_DEPLOYMENT_TARGET=15.0 "$CARGO" build --release --locked --features "$features" \
        --manifest-path "$manifest" --target-dir "$build/gpui-mac"
fi
mkdir -p "$app/Contents/"{MacOS,Frameworks,Resources}
bash scripts/build-ffmpeg.sh "$app"
cp Native/Info.plist "$app/Contents/"
cp Desktop/assets/PowerWordQuill.icns "$app/Contents/Resources/"
cp "$build/native/libCallWhisper.dylib" "$app/Contents/Frameworks/"
cp "$upstream/LICENSE" "$app/Contents/Resources/Whisper-LICENSE.txt"
"$CARGO" metadata --locked --manifest-path "$manifest" --features "$features" \
    --filter-platform aarch64-apple-darwin --format-version 1 |
    python3 scripts/package-rust-licenses.py "$app/Contents/Resources/Licenses"
if [[ ! -f "$app/Contents/Resources/ggml-small.en-q5_1.bin" ]] ||
    ! cmp -s "$model" "$app/Contents/Resources/ggml-small.en-q5_1.bin"; then
    cp "$model" "$app/Contents/Resources/"
fi
rm -f -- "$app/Contents/Resources/Codex.pdf"

if [[ "$features" == live-whisper ]]; then
    plutil -replace CFBundleIdentifier -string local.callnotes.gpui "$app/Contents/Info.plist"
    plutil -replace CFBundleDisplayName -string "Power Word Quill" "$app/Contents/Info.plist"
    plutil -replace CFBundleShortVersionString -string "2.0.0" "$app/Contents/Info.plist"
    cp vendor/gpui/LICENSE-APACHE "$app/Contents/Resources/Licenses/GPUI.txt"
    cp "$build/gpui-mac/release/power-word-quill" "$app/Contents/MacOS/PowerWordQuill"
    swiftc -parse-as-library -O -whole-module-optimization -module-cache-path "$build/swift" -target arm64-apple-macosx15.0 \
        Native/MacMedia.swift Sources/AudioNormalizer.swift -o "$app/Contents/MacOS/call-notes-media"
    codesign --force --sign - "$app/Contents/MacOS/call-notes-media"
else
    swiftc -O -whole-module-optimization -module-cache-path "$build/swift" -swift-version 6 -target arm64-apple-macosx15.0 \
        -import-objc-header Native/CallNotesBridge.h -L "$build/rust/release" -lcall_notes_backend \
        -L "$build/native" -lCallWhisper -framework Security -framework CoreFoundation \
        -Xlinker -rpath -Xlinker @executable_path/../Frameworks \
        Sources/*.swift -o "$app/Contents/MacOS/PowerWordQuill"
fi
codesign --force --sign - "$app/Contents/Frameworks/libCallWhisper.dylib"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
echo "Built $app"
