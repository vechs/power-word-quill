# CI and releases

**Desktop checks** runs on every pull request and again on pushes to `main`, including merges. One Ubuntu job checks version metadata, shell scripts, host routing, release rules and Rust formatting. It runs locked `cargo check` with default features and Clippy with all features across the root workspace, including tests and examples. The host checks exercise the browser feed reader. Verify the [WebAssembly build](browser.md) separately. Correctness and suspicious-code lints fail the job. These checks can compile dependencies, build scripts and procedural macros. They skip application linking, packaging and release uploads.

**PWQ release** runs on creation of a numeric `X.Y.Z` tag. Configure [Android signing](#android-signing) and [registry access](#server-images) first. After merging, fetch the current branch and tag the commit to publish. For example, to release the latest `main` as `0.5.3` if that version is unused, run

```sh
git fetch origin main
git tag -a 0.5.3 origin/main -m "Power Word Quill 0.5.3"
git push origin refs/tags/0.5.3
```

Lightweight and annotated tags work. The tagged commit must be reachable from `origin/main`. CI uses the tag to set the shared app and core version, root lockfile, Mac app version and Windows resources in each disposable build checkout. No extra PR or version commit is required. Local builds keep the checked-in version. Moving or deleting a tag starts no builds. To retry a failed release, rerun the original **PWQ release** workflow.

The release workflow builds the [WebAssembly editor](browser.md) once from the verified commit. All five native jobs download the same internal `web-editor` artifact and require it when compiling the desktop app. It contains no session data.

Each desktop build runs on a [GitHub-hosted runner](https://docs.github.com/en/actions/reference/runners/github-hosted-runners) matching the target OS and CPU.

| Target | Runner | Native checks |
| --- | --- | --- |
| macOS ARM64 | `macos-26` | Rust suites, recorded microphone, code signatures, FFmpeg playback |
| Linux AMD64 | `ubuntu-24.04` | PipeWire frame reader, ELF architecture and dependencies |
| Linux ARM64 | `ubuntu-24.04-arm` | PipeWire frame reader, ELF architecture and dependencies |
| Windows AMD64 | `windows-2025` | MSVC executable, version resources and Whisper DLL interface |
| Windows ARM64 | `windows-11-arm` | MSVC executable, version resources and Whisper DLL interface |

Each desktop runner verifies its archive and starts the unpacked app with `--version` before uploading the archive and its `.sha256` file. This checks the native loader without opening a window or requesting capture permissions. A separate Ubuntu job downloads the five desktop archives and signed Android APK and verifies all six checksums together.

The desktop job summary separates estimated scheduling time, runner startup, native tests and build/packaging using [GitHub’s job timestamps](https://docs.github.com/en/rest/actions/workflow-jobs). “Ready to start” begins at the later of job creation and the last recorded prerequisite finishing. “Start to first step” captures additional delay before the first step starts. Neither identifies why a runner was unavailable. A dash means missing timing data. A job that never starts cannot report its own summary. To inspect an attempt independently with GitHub CLI, substitute its run ID and attempt number.

```sh
gh api 'repos/vechs/power-word-quill/actions/runs/RUN_ID/attempts/ATTEMPT/jobs?per_page=100' | python3 .github/scripts/release-times.py
```

CI caches verified Whisper downloads, native libraries, Linux SDK downloads and compiled Cargo dependencies. Each target reports cache hits. To bypass cache reads and writes, set the Actions repository variable `PWQ_CLEAN_BUILD` to `true` before rerunning the workflow and remove it afterwards. Incremental compilation is enabled only for tests. Local cross-build commands remain available.

After the server images publish and all six checksum checks pass, the publish job verifies that the tag is unchanged and the commit is still on `main` before creating a GitHub Release with five archives, one signed APK and six SHA-256 files. Existing releases are skipped. The Foundry connector and relay have separate workflows.

The [documentation workflow](docs.md) publishes the manual independently of application releases.

## Android signing

The [Android reader](android.md) is cross-compiled for ARM64 on an AMD64 `ubuntu-24.04` runner with Android SDK 35, build tools 35.0.0 and NDK r28c. It runs alongside the browser build. The APK uses the release tag as its version name. The version code is `major × 1,000,000 + minor × 1,000 + patch`. Minor and patch must each be below 1,000. Codes 1 and 2 belong to the prototype.

Before the first release, create a dedicated PKCS12 signing key outside the checkout. Keep an encrypted backup of the key and password. [Android updates](https://developer.android.com/studio/publish/app-signing) require a consistent signing identity. Preserve the alias `pwq` and use the same strong password for the key and keystore. Run the following in a private directory with a JDK and GitHub CLI authenticated to the release repository.

```sh
umask 077
keytool -genkeypair -storetype PKCS12 -keystore pwq-release.p12 -alias pwq \
  -keyalg RSA -keysize 4096 -validity 10000 -dname 'CN=Power Word Quill'
base64 < pwq-release.p12 | tr -d '\n' | gh secret set PWQ_ANDROID_KEYSTORE_BASE64 --repo vechs/power-word-quill
gh secret set PWQ_ANDROID_KEYSTORE_PASSWORD --repo vechs/power-word-quill
```

Enter the password at the prompt. Never commit the keystore or put it in an Actions cache. Restrict who can change workflows and create release tags. Preflight stops before compilation if either repository secret is missing. The Android build checks the ABI and version before transferring the unsigned APK to a separate signing job. Only the signing step receives the key. It runs [apksigner](https://developer.android.com/tools/apksigner), checks ZIP alignment and generates the checksum for the signed APK. Only the signed APK and its digest enter the release.

## Server images

**Server checks** runs on changes to either service, server tests, Compose configuration, server workflows or the Rust toolchain. Pull requests run integration tests and validate Compose. On `main`, successful checks also invoke **PWQ container images**. A release tag invokes these same checks at the verified commit, even if that commit only changed the desktop.

The build matrix uses `ubuntu-24.04` for AMD64 and `ubuntu-24.04-arm` for ARM64. Each native runner builds and smoke-tests one image with networking disabled during the test. BuildKit caches compiled dependencies and layers separately by component and architecture. After all four pass, a separate publisher uses the repository's `GITHUB_TOKEN` with `packages: write` to upload the tested images and verify both Linux architectures in each manifest.

| Trigger | Tags on both `ghcr.io/vechs/pwq-server` and `ghcr.io/vechs/pwq-worker` |
| --- | --- |
| Relevant push to `main` | `main` for preview deployments |
| New validated `X.Y.Z` tag | The exact numeric version and `latest` |

Allow Actions to write packages. If a package already exists, grant this repository write access in its package settings. [GHCR packages initially default to private](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry). After the first push, check both packages and make them public before advertising anonymous pulls. Private deployments require an authenticated registry client. See [deployment](../server/deploy.md) for version pinning, local builds and the optional worker.
