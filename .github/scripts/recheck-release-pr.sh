#!/bin/bash
set -euo pipefail
repo="repos/$GITHUB_REPOSITORY"
sha=$(git rev-parse HEAD)
version=$(python3 scripts/release-version.py)
[[ $GITHUB_REF_NAME == "$version" ]] || exit 0

# Only the latest PR run on this exact commit can be waiting for this tag.
# If the tag came first, the future PR run will find it at checkout.
runs=$(gh api "$repo/actions/workflows/desktop-release.yml/runs?event=pull_request&head_sha=$sha")
match=$(jq -r --arg sha "$sha" '
    [.workflow_runs[] | select(.head_sha == $sha) | . as $run
     | .pull_requests[] | select(.base.ref == "main" and .head.sha == $sha)
     | {run: $run.id, pr: .number}]
    | max_by(.run) // empty | [.run, .pr] | @tsv' <<< "$runs")
[[ -n $match ]] || exit 0
read -r run number <<< "$match"

# If a tag races with checkout, wait only for the eligibility decision.
# A skipped marker means the PR already took the build path.
for _ in {1..12}; do
    state=$(gh api "$repo/actions/runs/$run" --jq '.conclusion // .status')
    [[ $state == success || $state == in_progress ]] || exit 0
    jobs=$(gh api "$repo/actions/runs/$run/jobs?filter=latest")
    marker=$(jq -r '.jobs[].steps[]? | select(.name == "Waiting for release tag") | .conclusion' <<< "$jobs")
    [[ $marker != skipped ]] || exit 0
    if [[ $state == success ]]; then
        [[ $marker == success ]] || exit 0
        current=$(gh api "$repo/pulls/$number" --jq '[.state, .base.ref, .head.repo.full_name, .head.sha] | join(" ")')
        [[ $current == "open main $GITHUB_REPOSITORY $sha" ]] || exit 0
        gh api --method POST "$repo/actions/runs/$run/rerun"
        exit 0
    fi
    sleep 5
done
echo "::warning::PR check still running. If it skipped the build, rerun Desktop release on PR #$number."
