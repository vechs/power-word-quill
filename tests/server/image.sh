#!/usr/bin/env bash
# Exercise the packaged programs with no credentials or network access.
set -euo pipefail
engine=${CONTAINER_ENGINE:-docker}
image="pwq-$1:test-$2"
test "$("$engine" image inspect --format '{{.Os}}/{{.Architecture}}' "$image")" = "linux/$2"
test "$("$engine" image inspect --format '{{.Config.User}}' "$image")" = 10001:10001
if [[ -n ${PWQ_EXPECTED_COMPATIBILITY:-} ]]; then
    manifest=$("$engine" run --rm --network none --entrypoint cat "$image" /usr/share/pwq/compatibility.json)
    test "$manifest" = "$PWQ_EXPECTED_COMPATIBILITY"
fi
case "$1" in
    server)
        expected=PWQ_DATABASE_URL
        # Verify the default points at the exact portal tested before packaging.
        # A server can still start with just the embedded classic interface.
        # shellcheck disable=SC2016 # Evaluate PWQ_PORTAL_DIR inside the container.
        (cd dist/hybrid && sha256sum ./licenses.json ./*.js ./*.css ./*.wasm ./*.br) |
            "$engine" run --rm -i --network none --entrypoint sh "$image" -ec '
                cd "${PWQ_PORTAL_DIR:?missing hybrid portal}"
                sha256sum -c -
            '
        ;;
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
