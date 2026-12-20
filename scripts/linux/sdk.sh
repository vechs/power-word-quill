#!/bin/bash
# Invoked from the repository root with the Linux cross-toolchain environment.
set -euo pipefail
source scripts/downloads.sh

sdk="$WORK/sdk"
link="$WORK/link-libs"
debian=https://deb.debian.org/debian/pool/main
mkdir -p "$sdk" "$link" "$PKG/licenses" "$PKG/tools"

# Never install the target packages on the host. Stage only the requested
# static archives from each versioned package for the desktop linker.
extract_deb() {
    local archive=${1##*/} library notice
    local package=${archive%%_*} usr="$sdk/$archive/usr"
    fetch "$archive" "$debian/$1" "$2"
    unpack_deb "$archive" "$sdk/$archive"
    shift 2
    for library in "$@"; do
        cp "$usr/lib/x86_64-linux-gnu/lib$library.a" "$link/"
    done
    # libbz2-dev links to its runtime notice. PipeWire and SPA share one.
    case "$package" in
        libbz2-dev|libpipewire-0.3-dev|libspa-0.2-dev) return 0 ;;
        libbz2-1.0) notice=bzip2 ;;
        libpipewire-0.3-0t64) notice=pipewire ;;
        *) notice=$package ;;
    esac
    cp "$usr/share/doc/$package/copyright" "$PKG/licenses/$notice.txt"
}

extract_deb f/fontconfig/libfontconfig-dev_2.14.1-4_amd64.deb \
    74f4bbde5795e4fb4c453308bd0eb8ef45d7ade3cf11b3c18394f9e2c15d28df fontconfig
extract_deb f/freetype/libfreetype-dev_2.12.1+dfsg-5+deb12u4_amd64.deb \
    5fa327ae78e645cff5a2aadad92ca3640abc5cee7ad5368d7551bea8930202af freetype
extract_deb libp/libpng1.6/libpng-dev_1.6.39-2+deb12u5_amd64.deb \
    25649c413d02092ae7b1093a3c3ee54cbd2d4fdb0a0494787e434ccf0905903f png16
extract_deb z/zlib/zlib1g-dev_1.2.13.dfsg-1_amd64.deb \
    f9ce531f60cbd5df37996af9370e0171be96902a17ec2bdbd8d62038c354094f z
extract_deb b/brotli/libbrotli-dev_1.0.9-2+b6_amd64.deb \
    932de11d4d9caee3300319b2fdf6ca505ca739706be48737df5e40ee90ccb6ca brotlidec brotlicommon
extract_deb b/bzip2/libbz2-dev_1.0.8-5+b1_amd64.deb \
    df7204e188f7514ceae9c6f57c6c8b25ce8a642746fe284c6e89122ef26b7e57 bz2
extract_deb b/bzip2/libbz2-1.0_1.0.8-5+b1_amd64.deb \
    54149da3f44b22d523b26b692033b84503d822cc5122fed606ea69cc83ca5aeb

pw_dev=libpipewire-0.3-dev_1.4.2-1_amd64.deb
spa_dev=libspa-0.2-dev_1.4.2-1_amd64.deb
pw_lib=libpipewire-0.3-0t64_1.4.2-1_amd64.deb
extract_deb "p/pipewire/$pw_dev" \
    6f7f4c555b6ce362ff556e7f063f92e878510564de434d56a0ded73788e83bd1
extract_deb "p/pipewire/$spa_dev" \
    7d8d46d5a98a031373d01eb74c2a1e40152294bbcaf6fb9320f88648cfde44bd
extract_deb "p/pipewire/$pw_lib" \
    68522d7dff91b0f759fe58e685e19422bc2bb43dc8d6fd41f025954da09a3d0f

# Build Expat against the target glibc baseline and supply the static
# xkbcommon archive missing from Debian's development package.
fetch expat-2.11.0.tar.gz https://codeload.github.com/libexpat/libexpat/tar.gz/refs/tags/R_2_11_0 \
    4b85df712560046e50a272887c0d558ad0c58528dd49fd40cae3630993d4e813
unpack expat-2.11.0.tar.gz "$sdk/expat-2.11.0"
"$CMAKE" -S "$sdk/expat-2.11.0/expat" -B "$sdk/expat-build" -G Ninja \
    -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=x86_64 -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_C_COMPILER="$CC" -DCMAKE_AR="$AR" -DCMAKE_RANLIB="$RANLIB" \
    -DEXPAT_SHARED_LIBS=OFF -DEXPAT_BUILD_TOOLS=OFF -DEXPAT_BUILD_TESTS=OFF \
    -DEXPAT_BUILD_EXAMPLES=OFF -DEXPAT_BUILD_DOCS=OFF -DEXPAT_ENABLE_INSTALL=OFF
"$CMAKE" --build "$sdk/expat-build" --parallel "$BUILD_JOBS" --target expat

xkb_archive=libxkbcommon_1.5.0.orig.tar.xz
fetch "$xkb_archive" "$debian/libx/libxkbcommon/$xkb_archive" \
    560f11c4bbbca10f495f3ef7d3a6aa4ca62b4f8fb0b52e7d459d18a26e46e017
unpack "$xkb_archive" "$sdk/libxkbcommon-1.5.0"
cat > "$sdk/x86_64-linux.ini" <<EOF
[binaries]
c = '$CC'
ar = '$AR'
[host_machine]
system = 'linux'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
[properties]
needs_exe_wrapper = true
EOF
meson setup "$sdk/xkb-build" "$sdk/libxkbcommon-1.5.0" \
    --cross-file="$sdk/x86_64-linux.ini" --buildtype=release --default-library=static \
    --prefix=/usr --sysconfdir=/etc -Denable-tools=false -Denable-docs=false \
    -Denable-x11=false -Denable-wayland=false -Denable-xkbregistry=false \
    -Dxkb-config-root=/usr/share/X11/xkb -Dx-locale-root=/usr/share/X11/locale
ninja -C "$sdk/xkb-build" -j "$BUILD_JOBS" libxkbcommon.a

cp "$sdk/expat-build/libexpat.a" "$sdk/xkb-build/libxkbcommon.a" "$link/"
cp "$sdk/expat-2.11.0/expat/COPYING" "$PKG/licenses/expat.txt"
cp "$sdk/libxkbcommon-1.5.0/LICENSE" "$PKG/licenses/libxkbcommon.txt"

# PipeWire is provided by the destination system and is linked separately
# by the frame helper. Its own dependencies resolve on the Linux host.
PIPEWIRE_CFLAGS="-I$sdk/$pw_dev/usr/include/pipewire-0.3 -I$sdk/$spa_dev/usr/include/spa-0.2" \
PIPEWIRE_LIBS="-Wl,--allow-shlib-undefined $sdk/$pw_lib/usr/lib/x86_64-linux-gnu/libpipewire-0.3.so.0" \
    bash Linux/Desktop/build-frames.sh "$WORK/frames"
cp "$WORK/frames/call-notes-pipewire-frames" "$PKG/tools/"
