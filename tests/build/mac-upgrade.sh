#!/bin/bash
# Compare the previous and candidate app and media helper without launching
# either, requesting microphone permission, reading grants or replacing files.
set -euo pipefail
if [[ $# != 2 ]]; then
    echo "Usage: bash tests/build/mac-upgrade.sh OLD.app NEW.app" >&2
    exit 2
fi
for app in "$@"; do
    codesign --verify --deep --strict "$app"
    test "$(plutil -extract CFBundleIdentifier raw "$app/Contents/Info.plist")" = local.powerwordquill
    test -n "$(plutil -extract NSMicrophoneUsageDescription raw "$app/Contents/Info.plist")"
done
for suffix in '' '/Contents/MacOS/power-word-quill-media'; do
    requirement=$(codesign -d -r- "$1$suffix" 2>&1 | sed -n 's/^designated => //p')
    test -n "$requirement"
    codesign --verify --strict -R="$requirement" "$2$suffix"
done
echo 'Both updated signatures satisfy the earlier designated requirements. Confirm microphone access manually in a test account.'
