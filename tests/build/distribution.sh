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
PWQ_MACOS_TEAM_ID=ABCDEFGHIJ
PWQ_MACOS_P12_BASE64=fixture
PWQ_MACOS_P12_PASSWORD=fixture
PWQ_NOTARY_KEY_BASE64=fixture
PWQ_NOTARY_KEY_ID=AB12345678
PWQ_NOTARY_ISSUER_ID=11111111-2222-3333-4444-555555555555
pwq_check_signer_inputs
for name in PWQ_SIGN_IDENTITY PWQ_MACOS_TEAM_ID PWQ_MACOS_P12_BASE64 PWQ_MACOS_P12_PASSWORD \
    PWQ_NOTARY_KEY_BASE64 PWQ_NOTARY_KEY_ID PWQ_NOTARY_ISSUER_ID; do
    if (unset "$name"; pwq_check_signer_inputs) 2>"$stage/input-error"; then exit 1; fi
    grep -q "Check ${name/PWQ_SIGN_IDENTITY/PWQ_MACOS_SIGN_IDENTITY}" "$stage/input-error"
done
if PWQ_NOTARY_ISSUER_ID=private-fixture pwq_check_signer_inputs 2>"$stage/input-error"; then exit 1; fi
if grep -q 'private-fixture' "$stage/input-error"; then exit 1; fi
if PWQ_NOTARY_KEY_ID=bad pwq_check_signer_inputs 2>/dev/null; then exit 1; fi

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
        local id=local.powerwordquill
        if [[ $3 == */power-word-quill-media ]]; then id=local.powerwordquill.media; fi
        printf '%s\n' "Identifier=$id" 'TeamIdentifier=ABCDEFGHIJ' 'Authority=Developer ID Application: Test'
        if [[ ${bad_runtime:-} != "$3" ]]; then
            echo 'CodeDirectory v=20500 flags=0x10000(runtime) hashes=1+1'
        fi
        if [[ ${bad_timestamp:-} != "$3" ]]; then echo 'Timestamp=fixture'; fi
    elif [[ ${bad_leaf:-} == "$4" ]]; then
        printf 'other leaf' > "${3}0"
    else
        printf 'synthetic leaf' > "${3}0"
    fi
}
pin=$(printf 'synthetic leaf' | shasum -a 1 | awk '{ print $1 }')
pwq_verify_identity "$app" "$stage" "$pin" ABCDEFGHIJ
for nested in MacOS/power-word-quill-media MacOS/ffmpeg MacOS/ffprobe Frameworks/libCallWhisper.dylib; do
    if bad_leaf="$app/Contents/$nested" pwq_verify_identity "$app" "$stage" "$pin" ABCDEFGHIJ; then exit 1; fi
done
if bad_runtime="$app" pwq_verify_identity "$app" "$stage" "$pin" ABCDEFGHIJ; then exit 1; fi
if bad_timestamp="$app" pwq_verify_identity "$app" "$stage" "$pin" ABCDEFGHIJ; then exit 1; fi
if pwq_verify_identity "$app" "$stage" "$pin" MISMATCHED; then exit 1; fi
if pwq_verify_identity "$app" "$stage" "$PWQ_SIGN_IDENTITY" ABCDEFGHIJ; then exit 1; fi
python3 -I tests/build/test_mac_staging.py
echo 'Development and distribution signing policy passed.'
