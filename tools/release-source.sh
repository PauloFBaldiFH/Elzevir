#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Run on the triggering checkout, with tag history available for manual retries.
set -euo pipefail
event=$1 ref=$2 tag=$3
[[ ${#tag} -le 40 && "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z-]+(\.[0-9A-Za-z-]+)*)?$ ]] ||
    { echo 'Invalid release tag' >&2; exit 1; }
commit=$(git rev-parse --verify "refs/tags/$tag^{commit}")
case "$event" in
    push)
        [[ "$ref" == "refs/tags/$tag" && "$commit" == "$(git rev-parse HEAD)" ]]
        ;;
    workflow_dispatch)
        [[ "$ref" == refs/heads/main && "$tag" == *-* ]] ||
            { echo 'Retry a prerelease from main only' >&2; exit 1; }
        git merge-base --is-ancestor "$commit" HEAD ||
            { echo 'The tagged commit must be on main' >&2; exit 1; }
        ;;
    *) exit 1 ;;
esac
printf 'tag=%s\ncommit=%s\n' "$tag" "$commit"
