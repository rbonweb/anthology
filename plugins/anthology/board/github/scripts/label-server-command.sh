#!/usr/bin/env bash
# Adds the needs:server-command label to a pull request when its "Deployment steps" section holds
# a command, and removes it when the section is None, empty or missing.
#
# Input (environment): GITHUB_REPOSITORY (owner/name), PR_NUMBER, PR_BODY (untrusted text; it is
# only read as data), and a gh login (GH_TOKEN). It changes nothing when the label is already right.
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
repo=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}
pr=${PR_NUMBER:?PR_NUMBER is not set}
case $pr in
    '' | *[!0-9]*)
        echo "label-server-command: PR_NUMBER is not a number" >&2
        exit 2
        ;;
esac

label='needs:server-command'

steps=$(printf '%s\n' "${PR_BODY:-}" | bash "$here/deployment-steps.sh")
current=$(gh api "repos/$repo/issues/$pr" --jq '.labels[].name')

has_label=0
if grep -Fxq -- "$label" <<<"$current"; then
    has_label=1
fi

if [ -n "$steps" ] && [ "$has_label" -eq 0 ]; then
    gh api --method POST "repos/$repo/issues/$pr/labels" -f "labels[]=$label" >/dev/null
    echo "added $label to #$pr"
elif [ -z "$steps" ] && [ "$has_label" -eq 1 ]; then
    gh api --method DELETE "repos/$repo/issues/$pr/labels/needs%3Aserver-command" >/dev/null
    echo "removed $label from #$pr"
else
    echo "no label change on #$pr"
fi
