#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

usage() {
    echo "Usage: ./scripts/build.sh [macos-arm64|macos-swift|linux-amd64|linux-arm64|windows-amd64|windows-arm64|all] (default: macos-arm64)"
}

if (( $# > 1 )); then usage >&2; exit 2; fi
target=${1-macos-arm64}
case "$target" in
    macos-arm64|macos-swift|linux-amd64|linux-arm64|windows-amd64|windows-arm64|all) ;;
    -h|--help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
esac

if [[ $(uname -s) != Darwin || $(uname -m) != arm64 ]]; then
    echo "Run this build in a native Apple Silicon shell on macOS." >&2
    exit 1
fi
if [[ "$PWD" == *[[:space:]]* ]]; then
    echo "Use a checkout path without spaces. FFmpeg's configure script splits compiler flags." >&2
    exit 1
fi
export BUILD_JOBS=${BUILD_JOBS:-8}
if ! [[ "$BUILD_JOBS" =~ ^[1-9][0-9]*$ ]]; then
    echo "BUILD_JOBS must be a positive integer." >&2
    exit 2
fi
export CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS:-$BUILD_JOBS}
source scripts/host-tools.sh

mkdir -p .build dist
source scripts/downloads.sh
DOWNLOADS=$PWD/.build
version=1.9.6
export WHISPER_SOURCE="$DOWNLOADS/whisper-$version"
export WHISPER_MODEL="$DOWNLOADS/ggml-small.en-q5_1.bin"
fetch "whisper-$version.tar.gz" "https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v$version" \
    7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445
fetch "${WHISPER_MODEL##*/}" https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en-q5_1.bin \
    bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30
unpack "whisper-$version.tar.gz" "$WHISPER_SOURCE"

case "$target" in
    windows-*) bash scripts/build-windows-cross.sh "${target#windows-}" ;;
    linux-*) bash scripts/build-linux.sh "${target#linux-}" ;;
    macos-*) bash scripts/build-macos.sh "$target" ;;
    all)
        bash scripts/build-macos.sh macos-arm64
        for arch in amd64 arm64; do
            bash scripts/build-linux.sh "$arch"
            bash scripts/build-windows-cross.sh "$arch"
        done
        ;;
esac
