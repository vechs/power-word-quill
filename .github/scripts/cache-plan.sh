#!/bin/bash
# Print the workspace mappings and the exact, target-specific native cache inputs.
# Scripts run from the repository root. Never cache all of .build, dist or $HOME.
set -euo pipefail
source scripts/downloads.sh
# Changes to profiling, documentation and unrelated packaging scripts must
# not invalidate native builds. Hash every source used by the selected host.
native_sources() {
    local digest
    digest=$("${sha256[@]}" .github/actions/native-libraries/action.yml \
        .github/scripts/{prepare-runner,cache-plan,toolchain-id}.sh \
        adapters/whisper/{CallWhisper.cpp,CallWhisper.h,CMakeLists.txt} "$@" | "${sha256[@]}")
    echo "sources=${digest%% *}"
}
case "$1" in
    macos-arm64)
        native_sources scripts/{downloads,whisper-source,build-mac-whisper,build-ffmpeg}.sh
        echo "workspaces=. -> $(bash scripts/desktop-target.sh)"
        cat <<'PLAN'
native<<END
.build/whisper-adapter/libCallWhisper.dylib
.build/ffmpeg-sources
.build/ffmpeg/*/config.sha256
.build/ffmpeg/*/ffmpeg-*/ffmpeg
.build/ffmpeg/*/ffmpeg-*/ffprobe
.build/ffmpeg/*/ffmpeg-*/COPYING.LGPLv2.1
.build/ffmpeg/*/lame-*/COPYING
.build/ffmpeg/*/lame-*/LICENSE
.build/ffmpeg/*/libogg-*/COPYING
.build/ffmpeg/*/libvorbis-*/COPYING
END
PLAN
        ;;
    linux-amd64|linux-arm64)
        native_sources scripts/{build,downloads,host-tools,whisper-source,build-linux}.sh \
            scripts/linux/*.sh adapters/whisper/split-shaders.py
        cat <<PLAN
workspaces=. -> .build/$1/desktop-target
native<<END
.build/linux-downloads
.build/$1/whisper-adapter/libCallWhisper.so
END
PLAN
        ;;
    windows-amd64|windows-arm64)
        native_sources scripts/build-windows.ps1 adapters/whisper/CallWhisper.def
        base=".build/$1"
        cat <<PLAN
workspaces=. -> $base/rust
native<<END
$base/whisper-adapter/Release/CallWhisper.dll
$base/whisper-adapter/Release/CallWhisper.lib
END
model<<END
$base/whisper.tar.gz
$base/ggml-small.en-q5_1.bin
END
PLAN
        exit 0 ;;
    *) echo "Unknown CI target: $1" >&2; exit 2 ;;
esac
cat <<'PLAN'
model<<END
.build/whisper-*.tar.gz
.build/ggml-small.en-q5_1.bin
END
PLAN
