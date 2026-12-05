#!/bin/sh
# The runner's job-started hook (ACTIONS_RUNNER_HOOK_JOB_STARTED, set by entrypoint.sh): every job
# starts clean, with no stray containers and an empty workspace.
#
# The workspace is emptied by a throwaway container, as root: a container that a job started through
# the Docker socket may have left files the runner user cannot delete, which would break the next
# checkout. The folder is the runner's own workspace for this repository, <work>/anthology/anthology,
# built from the work folder that runner.sh sets and nothing a job can set: nothing else is ever
# emptied.
set -eu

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

workspace=$work/anthology/anthology
if [ -d "$workspace" ]; then
    exec docker run --rm --user 0 --entrypoint find -v "$workspace":/ws "$image" /ws -mindepth 1 -delete
fi
