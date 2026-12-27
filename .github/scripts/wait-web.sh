#!/bin/bash
# Only inspect this workflow run. A failed-jobs retry may reuse the browser
# editor produced by an earlier successful attempt of this same commit.
set -euo pipefail
run="repos/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID"
# Keep API calls bounded across all five runners, even if the editor takes
# its full 45 minutes. Retry transient request failures independently.
query() {
    local response delay
    for delay in 2 4 8; do
        if response=$(gh api "$run/$1" --jq "$2"); then
            printf '%s' "${response//$'\r'/}"
            return 0
        fi
        sleep "$delay"
    done
    return 1
}
for ((poll=0; poll<100; poll++)); do
    state=$(query "jobs?filter=latest&per_page=100" \
        '.jobs[] | select(.name == "Prepare shared browser editor") | (.conclusion // .status)')
    case "$state" in
        queued|in_progress|waiting|pending|requested) ;;
        success|'')
            # The job list from a partial rerun may omit the producer.
            # Wait for the completed upload to become visible as well.
            if [[ "$state" == success || "$GITHUB_RUN_ATTEMPT" -gt 1 ]]; then
                artifact=$(query "artifacts?name=web-editor" \
                    '.artifacts[] | select(.name == "web-editor") | if .expired then "expired" else .id end')
                if [[ "$artifact" =~ ^[0-9]+$ ]]; then exit 0; fi
                if [[ "$artifact" == expired ]]; then
                    echo "The editor artifact expired. Rerun all jobs for this release." >&2
                    exit 1
                fi
            fi
            ;;
        *) echo "Browser editor job ended with status: $state" >&2; exit 1 ;;
    esac
    if ((poll < 15)); then sleep 10; else sleep 30; fi
done
echo "Timed out waiting for this run's browser editor" >&2
exit 1
