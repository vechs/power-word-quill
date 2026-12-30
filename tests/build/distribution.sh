#!/bin/bash
# Exercise signing and notarisation policy on Linux/macOS without a real identity,
# a GUI, credentials, a copy of the app, a network request or permission changes.
set -euo pipefail
cd "$(dirname "$0")/../.."
source platform/macos/distribution.sh
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
app="$stage/Power Word Quill.app"
mkdir -p "$app"
events="$stage/events"
PWQ_SIGN_IDENTITY=1234567890123456789012345678901234567890
identity="1) $PWQ_SIGN_IDENTITY \"Developer ID Application: Example (EXAMPLE)\""
codesign() { echo "codesign $*" >> "$events"; }
ditto() { echo "ditto $*" >> "$events"; }
spctl() { echo "spctl $*" >> "$events"; }
xcrun() {
    echo "xcrun $*" >> "$events"
    if [[ $1 == notarytool ]]; then
        printf '{"id":"fixture","status":"%s"}\n' "$response"
    fi
}
PWQ_NOTARY_PROFILE=
if pwq_check_distribution "$PWQ_SIGN_IDENTITY" "$identity" 2>/dev/null; then exit 1; fi
PWQ_NOTARY_PROFILE=fixture
if pwq_check_distribution - "$identity" 2>/dev/null; then exit 1; fi
if pwq_check_distribution "$PWQ_SIGN_IDENTITY" "${identity/Developer ID Application/Apple Development}" 2>/dev/null; then exit 1; fi
pwq_check_distribution "$PWQ_SIGN_IDENTITY" "$identity"
pwq_sign_bundle "$app" - 0
if grep -Eq 'timestamp|runtime|entitlements|notarytool submit' "$events"; then exit 1; fi
[[ $(grep -c '^codesign --force --sign - ' "$events") == 5 ]]
pwq_sign_bundle "$app" "$PWQ_SIGN_IDENTITY" 1
[[ $(grep -c -- '--timestamp --options runtime' "$events") == 5 ]]
[[ $(grep -c -- '--entitlements platform/macos/AudioInput.entitlements' "$events") == 2 ]]
response=Invalid
if pwq_notarize_bundle "$app" "$stage" 2>/dev/null; then exit 1; fi
if grep -q '^xcrun stapler' "$events"; then exit 1; fi
response=Accepted
if pwq_notarize_bundle "$app" "$stage/elsewhere"; then exit 1; fi
pwq_notarize_bundle "$app" "$stage"
[[ $(grep -c '^xcrun notarytool submit' "$events") == 2 ]]
[[ $(grep -c '^xcrun stapler staple' "$events") == 1 ]]
grep -Fqx "xcrun stapler validate $app" "$events"
grep -Fqx "spctl --assess --type execute $app" "$events"
PWQ_SIGNING_KEYCHAIN="$stage/test.keychain-db"
pwq_sign_bundle "$app" "$PWQ_SIGN_IDENTITY" 1
pwq_notarize_bundle "$app" "$stage"
[[ $(grep -c -- "--keychain $PWQ_SIGNING_KEYCHAIN" "$events") == 6 ]]
codesign() {
    if [[ $1 == -dv ]]; then
        printf '%s\n' 'Identifier=local.powerwordquill' 'TeamIdentifier=ABCDEFGHIJ' 'Authority=Developer ID Application: Test'
    else
        printf 'synthetic leaf' > "${3}0"
    fi
}
pin=$(printf 'synthetic leaf' | shasum -a 1 | awk '{ print $1 }')
pwq_verify_identity "$app" "$stage" "$pin" ABCDEFGHIJ
if pwq_verify_identity "$app" "$stage" "$pin" MISMATCHED; then exit 1; fi
if pwq_verify_identity "$app" "$stage" "$PWQ_SIGN_IDENTITY" ABCDEFGHIJ; then exit 1; fi
python3 -I tests/build/test_mac_staging.py
echo 'Development and distribution signing policy passed.'
