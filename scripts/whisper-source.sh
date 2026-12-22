# Sourced by the package builds and the standalone macOS microphone check.
source scripts/downloads.sh
DOWNLOADS=$PWD/.build
version=1.9.6
export WHISPER_SOURCE="$DOWNLOADS/whisper-$version"
export WHISPER_MODEL="$DOWNLOADS/ggml-small.en-q5_1.bin"
fetch "whisper-$version.tar.gz" "https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v$version" \
    7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445
fetch "${WHISPER_MODEL##*/}" https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-small.en-q5_1.bin \
    bfdff4894dcb76bbf647d56263ea2a96645423f1669176f4844a1bf8e478ad30
unpack "whisper-$version.tar.gz" "$WHISPER_SOURCE"
