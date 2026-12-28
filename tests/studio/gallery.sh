#!/usr/bin/env bash
# Hidden-window GPUI smoke test. Run from the repository root on macOS.
set -euo pipefail
if (( $# > 1 )); then
    echo "Usage: bash tests/studio/gallery.sh [approved-baseline-directory]" >&2
    exit 2
fi
if [[ $(uname -s) != Darwin ]]; then
    echo "The native gallery comparison currently runs on macOS." >&2
    exit 2
fi
if (( $# == 1 )) && [[ ! -d $1 ]]; then
    echo "The requested baseline directory is missing." >&2
    exit 2
fi

unset PWQ_GALLERY_SNAPSHOTS PWQ_GALLERY_BASELINE
mkdir -p dist/gallery
run=$(mktemp -d dist/gallery/run.XXXXXXXX)
echo "Gallery output in $run"
gallery=(cargo run --locked -j 2 -p quill_gallery --features screenshots -- --check)
if (( $# == 1 )); then
    baseline=$1
else
    baseline=$run/baseline
    PWQ_GALLERY_SNAPSHOTS="$baseline" "${gallery[@]}"
fi
PWQ_GALLERY_SNAPSHOTS="$run/current" PWQ_GALLERY_BASELINE="$baseline" "${gallery[@]}"
for scene in dark-100 light-125 graph-contrast-125; do
    test -s "$run/current/$scene.png"
done

# Make sure two visibly different frames fail the comparison. The real
# baseline remains read-only, including when it came from an earlier commit.
mkdir "$run/mismatch"
cp "$run/current/light-125.png" "$run/mismatch/dark-100.png"
if PWQ_GALLERY_SNAPSHOTS="$run/rejected" PWQ_GALLERY_BASELINE="$run/mismatch" \
    "${gallery[@]}" > "$run/negative.log" 2>&1; then
    echo "Gallery failed to detect a changed frame." >&2
    exit 1
fi
grep -q 'pixels changed in dark-100.png' "$run/negative.log" || {
    cat "$run/negative.log" >&2
    exit 1
}
echo "Gallery matched all three frames and detected the deliberately changed baseline."
