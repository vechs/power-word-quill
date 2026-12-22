#!/bin/bash
# Check just the distributable archives, including a freshly extracted Mac app.
set -euo pipefail
cd "$(dirname "$0")/../.."

dist=${1:-dist}
version=$(python3 scripts/release-version.py)
mkdir -p .build
scratch=$(mktemp -d "$PWD/.build/check-package.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
check_digest() {
    # Only hash the expected archive, even when validating downloaded artifacts.
    local name=$1
    (cd "$dist" && shasum -a 256 "$name" | cmp - "$name.sha256")
}
check_digest power-word-quill-macos-arm64.zip
/usr/bin/ditto -x -k "$dist/power-word-quill-macos-arm64.zip" "$scratch"
app="$scratch/Power Word Quill.app"
codesign --verify --deep --strict "$app"
test "$(plutil -extract CFBundleShortVersionString raw "$app/Contents/Info.plist")" = "$version"
test "$(plutil -extract CFBundleDisplayName raw "$app/Contents/Info.plist")" = "Power Word Quill"
test "$(plutil -extract CFBundleName raw "$app/Contents/Info.plist")" = "Power Word Quill"
test "$(plutil -extract CFBundleExecutable raw "$app/Contents/Info.plist")" = PowerWordQuill
test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = local.powerwordquill
codesign -dv "$app" 2>&1 | grep -x 'Identifier=local.powerwordquill'
test ! -e "$app/Contents/MacOS/call-notes-media"
test -n "$(plutil -extract NSMicrophoneUsageDescription raw "$app/Contents/Info.plist")"
helper="$app/Contents/MacOS/power-word-quill-media"
codesign -dv "$helper" 2>&1 | grep -x 'Identifier=local.powerwordquill.media'
# The GPUI host owns both the system picker and the selected stream. The
# microphone and OCR helper must have no independent screen capture path.
app_symbols=$(/usr/bin/nm -u "$app/Contents/MacOS/PowerWordQuill")
grep -F 'OBJC_CLASS_$_SCContentSharingPicker' <<< "$app_symbols"
grep -Fx '_OBJC_CLASS_$_SCStream' <<< "$app_symbols"
helper_symbols=$(/usr/bin/nm -u "$helper")
if grep -E 'SCContentSharingPicker|SCShareableContent|SCStream|CG(Preflight|Request)ScreenCaptureAccess' <<< "$helper_symbols"; then
    echo "Unexpected independent screen access in media helper" >&2
    exit 1
fi
# Only inspect the status protocol. Never request grants during a build check.
"$helper" permissions | python3 -c '
import json, sys
access = json.load(sys.stdin)
if set(access) != {"microphone"} or not all(isinstance(v, bool) for v in access.values()):
    raise SystemExit("Invalid microphone permission response")
'
cmp Desktop/assets/PowerWordQuill.icns "$app/Contents/Resources/PowerWordQuill.icns"
for binary in "$app/Contents/"{MacOS/PowerWordQuill,MacOS/power-word-quill-media,MacOS/ffmpeg,Frameworks/libCallWhisper.dylib}; do
    [[ $(lipo -archs "$binary") == arm64 ]] || { echo "Expected only arm64 in $binary" >&2; exit 1; }
done
"$app/Contents/MacOS/ffmpeg" -version >/dev/null
# Playback seeks into a file and streams decoded samples through stdout. A
# file-only FFmpeg passes version checks and can encode recordings, but cannot play them.
python3 - "$app/Contents/MacOS/ffmpeg" <<'PYTHON'
import math
from pathlib import Path
import struct
import subprocess
import sys
import tempfile

ffmpeg = [sys.argv[1], "-v", "error"]
pcm = ["-f", "s16le", "-ar", "16000", "-ac", "1"]
tone = b"".join(struct.pack("<h", round(9000 * math.sin(n * 0.076))) for n in range(16000))
with tempfile.TemporaryDirectory() as temp:
    for extension in ["aiff", "wav", "mp3", "flac", "ogg", "aac", "m4a"]:
        path = str(Path(temp) / f"fixture.{extension}")
        subprocess.run(ffmpeg + pcm + ["-i", "pipe:0", path], input=tone, check=True)
        audio = subprocess.check_output(
            ffmpeg + ["-ss", "0.25", "-i", path, "-t", "0.5"] + pcm + ["pipe:1"]
        )
        if len(audio) != 16000 or not any(audio):
            raise SystemExit(f"Invalid {extension} playback after seek")
PYTHON

model="$app/Contents/Resources/ggml-small.en-q5_1.bin"
echo "bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30  $model" | shasum -a 256 -c -

check_linux() {
    local arch=$1 name=power-word-quill-linux-$1 pkg
    check_digest "$name.tar.gz"
    /usr/bin/tar -xzf "$dist/$name.tar.gz" -C "$scratch"
    pkg="$scratch/$name"
    test "$(cat "$pkg/VERSION")" = "$version"
    for binary in "$pkg/power-word-quill" "$pkg/tools/call-notes-pipewire-frames" "$pkg/lib/libCallWhisper.so"; do
        if [[ ! -x "$binary" ]]; then
            echo "Missing or incorrect Linux binary $binary" >&2
            exit 1
        fi
    done
    # Only the application adapter and frame reader ship with the Linux executable.
    test "$(ls -A "$pkg/lib")" = libCallWhisper.so
    test "$(ls -A "$pkg/tools")" = call-notes-pipewire-frames
    # Inspect ELF64 .dynamic on the Mac without needing a Linux loader or a
    # particular Homebrew installation of readelf.
    python3 - "$pkg" "$arch" <<'PYTHON'
from pathlib import Path
from struct import iter_unpack, unpack_from
import sys

def needed(path):
    data = path.read_bytes()
    assert data[:6] == b"\x7fELF\x02\x01", path
    assert unpack_from("<H", data, 18)[0] == {"amd64": 62, "arm64": 183}[sys.argv[2]], path
    section_offset, = unpack_from("<Q", data, 40)
    size, count = unpack_from("<HH", data, 58)
    sections = [unpack_from("<IIQQQQIIQQ", data, section_offset + size*i) for i in range(count)]
    dynamic = next(section for section in sections if section[1] == 6)  # SHT_DYNAMIC
    strings = sections[dynamic[6]][4]  # linked string table's file offset
    entries = data[dynamic[4]:dynamic[4]+dynamic[5]]
    return {data[strings+offset:data.index(b"\0", strings+offset)].decode()
            for tag, offset in iter_unpack("<qQ", entries) if tag == 1}  # DT_NEEDED

root = Path(sys.argv[1])
for name, required in {
    "power-word-quill": {"libCallWhisper.so", "libxkbcommon.so.0"},
    "tools/call-notes-pipewire-frames": {"libpipewire-0.3.so.0"},
    "lib/libCallWhisper.so": {"libvulkan.so.1"},
}.items():
    missing = required - needed(root/name)
    if missing:
        raise SystemExit(f"{name} is missing dynamic dependencies {sorted(missing)}")
PYTHON
    for resource in "$pkg"/licenses/{rust-packages,whisper-cpp,GPUI}.txt; do
        if [[ ! -s "$resource" ]]; then
            echo "Missing Linux resource $resource" >&2
            exit 1
        fi
    done
    cmp Desktop/assets/power-word-quill.svg "$pkg/power-word-quill.svg"
    cmp Desktop/assets/local.callnotes.discord.desktop "$pkg/local.callnotes.discord.desktop"
    cmp "$model" "$pkg/models/ggml-small.en-q5_1.bin"
}

check_windows() {
    local arch=$1 name=power-word-quill-windows-$1
    check_digest "$name.zip"
    python3 - "$name" "$arch" "$model" "$dist" "$version" <<'PYTHON'
from pathlib import Path
from struct import unpack_from
import sys
from zipfile import ZipFile

name, arch, model, dist, version = sys.argv[1:]
with ZipFile(Path(dist) / f"{name}.zip") as archive:
    assert archive.testzip() is None, name
    assert archive.read(f"{name}/VERSION").decode().strip() == version, name
    for binary in ["power-word-quill.exe", "CallWhisper.dll"]:
        path = f"{name}/{binary}"
        data = archive.read(path)
        if binary.endswith(".exe"):
            assert "Power Word Quill".encode("utf-16-le") in data, path
            assert version.encode("utf-16-le") in data, path
            assert b"\x89PNG\r\n\x1a\n" in data, path
        assert data[:2] == b"MZ", path
        pe = unpack_from("<I", data, 0x3c)[0]
        assert data[pe:pe+4] == b"PE\0\0", path
        assert unpack_from("<H", data, pe+4)[0] == {"amd64": 0x8664, "arm64": 0xaa64}[arch], path
    for license in ["rust-packages", "Whisper", "LLVM", "GPUI"]:
        assert archive.read(f"{name}/licenses/{license}.txt"), license
    assert archive.read(f"{name}/models/{Path(model).name}") == Path(model).read_bytes(), name
PYTHON
}

for arch in amd64 arm64; do
    check_linux "$arch"
    check_windows "$arch"
done
echo "All five release packages passed."
