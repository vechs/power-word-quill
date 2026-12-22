#!/bin/bash
# Use the renderer's pinned compiler on the actual target CPU, including on
# Windows ARM where Git Bash or the preinstalled rustup may be x64 processes.
set -euo pipefail
case "$1:$RUNNER_OS:$RUNNER_ARCH" in
    macos-arm64:macOS:ARM64)   host=aarch64-apple-darwin ;;
    linux-amd64:Linux:X64)     host=x86_64-unknown-linux-gnu ;;
    linux-arm64:Linux:ARM64)   host=aarch64-unknown-linux-gnu ;;
    windows-amd64:Windows:X64) host=x86_64-pc-windows-msvc ;;
    windows-arm64:Windows:ARM64) host=aarch64-pc-windows-msvc ;;
    *) echo "Cannot build $1 natively on $RUNNER_OS/$RUNNER_ARCH" >&2; exit 2 ;;
esac

case "$RUNNER_OS" in
    macOS)
        if ! command -v rustup >/dev/null; then
            brew install rustup
            prefix=$(brew --prefix rustup)
            export PATH="$prefix/bin:$PATH"
        fi
        command -v cmake || brew install cmake
        command -v pkg-config || brew install pkgconf
        command -v ffmpeg || brew install ffmpeg
        ;;
    Linux)
        sudo apt-get -o Acquire::Retries=3 update
        sudo apt-get -o Acquire::Retries=3 install -y --no-install-recommends \
            build-essential binutils pkg-config cmake ninja-build glslc curl ca-certificates \
            python3 xz-utils perl libfontconfig1 libfreetype6 libxkbcommon0 libwayland-client0 \
            libvulkan1 libpipewire-0.3-0t64
        ;;
esac
version=$(awk -F '"' '/^channel =/ {print $2}' vendor/gpui/rust-toolchain.toml)
toolchain="$version-$host"
rustup toolchain install "$toolchain" --profile minimal --no-self-update --force-non-host
rustc_path=$(rustup which --toolchain "$toolchain" rustc | tr -d '\r')
if [[ $RUNNER_OS == Windows ]]; then rustc_path=$(cygpath -u "$rustc_path"); fi
bin=$(dirname "$rustc_path")
export PATH="$bin:$PATH"
rustc -vV | tr -d '\r' | grep -Fx "host: $host"
if [[ $RUNNER_OS == Windows ]]; then
    cygpath -w "$bin" >> "$GITHUB_PATH"
else
    echo "$bin" >> "$GITHUB_PATH"
fi
echo "RUSTUP_TOOLCHAIN=$toolchain" >> "$GITHUB_ENV"

# Rust 1.100's Darwin rust-objcopy looks in its sibling lib directory,
# while rustup installs libLLVM in the toolchain's top-level lib directory.
if [[ $RUNNER_OS == macOS ]]; then
    host_lib=$(rustc --print target-libdir)
    llvm=$(rustc --print sysroot)/lib/libLLVM.dylib
    if [[ -f "$llvm" && ! -e "$host_lib/libLLVM.dylib" ]]; then
        ln -s "$llvm" "$host_lib/libLLVM.dylib"
    fi
    "$host_lib/../bin/rust-objcopy" --version
fi
