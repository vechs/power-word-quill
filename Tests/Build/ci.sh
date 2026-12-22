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

for target in macos-arm64 linux-{amd64,arm64} windows-{amd64,arm64}; do
    plan=$(bash .github/scripts/cache-plan.sh "$target")
    case "$target" in
        macos-*) cargo=gpui-mac; library=native/libCallWhisper.dylib
                 grep -Fxq 'Backend -> ../.build/rust' <<< "$plan"
                 grep -Fxq 'Desktop -> ../.build/gpui-desktop' <<< "$plan" ;;
        linux-*) cargo="$target/desktop-target"; library="$target/whisper/libCallWhisper.so" ;;
        windows-*) base="windows-cross/${target#windows-}"
                   cargo="$base/rust"; library="$base/native/libCallWhisper.dll"
                   grep -Fxq ".build/$library.a" <<< "$plan" ;;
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
echo 'CI build scope, cache paths and native fallback passed.'
