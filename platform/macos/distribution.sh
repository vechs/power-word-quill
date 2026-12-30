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
        if [[ -n ${PWQ_SIGNING_KEYCHAIN:-} ]]; then
            sign+=(--keychain "$PWQ_SIGNING_KEYCHAIN")
        fi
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
    local -a profile
    profile=(--keychain-profile "$PWQ_NOTARY_PROFILE")
    if [[ -n ${PWQ_SIGNING_KEYCHAIN:-} ]]; then
        profile+=(--keychain "$PWQ_SIGNING_KEYCHAIN")
    fi
    # Only a new staging bundle may be sent. Never submit a local installation.
    [[ "$bundle" == "$stage/Power Word Quill.app" && -n "$stage" && -d "$bundle" && ! -L "$bundle" ]] || return 1
    ditto -c -k --sequesterRsrc --keepParent "$bundle" "$stage/submit.zip" || return 1
    xcrun notarytool submit "$stage/submit.zip" "${profile[@]}" \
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

# Check the actual leaf certificate, not only the signing label or Team ID.
pwq_verify_identity() {
    local app=$1 dir=$2 expected=$3 team=$4 metadata fingerprint
    metadata=$(codesign -dv --verbose=4 "$app" 2>&1) || return 1
    grep -Fxq 'Identifier=local.powerwordquill' <<< "$metadata" || return 1
    grep -Fxq "TeamIdentifier=$team" <<< "$metadata" || return 1
    grep -q '^Authority=Developer ID Application: ' <<< "$metadata" || return 1
    codesign -d --extract-certificates "$dir/leaf-" "$app" || return 1
    fingerprint=$(shasum -a 1 "$dir/leaf-0" | awk '{ print toupper($1) }') || return 1
    [[ "$fingerprint" == "$(tr '[:lower:]' '[:upper:]' <<< "$expected")" ]]
}
