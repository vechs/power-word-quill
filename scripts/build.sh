#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
    echo "Usage: ./scripts/build.sh [macos-arm64|linux-amd64|linux-arm64|windows-amd64|windows-arm64|all]"
    echo "Without a target, build for the current shell's OS and architecture."
    echo "all builds five targets on Apple Silicon, Linux and Windows on Linux/WSL, or both Windows targets on Windows."
    echo "Small is always bundled. Set PWQ_WHISPER_MODELS to medium,turbo,large, a subset, or all for offline use."
}

if (( $# > 1 )); then usage >&2; exit 2; fi
case "${1-}" in -h|--help) usage; exit 0 ;; esac
case "$(uname -s)" in
    Darwin) host=macos ;;
    Linux) host=linux ;; # Includes WSL.
    MINGW*|MSYS*|CYGWIN*) host=windows ;;
    *) echo "Unsupported host. Use macOS, Linux, WSL or Git Bash on Windows." >&2; exit 1 ;;
esac
case "$(uname -m)" in
    arm64|aarch64) machine=arm64 ;;
    x86_64|amd64) machine=amd64 ;;
    *) echo "This build requires an arm64 or amd64 host." >&2; exit 1 ;;
esac
export BUILD_HOST="$host-$machine"
target=${1-$BUILD_HOST}
if [[ "$BUILD_HOST" == macos-amd64 || ( "$target" == macos-arm64 && "$host" != macos ) ]]; then
    echo "The macOS build requires Apple Silicon and Apple's SDK." >&2
    exit 1
fi
case "$target" in
    macos-arm64|linux-amd64|linux-arm64|windows-amd64|windows-arm64|all) ;;
    *) usage >&2; exit 2 ;;
esac

if [[ "$host" == windows ]]; then
    case "$target" in
        all) architectures=(amd64 arm64) ;;
        windows-*) architectures=("${target#windows-}") ;;
        *) echo "Run the Linux build from a Linux or WSL shell." >&2; exit 1 ;;
    esac
    shell=powershell.exe
    if command -v pwsh.exe >/dev/null; then shell=pwsh.exe; fi
    if ! command -v "$shell" >/dev/null || ! command -v cygpath >/dev/null; then
        echo "Use Git Bash or MSYS2 with PowerShell installed. See README.md for Windows build tools." >&2
        exit 1
    fi
    native_script=$(cygpath -w "$PWD/scripts/build-windows.ps1")
    for arch in "${architectures[@]}"; do
        "$shell" -NoProfile -File "$native_script" -Arch "$arch"
    done
    exit 0
fi
if [[ "$PWD" == *[[:space:]]* ]]; then
    echo "Use a checkout path without spaces. Native compiler flags contain absolute paths." >&2
    exit 1
fi
# WSL and small Linux VMs often expose more CPUs than their RAM can feed.
# Reserve roughly 2 GiB per compiler job unless the caller chose a limit.
if [[ "$host" == linux && -z ${BUILD_JOBS:-} && -r /proc/meminfo ]]; then
    BUILD_JOBS=$(awk '/^MemTotal:/ { n=int($2/2097152); print n<1 ? 1 : (n>8 ? 8 : n) }' /proc/meminfo)
fi
export BUILD_JOBS=${BUILD_JOBS:-8}
if ! [[ "$BUILD_JOBS" =~ ^[1-9][0-9]*$ ]]; then
    echo "BUILD_JOBS must be a positive integer." >&2
    exit 2
fi
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-$BUILD_JOBS}
source scripts/host-tools.sh
PWQ_VERSION=$(python3 scripts/release-version.py)
export PWQ_VERSION

mkdir -p .build dist
source scripts/whisper-source.sh

case "$target" in
    windows-*) bash scripts/build-windows-cross.sh "${target#windows-}" ;;
    linux-*) bash scripts/build-linux.sh "${target#linux-}" ;;
    macos-arm64) bash scripts/build-macos.sh ;;
    all)
        if [[ "$host" == macos ]]; then bash scripts/build-macos.sh; fi
        for arch in amd64 arm64; do
            bash scripts/build-linux.sh "$arch"
            bash scripts/build-windows-cross.sh "$arch"
        done
        ;;
esac
