#!/bin/bash
# Also used before the release build to exercise the microphone pipeline in CI.
set -euo pipefail
cd "$(dirname "$0")/.."
unset MACOSX_DEPLOYMENT_TARGET
if [[ -z ${WHISPER_SOURCE:-} ]]; then
    source scripts/whisper-source.sh
fi
build="$PWD/.build"
if [[ ${PWQ_NATIVE_CACHE_HIT:-} == true && -s "$build/whisper-adapter/libCallWhisper.dylib" ]]; then
    exit 0
fi
upstream=$WHISPER_SOURCE
CMAKE=${CMAKE:-cmake}
"$CMAKE" -S adapters/whisper -B "$build/whisper-adapter" -DWHISPER_SOURCE="$upstream" \
    -DCMAKE_C_FLAGS_RELEASE="-O3 -DNDEBUG -mcpu=apple-m1" \
    -DCMAKE_CXX_FLAGS_RELEASE="-O3 -DNDEBUG -mcpu=apple-m1" \
    -DCMAKE_INTERPROCEDURAL_OPTIMIZATION_RELEASE=ON \
    -DCMAKE_BUILD_TYPE=Release -DCMAKE_OSX_ARCHITECTURES=arm64 -DCMAKE_OSX_DEPLOYMENT_TARGET=15.0
"$CMAKE" --build "$build/whisper-adapter" --parallel "${BUILD_JOBS:-8}"
