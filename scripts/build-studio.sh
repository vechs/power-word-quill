#!/bin/bash
# Local experiment only. Keep the shipping browser bundle completely separate.
set -euo pipefail
cd "$(dirname "$0")/.."
target=wasm32-unknown-unknown
version=$(awk '/^name = "wasm-bindgen"$/ {getline; gsub(/"/, "", $3); print $3; exit}' Cargo.lock)
if [[ "$(wasm-bindgen --version 2>/dev/null || true)" != "wasm-bindgen $version" ]]; then
    echo "Install the matching CLI with cargo install wasm-bindgen-cli --locked --version $version" >&2
    exit 1
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-.build/studio}"
features=()
profile=release
out=dist/studio
case "${1:-}" in
    --portal) profile=studio-small; out=dist/portal; features=(--features portal) ;;
    --small) profile=studio-small; out=dist/studio-small ;;
    --oz) profile=studio-small; out=dist/studio-oz ;;
    "") ;;
    *) echo "Usage: $0 [--small|--oz|--portal]" >&2; exit 2 ;;
esac
cargo build --locked ${features[@]+"${features[@]}"} --profile "$profile" -p quill_studio --lib --target "$target"
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
    --out-dir "$out" "$CARGO_TARGET_DIR/$target/$profile/quill_studio.wasm"
if [[ "${1:-}" == --oz || ${1:-} == --portal ]]; then
    wasm-opt -Oz --enable-bulk-memory --enable-sign-ext --enable-mutable-globals \
        --enable-nontrapping-float-to-int --enable-reference-types --enable-multivalue \
        "$out/quill_studio_bg.wasm" -o "$out/quill_studio_bg.wasm"
fi
if [[ ${1:-} == --portal ]]; then
    cp crates/quill_studio/site/{portal.css,portal.js,drawable.js,account-host.js,notebook-host.js,session-host.js} "$out/"
    cp crates/quill_server/web/microphone-io.js "$out/"
    node scripts/compress-portal.mjs "$out"
    echo "Restart the server with PWQ_PORTAL_DIR=$PWD/$out"
    exit 0
fi
cp crates/quill_studio/site/{studio.css,studio.js,index.html} crates/quill_server/web/demo/lantern-coast.json \
    crates/quill/assets/power-word-quill.svg "$out/"
echo "Preview with python3 -m http.server 8000 --bind 127.0.0.1 --directory $out"
