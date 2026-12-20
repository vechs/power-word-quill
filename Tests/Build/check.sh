#!/bin/bash
# Check the actual release files after ./scripts/build.sh all on Apple Silicon.
set -euo pipefail
cd "$(dirname "$0")/../.."

app="dist/Call Notes.app"
codesign --verify --deep --strict "$app"
for binary in "$app/Contents/"{MacOS/CallNotes,MacOS/ffmpeg,Frameworks/libCallWhisper.dylib}; do
    lipo -verify_arch arm64 "$binary"
done
"$app/Contents/MacOS/ffmpeg" -version >/dev/null

name=call-notes-linux-amd64
(cd dist && shasum -a 256 -c "$name.tar.gz.sha256")
mkdir -p .build
scratch=$(mktemp -d "$PWD/.build/check-package.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
/usr/bin/tar -xzf "dist/$name.tar.gz" -C "$scratch"
pkg="$scratch/$name"
for binary in "$pkg/call-notes-desktop" "$pkg/tools/"{call-notes-pipewire-frames,ffmpeg,tesseract} \
    "$pkg/lib/"{libCallWhisper.so,libvulkan.so.1,libEGL.so.1,libGLdispatch.so.0,libwayland-{client,cursor}.so.0,libwayland-egl.so.1}; do
    if [[ ! -x "$binary" ]] || ! file -b "$binary" | grep -q 'ELF 64-bit.*x86-64'; then
        echo "Missing or incorrect Linux binary $binary" >&2
        exit 1
    fi
done
test -x "$pkg/run-nixos.sh"
for resource in "$pkg"/licenses/{rust-packages,whisper-cpp}.txt "$pkg/resources/tessdata/eng.traineddata" \
    "$pkg/share/X11/locale/compose.dir" "$pkg/sources/ffmpeg"/ffmpeg-*.tar.xz; do
    if [[ ! -s "$resource" ]]; then
        echo "Missing Linux resource $resource" >&2
        exit 1
    fi
done
cmp "$app/Contents/Resources/ggml-small.en-q5_1.bin" "$pkg/models/ggml-small.en-q5_1.bin"
echo "Both release packages passed."
