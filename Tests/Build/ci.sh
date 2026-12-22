#!/bin/bash
# Exercise CI decisions without a runner, network, private data or real build output.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

# Test real lightweight and annotated tags with offline GitHub responses.
(
    mkdir "$scratch/release"
    cd "$scratch/release"
    export GIT_CONFIG_GLOBAL=/dev/null
    git init -q
    git config user.email ci@example.invalid
    git config user.name CI
    mkdir scripts bin
    echo 'print("0.5.1")' > scripts/release-version.py
    git add scripts
    git commit -qm initial
    git tag 0.5.1
    git commit -q --allow-empty -m release
    export GITHUB_EVENT_NAME=pull_request GITHUB_BASE_REF=main
    export GITHUB_REPOSITORY=fixture/repo PR_NUMBER=2 GITHUB_REF_NAME=0.5.1
    export PR_HEAD GITHUB_SHA
    PR_HEAD=$(git rev-parse HEAD)
    GITHUB_SHA=$(git rev-parse HEAD~1)
    cat > bin/gh <<'STUB'
#!/bin/bash
set -eu
[[ $1 == api ]]
case "$2" in
    */pulls/2) echo "${CURRENT:-open main $GITHUB_REPOSITORY $PR_HEAD}" ;;
    --paginate) [[ $3 == */releases\?* ]]; echo "${PUBLISHED:-}" ;;
    */workflows/desktop-release.yml/runs\?event=pull_request\&head_sha="$PR_HEAD") echo "$RUNS" ;;
    */runs/43/jobs\?filter=latest)
        printf '{"jobs":[{"steps":[{"name":"Waiting for release tag","conclusion":"%s"}]}]}\n' "$MARKER" ;;
    */runs/43) echo "$STATUS" ;;
    --method) [[ $3 == POST && $4 == repos/fixture/repo/actions/runs/43/rerun ]]; echo rerun ;;
    *) exit 1 ;;
esac
STUB
    chmod +x bin/gh
    expect_output() {
        local actual
        actual=$(PATH="$PWD/bin:$PATH" bash "$root/.github/scripts/$1.sh")
        [[ "$actual" == "$2" ]] || { echo "Unexpected $1 output '$actual', expected '$2'" >&2; exit 1; }
    }
    # A tag on another commit or a different version on this commit cannot qualify.
    git tag 0.5.0
    expect_output build-scope waiting=true
    git tag -d 0.5.1 >/dev/null
    expect_output build-scope waiting=true
    git tag 0.5.1
    expect_output build-scope "$(printf 'version=0.5.1\ntag_object=%s' "$PR_HEAD")"
    git tag -fa 0.5.1 -m release >/dev/null
    expect_output build-scope "$(printf 'version=0.5.1\ntag_object=%s' "$(git rev-parse refs/tags/0.5.1)")"
    GITHUB_EVENT_NAME=push expect_output build-scope ''
    GITHUB_EVENT_NAME=workflow_dispatch expect_output build-scope ''
    GITHUB_BASE_REF=develop expect_output build-scope ''
    CURRENT="closed main fixture/repo $PR_HEAD" expect_output build-scope ''
    CURRENT="open main fixture/fork $PR_HEAD" expect_output build-scope ''
    CURRENT="open main fixture/repo $GITHUB_SHA" expect_output build-scope ''
    PUBLISHED=0.5.1 expect_output build-scope ''

    # A late tag wakes exactly the latest PR run that explicitly waited for it.
    export STATUS=success MARKER=success RUNS
    RUNS=$(cat <<JSON
{"workflow_runs":[
  {"id":44,"head_sha":"$GITHUB_SHA","pull_requests":[{"number":2,"base":{"ref":"main"},"head":{"sha":"$PR_HEAD"}}]},
  {"id":43,"head_sha":"$PR_HEAD","pull_requests":[{"number":2,"base":{"ref":"main"},"head":{"sha":"$PR_HEAD"}}]},
  {"id":42,"head_sha":"$PR_HEAD","pull_requests":[{"number":2,"base":{"ref":"main"},"head":{"sha":"$PR_HEAD"}}]}
]}
JSON
)
    expect_output recheck-release-pr rerun
    GITHUB_REF_NAME=0.5.0 expect_output recheck-release-pr ''
    CURRENT="open develop fixture/repo $PR_HEAD" expect_output recheck-release-pr ''
    CURRENT="open main fixture/repo $GITHUB_SHA" expect_output recheck-release-pr ''
    CURRENT="closed main fixture/repo $PR_HEAD" expect_output recheck-release-pr ''
    RUNS='{"workflow_runs":[]}' expect_output recheck-release-pr ''
    MARKER=skipped expect_output recheck-release-pr ''
    STATUS=in_progress MARKER=skipped expect_output recheck-release-pr ''
    STATUS=queued expect_output recheck-release-pr ''
    STATUS=cancelled expect_output recheck-release-pr ''
    STATUS=failure expect_output recheck-release-pr ''
)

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
check_runner() (
    export PATH="$scratch/bin:$PATH" TEST_ROOT="$scratch" TEST_HOST="$4"
    export GITHUB_ENV="$scratch/env" GITHUB_PATH="$scratch/path"
    export RUNNER_OS="$2" RUNNER_ARCH="$3"
    bash .github/scripts/prepare-runner.sh "$1" >/dev/null
    grep -Fq -- "-$4" "$GITHUB_ENV"
)
check_runner macos-arm64 macOS ARM64 aarch64-apple-darwin
check_runner linux-amd64 Linux X64 x86_64-unknown-linux-gnu
check_runner linux-arm64 Linux ARM64 aarch64-unknown-linux-gnu
check_runner windows-amd64 Windows X64 x86_64-pc-windows-msvc
check_runner windows-arm64 Windows ARM64 aarch64-pc-windows-msvc
if RUNNER_OS=macOS RUNNER_ARCH=ARM64 bash .github/scripts/prepare-runner.sh windows-arm64 2>/dev/null; then exit 1; fi
if RUNNER_OS=Windows RUNNER_ARCH=X64 bash .github/scripts/prepare-runner.sh windows-arm64 2>/dev/null; then exit 1; fi

for target in macos-arm64 linux-{amd64,arm64} windows-{amd64,arm64}; do
    plan=$(bash .github/scripts/cache-plan.sh "$target")
    case "$target" in
        macos-*) cargo=gpui-mac; library=native/libCallWhisper.dylib
                 grep -Fxq 'Backend -> ../.build/rust' <<< "$plan"
                 grep -Fxq 'Desktop -> ../.build/gpui-desktop' <<< "$plan" ;;
        linux-*) cargo="$target/desktop-target"; library="$target/whisper/libCallWhisper.so" ;;
        windows-*) cargo="$target/rust"; library="$target/native/Release/CallWhisper.dll"
                   grep -Fxq ".build/$target/native/Release/CallWhisper.lib" <<< "$plan"
                   grep -Fxq ".build/$target/whisper.tar.gz" <<< "$plan"
                   grep -Fxq ".build/$target/ggml-small.en-q5_1.bin" <<< "$plan" ;;
    esac
    grep -Fq "Desktop -> ../.build/$cargo" <<< "$plan"
    grep -Fxq ".build/$library" <<< "$plan"
done
if bash .github/scripts/cache-plan.sh all >/dev/null 2>&1; then exit 1; fi

# Only an exact cache hit with the expected library may bypass compilation.
mkdir -p "$scratch/scripts" "$scratch/.build/native"
cp scripts/build-mac-whisper.sh "$scratch/scripts/"
export WHISPER_SOURCE="$scratch/fixture" CMAKE=false PWQ_NATIVE_CACHE_HIT=true
if bash "$scratch/scripts/build-mac-whisper.sh"; then exit 1; fi
echo fixture > "$scratch/.build/native/libCallWhisper.dylib"
bash "$scratch/scripts/build-mac-whisper.sh"
if PWQ_NATIVE_CACHE_HIT=false bash "$scratch/scripts/build-mac-whisper.sh"; then exit 1; fi
echo 'CI build scope, native host routing, cache paths and fallback passed.'
