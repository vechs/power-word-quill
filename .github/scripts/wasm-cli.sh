#!/bin/bash
# Only this executable is shared between trusted main builds and releases.
set -euo pipefail
root="$GITHUB_WORKSPACE/.build/wasm-cli"
version=${1:?missing wasm-bindgen version}
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
if [[ "$("$root/bin/wasm-bindgen" --version 2>/dev/null || true)" != "wasm-bindgen $version" ]]; then
    cargo install --locked --root "$root" --bin wasm-bindgen --force wasm-bindgen-cli --version "=$version"
fi
test "$("$root/bin/wasm-bindgen" --version)" = "wasm-bindgen $version"
echo "$root/bin" >> "$GITHUB_PATH"
