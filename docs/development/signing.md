# Signing on macOS

You can [build from source](build.md) without setting up a certificate. On a fresh Mac with no development identity, the build uses an ad hoc signature. If macOS asks for microphone access after each rebuild, choose a stable identity once and reuse it. The app’s [designated requirement](https://developer.apple.com/documentation/technotes/tn3127-inside-code-signing-requirements/) tells macOS how to recognise a new build. An ad hoc signature ties that check to a particular binary.

- **Already using Xcode?** Create an **Apple Development** certificate in **Xcode → Settings → Apple Accounts → Manage Certificates → +**. The build automatically selects a single valid Apple Development identity. With multiple identities, [choose one by fingerprint](#select-the-identity).
- **Building only on your own Mac?** The optional [self-signed setup](#create-a-local-signing-identity) below works with Command Line Tools and requires no Apple Developer membership. It was tested across two different builds on the same Mac. macOS controls the final permission decision.
- **Distributing to other people?** Keep your local identity private. [Apple’s signing guide](https://developer.apple.com/library/archive/technotes/tn2206/_index.html) explains the limits of self-signed identities. For public distribution outside the Mac App Store, see [Developer ID and notarization](https://developer.apple.com/developer-id/).

## Create a local signing identity

Run this **once** in Terminal using zsh or Bash, as your normal user. It creates a ten-year certificate for code signing and imports its private key into your login Keychain as non-exportable. The only tool granted access at import is Apple's `codesign`. Trust applies to code signing in your user account. Never run this with `sudo` or trust someone else's certificate.

Choose a temporary **export password** when OpenSSL asks, confirm it, then enter that same password in the Keychain import dialog. macOS may separately ask you to authenticate the trust change. The temporary files are removed when the block exits.

```bash
(
  set -eu
  umask 077
  name="Power Word Quill Local Development"
  login="$HOME/Library/Keychains/login.keychain-db"
  if /usr/bin/security find-certificate -c "$name" "$login" >/dev/null 2>&1; then
    echo "Certificate already exists. Check the identity before continuing."
    exit 1
  fi

  work=$(mktemp -d /private/tmp/pwq-signing.XXXXXXXX)
  trap '/bin/rm -rf "$work"' EXIT
  cd "$work"
  cat > request.cnf <<'EOF'
[req]
distinguished_name = subject
prompt = no
x509_extensions = signing
[subject]
CN = Power Word Quill Local Development
[signing]
basicConstraints = critical,CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = critical,codeSigning
subjectKeyIdentifier = hash
EOF

  secret=$(/usr/bin/openssl rand -hex 32)
  /usr/bin/openssl req -new -newkey rsa:3072 -x509 -days 3650 -sha256 \
    -config request.cnf -keyout private.pem -out public.pem \
    -passout fd:3 3<<<"$secret"
  /usr/bin/openssl pkcs12 -export -name "$name" -inkey private.pem \
    -in public.pem -out identity.p12 -passin fd:3 3<<<"$secret"
  unset secret
  /usr/bin/openssl x509 -in public.pem -outform DER -out public.cer
  /usr/bin/security import identity.p12 -k "$login" -f pkcs12 \
    -x -T /usr/bin/codesign
  /usr/bin/security add-trusted-cert -r trustRoot -p codeSign \
    -k "$login" public.cer
)
```

## Select the identity

List the valid identities and copy the 40-character fingerprint next to **Power Word Quill Local Development** or your chosen Apple Development certificate.

```sh
security find-identity -v -p codesigning
```

Add the following line to your own `~/.zprofile` for zsh login shells, replacing the placeholder. If Home Manager manages your shell files, use a writable login profile or your shell configuration source. Keep this preference outside the checkout. Only the public fingerprint goes in the profile.

```sh
export PWQ_SIGN_IDENTITY="REPLACE_WITH_CERTIFICATE_FINGERPRINT"
```

Open a new login shell, or run the same export in the current shell. If you build from an IDE or a non-login shell, make sure its environment also contains the variable. An invalid explicit fingerprint stops the build before it replaces the app.

## Verify two consecutive builds

Quit Power Word Quill before rebuilding. From the repository root, run these commands, open the app and approve microphone access if prompted. No recording is needed.

```sh
./scripts/build.sh macos-arm64
app="dist/macos-arm64/Power Word Quill.app"
codesign --verify --deep --strict "$app"
codesign -dvvv -r- "$app"
codesign -dvvv -r- "$app/Contents/MacOS/power-word-quill-media"
open "$app"
```

Quit the app and repeat the commands after your next code change. The app and helper have distinct identifiers, `local.powerwordquill` and `local.powerwordquill.media`. With the local certificate, each `designated =>` line should still match its previous identifier and certificate fingerprint even when the `CDHash` changes. The second launch should retain microphone approval.

Keep one installed copy at the build path so **Quit & Reopen** finds the right bundle. Store older builds as ZIPs. On macOS 15.2 and later, **Capture** opens the system picker for a fresh Discord selection. This is separate from microphone access. Leave existing privacy grants in place.

## Optional distribution build

The standard build never submits an app to Apple. To [notarize a public build](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution), use a clean checkout on Apple Silicon with a valid **Developer ID Application** certificate, Apple’s `notarytool` and `stapler`. A local self-signed certificate cannot be used. Create a [notarytool Keychain profile](https://developer.apple.com/documentation/technotes/tn3147-migrating-to-the-latest-notarization-tool) once, following the interactive credential prompts. Keep credentials out of shell history and logs.

```sh
xcrun notarytool store-credentials PWQ-Distribution
PWQ_DISTRIBUTE=1 PWQ_SIGN_IDENTITY=DEVELOPER_ID_APPLICATION_FINGERPRINT \
  PWQ_NOTARY_PROFILE=PWQ-Distribution ./scripts/build.sh macos-arm64
bash tests/build/check.sh dist/notarized macos-arm64
```

Replace the fingerprint placeholder with the 40-character fingerprint of your distribution identity. Use these variables for that invocation only. This command sends a freshly staged, signed app to Apple. The build applies the hardened runtime and secure timestamps to nested code and the host. Only the app and microphone helper receive the [audio input entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.device.audio-input). After acceptance, stapling, ticket validation and a Gatekeeper check, the build creates a new ZIP and SHA-256 under `dist/notarized`. A failure leaves any previous output in place. Check the command exit status before distributing. The ordinary local app remains untouched. GitHub releases require separate configuration.

### Upgrade check

Unpack the previous and candidate archives into separate temporary directories. Run the following before installing the candidate.

```sh
bash tests/build/mac-upgrade.sh "old/Power Word Quill.app" "new/Power Word Quill.app"
```

This checks both signatures, bundle ID, usage descriptions and continued satisfaction of the previous app and helper signing requirements. It cannot predict the OS privacy decision. In a disposable macOS test account, launch the old build, grant microphone access and confirm input with a short synthetic session. Quit it, install the new build at the same path, relaunch and verify that the previous campaign, playback and microphone still work without another consent prompt. Leave grants intact throughout.

## Troubleshooting

- **Certificate missing from the valid list?** Run `security find-identity -p codesigning` without `-v`. If your own certificate shows `CSSMERR_TP_NOT_TRUSTED` after a cancelled prompt, open that certificate in **Keychain Access → login → My Certificates**. Expand **Trust**, change only **Code Signing** to **Always Trust**, then close and authenticate. [Apple’s Keychain guide](https://support.apple.com/guide/keychain-access/change-the-trust-settings-of-a-certificate-kyca11871/mac) describes these settings. Check the valid list again.
- **Still seeing an ad hoc signature?** Check `printenv PWQ_SIGN_IDENTITY` in the shell running the build. A value of `-` explicitly requests ad hoc signing. Changing identities, including switching to a downloaded release, can cause another microphone prompt.
- **Want to stop using the local identity?** Remove the export from your profile and run `unset PWQ_SIGN_IDENTITY`. To deliberately replace a signed build with an ad hoc one, run `PWQ_SIGN_IDENTITY=- ./scripts/build.sh macos-arm64`. You can revert the certificate’s Code Signing trust in Keychain Access if you retire it.

For an isolated library, run `CALL_NOTES_PREVIEW_HOME="$PWD/.build/preview" "dist/macos-arm64/Power Word Quill.app/Contents/MacOS/PowerWordQuill"`. Preview launches check permission passively, so use a normal launch for the first approval. FFmpeg source and notices are under `Contents/Resources/FFmpeg`.

## Sign GitHub releases

The repository variable `PWQ_MACOS_DISTRIBUTE` controls public tag builds. Leave it unset for ad hoc builds until your distribution identity is ready. After enabling signing, keep it enabled across updates and renew the certificate under the same Apple team. Changing from an ad hoc build can prompt for permission once. Signing cannot unlock a locked login Keychain.

1. Enrol in the Apple Developer Program. Create a **Developer ID Application** certificate for distribution outside the App Store. Export that identity and its private key as a password-protected PKCS#12 file. Use a dedicated [App Store Connect team API key](https://developer.apple.com/documentation/appstoreconnectapi/creating-api-keys-for-app-store-connect-api) authorised for notarisation. Keep both originals backed up securely.
2. In GitHub **Settings → Environments**, create `macos-signing` before enabling the workflow. Restrict deployments to release tags (for example `*.*.*` as a **tag** rule), require independent approval and prevent self-review and administrator bypass. Protect release tag creation and updates and require review of changes to workflows and the Mac signing scripts. Review the tag, commit, signing policy and source of the build before releasing credentials. If the required environment protections are unavailable, keep hosted signing off and use the local distribution procedure.
3. Add the following values **only to that environment**. Use the 40-character fingerprint shown by `security find-identity -v -p codesigning`. For the encoded files, use `base64 -i path/to/file | pbcopy` on a trusted Mac, paste directly into the corresponding secret and clear the clipboard. Never paste these credentials into chat, logs, repository files or workflow inputs.

    | Environment setting | Kind | Value |
    | --- | --- | --- |
    | `PWQ_MACOS_SIGN_IDENTITY` | Variable | Developer ID Application certificate fingerprint |
    | `PWQ_MACOS_TEAM_ID` | Variable | Ten-character Apple Developer Team ID |
    | `PWQ_MACOS_P12_BASE64` | Secret | Base64 of the exported PKCS#12 file |
    | `PWQ_MACOS_P12_PASSWORD` | Secret | Export password |
    | `PWQ_NOTARY_KEY_BASE64` | Secret | Base64 of the team API key's `.p8` file |
    | `PWQ_NOTARY_KEY_ID` | Secret | App Store Connect key ID |
    | `PWQ_NOTARY_ISSUER_ID` | Secret | App Store Connect issuer UUID |

4. In **Settings → Secrets and variables → Actions → Variables**, set the **repository** variable `PWQ_MACOS_DISTRIBUTE=true`. The preflight job needs this policy before the environment is unlocked. A missing credential, unexpected identity, rejected submission or skipped signing job then blocks the desktop release. Never disable the policy to work around a signing failure.

Run `bash tests/build/distribution.sh` before tagging. It uses synthetic settings and signatures. It exercises missing inputs, mismatched certificates, missing runtime flags and timestamps, rejected notarisation and unsafe archives without contacting Apple. An actual release still needs valid credentials and Apple acceptance.

The protected job rechecks the tag, checks out only signing policy files from the verified commit, validates the tested archive and stages it in an empty directory. The isolated GitHub-hosted Mac never launches the app. It checks the signing settings, key ID and issuer UUID before creating a Keychain. It creates a temporary Keychain with a non-exportable signing key and a named notary profile. It signs nested code first, checks the fingerprint, Team ID, hardened runtime and secure timestamp on each executable and library, submits the fresh build to Apple, staples the ticket and destroys the signing material. The job unpacks the final archive and verifies its identity, ticket and Gatekeeper assessment before producing its checksum. The publisher can only select the final package.

See [GitHub’s certificate installation guide](https://docs.github.com/en/actions/how-tos/deploy/deploy-to-third-party-platforms/sign-xcode-applications) and [deployment protection rules](https://docs.github.com/en/actions/reference/workflows-and-actions/deployments-and-environments). For a real signed release, compare the app and helper designated requirements across two successive builds as above.
