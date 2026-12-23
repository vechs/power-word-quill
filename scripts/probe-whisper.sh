#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

cmake=${CMAKE:-cmake}
cargo=${CARGO:-cargo}
version=1.9.6
source_dir="$PWD/.build/whisper-$version"
archive="$PWD/.build/whisper-$version.tar.gz"
mkdir -p "$source_dir"
if [[ ! -f "$archive" ]]; then
    curl -fL --retry 2 -o "$archive.partial" "https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v$version"
    mv "$archive.partial" "$archive"
fi
if command -v sha256sum >/dev/null; then
    sum=(sha256sum -c -)
else
    sum=(shasum -a 256 -c -)
fi
printf '%s  %s\n' 7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445 "$archive" | "${sum[@]}"
tar -xzf "$archive" --strip-components=1 -C "$source_dir"

case "$(uname -s)" in
    Darwin) profile=metal ;;
    Linux) profile=${CALL_NOTES_WHISPER_BUILD:-vulkan} ;;
    *) echo "The Whisper probe runs on Linux or macOS." >&2; exit 2 ;;
esac

case "$profile" in
    cpu|metal) gpu_flags=() ;;
    vulkan) gpu_flags=(-DGGML_VULKAN=ON) ;;
    cuda) gpu_flags=(-DGGML_CUDA=ON "-DCMAKE_CUDA_ARCHITECTURES=${CUDAARCHS:-native}") ;;
    rocm) gpu_flags=(-DGGML_HIP=ON "-DAMDGPU_TARGETS=${AMDGPU_TARGETS:-gfx1201}") ;;
    *) echo "Set CALL_NOTES_WHISPER_BUILD to cpu, vulkan, cuda or rocm." >&2; exit 2 ;;
esac

native="$PWD/.build/whisper-probe-$profile/adapter"
"$cmake" -S adapters/whisper -B "$native" -DWHISPER_SOURCE="$source_dir" -DCMAKE_BUILD_TYPE=Release "${gpu_flags[@]}"
"$cmake" --build "$native" --parallel "${BUILD_JOBS:-8}"

sep=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="-L${sep}native=$native${sep}-l${sep}dylib=CallWhisper${sep}-C${sep}link-arg=-Wl,-rpath,$native"
"$cargo" run --release --locked --manifest-path crates/quill_core/Cargo.toml --features whisper \
    --example whisper-probe --target-dir "$native/rust" -- "$@"
