#!/bin/bash
# Runs only on a fresh GitHub-hosted signer. Never build or execute the staged app here.
set +x
set -euo pipefail
umask 077
source platform/macos/distribution.sh
[[ ${PWQ_DISTRIBUTE:-} == 1 && ${RUNNER_OS:-} == macOS && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]
[[ ${PWQ_SIGN_IDENTITY:-} =~ ^[[:xdigit:]]{40}$ && ${PWQ_MACOS_TEAM_ID:-} =~ ^[A-Z0-9]{10}$ ]]
: "${PWQ_MACOS_P12_BASE64:?Missing signing certificate}" "${PWQ_MACOS_P12_PASSWORD:?Missing certificate password}"
: "${PWQ_NOTARY_KEY_BASE64:?Missing notary key}" "${PWQ_NOTARY_KEY_ID:?Missing key ID}" "${PWQ_NOTARY_ISSUER_ID:?Missing issuer}"
export -n PWQ_MACOS_P12_BASE64 PWQ_MACOS_P12_PASSWORD PWQ_NOTARY_KEY_BASE64 PWQ_NOTARY_KEY_ID PWQ_NOTARY_ISSUER_ID
stage="${RUNNER_TEMP:?}/pwq-stage"
bundle="$stage/Power Word Quill.app"
[[ -d "$bundle" && ! -L "$bundle" ]]
private="$RUNNER_TEMP/pwq-signing"
PWQ_SIGNING_KEYCHAIN="$private/release.keychain-db"
PWQ_NOTARY_PROFILE=pwq-release
mkdir "$private"
cleanup() {
    if [[ -e "$PWQ_SIGNING_KEYCHAIN" ]]; then
        security delete-keychain "$PWQ_SIGNING_KEYCHAIN" || true
    fi
    rm -rf "$private"
}
trap cleanup EXIT
trap 'exit 1' INT TERM HUP

password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$PWQ_SIGNING_KEYCHAIN"
security set-keychain-settings -lut 3600 "$PWQ_SIGNING_KEYCHAIN"
security unlock-keychain -p "$password" "$PWQ_SIGNING_KEYCHAIN"
printf '%s' "$PWQ_MACOS_P12_BASE64" | /usr/bin/base64 -D > "$private/identity.p12"
security import "$private/identity.p12" -k "$PWQ_SIGNING_KEYCHAIN" -f pkcs12 -x \
    -T /usr/bin/codesign -P "$PWQ_MACOS_P12_PASSWORD" >/dev/null
unset PWQ_MACOS_P12_BASE64 PWQ_MACOS_P12_PASSWORD
rm -f "$private/identity.p12"
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$PWQ_SIGNING_KEYCHAIN" >/dev/null
unset password
identities=$(security find-identity -v -p codesigning "$PWQ_SIGNING_KEYCHAIN")
pwq_check_distribution "$PWQ_SIGN_IDENTITY" "$identities"
# Confirm both pins before submitting any code to Apple.
pwq_sign_bundle "$bundle" "$PWQ_SIGN_IDENTITY" 1
pwq_verify_identity "$bundle" "$private" "$PWQ_SIGN_IDENTITY" "$PWQ_MACOS_TEAM_ID"
printf '%s' "$PWQ_NOTARY_KEY_BASE64" | /usr/bin/base64 -D > "$private/notary.p8"
xcrun notarytool store-credentials "$PWQ_NOTARY_PROFILE" --keychain "$PWQ_SIGNING_KEYCHAIN" \
    --key "$private/notary.p8" --key-id "$PWQ_NOTARY_KEY_ID" --issuer "$PWQ_NOTARY_ISSUER_ID" --validate >/dev/null
unset PWQ_NOTARY_KEY_BASE64 PWQ_NOTARY_KEY_ID PWQ_NOTARY_ISSUER_ID
rm -f "$private/notary.p8"
pwq_notarize_bundle "$bundle" "$stage"
cleanup
trap - EXIT
name=power-word-quill-macos-arm64.zip
mkdir signed
ditto -c -k --norsrc --keepParent "$bundle" "signed/$name"
# Verify the bytes sent to the publisher, without launching the program.
(cd signed && shasum -a 256 "$name" > "$name.sha256")
python3 -I platform/macos/stage-release.py signed "$stage/check" "$GITHUB_REF_NAME" --final
final="$stage/check/Power Word Quill.app"
codesign --verify --deep --strict "$final"
pwq_verify_identity "$final" "$stage/check" "$PWQ_SIGN_IDENTITY" "$PWQ_MACOS_TEAM_ID"
xcrun stapler validate "$final"
spctl --assess --type execute "$final"
cat "signed/$name.sha256" >> "$GITHUB_STEP_SUMMARY"
