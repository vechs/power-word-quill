#!/bin/bash
set -euo pipefail
source scripts/downloads.sh

export ARCH=${1:-amd64}
case "$ARCH" in
    amd64) export MACHINE=x86_64 ;;
    arm64) export MACHINE=aarch64 ;;
    *) echo "Unsupported Linux architecture $ARCH" >&2; exit 2 ;;
esac
export RUST_TARGET="$MACHINE-unknown-linux-gnu"
export WORK="$PWD/.build/linux-$ARCH"
export DOWNLOADS="$PWD/.build/linux-downloads"
mkdir -p "$WORK"
# Start with an empty package every time. Keep compiled objects and downloads
# separate so an obsolete library or model cannot leak into the release.
readonly package_name=power-word-quill-linux-$ARCH
stage=$(mktemp -d "$WORK/stage.XXXXXX")
trap 'rm -rf "$stage"' EXIT
export PKG="$stage/$package_name"
mkdir -p "$PKG"/{lib,tools,models,licenses,sources}
unset MACOSX_DEPLOYMENT_TARGET SDKROOT
source scripts/linux/toolchain.sh

for component in sdk whisper; do
    echo "Building linux-$ARCH: $component"
    bash "scripts/linux/$component.sh"
done

key=${RUST_TARGET//-/_}
cargo_key=$(printf '%s' "$key" | tr '[:lower:]' '[:upper:]')
export "CC_$key=$CC" "CXX_$key=$CXX" "AR_$key=$AR" "RANLIB_$key=$RANLIB"
export "CARGO_TARGET_${cargo_key}_LINKER=$CC"
export "CARGO_TARGET_${cargo_key}_RUSTFLAGS=--sysroot $RUST_SYSROOT -C strip=symbols -L native=$WORK/dynamic-libs -C link-arg=-Wl,--allow-shlib-undefined -C link-arg=-Wl,-rpath=\$ORIGIN/lib"
export CARGO_TARGET_DIR="$WORK/desktop-target"
export CALL_NOTES_WHISPER_LIB_DIR="$WORK/whisper-adapter"
unset CC CXX AR RANLIB
export "PKG_CONFIG_ALLOW_CROSS_$key=1" "PKG_CONFIG_LIBDIR_$key=$WORK/dynamic-libs" "PKG_CONFIG_PATH_$key="
"$CARGO" build --release --locked --manifest-path crates/quill/Cargo.toml --features live-whisper --target "$RUST_TARGET"
cp "$CARGO_TARGET_DIR/$RUST_TARGET/release/power-word-quill" "$PKG/"
"$CARGO" metadata --locked --manifest-path crates/quill/Cargo.toml --features live-whisper \
    --filter-platform "$RUST_TARGET" --format-version 1 |
    python3 scripts/package-rust-licenses.py "$PKG/licenses"
cp platform/linux/pipewire/pipewire-frames.{c,rs} platform/linux/pipewire/build-frames.sh "$PKG/sources/"
cp vendor/gpui/LICENSE-APACHE "$PKG/licenses/GPUI.txt"
cp README.md platform/linux/README.txt "$PKG/"
printf '%s\n' "$PWQ_VERSION" > "$PKG/VERSION"
cp crates/quill/assets/{power-word-quill.svg,local.callnotes.discord.desktop} "$PKG/"

COPYFILE_DISABLE=1 tar -cf - -C "$stage" "$package_name" | gzip -3 > "$stage/$package_name.tar.gz"
(cd "$stage" && "${sha256[@]}" "$package_name.tar.gz" > "$package_name.tar.gz.sha256")
mv "$stage/$package_name.tar.gz" "$stage/$package_name.tar.gz.sha256" dist/
echo "Built $PWD/dist/$package_name.tar.gz and its SHA-256 checksum"
