# Sourced by the package builds and the standalone macOS microphone check.
source scripts/downloads.sh
DOWNLOADS=$PWD/.build
version=1.9.6
export WHISPER_SOURCE="$DOWNLOADS/whisper-$version"
model_plan=$(python3 scripts/whisper-models.py)
fetch "whisper-$version.tar.gz" "https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v$version" \
    7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445
while read -r filename url digest; do
    fetch "$filename" "$url" "$digest"
done <<< "$model_plan"
unpack "whisper-$version.tar.gz" "$WHISPER_SOURCE"
