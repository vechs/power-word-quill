#!/usr/bin/env bash
# Exercise the packaged programs with no credentials or network access.
set -euo pipefail
engine=${CONTAINER_ENGINE:-docker}
image="pwq-$1:test-$2"
test "$("$engine" image inspect --format '{{.Os}}/{{.Architecture}}' "$image")" = "linux/$2"
test "$("$engine" image inspect --format '{{.Config.User}}' "$image")" = 10001:10001
case "$1" in
    server) expected=PWQ_DATABASE_URL ;;
    worker)
        expected=PWQ_WORKER_TOKEN
        "$engine" run --rm --network none --entrypoint ffmpeg "$image" -version
        "$engine" run --rm --network none --entrypoint whisper-cli "$image" --help
        ;;
    *) exit 1 ;;
esac
if output=$("$engine" run --rm --network none "$image" 2>&1); then
    echo "Unexpected startup without configuration" >&2
    exit 1
fi
grep -F "$expected" <<< "$output"
