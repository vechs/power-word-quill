#!/bin/bash
# The workflow filters tag creations. Resolve annotated tags to commits and
# require the tagged revision to be in the fetched history of main.
set -euo pipefail
[[ $GITHUB_EVENT_NAME == push && $GITHUB_REF == refs/tags/* ]] || exit 0
version=${GITHUB_REF#refs/tags/}
[[ $version =~ ^[0-9]+[.][0-9]+[.][0-9]+$ ]] || exit 0
commit=$(git rev-parse --verify "$GITHUB_SHA^{commit}")
[[ $(git rev-parse HEAD) == "$commit" ]]
tag_object=$(git rev-parse --verify "$GITHUB_REF")
if [[ $(git rev-parse "$GITHUB_REF^{commit}") != "$commit" ]]; then
    echo "The tag has moved since this push." >&2
    exit 1
fi
main=$(git rev-parse --verify 'refs/remotes/origin/main^{commit}')
if ! git merge-base --is-ancestor "$commit" "$main"; then
    echo "Skipping $version because its commit is outside main." >&2
    exit 0
fi

# Re-running the workflow should never rebuild a published release.
published=$(gh api --paginate "repos/$GITHUB_REPOSITORY/releases?per_page=100" --jq '.[].tag_name')
if grep -Fxq "$version" <<< "$published"; then
    echo "$version already has a release. Skipping the build." >&2
    exit 0
fi
echo "version=$version"
echo "commit=$commit"
echo "tag_object=$tag_object"
