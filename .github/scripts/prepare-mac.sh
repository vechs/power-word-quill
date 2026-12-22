#!/bin/bash
# Use the same Rust version as the vendored renderer, including for host tools.
set -euo pipefail
test "$(uname -m)" = arm64
version=$(awk -F '"' '/^channel =/ {print $2}' vendor/gpui/rust-toolchain.toml)
if ! command -v rustup >/dev/null; then
    brew install rustup
    prefix=$(brew --prefix rustup)
    export PATH="$prefix/bin:$PATH"
fi
rustup toolchain install "$version" --profile minimal --no-self-update
rustc_path=$(rustup which --toolchain "$version" rustc)
dirname "$rustc_path" >> "$GITHUB_PATH"
# Rust 1.100's Darwin rust-objcopy looks in its sibling lib directory,
# while rustup installs libLLVM in the toolchain's top-level lib directory.
if [[ ${GITHUB_ACTIONS:-} == true ]]; then
    host_lib=$("$rustc_path" --print target-libdir)
    llvm=$("$rustc_path" --print sysroot)/lib/libLLVM.dylib
    if [[ -f "$llvm" && ! -e "$host_lib/libLLVM.dylib" ]]; then
        ln -s "$llvm" "$host_lib/libLLVM.dylib"
    fi
    "$host_lib/../bin/rust-objcopy" --version
fi
command -v cmake || brew install cmake
command -v pkg-config || brew install pkgconf
case "$1" in
    macos-arm64) command -v ffmpeg || brew install ffmpeg ;;
    linux-*) command -v ninja || brew install ninja
             command -v glslc || brew install shaderc ;;
    windows-*) command -v ninja || brew install ninja ;;
esac
