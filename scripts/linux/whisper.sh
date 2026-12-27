#!/bin/bash
set -euo pipefail
source scripts/downloads.sh
spirv=SPIRV-Headers-1.4.341.0
fetch "$spirv.tar.gz" https://codeload.github.com/KhronosGroup/SPIRV-Headers/tar.gz/refs/tags/vulkan-sdk-1.4.341.0 \
    cab0a654c4917e16367483296b44cdb1d614e3120c721beafcd37e3a8580486c
unpack "$spirv.tar.gz" "$WORK/$spirv"
if [[ ${PWQ_NATIVE_CACHE_HIT:-} != true || ! -s "$WORK/whisper-adapter/libCallWhisper.so" ]]; then
    cross=(-G Ninja -DCMAKE_SYSTEM_NAME=Linux -DCMAKE_SYSTEM_PROCESSOR="$MACHINE"
        -DCMAKE_C_COMPILER="$CC" -DCMAKE_CXX_COMPILER="$CXX" -DCMAKE_AR="$AR" -DCMAKE_RANLIB="$RANLIB")
    unset CC CXX AR RANLIB
    "$CMAKE" -S "$WORK/$spirv" -B "$WORK/spirv-build" "${cross[@]}" -DCMAKE_INSTALL_PREFIX="$WORK/spirv" \
        -DSPIRV_HEADERS_ENABLE_TESTS=OFF
    "$CMAKE" --install "$WORK/spirv-build"
    # Keep the link path stable across staging directories.
    ln -sf "$WORK/dynamic-libs/libvulkan.so" "$WORK/libvulkan.so.1"
    "$CMAKE" -S adapters/whisper -B "$WORK/whisper-adapter" "${cross[@]}" \
        -DCMAKE_BUILD_TYPE=Release -DWHISPER_SOURCE="$WHISPER_SOURCE" \
        -DCMAKE_PREFIX_PATH="$WORK/spirv" -DCMAKE_CXX_FLAGS="-isystem $WORK/spirv/include" \
        -DVulkan_INCLUDE_DIR="$WORK/vulkan-include" -DVulkan_LIBRARY="$WORK/libvulkan.so.1" \
        -DVulkan_GLSLC_EXECUTABLE="$(command -v glslc)" -DGGML_VULKAN=ON -DGGML_OPENMP=OFF \
        -DCMAKE_BUILD_WITH_INSTALL_RPATH=ON "-DCMAKE_INSTALL_RPATH=\$ORIGIN" -DCMAKE_SHARED_LINKER_FLAGS=-Wl,-s
    "$CMAKE" --build "$WORK/whisper-adapter" --target CallWhisper --parallel "$BUILD_JOBS"
fi

if [[ ${PWQ_PREPARE_NATIVE:-} == 1 ]]; then exit 0; fi
cp "$WORK/whisper-adapter/libCallWhisper.so" "$PKG/lib/"
cp "$WHISPER_SOURCE/LICENSE" "$PKG/licenses/whisper-cpp.txt"
cat "$WORK/$spirv"/{LICENSE,LICENSES/*.txt} > "$PKG/licenses/spirv-headers.txt"
python3 scripts/whisper-models.py --stage "$PWD/.build" "$PKG/models"
