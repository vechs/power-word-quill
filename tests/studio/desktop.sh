#!/usr/bin/env bash
# Capture the real desktop, without using a stored account or screen recording.
set -euo pipefail
if [[ $(uname -s) != Darwin ]]; then echo "Desktop capture requires macOS" >&2; exit 2; fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cargo rustc --locked -p power-word-quill --bin power-word-quill --features gpui_platform/test-support -- --cfg pwq_knowledge_capture
mkdir -p dist
export PWQ_KNOWLEDGE_CAPTURES="${1:-dist/desktop-parity}"
mkdir "$PWQ_KNOWLEDGE_CAPTURES"
preview=$(mktemp -d)
trap 'rm -rf "$preview"' EXIT
CALL_NOTES_PREVIEW_HOME="$preview" "$CARGO_TARGET_DIR/debug/power-word-quill"
if [[ -n ${PWQ_CAPTURE_TOUR:-} ]]; then
    for page in classification highlight-sort edit timing storage room assistant sync; do
        test -s "$PWQ_KNOWLEDGE_CAPTURES/desktop-$page.png"
    done
    exit 0
fi
if [[ -n ${PWQ_CAPTURE_DEVICE_PLUGINS:-} ]]; then
    for page in library workspace modal; do
        test -s "$PWQ_KNOWLEDGE_CAPTURES/desktop-device-$page.png"
    done
    exit 0
fi
if [[ -n ${PWQ_CAPTURE_WIZARD_ONLY:-} ]]; then
    for page in wizard monster encounter balance template bestiary; do
        test -s "$PWQ_KNOWLEDGE_CAPTURES/desktop-$page.png"
    done
    exit 0
fi
for page in sessions references highlights actors curate review shortcuts licenses \
    settings-{general,theme,hotkeys,audio,discord,assistant,devices} notebook-empty notebook \
    journal board graph graph-list timeline transfer prepare recap evidence assets statistics atlas announcements calendar worlds public-link developer usage plugin journalbook wizard monster encounter balance template bestiary campaign spellings identities; do
    test -s "$PWQ_KNOWLEDGE_CAPTURES/desktop-$page.png"
done
