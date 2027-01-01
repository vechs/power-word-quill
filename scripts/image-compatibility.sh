#!/usr/bin/env bash
# Emit one compact, public image manifest from the same source as PWQ Server.
set -euo pipefail
cd "$(dirname "$0")/.."
jq -ce --arg revision "${PWQ_BUILD_REVISION:-}" --arg release "${PWQ_RELEASE_TAG:-}" '
  .desktop.requires_api as $desktop | .android.requires_api as $android |
  select(.schema == 1 and
    (.server.apis | index($desktop) != null and index($android) != null) and
    ([$desktop, $android] | all(type == "number" and . >= 1 and . == floor))) |
  ($release | if . == "" then null else . end) as $tag |
  .server.revision=($revision | if . == "" then null else . end) |
  .server.release=$tag | .desktop.release=$tag | .android.release=$tag
' crates/quill_server/src/compatibility.json
