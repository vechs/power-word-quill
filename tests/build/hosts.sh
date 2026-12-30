#!/bin/bash
# Exercise the real dispatcher with fake OS probes and build tools, offline.
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d "$PWD/.build-hosts.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
mkdir "$scratch/scripts" "$scratch/bin"
cp scripts/build.sh scripts/whisper-source.sh scripts/whisper-models.py "$scratch/scripts/"
mkdir -p "$scratch/crates/quill_core/src"
cp crates/quill_core/src/models.json "$scratch/crates/quill_core/src/"
cd "$scratch"
export PATH="$scratch/bin:$PATH"
cat >bin/uname <<'STUB'
#!/bin/bash
case "$1" in
    -s) echo "$OS_NAME" ;;
    -m) echo "$CPU_NAME" ;;
    *) exit 1 ;;
esac
STUB
cat >bin/cygpath <<'STUB'
#!/bin/bash
test "$1" = -w && test "$2" = "$PWD/scripts/build-windows.ps1" || exit 1
echo 'C:\Program Files\Quill\scripts\build-windows.ps1'
STUB
cat >bin/powershell.exe <<'STUB'
#!/bin/bash
[[ $# == 7 && "$6" == -DesktopProfile && "$7" == "$PWQ_DESKTOP_PROFILE" && "$1" == -NoProfile && "$2" == -File && "$3" == 'C:\Program Files\Quill\scripts\build-windows.ps1' && "$4" == -Arch ]] || exit 1
check-profile || exit 1
echo "msvc-$5"
STUB
cat >bin/check-profile <<'STUB'
#!/bin/bash
[[ "$EXPECTED_PROFILE" == "$PWQ_DESKTOP_PROFILE" ]] || exit 1
expected="$PWD/dist"
if [[ $EXPECTED_PROFILE == fast-dev ]]; then expected+=/fast-dev; fi
[[ $expected == "$PWQ_DESKTOP_DIST" ]]
STUB
chmod +x bin/*
touch scripts/host-tools.sh
echo 'print("0.5.0")' >scripts/release-version.py
printf 'fetch(){ :; }\nunpack(){ :; }\n' >scripts/downloads.sh
echo 'check-profile && echo macos-arm64' >scripts/build-macos.sh
echo 'echo wasm32' >scripts/build-web.sh
echo 'echo android-arm64' >scripts/build-android.sh
cat >scripts/build-linux.sh <<'STUB'
check-profile && echo linux-"$1"
STUB
cat >scripts/build-windows-cross.sh <<'STUB'
check-profile && echo cross-"$1"
STUB

check() {
    export OS_NAME="$1" CPU_NAME="$2"
    local expected=$3 result profile=release
    shift 3
    if [[ ${1:-} == --fast-dev ]]; then profile=fast-dev; fi
    export EXPECTED_PROFILE=$profile
    if [[ $expected == reject ]]; then
        if ./scripts/build.sh "$@" > /dev/null 2>&1; then
            echo "Unexpected success on $OS_NAME $CPU_NAME for $*" >&2
            exit 1
        fi
    else
        result=$(./scripts/build.sh "$@")
        if [[ ${result//$'\n'/ } != "$expected" ]]; then
            echo "Expected '$expected' on $OS_NAME $CPU_NAME for $*, got '$result'." >&2
            exit 1
        fi
    fi
}
cross="linux-amd64 cross-amd64 linux-arm64 cross-arm64"
check Darwin arm64 android-arm64 android-arm64
check Linux x86_64 android-arm64 android-arm64
check Darwin arm64 wasm32 web
check Linux x86_64 wasm32 web
check MINGW64_NT-10.0 x86_64 wasm32 web
check Darwin arm64 macos-arm64
check Darwin arm64 macos-arm64 --fast-dev
check Linux x86_64 linux-amd64 --fast-dev linux-amd64
check Linux aarch64 cross-amd64 --fast-dev windows-amd64
check MINGW64_NT-10.0 x86_64 msvc-amd64 --fast-dev
check Darwin arm64 reject --fast-dev web
check Darwin arm64 reject --fast-dev android-arm64
PWQ_OFFICIAL_DESKTOP=1 check Linux x86_64 reject --fast-dev
PWQ_DISTRIBUTE=1 check Darwin arm64 reject --fast-dev
PWQ_DESKTOP_PROFILE=fast-dev check Darwin arm64 macos-arm64
check Darwin arm64 "macos-arm64 $cross" all
check Darwin x86_64 reject macos-arm64
check Darwin arm64 reject macos-swift
check Linux x86_64 linux-amd64
check Linux aarch64 linux-arm64
check Linux x86_64 "$cross" all
check Linux aarch64 cross-amd64 windows-amd64
check Linux x86_64 reject macos-arm64
check Linux x86_64 reject windows-arm64 linux-amd64
check Linux i686 reject
check MINGW64_NT-10.0 x86_64 msvc-amd64
check MSYS_NT-10.0 aarch64 msvc-arm64
check MINGW64_NT-10.0 x86_64 "msvc-amd64 msvc-arm64" all
check MINGW64_NT-10.0 x86_64 reject linux-amd64
check MINGW64_NT-10.0 x86_64 reject macos-arm64
mv bin/powershell.exe bin/pwsh.exe
check MSYS_NT-10.0 x86_64 msvc-arm64 windows-arm64
echo "Build host routing passed."

# Simulate a Mac bundle reused between builds and a Windows ZIP. Replace
# weights only inside this disposable checkout to keep the tests offline.
python3 - <<'PY'
import hashlib
import json
from pathlib import Path

catalogue = Path("crates/quill_core/src/models.json")
data = json.loads(catalogue.read_text())
for model in data["models"]:
    payload = model["name"].encode()
    model["sha256"] = hashlib.sha256(payload).hexdigest()
    model["bytes"] = len(payload)
    (Path(".build") / model["file"]).write_bytes(payload)
catalogue.write_text(json.dumps(data))
PY
mkdir -p package/models
models() { python3 scripts/whisper-models.py "$@"; }
export PWQ_WHISPER_MODELS=all
models --stage .build package/models
models --verify package/models
[[ $(models | wc -l) -eq 4 ]]
export PWQ_WHISPER_MODELS=turbo,medium
models --stage .build package/models
models --verify package/models
[[ $(models | wc -l) -eq 3 ]]
python3 -m zipfile -c package.zip package
models --verify package.zip
unset PWQ_WHISPER_MODELS
models --stage .build package/models
models --verify package/models
[[ $(models | wc -l) -eq 1 ]]
[[ $(cat package/models/ggml-small.en-q5_1.bin) == Small ]]
echo damaged > package/models/ggml-small.en-q5_1.bin
if models --verify package/models 2>/dev/null; then exit 1; fi
if PWQ_WHISPER_MODELS=unknown models 2>/dev/null; then exit 1; fi
echo "Whisper model packaging passed."
