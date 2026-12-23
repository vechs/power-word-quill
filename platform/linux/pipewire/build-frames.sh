#!/usr/bin/env bash
# For cross builds set CC, RUST_TARGET, PIPEWIRE_CFLAGS and PIPEWIRE_LIBS.
set -euo pipefail
cd "$(dirname "$0")"
target=${RUST_TARGET:-$(rustc -vV | awk '/^host:/{print $2}')}
out=${1:-../../../.build/linux-desktop-portable}
mkdir -p "$out"
cc=${CC:-cc}
read -r -a includes <<< "${PIPEWIRE_CFLAGS:-$(pkg-config --cflags libpipewire-0.3)}"
read -r -a libs <<< "${PIPEWIRE_LIBS:-$(pkg-config --libs libpipewire-0.3)}"
"$cc" -O2 "${includes[@]}" -c pipewire-frames.c -o "$out/spa.o"
rustflags=()
if [[ -n "${RUST_SYSROOT:-}" ]]; then rustflags+=(--sysroot "$RUST_SYSROOT"); fi
rustc "${rustflags[@]}" --edition=2024 --target "$target" -C opt-level=3 -C panic=abort -C strip=symbols \
    -C linker="$cc" -C link-arg="$out/spa.o" -C link-args="${libs[*]}" \
    pipewire-frames.rs -o "$out/call-notes-pipewire-frames"
