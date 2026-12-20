#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

if [[ $(uname -m) != arm64 ]]; then
    echo "Run this build in a native Apple Silicon shell." >&2
    exit 1
fi
cmake=${CMAKE:-cmake}
if ! command -v "$cmake" >/dev/null; then
    echo "Install CMake or set CMAKE to its executable path." >&2
    exit 1
fi

cargo=${CARGO:-cargo}
if ! command -v "$cargo" >/dev/null; then
    echo "Install Rust with rustup or set CARGO to its executable path." >&2
    exit 1
fi
export PATH="$(dirname "$(command -v "$cargo")"):$PATH"

export MACOSX_DEPLOYMENT_TARGET=15.0
build="$PWD/.build"
version=1.9.6
archive="$build/whisper-$version.tar.gz"
model="$build/ggml-small.en-q5_1.bin"
mkdir -p "$build"

fetch() {
    local file=$1 url=$2 sha=$3
    if [[ ! -f "$file" ]]; then
        curl -fL --retry 2 -o "$file.partial" "$url"
        printf '%s  %s\n' "$sha" "$file.partial" | shasum -a 256 -c -
        mv "$file.partial" "$file"
    else
        printf '%s  %s\n' "$sha" "$file" | shasum -a 256 -c -
    fi
}

fetch "$archive" "https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v$version" \
    7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445
fetch "$model" https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en-q5_1.bin \
    bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30

upstream="$build/whisper-$version"
mkdir -p "$upstream"
tar -xzf "$archive" --strip-components=1 -C "$upstream"
"$cmake" -S Native -B "$build/native" -DWHISPER_SOURCE="$upstream" \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=15.0
"$cmake" --build "$build/native" --parallel "${BUILD_JOBS:-8}"

"$cargo" build --release --locked --features whisper --manifest-path Backend/Cargo.toml --target-dir "$build/rust"

app="$PWD/dist/Call Notes.app"
mkdir -p "$app/Contents/"{MacOS,Frameworks,Resources}
bash scripts/build-ffmpeg.sh "$app"
cp Native/Info.plist "$app/Contents/"
cp "$build/native/libCallWhisper.dylib" "$app/Contents/Frameworks/"
cp "$upstream/LICENSE" "$app/Contents/Resources/Whisper-LICENSE.txt"
"$cargo" metadata --locked --manifest-path Backend/Cargo.toml --features whisper \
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
echo "Built $app"
