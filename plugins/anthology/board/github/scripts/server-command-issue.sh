#!/usr/bin/env bash
# Opens one issue "Run after merge: <PR title>" for a merged pull request that carries the
# needs:server-command label, and leaves one comment on the PR that links to it.
#
# Input (environment): GITHUB_REPOSITORY (owner/name), PR_NUMBER, PR_TITLE and PR_BODY (untrusted
# text: they are only read as data and sent to the API as plain fields), MERGED_BY (the login of
# the user who merged; empty when unknown), GITHUB_SERVER_URL (optional), and a gh login
# (GH_TOKEN). A second run for the same PR opens nothing: the comment on the PR is the record.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}
pr=${PR_NUMBER:?PR_NUMBER is not set}
case $pr in
    '' | *[!0-9]*)
        echo "server-command-issue: PR_NUMBER is not a number" >&2
        exit 2
        ;;
esac
server=${GITHUB_SERVER_URL:-https://github.com}
pr_url="$server/$repo/pull/$pr"
merged_by=${MERGED_BY:-}

marker='<!-- anthology-board -->'
done_marker='<!-- anthology-board:server-command-issue -->'

comments=$(gh api --paginate "repos/$repo/issues/$pr/comments" --jq '.[].body')
if grep -Fq -- "$done_marker" <<<"$comments"; then
    echo "#$pr already has its post-merge issue"
    exit 0
fi

steps=$(printf '%s\n' "${PR_BODY:-}" | bash "$here/deployment-steps.sh")
if [ -z "$steps" ]; then
    steps='The PR has the needs:server-command label, but its "Deployment steps" section is empty or says None. Read the PR for the command.'
fi

# One line, at most 250 characters, so it fits a GitHub title.
title=$(printf '%s' "${PR_TITLE:-}" | tr '\r\n' '  ')
title="Run after merge: ${title:0:230}"

# The copied steps come last, so an unclosed code fence in them cannot swallow the checkbox.
body="This issue was opened by an automated workflow when PR #$pr was merged.
$marker

Pull request: $pr_url

- [ ] Done, and the check passed

Deployment steps, copied from the pull request:

$steps"

args=(
    -f "title=$title"
    -f "body=$body"
    -f 'labels[]=needs:owner-action'
    -f 'labels[]=needs:server-command'
)
if [ -n "$merged_by" ]; then
    args+=(-f "assignees[]=$merged_by")
fi

number=$(gh api --method POST "repos/$repo/issues" "${args[@]}" --jq '.number')
echo "opened issue #$number for PR #$pr"

note="An automated workflow opened #$number for the command that must run after this merge.
$marker
$done_marker"
gh api --method POST "repos/$repo/issues/$pr/comments" -f "body=$note" >/dev/null
