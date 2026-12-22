#!/bin/bash
# Print the workspace mappings and the exact, target-specific native cache inputs.
# Scripts run from the repository root. Never cache all of .build, dist or $HOME.
set -euo pipefail
case "$1" in
    macos-arm64)
        cat <<'PLAN'
workspaces<<END
Desktop -> ../.build/gpui-mac
Desktop -> ../.build/gpui-desktop
Backend -> ../.build/rust
END
native<<END
.build/native/libCallWhisper.dylib
.build/ffmpeg-sources
.build/ffmpeg/*/config.sha256
.build/ffmpeg/*/ffmpeg-*/ffmpeg
.build/ffmpeg/*/ffmpeg-*/COPYING.LGPLv2.1
.build/ffmpeg/*/lame-*/COPYING
.build/ffmpeg/*/lame-*/LICENSE
.build/ffmpeg/*/libogg-*/COPYING
.build/ffmpeg/*/libvorbis-*/COPYING
END
PLAN
        ;;
    linux-amd64|linux-arm64)
        cat <<PLAN
workspaces=Desktop -> ../.build/$1/desktop-target
native<<END
.build/linux-downloads
.build/$1/whisper/libCallWhisper.so
END
PLAN
        ;;
    windows-amd64|windows-arm64)
        base=".build/$1"
        cat <<PLAN
workspaces=Desktop -> ../$base/rust
native<<END
$base/native/Release/CallWhisper.dll
$base/native/Release/CallWhisper.lib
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
