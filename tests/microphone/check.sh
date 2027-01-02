#!/bin/bash
# Exercise the same normalizer, speech gate and Whisper decoder as the GPUI app.
set -euo pipefail
cd "$(dirname "$0")/../.."
case ${1:-} in
    "") export PWQ_FIXTURE_BACKEND=cpu ;;
    --metal) export PWQ_FIXTURE_BACKEND=metal ;;
    *) echo "Usage: bash tests/microphone/check.sh [--metal]" >&2; exit 2 ;;
esac
export PWQ_FIXTURE_MODEL="$PWD/.build/ggml-small.en-q5_1.bin"
export CALL_NOTES_WHISPER_LIB_DIR="$PWD/.build/whisper-adapter"
test -f "$CALL_NOTES_WHISPER_LIB_DIR/libCallWhisper.dylib" || {
    echo "Build macos-arm64 first." >&2
    exit 1
}
scratch=$(mktemp -d "$PWD/.build/mic-fixture.XXXXXX")
trap 'rm -rf "$scratch"' EXIT
export PWQ_FIXTURE_PCM="$scratch/speech.pcm"
swiftc -target arm64-apple-macosx15.0 -module-cache-path .build/swift \
    platform/macos/AudioNormalizer.swift platform/macos/Playback.swift tests/microphone/main.swift -o "$scratch/convert"
"$scratch/convert" "$PWQ_FIXTURE_PCM"
export DYLD_LIBRARY_PATH="$CALL_NOTES_WHISPER_LIB_DIR${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}"
cargo test --locked -p power-word-quill --target-dir "$(bash scripts/desktop-target.sh)" \
    --features live-whisper recorded_microphone_pipeline -- --ignored
