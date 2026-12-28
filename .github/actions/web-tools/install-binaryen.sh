#!/bin/bash
# Ubuntu 24.04's wasm-opt 108 breaks the wasm-bindgen externref table at startup.
# Both portal workflows use the same verified x86-64 Linux build.
set -euo pipefail
version=133
digest=2dc9c7813f5375db93d96ead4b78222fcc3e2677bbb832297af4797782a37489
root="$(mktemp -d "$RUNNER_TEMP/binaryen.XXXXXXXX")"
archive="$root/binaryen.tar.gz"
curl --fail --silent --show-error --location --retry 3 --output "$archive" \
    "https://github.com/WebAssembly/binaryen/releases/download/version_$version/binaryen-version_$version-x86_64-linux.tar.gz"
echo "$digest  $archive" | sha256sum --check
tar -xzf "$archive" -C "$root" --strip-components=2 "binaryen-version_$version/bin/wasm-opt"
"$root/wasm-opt" --version
echo "$root" >> "$GITHUB_PATH"
