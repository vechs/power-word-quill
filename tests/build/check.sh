#!/bin/bash
# With a target, run the freshly unpacked executable on its native runner.
# Without a target, inspect all five archives on a Mac without launching the UI.
set -euo pipefail
cd "$(dirname "$0")/../.."

dist=${1:-dist}
target=${2:-all}
python=python3
if [[ $target == windows-* ]]; then python=python; fi
version=$("$python" scripts/release-version.py | tr -d '\r')
mkdir -p .build
scratch=$(mktemp -d .build/check-package.XXXXXX)
trap 'rm -rf "$scratch"' EXIT
"$python" scripts/package-rust-licenses.py --notices "$scratch/expected"
check_digest() {
    # Only hash the expected archive, even when validating downloaded artifacts.
    "$python" - "$dist" "$1" <<'PYTHON'
import hashlib
from pathlib import Path
import sys

archive = Path(sys.argv[1]) / sys.argv[2]
digest = hashlib.sha256()
with archive.open("rb") as data:
    for block in iter(lambda: data.read(1024 * 1024), b""):
        digest.update(block)
if archive.with_name(archive.name + ".sha256").read_bytes() != f"{digest.hexdigest()}  {archive.name}\n".encode():
    raise SystemExit(f"Wrong checksum for {archive.name}")
PYTHON
}

check_macos() {
    local app helper app_symbols helper_symbols binary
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
    grep -F "OBJC_CLASS_\$_SCContentSharingPicker" <<< "$app_symbols"
    grep -Fx "_OBJC_CLASS_\$_SCStream" <<< "$app_symbols"
    helper_symbols=$(/usr/bin/nm -u "$helper")
    if grep -E 'SCContentSharingPicker|SCShareableContent|SCStream|CG(Preflight|Request)ScreenCaptureAccess' <<< "$helper_symbols"; then
        echo "Unexpected independent screen access in media helper" >&2
        exit 1
    fi
    # Only inspect the status protocol. Never request grants during a build check.
    "$helper" permissions | python3 -c '
import json, sys
access = json.load(sys.stdin)
if set(access) != {"microphone"} or not isinstance(access["microphone"], bool):
    raise SystemExit("Invalid microphone permission response")
'
    cmp crates/quill/assets/PowerWordQuill.icns "$app/Contents/Resources/PowerWordQuill.icns"
    for notice in "$scratch/expected"/{Handy,Earshot}.txt; do
        cmp "$notice" "$app/Contents/Resources/Licenses/${notice##*/}"
    done
    for binary in "$app/Contents/"{MacOS/PowerWordQuill,MacOS/power-word-quill-media,MacOS/ffmpeg,MacOS/ffprobe,Frameworks/libCallWhisper.dylib}; do
        [[ $(lipo -archs "$binary") == arm64 ]] || { echo "Expected only arm64 in $binary" >&2; exit 1; }
    done
    "$app/Contents/MacOS/ffmpeg" -version >/dev/null
    "$app/Contents/MacOS/ffprobe" -version >/dev/null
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
        stream = subprocess.check_output([
            str(Path(sys.argv[1]).with_name("ffprobe")), "-v", "error", "-protocol_whitelist", "file",
            "-select_streams", "a", "-show_entries", "stream=index", "-of", "csv=p=0", path
        ])
        if stream.strip() != b"0":
            raise SystemExit(f"Could not find {extension} audio for import")
        audio = subprocess.check_output(
            ffmpeg + ["-ss", "0.25", "-i", path, "-t", "0.5"] + pcm + ["pipe:1"]
        )
        if len(audio) != 16000 or not any(audio):
            raise SystemExit(f"Invalid {extension} playback after seek")
PYTHON
    "$python" scripts/whisper-models.py --verify "$app/Contents/Resources"
    executable="$app/Contents/MacOS/PowerWordQuill"
}

check_linux() {
    local arch=$1 name=power-word-quill-linux-$1 pkg
    check_digest "$name.tar.gz"
    /usr/bin/tar -xzf "$dist/$name.tar.gz" -C "$scratch"
    pkg="$scratch/$name"
    test "$(cat "$pkg/VERSION")" = "$version"
    for binary in "$pkg/power-word-quill" "$pkg/tools/quill-pipewire-frames" "$pkg/lib/libCallWhisper.so"; do
        if [[ ! -x "$binary" ]]; then
            echo "Missing or incorrect Linux binary $binary" >&2
            exit 1
        fi
    done
    # Only the application adapter and frame reader ship with the Linux executable.
    test "$(ls -A "$pkg/lib")" = libCallWhisper.so
    test "$(ls -A "$pkg/tools")" = quill-pipewire-frames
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
    "tools/quill-pipewire-frames": {"libpipewire-0.3.so.0"},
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
    cmp crates/quill/assets/power-word-quill.svg "$pkg/power-word-quill.svg"
    for notice in "$scratch/expected"/{Handy,Earshot}.txt; do
        cmp "$notice" "$pkg/licenses/${notice##*/}"
    done
    cmp crates/quill/assets/local.callnotes.discord.desktop "$pkg/local.callnotes.discord.desktop"
    "$python" scripts/whisper-models.py --verify "$pkg/models"
    executable="$pkg/power-word-quill"
}

check_windows() {
    local arch=$1 name=power-word-quill-windows-$1
    check_digest "$name.zip"
    "$python" - "$name" "$arch" "$dist" "$version" "$scratch" "$target" <<'PYTHON'
from pathlib import Path
from struct import unpack_from
import sys
from zipfile import ZipFile

name, arch, dist, version, scratch, target = sys.argv[1:]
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
        if target != "all":
            archive.extract(path, scratch)
    licenses = ["rust-packages", "Whisper", "GPUI"]
    if f"{name}/BUILD_TARGET" in archive.namelist():
        cpu = {"amd64": "x86_64", "arm64": "aarch64"}[arch]
        assert archive.read(f"{name}/BUILD_TARGET").decode().strip() == f"{cpu}-pc-windows-msvc"
    else:
        # Local LLVM-MinGW cross-builds ship the toolchain's license.
        assert target == "all", "Native CI requires an MSVC build"
        licenses.append("LLVM")
    for license in licenses:
        assert archive.read(f"{name}/licenses/{license}.txt"), license
    for notice in ["Handy.txt", "Earshot.txt"]:
        assert archive.read(f"{name}/licenses/{notice}") == (Path(scratch) / "expected" / notice).read_bytes(), notice
PYTHON
    "$python" scripts/whisper-models.py --verify "$dist/$name.zip"
    executable="$scratch/$name/power-word-quill.exe"
}

case "$target" in
    all)
        check_macos
        for arch in amd64 arm64; do
            check_linux "$arch"
            check_windows "$arch"
        done
        echo "All five release packages passed."
        exit 0 ;;
    macos-arm64) check_macos ;;
    linux-amd64|linux-arm64) check_linux "${target#linux-}" ;;
    windows-amd64|windows-arm64) check_windows "${target#windows-}" ;;
    *) echo "Unknown package target $target" >&2; exit 2 ;;
esac

# Redirect stdout explicitly for the Windows GUI executable. No display,
# Discord, audio devices, credentials or user data are required.
"$python" - "$executable" "$version" <<'PYTHON'
from pathlib import Path
import subprocess
import sys

binary = Path(sys.argv[1]).resolve()
version = subprocess.check_output([str(binary), "--version"], cwd=binary.parent, timeout=30)
if version.decode().strip() != f"Power Word Quill {sys.argv[2]}":
    raise SystemExit(f"Unexpected version response from {binary.name}: {version!r}")
print(version.decode().strip())
PYTHON
