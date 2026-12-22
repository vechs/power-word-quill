#!/bin/bash
# Exercise CI decisions without a runner, network, private data or real build output.
set -euo pipefail
cd "$(dirname "$0")/../.."
root=$PWD
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT

# Use the real script with a synthetic multi-commit push. A docs-only tip
# must not obscure a lockfile change earlier in the push.
(
    cd "$scratch"
    export GIT_CONFIG_GLOBAL=/dev/null
    git init -q
    git config user.email ci@example.invalid
    git config user.name CI
    mkdir -p Desktop
    echo old > Desktop/Cargo.lock
    git add Desktop/Cargo.lock
    git commit -qm initial
    base=$(git rev-parse HEAD)
    echo new > Desktop/Cargo.lock
    git commit -qam lockfile
    changed=$(git rev-parse HEAD)
    touch README.md
    git add README.md
    git commit -qm docs
    export GITHUB_SHA
    GITHUB_SHA=$(git rev-parse HEAD)
    check_scope() {
        local actual
        actual=$(GITHUB_EVENT_NAME="$1" GITHUB_REF="$2" BEFORE="$3" bash "$root/.github/scripts/build-scope.sh")
        [[ "$actual" == "build=$4" ]] || { echo "Unexpected scope for $*: $actual" >&2; exit 1; }
    }
    check_scope push refs/heads/main "$base" true
    check_scope push refs/heads/main "$changed" false
    check_scope push refs/heads/main 0000000000000000000000000000000000000000 true
    check_scope workflow_dispatch refs/heads/main '' true
    check_scope pull_request refs/pull/1/merge '' true
    check_scope push refs/tags/0.5.0 "$changed" true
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
