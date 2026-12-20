#!/bin/bash
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "Usage: build-ffmpeg-amd64.sh <source archives directory> <build directory>" >&2
    exit 2
fi

archives=$(cd "$1" && pwd)
mkdir -p "$2"
build=$(cd "$2" && pwd)
prefix="$build/dependencies"
jobs=${BUILD_JOBS:-8}
cmake=${CMAKE:-cmake}
cc=${CC:-x86_64-linux-gnu-gcc}
ar=${AR:-x86_64-linux-gnu-ar}
ranlib=${RANLIB:-x86_64-linux-gnu-ranlib}

if command -v sha256sum >/dev/null; then
    check=(sha256sum -c -)
else
    check=(shasum -a 256 -c -)
fi
(
    cd "$archives"
    "${check[@]}" <<'HASHES'
8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac  ffmpeg-8.1.4.tar.xz
ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e  lame_3.100.orig.tar.gz
83e6704730683d004d20e21b8f7f55dcb3383cdf84c0daedf30bde175f774638  libogg-1.3.6.tar.gz
b33cc4934322bcbf6efcbacf49e3ca01aadbea4114ec9589d1b1e9d20f72954b  libvorbis-1.3.7.tar.xz
HASHES
)
for source in ffmpeg-8.1.4.tar.xz lame_3.100.orig.tar.gz libogg-1.3.6.tar.gz libvorbis-1.3.7.tar.xz; do
    tar xf "$archives/$source" -C "$build"
done
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
unset PKG_CONFIG_PATH
(
    cd "$build/lame-3.100"
    CC="$cc" AR="$ar" RANLIB="$ranlib" \
        ./configure --host=x86_64-linux-gnu --prefix="$prefix" --disable-shared --enable-static \
        --disable-frontend --disable-decoder --disable-gtktest
    make -j "$jobs"
    make install
)
for library in libogg-1.3.6 libvorbis-1.3.7; do
    "$cmake" -S "$build/$library" -B "$build/$library-build" -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
        -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=x86_64 -DCMAKE_C_COMPILER="$cc" \
        -DCMAKE_AR="$ar" -DCMAKE_RANLIB="$ranlib" -DCMAKE_BUILD_TYPE=Release \
        -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_PREFIX_PATH="$prefix" -DBUILD_SHARED_LIBS=OFF
    "$cmake" --build "$build/$library-build" --parallel "$jobs"
    "$cmake" --install "$build/$library-build"
done
(
    cd "$build/ffmpeg-8.1.4"
    # A glibc sysctl symbol can exist even when the cross SDK omits its header.
    # Probe both before enabling FFmpeg's sysctl-specific CPU code.
    sed 's/^check_func  sysctl$/check_func_headers sys\/sysctl.h sysctl/' configure > configure.portable
    # Strip with the target linker. The macOS strip tool cannot process ELF.
    bash configure.portable --enable-cross-compile --target-os=linux --arch=x86_64 --cc="$cc" --ar="$ar" --ranlib="$ranlib" \
        --disable-autodetect --disable-everything --disable-x86asm --disable-asm \
        --disable-network --disable-doc --disable-debug --disable-shared --enable-static --disable-stripping \
        --disable-ffprobe --disable-ffplay --disable-avdevice --disable-swscale \
        --pkg-config-flags=--static --extra-cflags="-I$prefix/include" --extra-ldflags="-L$prefix/lib -Wl,-s" \
        --enable-libmp3lame --enable-libvorbis --enable-protocol=file,pipe \
        --enable-demuxer=aac,aiff,flac,mov,mp3,ogg,pcm_s16le,wav \
        --enable-muxer=adts,aiff,flac,ipod,mp3,ogg,pcm_s16le,wav \
        --enable-decoder=aac,alac,flac,mp3,opus,vorbis,pcm_s16be,pcm_s16le \
        --enable-encoder=aac,flac,libmp3lame,libvorbis,pcm_s16be,pcm_s16le \
        --enable-parser=aac,mpegaudio,flac,opus,vorbis --enable-filter=aresample
    make -j "$jobs" ffmpeg
)
