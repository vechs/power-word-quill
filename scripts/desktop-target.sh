#!/bin/bash
# Metal's GPUI build script caches an absolute source path. Moving an
# archive or sharing a cache with another checkout must select a new target.
set -euo pipefail
source scripts/downloads.sh
digest=$(pwd -P | "${sha256[@]}")
printf '.build/gpui-desktop/%s\n' "${digest:0:24}"
