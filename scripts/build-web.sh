#!/bin/bash
# Build the editor once, independently of native media helpers.
set -euo pipefail
cd "$(dirname "$0")/.."
target=wasm32-unknown-unknown
version=$(awk '/^name = "wasm-bindgen"$/ {getline; gsub(/"/, "", $3); print $3; exit}' Cargo.lock)
if [[ "$(wasm-bindgen --version 2>/dev/null || true)" != "wasm-bindgen $version" ]]; then
    echo "Install the matching CLI with cargo install wasm-bindgen-cli --locked --version $version" >&2
    exit 1
fi
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build --locked --release --target "$target" -p quill_web
mkdir -p dist
out=$(mktemp -d dist/.editor.XXXXXX)
trap 'rm -rf "$out"' EXIT
mkdir -p "$out/locales"
# Keep Rust function names in the Cargo artifact for debugging, outside the served module.
wasm-bindgen --target web --no-typescript --remove-name-section --remove-producers-section \
    --out-dir "$out" "$CARGO_TARGET_DIR/$target/release/quill_web.wasm"
cp crates/quill_web/site/* crates/quill/assets/power-word-quill.svg LICENSE.md "$out/"
# Bundle the same in-page controls as the server without extra startup requests.
shared=crates/quill_server/web
cat "$shared/confirm.js" "$shared/player.js" crates/quill_web/site/reader.js > "$out/reader.js"
cat crates/quill_web/site/reader.css "$shared/controls.css" > "$out/reader.css"
cp crates/quill/locales/*.json "$out/locales/"
python3 scripts/package-rust-licenses.py "$out/licenses" "$target"
cp vendor/gpui/assets/fonts/ibm-plex-sans/license.txt "$out/licenses/IBM-Plex-Sans.txt"
cp vendor/gpui/LICENSE-APACHE "$out/licenses/GPUI.txt"
python3 scripts/package-web.py "$out"
mkdir -p dist/web
cp -R "$out/." dist/web/
echo "Serve the browser app with python3 -m http.server 8000 --bind 127.0.0.1 --directory dist/web"
