#!/bin/bash
# Exercise the real dispatcher with fake OS probes and build tools, offline.
set -euo pipefail
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d "$PWD/.build-hosts.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
mkdir "$scratch/scripts" "$scratch/bin"
cp scripts/build.sh scripts/whisper-source.sh "$scratch/scripts/"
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
[[ $# == 5 && "$1" == -NoProfile && "$2" == -File && "$3" == 'C:\Program Files\Quill\scripts\build-windows.ps1' && "$4" == -Arch ]] || exit 1
echo "msvc-$5"
STUB
chmod +x bin/*
touch scripts/host-tools.sh
echo 'print("0.5.0")' >scripts/release-version.py
printf 'fetch(){ :; }\nunpack(){ :; }\n' >scripts/downloads.sh
echo 'echo macos-arm64' >scripts/build-macos.sh
cat >scripts/build-linux.sh <<'STUB'
echo linux-"$1"
STUB
cat >scripts/build-windows-cross.sh <<'STUB'
echo cross-"$1"
STUB

check() {
    export OS_NAME="$1" CPU_NAME="$2"
    local expected=$3 result
    shift 3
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
check Darwin arm64 macos-arm64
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
