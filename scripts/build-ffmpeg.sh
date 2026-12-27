#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

app=$1
config_hash=$(shasum -a 256 scripts/build-ffmpeg.sh | awk '{print $1}')
# Never reuse objects from older configure flags (including protocol lists).
build="$PWD/.build/ffmpeg/${config_hash:0:16}"
archives="$PWD/.build/ffmpeg-sources"
prefix="$build/dependencies"
jobs=${BUILD_JOBS:-8}
cmake=${CMAKE:-cmake}
ffmpeg="ffmpeg-8.1.4"
lame="lame-3.100"
ogg=libogg-1.3.6
vorbis=libvorbis-1.3.7
ffmpeg_archive="$ffmpeg.tar.xz"
lame_archive=lame_3.100.orig.tar.gz
ogg_archive="$ogg.tar.gz"
vorbis_archive="$vorbis.tar.xz"
mkdir -p "$build" "$archives"

DOWNLOADS=$archives
source scripts/downloads.sh

fetch "$ffmpeg_archive" "https://ffmpeg.org/releases/$ffmpeg_archive" \
    8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac
fetch "$lame_archive" "https://deb.debian.org/debian/pool/main/l/lame/$lame_archive" \
    ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e
fetch "$ogg_archive" "https://downloads.xiph.org/releases/ogg/$ogg_archive" \
    83e6704730683d004d20e21b8f7f55dcb3383cdf84c0daedf30bde175f774638
fetch "$vorbis_archive" "https://downloads.xiph.org/releases/vorbis/$vorbis_archive" \
    b33cc4934322bcbf6efcbacf49e3ca01aadbea4114ec9589d1b1e9d20f72954b

if [[ ! -x "$build/$ffmpeg/ffmpeg" || ! -x "$build/$ffmpeg/ffprobe" || ! -f "$build/config.sha256" || \
      $(cat "$build/config.sha256") != "$config_hash" ]]; then
    export MACOSX_DEPLOYMENT_TARGET=15.0
    export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
    unset PKG_CONFIG_PATH
    for file in "$ffmpeg_archive" "$lame_archive" "$ogg_archive" "$vorbis_archive"; do
        tar -xf "$archives/$file" -C "$build"
    done

    (
        cd "$build/$lame"
        CFLAGS="-O3 -mcpu=apple-m1" ./configure --prefix="$prefix" --disable-shared --enable-static --disable-frontend --disable-decoder
        make -j "$jobs"
        make install
    )

    for library in "$ogg" "$vorbis"; do
        library_build="$build/$library-build"
        "$cmake" -S "$build/$library" -B "$library_build" -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
            -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=15.0 \
            -DCMAKE_C_FLAGS_RELEASE="-O3 -DNDEBUG -mcpu=apple-m1" \
            -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_PREFIX_PATH="$prefix" -DBUILD_SHARED_LIBS=OFF
        "$cmake" --build "$library_build" --parallel "$jobs"
        "$cmake" --install "$library_build"
    done

    (
        cd "$build/$ffmpeg"
        ./configure --arch=arm64 --cpu=apple-m1 --cc=clang --disable-autodetect --disable-everything \
            --disable-network --disable-doc --disable-debug --disable-shared --enable-static \
            --enable-ffprobe --disable-ffplay --disable-avdevice --disable-swscale \
            --enable-optimizations --enable-lto=thin --pkg-config-flags=--static \
            --extra-cflags="-O3 -mcpu=apple-m1 -I$prefix/include" --extra-ldflags="-L$prefix/lib" \
            --enable-libmp3lame --enable-libvorbis --enable-protocol=file,pipe \
            --enable-demuxer=aac,aiff,flac,matroska,mov,mp3,ogg,pcm_s16le,wav \
            --enable-muxer=adts,aiff,flac,ipod,mp3,ogg,pcm_s16le,wav \
            --enable-decoder=aac,alac,flac,mp3,opus,vorbis,pcm_s16be,pcm_s16le,pcm_s24be,pcm_s24le,pcm_s32be,pcm_s32le,pcm_f32be,pcm_f32le,pcm_u8 \
            --enable-encoder=aac,flac,libmp3lame,libvorbis,pcm_s16be,pcm_s16le \
            --enable-parser=aac,mpegaudio,flac,opus,vorbis --enable-filter=aresample,atempo
        make -j "$jobs" ffmpeg ffprobe
    )
    printf '%s\n' "$config_hash" > "$build/config.sha256"
fi

"$build/$ffmpeg/ffmpeg" -hide_banner -protocols | grep -Eq '^[[:space:]]+pipe$'
"$build/$ffmpeg/ffmpeg" -hide_banner -filters | grep -E "[[:space:]]atempo[[:space:]]" >/dev/null

if [[ ${PWQ_PREPARE_NATIVE:-} == 1 ]]; then exit 0; fi
resources="$app/Contents/Resources/FFmpeg"
mkdir -p "$app/Contents/MacOS" "$resources"
cp "$build/$ffmpeg/"{ffmpeg,ffprobe} "$app/Contents/MacOS/"
cp "$archives/"{"$ffmpeg_archive","$lame_archive","$ogg_archive","$vorbis_archive"} "$resources/"
cp scripts/build-ffmpeg.sh scripts/downloads.sh "$resources/"
cp "$build/$ffmpeg/COPYING.LGPLv2.1" "$resources/FFmpeg-LGPL-2.1.txt"
cp "$build/$lame/COPYING" "$resources/LAME-COPYING.txt"
cp "$build/$lame/LICENSE" "$resources/LAME-LICENSE.txt"
cp "$build/$ogg/COPYING" "$resources/Ogg-COPYING.txt"
cp "$build/$vorbis/COPYING" "$resources/Vorbis-COPYING.txt"
