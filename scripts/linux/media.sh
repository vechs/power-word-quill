#!/bin/bash
# Invoked from the repository root with the Linux toolchain environment.
set -euo pipefail
source scripts/downloads.sh
unset PKG_CONFIG_PATH PKG_CONFIG_LIBDIR PKG_CONFIG_SYSROOT_DIR

ocr="$WORK/ocr"
lept=leptonica-1.85.0
tess=tesseract-5.5.2
fetch "$lept.tar.gz" https://codeload.github.com/DanBloomberg/leptonica/tar.gz/refs/tags/1.85.0 \
    c01376bce0379d4ea4bc2ec5d5cbddaa49e2f06f88242619ab8c059e21adf233
fetch "$tess.tar.gz" https://codeload.github.com/tesseract-ocr/tesseract/tar.gz/refs/tags/5.5.2 \
    6235ea0dae45ea137f59c09320406f5888383741924d98855bd2ce0d16b54f21
fetch eng.traineddata https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/4.1.0/eng.traineddata \
    7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2
unpack "$lept.tar.gz" "$ocr/$lept"
unpack "$tess.tar.gz" "$ocr/$tess"

flags=(-G Ninja -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR=x86_64
    -DCMAKE_C_COMPILER="$CC" -DCMAKE_AR="$AR" -DCMAKE_RANLIB="$RANLIB"
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=OFF)
# The desktop sends raw PNM images to Tesseract. No external image codecs
# are needed and the cross-compiled TIFF feature probe cannot run on macOS.
"$CMAKE" -S "$ocr/$lept" -B "$ocr/lept-build" "${flags[@]}" -DCMAKE_INSTALL_PREFIX="$ocr/prefix" \
    -DENABLE_ZLIB=OFF -DENABLE_PNG=OFF -DENABLE_GIF=OFF -DENABLE_JPEG=OFF -DENABLE_TIFF=OFF \
    -DENABLE_WEBP=OFF -DENABLE_OPENJPEG=OFF
"$CMAKE" --build "$ocr/lept-build" --parallel "$BUILD_JOBS"
"$CMAKE" --install "$ocr/lept-build"
# Zig accepts -mavx512f in the feature probe but needs EVEX512 to compile
# the matching intrinsics. Keep Tesseract's runtime dispatch up through AVX2.
# Debug PDF captions load embedded TIFF fonts even when reading PNM on stdin.
# Disable those fonts to match the image codecs compiled into Leptonica.
"$CMAKE" -S "$ocr/$tess" -B "$ocr/tess-build" "${flags[@]}" -DCMAKE_PREFIX_PATH="$ocr/prefix" \
    -DCMAKE_CXX_COMPILER="$CXX" -DCMAKE_CXX_COMPILER_AR="$AR" -DCMAKE_CXX_COMPILER_RANLIB="$RANLIB" \
    -DCMAKE_CXX_FLAGS=-DTESSERACT_DISABLE_DEBUG_FONTS \
    -DCMAKE_EXE_LINKER_FLAGS=-Wl,-s -DHAVE_AVX512F=OFF \
    -DENABLE_NATIVE=OFF -DLEPT_TIFF_RESULT=1 -DBUILD_TRAINING_TOOLS=OFF -DGRAPHICS_DISABLED=ON \
    -DDISABLE_ARCHIVE=ON -DDISABLE_CURL=ON -DDISABLE_TIFF=ON -DENABLE_PRECOMPILED_HEADERS=OFF -DENABLE_NINJA_POOL=OFF
"$CMAKE" --build "$ocr/tess-build" --parallel "$BUILD_JOBS" --target tesseract

mkdir -p "$PKG/tools" "$PKG/resources/tessdata" "$PKG/licenses" "$PKG/sources/ffmpeg"
cp "$ocr/tess-build/bin/tesseract" "$PKG/tools/"
cp "$DOWNLOADS/eng.traineddata" "$PKG/resources/tessdata/"
cp "$ocr/$lept/leptonica-license.txt" "$PKG/licenses/leptonica.txt"
cp "$ocr/$tess/LICENSE" "$PKG/licenses/tesseract-Apache-2.0.txt"
cat > "$PKG/licenses/models.txt" <<'NOTICE'
The English Whisper model (ggml-small.en-q5_1.bin) is distributed by the
whisper.cpp project at https://huggingface.co/ggerganov/whisper.cpp.
OpenAI publishes Whisper model weights under the MIT license.

The English traineddata file is from https://github.com/tesseract-ocr/tessdata_fast
release 4.1.0, distributed under Apache License 2.0. Its license text is included
as tesseract-Apache-2.0.txt.
NOTICE

archives=("$FFMPEG_ARCHIVES/"{ffmpeg-8.1.4.tar.xz,lame_3.100.orig.tar.gz,libogg-1.3.6.tar.gz,libvorbis-1.3.7.tar.xz})
# FFmpeg configures in-tree. Isolate its object files when the sources,
# build options or cross-compiler wrappers change.
key=$(shasum -a 256 Linux/Desktop/build-ffmpeg-amd64.sh "$CC" "$AR" "$RANLIB" "${archives[@]}" |
    shasum -a 256 | cut -c 1-16)
ffmpeg="$WORK/ffmpeg/$key"
if [[ ! -x "$ffmpeg/ffmpeg-8.1.4/ffmpeg" || ! -f "$ffmpeg/complete" ]]; then
    bash Linux/Desktop/build-ffmpeg-amd64.sh "$FFMPEG_ARCHIVES" "$ffmpeg"
    touch "$ffmpeg/complete"
fi
cp "$ffmpeg/ffmpeg-8.1.4/ffmpeg" "$PKG/tools/"
cp "${archives[@]}" "$PKG/sources/ffmpeg/"
cp Linux/Desktop/build-ffmpeg-amd64.sh "$PKG/sources/"
cp "$ffmpeg/ffmpeg-8.1.4/COPYING.LGPLv2.1" "$PKG/licenses/ffmpeg-LGPL-2.1.txt"
cp "$ffmpeg/lame-3.100/COPYING" "$PKG/licenses/lame-copying.txt"
cp "$ffmpeg/lame-3.100/LICENSE" "$PKG/licenses/lame-license.txt"
cp "$ffmpeg/libogg-1.3.6/COPYING" "$PKG/licenses/ogg.txt"
cp "$ffmpeg/libvorbis-1.3.7/COPYING" "$PKG/licenses/vorbis.txt"
