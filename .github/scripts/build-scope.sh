#!/bin/bash
# Tags, PRs and manual builds always exercise all targets. Warm the default
# branch's caches when build inputs change, including multi-commit pushes.
set -euo pipefail
if [[ $GITHUB_EVENT_NAME == push && $GITHUB_REF == refs/heads/main ]] &&
   git rev-parse --verify -q "${BEFORE}^{commit}" >/dev/null &&
   git diff --quiet "$BEFORE" "$GITHUB_SHA" -- \
       '.github/workflows/desktop-release.yml' '.github/scripts' scripts \
       '*/Cargo.lock' '*/Cargo.toml' '.cargo' '*/.cargo' '*/build.rs' \
       vendor/gpui Native; then
    echo 'build=false'
else
    echo 'build=true'
fi
