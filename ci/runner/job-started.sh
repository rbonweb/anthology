#!/bin/sh
# The runner's job-started hook (ACTIONS_RUNNER_HOOK_JOB_STARTED, set by entrypoint.sh). It runs
# before the first step of every job, and a hook that exits non-zero fails the job.
#
# 1. It refuses a job that is not our own code: only a `push` to this repository, or a
#    `pull_request` whose head repository is this repository, may run here. ci/jobs/route.sh is the
#    first line of defense (it picks the runner label); this is the second, on the machine, for a
#    workflow that names the label itself: a pull request from a fork can edit its own workflow
#    files. The event comes from GitHub's payload file (GITHUB_EVENT_PATH, which the runner writes),
#    not from anything a job can set, and the hook is in the image, not in the workspace.
# 2. It starts every job clean, with no stray containers and an empty workspace.
#
# The workspace is emptied by a throwaway container, as root, by ci/runner/clean-workspace.sh: a
# container that a job started through the Docker socket may have left files the runner user cannot
# delete, which would break the next checkout. The container gets the runner's work folder (set by
# runner.sh, never by a job) and checks the folders below it itself, so a link that a job put there
# is removed and never followed.
set -eu

# Where this runner is registered, and the only repository whose code it may run.
ours=rbonweb/anthology

refuse() {
    echo "job-started: refusing this job: $1" >&2
    exit 1
}

event_name=${GITHUB_EVENT_NAME:-}
event_path=${GITHUB_EVENT_PATH:-}
[ "${GITHUB_REPOSITORY:-}" = "$ours" ] || refuse "the repository is '${GITHUB_REPOSITORY:-}', not $ours"
case $event_name in
    push | pull_request) ;;
    *) refuse "the event is '$event_name', and only push and pull_request run here" ;;
esac
[ -f "$event_path" ] || refuse "there is no event file to read"
# Anything the script cannot read or does not find is a refusal. The payload is read as JSON, so
# text that a pull request's author controls (a title, a branch name) can never be taken for a field.
# shellcheck disable=SC2016 # JavaScript, not shell: $ does not appear in it
node -e '
const fs = require("fs");
const [file, ours, name] = process.argv.slice(1);
const field = (o, ...keys) => keys.reduce((v, k) => (v && typeof v === "object" ? v[k] : undefined), o);
const event = JSON.parse(fs.readFileSync(file, "utf8"));
let ok = field(event, "repository", "full_name") === ours;
if (ok && name === "pull_request") {
    ok = field(event, "pull_request", "head", "repo", "full_name") === ours;
}
process.exit(ok ? 0 : 1);
' "$event_path" "$ours" "$event_name" 2>/dev/null || refuse "the $event_name is not from $ours"

work=${ANTHOLOGY_RUNNER_WORK:?job-started: ANTHOLOGY_RUNNER_WORK is not set}
image=${ANTHOLOGY_RUNNER_IMAGE:?job-started: ANTHOLOGY_RUNNER_IMAGE is not set}

case $work in
    /?*) ;;
    *) echo "job-started: '$work' is not an absolute work folder" >&2; exit 1 ;;
esac
case /$work/ in
    */../*) echo "job-started: '$work' has a .. in it" >&2; exit 1 ;;
esac

# A job that was canceled (every push to a pull request cancels the older run) can leave the
# containers it started through the socket running, because their first process ignores the
# signal. Remove the ones that mount this runner's work folder, which no live job owns now. The
# runner's own container mounts it too, and stays.
docker ps -q | while read -r id; do
    case $(docker inspect -f '{{.Name}}' "$id") in
        /anthology-runner-*) continue ;;
    esac
    case $(docker inspect -f '{{range .Mounts}}{{.Source}}{{"\n"}}{{end}}' "$id") in
        *"$work"/*) docker rm -f "$id" >/dev/null || true ;;
    esac
done

# The eight runners keep their build folders (target volumes) on one disk, and a debug build grows
# a folder by tens of GB. When less than ANTHOLOGY_RUNNER_MIN_FREE_GB (default 25) is free, remove
# the build volumes that no container uses now. Caches (registry, toolchain, sccache) and runner
# registrations are never touched; a removed build folder is rebuilt by its next job.
min_free_gb=${ANTHOLOGY_RUNNER_MIN_FREE_GB:-25}
free_gb=$(df -Pk "$work" | awk 'NR == 2 { print int($4 / 1048576) }')
if [ -n "$free_gb" ] && [ "$free_gb" -lt "$min_free_gb" ]; then
    echo "job-started: ${free_gb} GB free, under ${min_free_gb}: removing idle build volumes" >&2
    docker volume ls -q --filter dangling=true | while read -r volume; do
        case $volume in
            anthology-rust-target-* | anthology-shims-target-* | anthology-atl-target | anthology-atl-release)
                docker volume rm "$volume" >/dev/null || true
                ;;
        esac
    done
fi

# A link at the first folder still counts: the clean-up removes it.
if [ -e "$work/anthology" ] || [ -L "$work/anthology" ]; then
    exec docker run --rm --user 0 --entrypoint /usr/local/bin/anthology-clean-workspace.sh \
        -v "$work":/ws "$image" /ws
fi
