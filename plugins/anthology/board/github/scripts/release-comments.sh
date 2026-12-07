#!/usr/bin/env bash
# After a release: comment "Released in <tag>" on every pull request merged since the previous tag
# and on the issues those pull requests close, and remove the release:next-batch label from them.
# An item that carries needs:restart also gets a line that asks the owner to restart.
#
# Usage: release-comments.sh TAG   (run inside a full clone: all tags and history)
# Environment: GITHUB_REPOSITORY (owner/name) and a gh login (GH_TOKEN).
#
# The previous tag is the nearest earlier tag of the same series: the characters before the first
# digit of TAG are the series prefix (anthology--v0.6.8 gives anthology--v). A comment carries a
# marker with the tag, so a second run (the tag push and the release event both fire this) adds
# nothing. With no earlier tag in the series nothing is done.
set -euo pipefail

tag=${1:?usage: release-comments.sh TAG}
repo=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}

# A tag name is typed by whoever pushes it. Only plain characters pass; this also rules out
# "-->" inside the marker comment and an option-like first character.
if ! [[ $tag =~ ^[A-Za-z0-9._+/-]+$ ]] || [[ $tag == -* ]]; then
    echo "release-comments: unusual tag name, nothing done" >&2
    exit 2
fi
if ! [[ $repo =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]]; then
    echo "release-comments: GITHUB_REPOSITORY is not owner/name" >&2
    exit 2
fi

if ! git rev-parse -q --verify "refs/tags/$tag^{commit}" >/dev/null; then
    echo "release-comments: tag $tag is not in this clone" >&2
    exit 2
fi

prefix=${tag%%[0-9]*}
prev=$(git describe --tags --abbrev=0 --match "${prefix}*" "refs/tags/$tag^" 2>/dev/null || true)
if [ -z "$prev" ]; then
    echo "no earlier tag in the series of $tag; nothing to do"
    exit 0
fi
echo "release $tag, since $prev"

marker='<!-- anthology-board -->'
tag_marker="<!-- anthology-board:released:$tag -->"

prs=""
while read -r sha; do
    [ -n "$sha" ] || continue
    found=$(gh api "repos/$repo/commits/$sha/pulls" --jq '.[] | select(.merged_at != null) | .number')
    prs="$prs
$found"
done < <(git rev-list "refs/tags/$prev..refs/tags/$tag")
prs=$(printf '%s\n' "$prs" | sed '/^$/d' | sort -un)

if [ -z "$prs" ]; then
    echo "no merged pull requests in $prev..$tag"
    exit 0
fi

items=""
for pr in $prs; do
    # Only issues of this repo count: a "closes other/repo#5" must not comment on our #5.
    # shellcheck disable=SC2016 # $i is a jq variable, not a shell one
    closed=$(gh pr view "$pr" --repo "$repo" --json closingIssuesReferences \
        --jq '.closingIssuesReferences[] | select(. as $i | $i.url | endswith("/'"$repo"'/issues/" + ($i.number | tostring))) | .number')
    items="$items
$pr
$closed"
done
items=$(printf '%s\n' "$items" | sed '/^$/d' | sort -un)

failures=0
comment_on() {
    local item=$1 labels comments text
    # The function runs as an `if` condition, where `set -e` is off: each gh call checks itself.
    labels=$(gh api "repos/$repo/issues/$item" --jq '.labels[].name') || return 1
    comments=$(gh api --paginate "repos/$repo/issues/$item/comments" --jq '.[].body') || return 1

    if grep -Fq -- "$tag_marker" <<<"$comments"; then
        echo "#$item already has its comment for $tag"
    else
        text="Released in $tag"
        if grep -Fxq -- 'needs:restart' <<<"$labels"; then
            text="$text

Owner: this change is active only after you restart Claude Code. Please restart it."
        fi
        text="$text

An automated workflow wrote this comment.
$marker
$tag_marker"
        gh api --method POST "repos/$repo/issues/$item/comments" -f "body=$text" >/dev/null || return 1
        echo "commented on #$item"
    fi

    if grep -Fxq -- 'release:next-batch' <<<"$labels"; then
        gh api --method DELETE "repos/$repo/issues/$item/labels/release%3Anext-batch" >/dev/null || return 1
        echo "removed release:next-batch from #$item"
    fi
}

for item in $items; do
    if ! comment_on "$item"; then
        echo "release-comments: failed on #$item" >&2
        failures=$((failures + 1))
    fi
done

[ "$failures" -eq 0 ]
