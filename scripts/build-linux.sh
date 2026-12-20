#!/bin/bash
set -euo pipefail
source scripts/downloads.sh

export WORK="$PWD/.build/linux-amd64"
export DOWNLOADS="$WORK/downloads" FFMPEG_ARCHIVES="$PWD/.build/ffmpeg-sources"
mkdir -p "$WORK"
# Start with an empty package every time. Keep compiled objects and downloads
# separate so an obsolete library or model cannot leak into the release.
readonly package_name=call-notes-linux-amd64
stage=$(mktemp -d "$WORK/stage.XXXXXX")
trap 'rm -rf "$stage"' EXIT
export PKG="$stage/$package_name"
mkdir -p "$PKG"/{lib,tools,models,licenses,resources,sources,share}
unset MACOSX_DEPLOYMENT_TARGET SDKROOT
bash scripts/build-ffmpeg.sh --sources-only
source scripts/linux/toolchain.sh

for component in sdk graphics whisper media; do
    echo "Building linux-amd64: $component"
    bash "scripts/linux/$component.sh"
done

export CC_x86_64_unknown_linux_gnu="$CC" CXX_x86_64_unknown_linux_gnu="$CXX"
export AR_x86_64_unknown_linux_gnu="$AR" RANLIB_x86_64_unknown_linux_gnu="$RANLIB"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$CC"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS="--sysroot $RUST_SYSROOT -C strip=symbols"
export CARGO_TARGET_DIR="$WORK/desktop-target"
export CALL_NOTES_WHISPER_LIB_DIR="$WORK/whisper"
unset CC CXX AR RANLIB
bash Linux/Desktop/build-portable-amd64.sh "$WORK/link-libs"
cp "$CARGO_TARGET_DIR/$RUST_TARGET/release/call-notes-desktop" "$PKG/"
"$CARGO" metadata --locked --manifest-path Linux/Desktop/Cargo.toml --features live-whisper \
    --filter-platform "$RUST_TARGET" --format-version 1 |
    python3 scripts/package-rust-licenses.py "$PKG/licenses"
cp Linux/Desktop/pipewire-frames.{c,rs} Linux/Desktop/build-frames.sh "$PKG/sources/"
cp README.md Linux/Desktop/README.txt Linux/Desktop/run-nixos.sh "$PKG/"
chmod +x "$PKG/run-nixos.sh"

COPYFILE_DISABLE=1 /usr/bin/tar -cf - -C "$stage" "$package_name" | gzip -3 > "$stage/$package_name.tar.gz"
(cd "$stage" && shasum -a 256 "$package_name.tar.gz" > "$package_name.tar.gz.sha256")
mv "$stage/$package_name.tar.gz" "$stage/$package_name.tar.gz.sha256" dist/
echo "Built $PWD/dist/$package_name.tar.gz and its SHA-256 checksum"
