#!/bin/bash
set -euo pipefail
# The app, Whisper and FFmpeg target macOS 15 explicitly. Keep Rust's own
# deployment target for host proc macros loaded by rustc during compilation.
unset MACOSX_DEPLOYMENT_TARGET
build="$PWD/.build"
upstream="$WHISPER_SOURCE"
model="$WHISPER_MODEL"

"$CMAKE" -S Native -B "$build/native" -DWHISPER_SOURCE="$upstream" \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=15.0
"$CMAKE" --build "$build/native" --parallel "${BUILD_JOBS:-8}"

CFLAGS_aarch64_apple_darwin="${CFLAGS_aarch64_apple_darwin:-${CFLAGS:-}} -mmacosx-version-min=15.0" \
    "$CARGO" build --release --locked --features whisper --manifest-path Backend/Cargo.toml --target-dir "$build/rust"

app="$PWD/dist/Call Notes.app"
mkdir -p "$app/Contents/"{MacOS,Frameworks,Resources}
bash scripts/build-ffmpeg.sh "$app"
cp Native/Info.plist "$app/Contents/"
cp "$build/native/libCallWhisper.dylib" "$app/Contents/Frameworks/"
cp "$upstream/LICENSE" "$app/Contents/Resources/Whisper-LICENSE.txt"
"$CARGO" metadata --locked --manifest-path Backend/Cargo.toml --features whisper \
    --filter-platform aarch64-apple-darwin --format-version 1 |
    python3 scripts/package-rust-licenses.py "$app/Contents/Resources/Licenses"
if [[ ! -f "$app/Contents/Resources/ggml-small.en-q5_1.bin" ]] ||
    ! cmp -s "$model" "$app/Contents/Resources/ggml-small.en-q5_1.bin"; then
    cp "$model" "$app/Contents/Resources/"
fi
rm -f -- "$app/Contents/Resources/Codex.pdf"

swiftc -O -module-cache-path "$build/swift" -swift-version 6 -target arm64-apple-macosx15.0 \
    -import-objc-header Native/CallNotesBridge.h -L "$build/rust/release" -lcall_notes_backend \
    -L "$build/native" -lCallWhisper -framework Security -framework CoreFoundation \
    -Xlinker -rpath -Xlinker @executable_path/../Frameworks \
    Sources/*.swift -o "$app/Contents/MacOS/CallNotes"
codesign --force --sign - "$app/Contents/Frameworks/libCallWhisper.dylib"
codesign --force --sign - "$app"
codesign --verify --deep --strict "$app"
echo "Built $app"
