#!/bin/sh
# CI job `route`: where the jobs of ci.yml that use the dedicated runner run (docs/ci-runners.md).
# This file is the one place that decides, and the one place that names the runner's labels.
#
# A job goes to the dedicated runner only when its code is ours:
#   - a `push` to this repository, or
#   - a `pull_request` whose head branch is in this repository (not a fork).
# Anything else (a fork pull request, `pull_request_target`, a manual or scheduled run, any other
# event, a run in another repository) stays on a GitHub-hosted runner. So does Dependabot: its pull
# requests come from a branch of this repository, but they build and test a new version of a
# dependency that nobody here has read.
#
# And all of it is off unless the repository variable ANTHOLOGY_CI_RUNNER is exactly `dedicated`:
# in the last measured run the dedicated machine was not as fast as GitHub (docs/ci-runners.md), so
# it stays registered and idle by default. Delete the variable to turn it off again, for example
# while the machine is down.
#
# Reads EVENT_NAME, REPOSITORY, HEAD_REPOSITORY (the pull request's head repository, empty for any
# other event), SWITCH, ACTOR (who started the run) and PR_AUTHOR (who wrote the pull request, empty
# for any other event), and prints one `runner=<JSON>` line for `runs-on: fromJSON(...)`.
#
#   ci/jobs/route.sh >>"$GITHUB_OUTPUT"
set -eu

event=${EVENT_NAME:?route: EVENT_NAME is not set}
repository=${REPOSITORY:?route: REPOSITORY is not set}
head=${HEAD_REPOSITORY:-}
switch=${SWITCH:-}
actor=${ACTOR:-}
author=${PR_AUTHOR:-}

# The dedicated runner is registered to this repository only.
ours=rbonweb/anthology
dedicated='["self-hosted","linux","x64","anthology"]'
hosted='"ubuntu-latest"'
bot='dependabot[bot]'

trusted=false
if [ "$repository" = "$ours" ] && [ "$switch" = dedicated ]; then
    case $event in
        push) trusted=true ;;
        pull_request) [ "$head" != "$ours" ] || trusted=true ;;
    esac
    # The bot may have started the run, or written the pull request that a person re-runs.
    if [ "$actor" = "$bot" ] || [ "$author" = "$bot" ]; then
        trusted=false
    fi
fi

if [ "$trusted" = true ]; then
    echo "route: $event in $repository goes to the dedicated runner" >&2
    printf 'runner=%s\n' "$dedicated"
else
    echo "route: $event in $repository (head '$head', switch '$switch') goes to GitHub-hosted runners" >&2
    printf 'runner=%s\n' "$hosted"
fi
