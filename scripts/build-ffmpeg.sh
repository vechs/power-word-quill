#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

app=$1
build="$PWD/.build/ffmpeg"
archives="$PWD/.build/ffmpeg-sources"
prefix="$build/dependencies"
jobs=${BUILD_JOBS:-8}
cmake=${CMAKE:-cmake}
ffmpeg=ffmpeg-8.1.4
lame=lame-3.100
ogg=libogg-1.3.6
vorbis=libvorbis-1.3.7
ffmpeg_archive="$ffmpeg.tar.xz"
lame_archive=lame_3.100.orig.tar.gz
ogg_archive="$ogg.tar.gz"
vorbis_archive="$vorbis.tar.xz"
mkdir -p "$build" "$archives"

fetch() {
    local filename=$1 url=$2 sha256=$3
    local file="$archives/$filename"
    if [[ ! -f "$file" ]]; then
        curl -fL --retry 2 -o "$file.partial" "$url"
        printf '%s  %s\n' "$sha256" "$file.partial" | shasum -a 256 -c -
        mv "$file.partial" "$file"
    else
        printf '%s  %s\n' "$sha256" "$file" | shasum -a 256 -c -
    fi
}

fetch "$ffmpeg_archive" "https://ffmpeg.org/releases/$ffmpeg_archive" \
    8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac
fetch "$lame_archive" "https://deb.debian.org/debian/pool/main/l/lame/$lame_archive" \
    ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e
fetch "$ogg_archive" "https://downloads.xiph.org/releases/ogg/$ogg_archive" \
    83e6704730683d004d20e21b8f7f55dcb3383cdf84c0daedf30bde175f774638
fetch "$vorbis_archive" "https://downloads.xiph.org/releases/vorbis/$vorbis_archive" \
    b33cc4934322bcbf6efcbacf49e3ca01aadbea4114ec9589d1b1e9d20f72954b

config_hash=$(shasum -a 256 scripts/build-ffmpeg.sh | awk '{print $1}')
if [[ ! -x "$build/$ffmpeg/ffmpeg" || ! -f "$build/config.sha256" || \
      $(cat "$build/config.sha256") != "$config_hash" ]]; then
    export MACOSX_DEPLOYMENT_TARGET=15.0
    export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
    unset PKG_CONFIG_PATH
    for file in "$ffmpeg_archive" "$lame_archive" "$ogg_archive" "$vorbis_archive"; do
        tar -xf "$archives/$file" -C "$build"
    done

    (
        cd "$build/$lame"
        ./configure --prefix="$prefix" --disable-shared --enable-static --disable-frontend --disable-decoder
        make -j "$jobs"
        make install
    )

    for library in "$ogg" "$vorbis"; do
        library_build="$build/$library-build"
        "$cmake" -S "$build/$library" -B "$library_build" -DCMAKE_POLICY_VERSION_MINIMUM=3.5 \
            -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=15.0 \
            -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_PREFIX_PATH="$prefix" -DBUILD_SHARED_LIBS=OFF
        "$cmake" --build "$library_build" --parallel "$jobs"
        "$cmake" --install "$library_build"
    done

    (
        cd "$build/$ffmpeg"
        ./configure --arch=arm64 --cc=clang --disable-autodetect --disable-everything \
            --disable-network --disable-doc --disable-debug --disable-shared --enable-static \
            --disable-ffprobe --disable-ffplay --disable-avdevice --disable-swscale \
            --pkg-config-flags=--static --extra-cflags="-I$prefix/include" --extra-ldflags="-L$prefix/lib" \
            --enable-libmp3lame --enable-libvorbis --enable-protocol=file \
            --enable-demuxer=aac,aiff,flac,mov,mp3,ogg,pcm_s16le,wav \
            --enable-muxer=adts,aiff,flac,ipod,mp3,ogg,pcm_s16le,wav \
            --enable-decoder=aac,alac,flac,mp3,opus,vorbis,pcm_s16be,pcm_s16le \
            --enable-encoder=aac,flac,libmp3lame,libvorbis,pcm_s16be,pcm_s16le \
            --enable-parser=aac,mpegaudio,flac,opus,vorbis --enable-filter=aresample
        make -j "$jobs" ffmpeg
    )
    printf '%s\n' "$config_hash" > "$build/config.sha256"
fi

resources="$app/Contents/Resources/FFmpeg"
mkdir -p "$app/Contents/MacOS" "$resources"
cp "$build/$ffmpeg/ffmpeg" "$app/Contents/MacOS/ffmpeg"
codesign --force --sign - "$app/Contents/MacOS/ffmpeg"
cp "$archives/"{"$ffmpeg_archive","$lame_archive","$ogg_archive","$vorbis_archive"} "$resources/"
cp scripts/build-ffmpeg.sh "$resources/"
cp "$build/$ffmpeg/COPYING.LGPLv2.1" "$resources/FFmpeg-LGPL-2.1.txt"
cp "$build/$lame/COPYING" "$resources/LAME-COPYING.txt"
cp "$build/$lame/LICENSE" "$resources/LAME-LICENSE.txt"
cp "$build/$ogg/COPYING" "$resources/Ogg-COPYING.txt"
cp "$build/$vorbis/COPYING" "$resources/Vorbis-COPYING.txt"
