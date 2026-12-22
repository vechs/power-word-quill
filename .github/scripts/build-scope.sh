#!/bin/bash
# Only release a version tag on the exact head of an open, same-repository PR.
# GITHUB_SHA points to GitHub's synthetic merge commit for this event.
set -euo pipefail
[[ $GITHUB_EVENT_NAME == pull_request && ${GITHUB_BASE_REF:-} == main ]] || exit 0
[[ $(git rev-parse HEAD) == "$PR_HEAD" ]] || exit 1

# A rerun can carry an old event after the PR was updated, closed or retargeted.
current=$(gh api "repos/$GITHUB_REPOSITORY/pulls/$PR_NUMBER" \
    --jq '[.state, .base.ref, .head.repo.full_name, .head.sha] | join(" ")')
[[ $current == "open main $GITHUB_REPOSITORY $PR_HEAD" ]] || exit 0

version=$(python3 scripts/release-version.py)
[[ $version =~ ^[0-9]+[.][0-9]+[.][0-9]+$ ]] || exit 1
ref="refs/tags/$version"
if [[ $(git rev-parse -q --verify "$ref^{commit}" || :) != "$PR_HEAD" ]]; then
    echo 'waiting=true'
    exit 0
fi

# Reopening a PR or rerunning its checks must not recreate an existing release.
published=$(gh api --paginate "repos/$GITHUB_REPOSITORY/releases?per_page=100" --jq '.[].tag_name')
if grep -Fxq "$version" <<< "$published"; then
    echo "$version already has a release. Skipping the build." >&2
    exit 0
fi
echo "version=$version"
echo "tag_object=$(git rev-parse "$ref")"
