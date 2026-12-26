#!/bin/bash
# Sourced by build-macos.sh. Normal development builds never submit to Apple.
pwq_check_distribution() {
    local fingerprint=$1 identities=$2
    if [[ -z ${PWQ_NOTARY_PROFILE:-} || -z ${PWQ_SIGN_IDENTITY:-} || "$fingerprint" == - ]] ||
        ! awk -v requested="$fingerprint" '
        length($2)==40 && toupper($2)==toupper(requested) && /"Developer ID Application: / { found=1 }
        END { exit !found }' <<< "$identities"; then
        echo 'Distribution requires PWQ_SIGN_IDENTITY for a valid Developer ID Application certificate and PWQ_NOTARY_PROFILE.' >&2
        return 1
    fi
    xcrun --find notarytool >/dev/null || return 1
    xcrun --find stapler >/dev/null
}

pwq_sign_bundle() {
    local bundle=$1 identity=$2 distribution=$3
    local -a sign input
    sign=(--force --sign "$identity")
    input=()
    if [[ "$distribution" == 1 ]]; then
        sign+=(--timestamp --options runtime)
        input=(--entitlements platform/macos/AudioInput.entitlements)
    fi
    # Both the parent app and its AVFoundation helper require microphone access.
    # Bash 3.2 treats the expansion of an empty array as unbound under set -u.
    codesign "${sign[@]}" ${input[@]+"${input[@]}"} --identifier local.powerwordquill.media "$bundle/Contents/MacOS/power-word-quill-media" || return 1
    codesign "${sign[@]}" "$bundle/Contents/MacOS/ffmpeg" || return 1
    codesign "${sign[@]}" "$bundle/Contents/MacOS/ffprobe" || return 1
    codesign "${sign[@]}" "$bundle/Contents/Frameworks/libCallWhisper.dylib" || return 1
    codesign "${sign[@]}" ${input[@]+"${input[@]}"} "$bundle" || return 1
    codesign --verify --deep --strict "$bundle" || return 1
}

pwq_notarize_bundle() {
    local bundle=$1 stage=$2
    # Only a new staging bundle may be sent. Never submit a local installation.
    [[ "$bundle" == "$stage/Power Word Quill.app" && -n "$stage" && -d "$bundle" && ! -L "$bundle" ]] || return 1
    ditto -c -k --sequesterRsrc --keepParent "$bundle" "$stage/submit.zip" || return 1
    xcrun notarytool submit "$stage/submit.zip" --keychain-profile "$PWQ_NOTARY_PROFILE" \
        --wait --timeout 45m --output-format json > "$stage/response.json" || return 1
    python3 - "$stage/response.json" <<'PY' || return 1
import json, sys
with open(sys.argv[1], encoding="utf-8") as report:
    result = json.load(report)
if result.get("status") != "Accepted":
    raise SystemExit(f"Notarization failed. Check notarytool log for submission {result.get('id')}.")
PY
    xcrun stapler staple "$bundle" || return 1
    xcrun stapler validate "$bundle" || return 1
    codesign --verify --deep --strict "$bundle" || return 1
    spctl --assess --type execute "$bundle"
}
