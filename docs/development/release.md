# CI and releases

**Desktop checks** runs on every pull request and again on pushes to `main`, including merges. One Ubuntu job checks version metadata, shell scripts, host routing, release rules and Rust formatting. It runs locked `cargo check` with default features and Clippy with all features across the root workspace, including tests and examples. The host checks exercise the browser feed reader. Verify the [WebAssembly build](browser.md) separately. Correctness and suspicious-code lints fail the job. These checks can compile dependencies, build scripts and procedural macros. They skip application linking, packaging and release uploads.

**PWQ release** runs on creation of a numeric `X.Y.Z` tag. Configure [Android signing](#android-signing) and [registry access](#server-images) first. After merging, fetch the current branch and tag the commit to publish. For example, to release the latest `main` as `0.5.3` if that version is unused, run

```sh
git fetch origin main
git tag -a 0.5.3 origin/main -m "Power Word Quill 0.5.3"
git push origin refs/tags/0.5.3
```

Lightweight and annotated tags work. The tagged commit must be reachable from `origin/main`. CI uses the tag to set the workspace version, matching package entries in the root and Android lockfiles, Mac app version and Windows resources in each disposable build checkout. No extra PR or version commit is required. Local builds keep the checked-in version. Moving or deleting a tag starts no builds. To retry a failed release, rerun the original **PWQ release** workflow.

The release workflow builds the [WebAssembly editor](browser.md) once from the verified commit. In parallel, the five desktop jobs prepare their toolchains and compile or restore their native libraries. Each waits for the same run's successful `web-editor` upload before compiling the app, which embeds the editor. The artifact contains no session data. A failed editor job stops packaging. A retry of failed jobs can reuse the successful editor from the same run. If its three-day retention has expired, rerun all jobs.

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

After the server images publish and all six checksum checks pass, the publish job verifies that the tag is unchanged and the commit is still on `main` before creating a GitHub Release with five archives, one signed APK and six SHA-256 files. Existing releases are skipped. The Foundry connector and relay have separate workflows.

To sign public Mac releases with a stable identity, configure the [protected Mac signing environment](signing.md#sign-github-releases) and set the repository variable `PWQ_MACOS_DISTRIBUTE=true` before tagging. When enabled, verification and publication require the notarised archive. Otherwise the Mac archive uses ad hoc signing.

The macOS test job and archive builder run independently on the same verified commit. Both use the editor built in that release run. The test runner restores or builds the Whisper adapter and checks the model digest. It skips the FFmpeg build. Checksum verification requires this job, even if all six packages are ready earlier. This trades a second Mac runner and some duplicate setup for less elapsed time.

**Android companion checks** stamps a synthetic release version (`1.23.456`) in its disposable checkout. The unsigned build checks that Cargo accepts the stamped lockfile and that Android reports the expected version. Include new workspace-version dependencies of the mobile app in both `scripts/release-version.py` and `tests/build/ci.sh`.

## Compiler probes

Run **Actions → Compiler probes → Run workflow** to compare the pinned toolchain, nightly defaults and nightly with four frontend threads. By default six independent Linux AMD64 runners compile the server or desktop executable using the release profile. Use the scope selector to measure only one binary. They skip distribution packaging. Each job records its exact compiler revision, Cargo timings and elapsed time after dependency downloads. Compare matching nightly commits only and repeat runs to account for runner variation.

Select **profiles** to hold the compiler constant and compare ThinLTO with LTO off, each with one or 16 codegen units. The pinned control uses the release defaults of ThinLTO and one unit. Compare both elapsed time and output size in the artifacts. Check runtime performance before considering changes to production profiles.

The final link runs once with the toolchain defaults, then three more times with each linker in alternating order using identical objects. The summary subtracts the six replay durations. Compare the warm medians separately from the full build time. The workflow discards the binaries, has read-only access and cannot publish a release.

## Build caches and timing

[GitHub separates caches by tag](https://docs.github.com/en/actions/reference/workflows-and-actions/dependency-caching#restrictions-for-accessing-a-cache). Release jobs can reuse compatible caches from `main`. **Warm release caches** runs on `main` when the workspace manifests, root lockfile, toolchain or web cache setup change. It prepares the browser dependencies and the exact `wasm-bindgen` executable separately. The executable key includes the CLI version, OS, CPU and Rust toolchain. The release still stamps and builds its own editor.

For repeat releases, run **Actions → Warm release caches → Run workflow** on `main` with **native** selected. Wait for all five native jobs to finish before tagging. You can also use the GitHub CLI.

```sh
gh workflow run warm-caches.yml --ref main -f native=true
```

Only this manual run on `main` saves desktop model downloads, native libraries and Mac Cargo dependencies. Tags restore them read-only, so a cold tag build cannot warm the next tag. Rerun after compiler, SDK, native source or dependency changes, or if GitHub evicts caches. A cache miss safely rebuilds inputs and a damaged download fails checksum validation. The helper hashes shared and platform-specific sources separately. Unrelated profiling and documentation edits leave native keys unchanged.

The warmer prepares native libraries on all five desktop targets. On `macos-26` it also compiles a disposable example against the app's release dependencies with live Whisper and the macOS 15 deployment target. It skips the desktop executable, packaging and signing. The release restores dependencies before stamping the version into the lockfile, then compiles the application with that release's own browser editor. Compiled Cargo warming is limited to the Mac archive job to conserve repository cache space. Other native runners still reuse Whisper and platform downloads. This trades manual runner minutes and cache storage for faster subsequent releases.

The studio and standalone editor builds reuse the last verified JavaScript and WebAssembly pair per variant under `.build/wasm-products/`. Cargo still checks source changes. A different compiled module, tool binary, version, option or helper invalidates the pair. Both output hashes must match. Host files, CSS, notices, compression and packaging still run. The desktop editor ZIP keeps its timestamp when its bytes match to avoid a redundant Swift and Rust rebuild.

The server and portal parity jobs restore candidates from separate Actions caches. The editor uses local reuse only because its binding step is short. Set `PWQ_CLEAN_BUILD=true` to bypass the product cache locally. For a cold compiler measurement also choose a fresh Cargo target directory.

Each release target reports cache hits, native preparation and time spent waiting for the editor. The repository variable `PWQ_CLEAN_BUILD=true` bypasses cache reads and writes and disables warming. Remove it after a clean run. Release jobs keep incremental compilation disabled. Local cross-build commands remain available.

Set `PWQ_SCCACHE=true` to trial compiler caching on the desktop matrix. This wraps Rust on all five targets and CMake C/C++ compilations on macOS and Linux. Windows uses Visual Studio for Whisper. The job summary reports compiler cache statistics. Leave the variable unset for the default build. Compare both a first run and a repeat, since fetching and storing objects costs time.

To compare a completed release against [0.6.3](https://github.com/vechs/power-word-quill/actions/runs/52098185723), set `RUN_ID` to the new workflow run ID and run the following from the repository root. Use full attempts for wall-clock comparisons. Missing or failed jobs have no duration. Negative changes are faster.

```sh
mkdir -p .build
gh api 'repos/vechs/power-word-quill/actions/runs/52098185723/attempts/1/jobs?per_page=100' > .build/release-0.6.3.json
gh api "repos/vechs/power-word-quill/actions/runs/$RUN_ID/attempts/1/jobs?per_page=100" |
  python3 .github/scripts/release-times.py --baseline .build/release-0.6.3.json
```

Server checks run up to three independent Python suites concurrently after the binaries build. The job summary includes each suite's result and duration. For a serial comparison in the same prepared test environment, run `python3 tests/server/integration.py --jobs 1` with the test binaries, PostgreSQL and `promtool` on `PATH`. The browser tests and deployment checks retain their own steps.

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

## Client and server compatibility

The container workflow runs `bash scripts/image-compatibility.sh` on the checked-out commit. Each server and worker image contains `/usr/share/pwq/compatibility.json` with the revision and, for a tagged build, the release version. The image smoke test checks the file before publication. PWQ Server also embeds the public contract in its binary and serves it under the configured base path. Workers expose no public route.

GitHub Releases contain five desktop archives, the signed Android APK and their six checksums. A hidden release note records the desktop API major as `<!-- pwq-desktop-api=1 -->`. Preserve this marker when editing notes. Keep this contract aligned with the client API major. A newer app can use an older server while they share an API. Optional features still require support at both ends. Roll out server support before distributing clients that depend on a new API.

On **Download & Install**, compare the candidate’s required API major with each server’s [public manifest](../server/api.md). Query the active address and all local destinations with a `last_connected_ms` timestamp, once per distinct base URL. Append `/compatibility.json` after any subpath. Send no credentials, follow no redirects and check up to four servers concurrently with a three-second deadline per request.

Name every incompatible, unreachable or unverifiable server, including the current one. A missing manifest is unverifiable. All server warnings allow **Install anyway**. Repeat the checks on confirmation and ask again for any new or changed warning. Malformed or duplicate desktop API markers invalidate release metadata. Unmarked legacy releases use API 1. Ignore old GitHub manifest attachments. Verify archive size and SHA-256 on every download.

Android installation is independent. Both native clients check explicit API advertisements on server responses. A missing header preserves compatibility with older deployments.

## Server images

**Server checks** runs on changes to either service, the hybrid portal and its shared dependencies, tests, deployment configuration, server workflows or the Rust toolchain. Pull requests run integration tests and validate Compose. On `main`, **PWQ container images** builds in parallel with integration tests. A release tag invokes these same checks at the verified commit, even if that commit only changed the desktop.

Server checks build the hybrid browser assets once and test sign-in, Preferences, navigation and the classic fallback. Both server image builds download the same bundle and verify the packaged files against it before publication.

The build matrix uses `ubuntu-24.04` for AMD64 and `ubuntu-24.04-arm` for ARM64. Each native runner builds and smoke-tests one image with networking disabled during the test. BuildKit caches compiled dependencies and layers separately by component and architecture. After the integration tests and all four image jobs pass, a separate publisher uses the repository's `GITHUB_TOKEN` with `packages: write` to stage server and worker images concurrently, recheck the source revision and verify both Linux architectures in each manifest.

| Trigger | Tags on both `ghcr.io/vechs/pwq-server` and `ghcr.io/vechs/pwq-worker` |
| --- | --- |
| Relevant push to `main` | `main` for preview deployments |
| New validated `X.Y.Z` tag | The exact numeric version and `latest` |

Allow Actions to write packages. If a package already exists, grant this repository write access in its package settings. [GHCR packages initially default to private](https://docs.github.com/en/packages/working-with-a-github-packages-registry/working-with-the-container-registry). After the first push, check both packages and make them public before advertising anonymous pulls. Private deployments require an authenticated registry client. See [deployment](../server/deploy.md) for version pinning, local builds and the optional worker.
