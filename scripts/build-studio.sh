#!/bin/bash
# The server image packages --hybrid. Keep the standalone recording editor separate.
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
    --hybrid) profile=studio-small; out=dist/hybrid; features=(--no-default-features --features hybrid) ;;
    --portal) profile=studio-small; out=dist/portal; features=(--features portal) ;;
    --small) profile=studio-small; out=dist/studio-small ;;
    --oz) profile=studio-small; out=dist/studio-oz ;;
    "") ;;
    *) echo "Usage: $0 [--small|--oz|--portal|--hybrid]" >&2; exit 2 ;;
esac
mkdir -p "$out"
cargo build --locked ${features[@]+"${features[@]}"} --profile "$profile" -p quill_studio --lib --target "$target"
optimise=()
if [[ "$profile" == studio-small && "$out" != dist/studio-small ]]; then
    optimise=(--optimise)
fi
python3 scripts/wasm_products.py "$CARGO_TARGET_DIR/$target/$profile/quill_studio.wasm" "$out" ${optimise[@]+"${optimise[@]}"}
if [[ ${1:-} == --portal || ${1:-} == --hybrid ]]; then
    cp crates/quill_studio/site/{portal.js,drawable.js,account-host.js,notebook-host.js,session-host.js} "$out/"
    cargo run --locked --quiet -p quill_design --example portal_css > "$out/portal.css"
    cat crates/quill_studio/site/portal.css >> "$out/portal.css"
    cp crates/quill_server/web/microphone-io.js "$out/"
    if [[ ${1:-} == --hybrid ]]; then
        # Drop obsolete generated files on incremental builds too.
        rm -f "$out"/{graph-host.js,quill_graph.js,quill_graph_bg.wasm}{,.br}
        cp crates/quill_studio/site/{graph-svg,graph-pan}.js "$out/"
        cat crates/quill_studio/site/{hybrid,board,graph,journal,timeline,sessions-toolbar,sessions-rows,sessions-tools}.css >> "$out/portal.css"
    fi
    cat crates/quill_studio/site/{preferences,preferences-theme,preferences-controls,accounts,wizard,notebook,campaign}.css >> "$out/portal.css"
    python3 scripts/package-rust-licenses.py "$1" "$out/licenses.json"
    node scripts/compress-portal.mjs "$out"
    echo "Restart the server with PWQ_PORTAL_DIR=$PWD/$out"
    exit 0
fi
cp crates/quill_studio/site/{studio.css,studio.js,index.html} crates/quill_server/web/demo/lantern-coast.json \
    crates/quill/assets/power-word-quill.svg "$out/"
echo "Preview with python3 -m http.server 8000 --bind 127.0.0.1 --directory $out"
