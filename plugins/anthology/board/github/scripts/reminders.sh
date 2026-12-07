#!/usr/bin/env bash
# Adds one reminder comment to every open issue or pull request that waits on the owner: it
# carries needs:owner-decision, needs:owner-review, needs:owner-action or needs:server-command, is
# older than 3 days, and has had no reminder from this script in the last 3 days.
#
# It only reads items and adds comments. It never closes, labels, unlabels, assigns or unassigns.
#
# Environment: GITHUB_REPOSITORY (owner/name) and a gh login (GH_TOKEN). ANTHOLOGY_BOARD_NOW (a
# Unix time in seconds) replaces the clock; the tests use it.
set -euo pipefail

repo=${GITHUB_REPOSITORY:?GITHUB_REPOSITORY is not set}
now=${ANTHOLOGY_BOARD_NOW:-$(date +%s)}

day=86400
age_limit=$((3 * day))
# A daily schedule starts a few minutes apart from day to day. One hour less than 3 days keeps a
# run that starts early from skipping a whole day.
reminder_gap=$((3 * day - 3600))

labels=(needs:owner-decision needs:owner-review needs:owner-action needs:server-command)
reminder_marker='<!-- anthology-board:reminder -->'
marker='<!-- anthology-board -->'

# number<TAB>created time, one line per item and label; an item with two labels shows twice.
candidates=""
for label in "${labels[@]}"; do
    rows=$(gh api --method GET --paginate "repos/$repo/issues" \
        -f state=open -f "labels=$label" -f per_page=100 \
        --jq '.[] | [.number, (.created_at | fromdateiso8601)] | @tsv')
    candidates="$candidates
$rows"
done
candidates=$(printf '%s\n' "$candidates" | sed '/^$/d' | sort -u -k1,1n)

failures=0
reminded=0
while IFS=$'\t' read -r number created; do
    [ -n "$number" ] || continue
    age=$((now - created))
    [ "$age" -gt "$age_limit" ] || continue

    # The latest reminder this script left, as a Unix time (0 when there is none).
    times=$(gh api --paginate "repos/$repo/issues/$number/comments" \
        --jq '.[] | select(.body | contains("'"$reminder_marker"'")) | (.created_at | fromdateiso8601)') || {
        failures=$((failures + 1))
        continue
    }
    last=$(printf '0\n%s\n' "$times" | sed '/^$/d' | sort -n | tail -n 1)
    if [ $((now - last)) -lt "$reminder_gap" ]; then
        continue
    fi

    body="This item has waited on the owner for $((age / day)) days. It still has a needs: label.

An automated workflow wrote this reminder. It changes nothing: no label, assignee or state.
$marker
$reminder_marker"
    if gh api --method POST "repos/$repo/issues/$number/comments" -f "body=$body" >/dev/null; then
        echo "reminded #$number"
        reminded=$((reminded + 1))
    else
        echo "reminders: could not comment on #$number" >&2
        failures=$((failures + 1))
    fi
done <<<"$candidates"

echo "reminders sent: $reminded"
[ "$failures" -eq 0 ]
