#!/bin/bash
# Run via build.sh windows-{amd64,arm64} on Apple Silicon or Linux.
set -euo pipefail
source scripts/downloads.sh
unset MACOSX_DEPLOYMENT_TARGET SDKROOT
arch=${1:-amd64}
case "$arch" in
    amd64)
        machine=x86_64
        target=x86_64-pc-windows-gnu
        hash=f96259e34f86f270d75944cfd870b40003c9601678269a2751708e5a0000ab06 ;;
    arm64)
        machine=aarch64
        target=aarch64-pc-windows-gnullvm
        hash=eec5ef64f34ff96f286349a7dc0add7c946a4a69cb02a960dd6016996c600d5f ;;
    *) echo "Unsupported Windows architecture $arch" >&2; exit 2 ;;
esac
base="$PWD/.build/windows-cross"
DOWNLOADS="$base/downloads"
work="$base/$arch"
mkdir -p "$work"
name=power-word-quill-windows-$arch
sysroot=$(rustc --print sysroot)
if [[ ! -d "$sysroot/lib/rustlib/$target/lib" ]]; then
    if [[ $(rustc --version) != "rustc 1.100.0 "* ]]; then
        echo "Install the matching standard library with rustup target add $target." >&2
        exit 1
    fi
    std="rust-std-1.100.0-$target"
    fetch "$std.tar.xz" "https://static.rust-lang.org/dist/$std.tar.xz" \
        "$hash"
    unpack "$std.tar.xz" "$work/$std"
    sysroot="$work/$std/rust-std-$target"
fi

case "$BUILD_HOST" in
    macos-arm64) llvm_host=macos-universal; hash=b4351e7d29b9b0a706802a29e9006b0c617e06608d8d781d521d463c783bf46c ;;
    linux-amd64) llvm_host=ubuntu-22.04-x86_64; hash=7f4e94c4c3a22644d55d161c15c3c0cb4aae2373a83af87e460bb8c0af7058be ;;
    linux-arm64) llvm_host=ubuntu-22.04-aarch64; hash=8285046ceb5fb848bcdb8db2bdaef075725453b128ab339f8d4498140dd62eb5 ;;
esac
llvm=llvm-mingw-20261215-ucrt-$llvm_host
fetch "$llvm.tar.xz" "https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/$llvm.tar.xz" "$hash"
unpack "$llvm.tar.xz" "$base/$llvm"
export PATH="$base/$llvm/bin:$PATH"

# Use the exact upstream shader release. GPUI checks its full source digest at compile time.
shaders="shaders-d3d11-04db7d470236"
fetch "$shaders.tar.gz" "https://github.com/zed-industries/gpui/releases/download/$shaders/gpui-shaders-windows-d3d11.tar.gz" \
    ba307e90222db50440c52de3bfec00a3342bdf23193591b4d20199629c6eb056
export GPUI_SHADERS_DIR="$base/$shaders"
stage=$(mktemp -d "$work/stage.XXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir -p "$GPUI_SHADERS_DIR"
tar -xzf "$DOWNLOADS/$shaders.tar.gz" -C "$stage"
# GPUI watches the directory. Rewriting identical blobs forces a full relink.
for shader in "$stage/shaders.sha256" "$stage"/*.cso; do
    test -s "$shader"
    if [[ "$shader" == *.cso ]]; then test "$(head -c 4 "$shader")" = DXBC; fi
    dest="$GPUI_SHADERS_DIR/${shader##*/}"
    cmp -s "$shader" "$dest" || cp "$shader" "$dest"
done

key=${target//-/_}
cargo_key=$(printf '%s' "$key" | tr '[:lower:]' '[:upper:]')
triple="$machine-w64-mingw32"
export "CC_$key=$triple-clang" "CXX_$key=$triple-clang++"
export "AR_$key=llvm-ar" "RC_$key=$base/$llvm/bin/llvm-rc"
export CALL_NOTES_WHISPER_LIB_DIR="$work/whisper-adapter"
if [[ ${PWQ_NATIVE_CACHE_HIT:-} != true || ! -s "$work/whisper-adapter/libCallWhisper.dll" || ! -s "$work/whisper-adapter/libCallWhisper.dll.a" ]]; then
    "$CMAKE" -S adapters/whisper -B "$work/whisper-adapter" -G Ninja \
        -DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR="$machine" \
        -DCMAKE_C_COMPILER="$triple-clang" -DCMAKE_CXX_COMPILER="$triple-clang++" \
        -DCMAKE_RC_COMPILER="$triple-windres" -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_SHARED_LINKER_FLAGS=-static -DWHISPER_SOURCE="$WHISPER_SOURCE" \
        -DGGML_OPENMP=OFF -DGGML_VULKAN=OFF
    "$CMAKE" --build "$work/whisper-adapter" --target CallWhisper --parallel "$BUILD_JOBS"
fi

linker="$work/windows-clang"
export CALL_NOTES_CLANG="$triple-clang"
cp scripts/windows-clang "$linker"
chmod +x "$linker"
export "CARGO_TARGET_${cargo_key}_LINKER=$linker"
export "CARGO_TARGET_${cargo_key}_RUSTFLAGS=--sysroot $sysroot -C link-self-contained=no"
# Embed the Explorer icon and product metadata. Keep identical resources
# untouched so Cargo can reuse the release binary on subsequent builds.
export POWER_WORD_QUILL_WINDOWS_RESOURCE="$work/quill.o"
(cd crates/quill/assets && "$triple-windres" -i windows.rc -O coff -o "$stage/quill.o")
cmp -s "$stage/quill.o" "$POWER_WORD_QUILL_WINDOWS_RESOURCE" || cp "$stage/quill.o" "$POWER_WORD_QUILL_WINDOWS_RESOURCE"
export CARGO_TARGET_DIR="$work/rust"
"$CARGO" build --release --locked --manifest-path crates/quill/Cargo.toml --features live-whisper --target "$target"

pkg="$stage/$name"
mkdir -p "$pkg"/{models,licenses}
cp "$CARGO_TARGET_DIR/$target/release/power-word-quill.exe" "$pkg/"
cp "$work/whisper-adapter/libCallWhisper.dll" "$pkg/CallWhisper.dll"
cp "$WHISPER_MODEL" "$pkg/models/"
cp "$WHISPER_SOURCE/LICENSE" "$pkg/licenses/Whisper.txt"
cp "$base/$llvm/LICENSE.TXT" "$pkg/licenses/LLVM.txt"
cp vendor/gpui/LICENSE-APACHE "$pkg/licenses/GPUI.txt"
cp README.md "$pkg/"
printf '%s\n' "$PWQ_VERSION" > "$pkg/VERSION"
"$CARGO" metadata --locked --manifest-path crates/quill/Cargo.toml --features live-whisper \
    --filter-platform "$target" --format-version 1 |
    python3 scripts/package-rust-licenses.py "$pkg/licenses"

llvm-readobj --coff-imports "$pkg/power-word-quill.exe" "$pkg/CallWhisper.dll" > "$stage/imports"
grep -qi 'Name: CallWhisper.dll' "$stage/imports"
if grep -Ei 'Name: (libgcc|libunwind|libwinpthread|libstdc|libc\+\+)' "$stage/imports"; then
    echo "Unexpected dependency on a Windows cross-toolchain DLL." >&2
    exit 1
fi
llvm-readobj --coff-exports "$pkg/CallWhisper.dll" | awk '/Name: /{print $2}' | sort > "$stage/exports"
awk 'NR>2 && NF {print $1}' adapters/whisper/CallWhisper.def | sort > "$stage/required"
diff -u "$stage/required" "$stage/exports"
(cd "$stage" && zip -qr "$name.zip" "$name" && unzip -tq "$name.zip" && "${sha256[@]}" "$name.zip" > "$name.zip.sha256")
mv "$stage/$name.zip" "$stage/$name.zip.sha256" dist/
echo "Built $PWD/dist/$name.zip and its SHA-256 checksum"
