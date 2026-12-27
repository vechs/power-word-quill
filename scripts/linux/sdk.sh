#!/bin/bash
# Invoked from the repository root with the Linux cross-toolchain environment.
set -euo pipefail
source scripts/downloads.sh

sdk="$WORK/sdk"
link="$WORK/dynamic-libs"
debian=https://deb.debian.org/debian/pool/main
mkdir -p "$sdk" "$link" "$PKG/tools"

# Link against real SONAMEs without copying the target distribution into the package.
extract_deb() {
    local archive=${1##*/}
    local sha=$2 source_file link_file
    if [[ "$ARCH" == arm64 ]]; then sha=$3; fi
    fetch "$archive" "$debian/$1" "$sha"
    unpack_deb "$archive" "$sdk/$archive"
    if [[ $# == 5 ]]; then
        # The fontconfig Rust build watches this entire directory. Leave it
        # untouched on repeat builds to avoid relinking GPUI and the app.
        source_file="$sdk/$archive/usr/lib/$MACHINE-linux-gnu/lib$4.so.$5"
        link_file="$link/lib$4.so"
        if [[ ! -L "$link_file" || $(readlink "$link_file") != "$source_file" ]]; then
            ln -sf "$source_file" "$link_file"
        fi
    fi
}

extract_deb "f/fontconfig/libfontconfig1_2.15.0-2.3_${ARCH}.deb" \
    7ae91ec59857cc8e375eb2bdd371a4a69daea38f7787d06d474a847867d852b1 \
    872781cf62926b68c34a4302a3caae334ff8d4d83a2b2477f8fb454460aadc99 fontconfig 1
extract_deb "f/freetype/libfreetype6_2.13.3+dfsg-1+deb13u2_${ARCH}.deb" \
    b57a449c874f2cc126a48149daa27b8d1a8935fbf1609ccfe28ca1610d00ee29 \
    e743a5b04183fcc2fc8347abadcecb30c82528012bd446f8168195bd1552721a freetype 6
extract_deb "libx/libxkbcommon/libxkbcommon0_1.7.0-2_${ARCH}.deb" \
    f75ee544f55acc6a271debfab3ea4ae0458afc89d81cfe1a71137e07d4895b86 \
    866888d3cfeb32388dd88a2615c4f78ebf8dd7b272821a83494cba260d8fa7d1 xkbcommon 0
extract_deb "v/vulkan-loader/libvulkan1_1.4.309.0-1_${ARCH}.deb" \
    f47da79cd140264fe21cceb08bc87a71bc7fec05819e4a421f3f518d21101a37 \
    f5f576d8b9e5703702a9f3254c8c5d130bef17da9db4aecd46ba86cec7a08930 vulkan 1
cat > "$sdk/fontconfig.pc" <<EOF
Name: Fontconfig
Description: Linux target fontconfig
Version: 2.15.0
Libs: -L$link -lfontconfig
EOF
cat > "$sdk/freetype2.pc" <<EOF
Name: FreeType
Description: Linux target freetype
Version: 26.2.20
Libs: -L$link -lfreetype
EOF
for pc in fontconfig.pc freetype2.pc; do
    cmp -s "$sdk/$pc" "$link/$pc" || cp "$sdk/$pc" "$link/$pc"
done

vk=1.4.341
fetch "Vulkan-Headers-$vk.tar.gz" "https://codeload.github.com/KhronosGroup/Vulkan-Headers/tar.gz/refs/tags/v$vk" \
    8876aad926b2e72bdefddc34885472d5332e2d20aa3ed57313466f0bc982cf3f
unpack "Vulkan-Headers-$vk.tar.gz" "$sdk/Vulkan-Headers-$vk"
ln -sfn "$sdk/Vulkan-Headers-$vk/include" "$WORK/vulkan-include"
if [[ ${PWQ_PREPARE_NATIVE:-} == 1 ]]; then exit 0; fi
cat "$sdk/Vulkan-Headers-$vk"/{LICENSE.md,LICENSES/*.txt} > "$PKG/licenses/vulkan-headers.txt"

pw_dev=libpipewire-0.3-dev_1.4.2-1_${ARCH}.deb
spa_dev=libspa-0.2-dev_1.4.2-1_${ARCH}.deb
pw_lib=libpipewire-0.3-0t64_1.4.2-1_${ARCH}.deb
extract_deb "p/pipewire/$pw_dev" \
    6f7f4c555b6ce362ff556e7f063f92e878510564de434d56a0ded73788e83bd1 \
    0cc2a8e1c2234bdd59581c842b405d1471178c59a1d3cf88b211713729ecd35f
extract_deb "p/pipewire/$spa_dev" \
    7d8d46d5a98a031373d01eb74c2a1e40152294bbcaf6fb9320f88648cfde44bd \
    0e6f052b893af6e8855b6f8024abd14a07b4d39a005ac1f9aa286d705cfbfa8d
extract_deb "p/pipewire/$pw_lib" \
    68522d7dff91b0f759fe58e685e19422bc2bb43dc8d6fd41f025954da09a3d0f \
    f25ab475f09ab5ec952f13a2d6b7a870dd5eb8c7806664baf8be9bdee3ae995b

# PipeWire is provided by the destination system and is linked separately
# by the frame helper. Its own dependencies resolve on the Linux host.
PIPEWIRE_CFLAGS="-I$sdk/$pw_dev/usr/include/pipewire-0.3 -I$sdk/$spa_dev/usr/include/spa-0.2" \
PIPEWIRE_LIBS="-Wl,--allow-shlib-undefined $sdk/$pw_lib/usr/lib/$MACHINE-linux-gnu/libpipewire-0.3.so.0" \
    bash platform/linux/pipewire/build-frames.sh "$WORK/frames"
cp "$WORK/frames/quill-pipewire-frames" "$PKG/tools/"
