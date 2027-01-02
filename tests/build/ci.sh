#!/bin/bash
# Exercise CI decisions without a runner, network, private data or real build output.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

# Exercise tag and ancestry checks in a disposable history, without a PR or network.
(
    mkdir "$scratch/release"
    cd "$scratch/release"
    export GIT_CONFIG_GLOBAL=/dev/null
    git init -q -b main
    git config user.email ci@example.invalid
    git config user.name CI
    git commit -qm initial --allow-empty
    git commit -qm release --allow-empty
    git update-ref refs/remotes/origin/main HEAD
    git tag 0.5.3
    export GITHUB_EVENT_NAME=push GITHUB_REF=refs/tags/0.5.3 GITHUB_REPOSITORY=fixture/repo
    export GITHUB_SHA
    GITHUB_SHA=$(git rev-parse HEAD)
    mkdir bin
    cat > bin/gh <<'STUB'
#!/bin/bash
set -eu
[[ $1 == api && $2 == --paginate && $3 == repos/fixture/repo/releases\?* ]]
echo "${PUBLISHED:-}"
STUB
    chmod +x bin/gh
    scope() {
        PATH="$PWD/bin:$PATH" bash "$root/.github/scripts/build-scope.sh"
    }
    expect_output() {
        local actual
        actual=$(scope)
        [[ "$actual" == "$1" ]] || { echo "Unexpected scope '$actual', expected '$1'" >&2; exit 1; }
    }
    eligible() {
        expect_output "$(printf 'version=0.5.3\ncommit=%s\ntag_object=%s' "$GITHUB_SHA" "$(git rev-parse "$GITHUB_REF")")"
    }
    eligible
    git tag -fa 0.5.3 -m release >/dev/null
    eligible
    PUBLISHED=0.5.3 expect_output ''
    GITHUB_EVENT_NAME=pull_request expect_output ''
    GITHUB_EVENT_NAME=workflow_dispatch expect_output ''
    GITHUB_REF=refs/heads/main expect_output ''
    GITHUB_REF=refs/tags/v0.5.3 expect_output ''
    GITHUB_REF=refs/tags/0.5.3-rc expect_output ''

    # main may advance while a tag waits for a runner.
    git commit -qm later --allow-empty
    git update-ref refs/remotes/origin/main HEAD
    git checkout -q --detach "$GITHUB_SHA"
    eligible
    git tag -f 0.5.3 HEAD~1 >/dev/null
    if scope >/dev/null 2>&1; then
        echo 'A moved tag must fail preflight' >&2
        exit 1
    fi
    git commit -qm unmerged --allow-empty
    GITHUB_SHA=$(git rev-parse HEAD)
    git tag -f 0.5.3 >/dev/null
    expect_output ''
)

# A new release needs no version-only commit. Keep the source checkout intact.
(
    mkdir -p "$scratch/version"/{crates/quill_mobile,platform/macos,platform/windows,scripts}
    for file in Cargo.toml Cargo.lock crates/quill_mobile/Cargo.lock platform/windows/windows.rc platform/macos/Info.plist scripts/release-version.py; do
        cp "$file" "$scratch/version/$file"
    done
    cd "$scratch/version"
    python3 scripts/release-version.py --stamp 1.23.456 >/dev/null
    [[ $(python3 scripts/release-version.py 1.23.456) == 1.23.456 ]]
    for bad in v1.2.3 01.2.3 1.2.65536 1.2.3-rc; do
        if python3 scripts/release-version.py --stamp "$bad" >/dev/null 2>&1; then exit 1; fi
    done
    echo 'FILEVERSION 1,2,3,0' >> platform/windows/windows.rc
    if python3 scripts/release-version.py --stamp 1.2.4 >/dev/null 2>&1; then exit 1; fi
    grep -Fxq 'version = "1.23.456"' Cargo.toml
    for name in quill_design quill_portal quill_sync quill_ui; do
        grep -Fx -A1 "name = \"$name\"" crates/quill_mobile/Cargo.lock | grep -Fxq 'version = "1.23.456"'
    done
    for name in power-word-quill quill_core quill_design quill_gallery quill_portal quill_studio quill_sync quill_ui quill_views quill_web; do
        grep -Fx -A1 "name = \"$name\"" Cargo.lock | grep -Fxq 'version = "1.23.456"'
    done
)

# Android versions sort in release order and fit the platform's versionCode.
[[ $(python3 scripts/android-version.py 0.6.1) == 6001 ]]
[[ $(python3 scripts/android-version.py 1.999.999) == 1999999 ]]
[[ $(python3 scripts/android-version.py 2.0.0) == 2000000 ]]
[[ $(python3 scripts/android-version.py 2100.0.0) == 2100000000 ]]
for bad in 0.0.2 0.06.1 v1.0.0 1.1000.0 1.0.1000 2100.0.1; do
    if python3 scripts/android-version.py "$bad" >/dev/null 2>&1; then exit 1; fi
done

# Exercise the actual bootstrap offline, including an x64 Git Bash on ARM
# Windows. No install, package manager, Xcode or Windows SDK is needed.
mkdir -p "$scratch/bin" "$scratch/tool/lib" "$scratch/tool/bin"
for command in brew sudo cmake pkg-config ffmpeg; do
    printf '#!/bin/bash\nexit 0\n' > "$scratch/bin/$command"
done
cat > "$scratch/bin/rustup" <<'STUB'
#!/bin/bash
case "$1" in
    toolchain) [[ $2 == install && $3 == *-"$TEST_HOST" ]] ;;
    which) echo "$TEST_ROOT/bin/rustc" ;;
    *) exit 1 ;;
esac
STUB
cat > "$scratch/bin/rustc" <<'STUB'
#!/bin/bash
case "$*" in
    -vV) echo "host: $TEST_HOST" ;;
    '--print target-libdir') echo "$TEST_ROOT/tool/lib" ;;
    '--print sysroot') echo "$TEST_ROOT/tool" ;;
    *) exit 1 ;;
esac
STUB
cat > "$scratch/bin/cygpath" <<'STUB'
#!/bin/bash
echo "$2"
STUB
cp "$scratch/bin/cmake" "$scratch/tool/bin/rust-objcopy"
chmod +x "$scratch"/bin/* "$scratch/tool/bin/rust-objcopy"
check_runner() {
    PATH="$scratch/bin:$PATH" TEST_ROOT="$scratch" TEST_HOST="$4" \
        GITHUB_ENV="$scratch/env" GITHUB_PATH="$scratch/path" \
        RUNNER_OS="$2" RUNNER_ARCH="$3" \
        bash .github/scripts/prepare-runner.sh "$1" >/dev/null
    grep -Fq -- "-$4" "$scratch/env"
}
check_runner macos-arm64 macOS ARM64 aarch64-apple-darwin
check_runner linux-amd64 Linux X64 x86_64-unknown-linux-gnu
check_runner linux-arm64 Linux ARM64 aarch64-unknown-linux-gnu
check_runner windows-amd64 Windows X64 x86_64-pc-windows-msvc
check_runner windows-arm64 Windows ARM64 aarch64-pc-windows-msvc
# Manual benchmarks should exercise the same targets without running a
# release or gaining repository write access.
python3 - <<'PY'
from pathlib import Path
import re

def workflow(name):
    return Path(".github/workflows", name + ".yml").read_text(encoding="utf-8")

def hosts(text):
    return sorted(re.findall(r"- target: ([\w-]+)\s+runner: ([\w-]+)", text))

# Audit before tagging, never in a release or its reusable server checks.
checks = workflow("desktop-checks")
events = checks.split("on:\n", 1)[1].split("\npermissions:", 1)[0]
assert re.findall(r"^  ([\w-]+):", events, re.M) == ["pull_request", "push"]
assert "branches: [main]" in events and "tags:" not in events
assert "cargo-audit" in checks and "audit --file" in checks
for release in ("desktop-release", "server-checks", "server-images"):
    assert "cargo-audit" not in workflow(release) and "audit --file" not in workflow(release)
portal, rest = workflow("server-checks").split("\n  server:\n")
integration, rest = rest.split("\n  images:\n")
images, publisher = rest.split("\n  publish:\n")
assert portal.count("build-studio.sh --hybrid") == 1
assert all("name: server-hybrid" in job for job in (portal, integration, workflow("server-images")))
assert all("needs: portal" in job for job in (integration, images))
assert "needs: [server, images]" in publisher and "packages: write" in publisher
assert "packages: write" not in portal + integration + images + workflow("server-images")
assert "github.event_name == 'push'" in images and "github.event_name == 'push'" in publisher
manual = workflow("archive-benchmarks")
assert hosts(manual) == hosts(workflow("desktop-release"))
assert len(hosts(manual)) == 5
assert re.findall(r"^  ([\w-]+):", manual.split("on:\n", 1)[1].split("\npermissions:", 1)[0], re.M) == ["workflow_dispatch"]
assert "contents: read" in manual and ": write" not in manual and "secrets." not in manual

warm = workflow("warm-caches")
release = workflow("desktop-release")
assert "--fast-dev" not in release + warm
assert "products: hybrid" in workflow("server-checks")
assert "products: parity" in workflow("portal-parity")
assert hosts(warm) == hosts(release)
assert warm.split("\nenv:\n")[1].split("\n\n")[0] == release.split("\nenv:\n")[1].split("\n\n")[0]
assert "branches: [main]" in warm and "pull_request" not in warm
assert warm.count("github.ref == 'refs/heads/main'") == 2
assert "inputs.native" in warm
for forbidden in (": write", "secrets.", "upload-artifact", "release-version.py", "dist/"):
    assert forbidden not in warm
for action in ("web-tools", "native-libraries"):
    for text in (warm, release):
        assert "uses: ./.github/actions/" + action in text
    steps = Path(".github/actions", action, "action.yml").read_text()
    for step in steps.split("\n    - "):
        if any(name in step for name in ("actions/cache@", "actions/cache/", "Swatinem/rust-cache@", "mozilla-actions/sccache-action@")):
            assert "inputs.clean != 'true'" in step
web = release.split("\n  web:\n")[1].split("\n  build:\n")[0]
assert web.index("actions/web-tools") < web.index("--stamp") < web.index("build.sh web")
build = release.split("\n  build:\n")[1].split("\n  verify:\n")[0]
assert "needs: preflight" in build and "actions: read" in build
assert build.index("actions/native-libraries") < build.index("wait-web.sh") < build.index("name: web-editor")
build, tests = build.split("\n  mac-tests:\n")
assert "cargo test" not in build and "needs: [preflight, web]" in tests
assert build.index("name: web-editor") < build.index("Build the Unix release archive")
assert "ref: ${{ needs.preflight.outputs.commit }}" in tests
assert tests.index("--stamp") < tests.index("actions/native-libraries") < tests.index("name: web-editor")
assert "microphone-only: 'true'" in tests and "TARGET: macos-arm64" in tests
assert build.index("actions/native-libraries") < build.index("--stamp")
native = Path(".github/actions/native-libraries/action.yml").read_text()
assert "hashFiles('scripts/**')" not in native
assert "actions/cache@" not in native and "restore-keys:" not in native
assert native.count("uses: actions/cache/restore@") == native.count("uses: actions/cache/save@") == 2
assert native.count("uses: Swatinem/rust-cache@") == 1
for step in native.split("\n    - "):
    if "uses: actions/cache/save@" in step or "uses: Swatinem/rust-cache@" in step:
        assert "github.ref == 'refs/heads/main'" in step and "github.event_name == 'workflow_dispatch'" in step
        assert "inputs.microphone-only != 'true'" in step
    if "uses: actions/cache/save@" in step:
        assert "cache-primary-key" in step and "cache-hit != 'true'" in step
    if "uses: Swatinem/rust-cache@" in step:
        assert "save-if:" in step and "cache-bin: false" in step
assert "if [[ $MICROPHONE_ONLY != true ]]" in native
assert "matrix.target == 'macos-arm64' && steps.plan.outputs.dependencies-hit != 'true'" in warm
assert "--example pwq_cache_warm" in warm and "MACOSX_DEPLOYMENT_TARGET=15.0" in warm
# The generated crate inherits the desktop workspace's deny(missing_docs).
assert re.search(r"printf .*'//! [^']+' 'fn main\(\) \{\}' > \"\$example\"", warm)
assert tests.index("name: web-editor") < tests.index("microphone/check.sh") < tests.index("cargo test")
assert "streamable_http_auth_scope_and_lifecycle -- --ignored" in tests
signer = release.split("\n  sign-macos:\n")[1].split("\n  verify:\n")[0]
assert "needs: [preflight, build, mac-tests, sign-android, web, sign-macos]" in release
assert "needs.preflight.outputs.mac_sign == 'true' && needs.sign-macos.result == 'success'" in release
assert "needs.preflight.outputs.mac_sign == 'false' && needs.sign-macos.result == 'skipped'" in release
assert "&& 'macos-staging' || format('pwq-{0}'" in build
assert "name: macos-staging" in signer and "name: pwq-macos-arm64" in signer
assert "needs.verify.result == 'success'" in release and "needs.server.result == 'success'" in release
assert "environment: macos-signing" in signer and "runs-on: macos-26" in signer
assert "sparse-checkout-cone-mode: false" in signer and "persist-credentials: false" in signer
assert "ref: ${{ needs.preflight.outputs.commit }}" in signer and "if: always()" in signer
assert "secrets.PWQ_MACOS" not in release.replace(signer, "") and "secrets.PWQ_NOTARY" not in release.replace(signer, "")
assert signer.index("stage-release.py incoming") < signer.index("secrets.PWQ_MACOS") < signer.index("actions/upload-artifact")
for forbidden in ("cargo ", "actions/cache", "rust-cache", ": write", "build.sh", "check.sh"):
    assert forbidden not in signer
PY

# Exercise a cold install, exact hit, version change and bad install without
# relying on a global wasm-bindgen or downloading anything.
(
    export GITHUB_WORKSPACE="$scratch/web" GITHUB_PATH="$scratch/web-path"
    mkdir -p "$scratch/cli"
    export PATH="$scratch/cli:$PATH"
    cat > "$scratch/cli/cargo" <<'STUB'
#!/bin/bash
set -eu
[[ $1 == install && $2 == --locked && $3 == --root && $5 == --bin && $6 == wasm-bindgen ]]
[[ $7 == --force && $8 == wasm-bindgen-cli && $9 == --version && ${10} == =* ]]
mkdir -p "$4/bin"
echo "${10}" >> "$4/installs"
printf '#!/bin/bash\necho wasm-bindgen %s\n' "${WRONG_VERSION:-${10#=}}" > "$4/bin/wasm-bindgen"
chmod +x "$4/bin/wasm-bindgen"
STUB
    chmod +x "$scratch/cli/cargo"
    for version in 0.2.1 0.2.1 0.2.2; do bash .github/scripts/wasm-cli.sh "$version"; done
    cli="$GITHUB_WORKSPACE/.build/wasm-cli"
    [[ $(cat "$cli/installs") == $'=0.2.1\n=0.2.2' ]]
    [[ $(tail -1 "$GITHUB_PATH") == "$cli/bin" ]]
    if WRONG_VERSION=0.2.0 bash .github/scripts/wasm-cli.sh 0.2.3; then exit 1; fi
)
if RUNNER_OS=macOS RUNNER_ARCH=ARM64 bash .github/scripts/prepare-runner.sh windows-arm64 2>/dev/null; then exit 1; fi
if RUNNER_OS=Windows RUNNER_ARCH=X64 bash .github/scripts/prepare-runner.sh windows-arm64 2>/dev/null; then exit 1; fi

for target in macos-arm64 linux-{amd64,arm64} windows-{amd64,arm64}; do
    plan=$(bash .github/scripts/cache-plan.sh "$target")
    case "$target" in
        macos-*) cargo=$(bash scripts/desktop-target.sh); cargo=${cargo#.build/}; library=whisper-adapter/libCallWhisper.dylib
                 grep -Fxq '.build/ffmpeg/*/ffmpeg-*/ffprobe' <<< "$plan" ;;
        linux-*) cargo="$target/desktop-target"; library="$target/whisper-adapter/libCallWhisper.so" ;;
        windows-*) cargo="$target/rust"; library="$target/whisper-adapter/Release/CallWhisper.dll"
                   grep -Fxq ".build/$target/whisper-adapter/Release/CallWhisper.lib" <<< "$plan"
                   grep -Fxq ".build/$target/whisper.tar.gz" <<< "$plan"
                   grep -Fxq ".build/$target/ggml-small.en-q5_1.bin" <<< "$plan" ;;
    esac
    grep -Eq '^sources=[0-9a-f]{64}$' <<< "$plan"
    grep -Fxq "workspaces=. -> .build/$cargo" <<< "$plan"
    grep -Fxq ".build/$library" <<< "$plan"
done
if bash .github/scripts/cache-plan.sh all >/dev/null 2>&1; then exit 1; fi

# Rehearse changing platform-specific and shared cache inputs in isolation.
(
    mkdir -p "$scratch/inputs/.github/actions" "$scratch/inputs/adapters"
    cp -R .github/actions/native-libraries "$scratch/inputs/.github/actions/"
    cp -R scripts "$scratch/inputs/"
    cp -R .github/scripts "$scratch/inputs/.github/"
    cp -R adapters/whisper "$scratch/inputs/adapters/"
    cd "$scratch/inputs"
    target=$(bash scripts/desktop-target.sh)
    [[ "$target" == .build/gpui-desktop/* ]]
    [[ "$target" != "$(cd "$root" && bash scripts/desktop-target.sh)" ]]
    mac=$(bash .github/scripts/cache-plan.sh macos-arm64)
    grep -Fxq "workspaces=. -> $target" <<< "$mac"
    linux=$(bash .github/scripts/cache-plan.sh linux-arm64)
    win=$(bash .github/scripts/cache-plan.sh windows-arm64)
    echo test >> scripts/profile-compiler.py
    [[ "$mac" == "$(bash .github/scripts/cache-plan.sh macos-arm64)" ]]
    echo test >> scripts/build-ffmpeg.sh
    [[ "$mac" != "$(bash .github/scripts/cache-plan.sh macos-arm64)" ]]
    [[ "$linux" == "$(bash .github/scripts/cache-plan.sh linux-arm64)" ]]
    [[ "$win" == "$(bash .github/scripts/cache-plan.sh windows-arm64)" ]]
    echo test >> adapters/whisper/CallWhisper.cpp
    [[ "$linux" != "$(bash .github/scripts/cache-plan.sh linux-arm64)" ]]
    [[ "$win" != "$(bash .github/scripts/cache-plan.sh windows-arm64)" ]]
)

# Only an exact cache hit with the expected library may bypass compilation.
mkdir -p "$scratch/scripts" "$scratch/.build/whisper-adapter"
cp scripts/build-mac-whisper.sh "$scratch/scripts/"
export WHISPER_SOURCE="$scratch/fixture" CMAKE=false PWQ_NATIVE_CACHE_HIT=true
if bash "$scratch/scripts/build-mac-whisper.sh"; then exit 1; fi
echo fixture > "$scratch/.build/whisper-adapter/libCallWhisper.dylib"
bash "$scratch/scripts/build-mac-whisper.sh"
if PWQ_NATIVE_CACHE_HIT=false bash "$scratch/scripts/build-mac-whisper.sh"; then exit 1; fi
echo 'CI build scope, native host routing, cache paths and fallback passed.'
