#!/bin/sh
# The runner's job-started hook (ACTIONS_RUNNER_HOOK_JOB_STARTED, set by entrypoint.sh). It runs
# before the first step of every job. The runner (v2.338.2, ScriptHandler) starts a `.sh` hook as
# `bash -e <this file>` (the shebang is ignored), so a command that fails here ends the hook. The
# tests run it under that bash, under a stricter `bash --noprofile --norc -e -o pipefail` (so that
# no pipeline can fail it either) and under sh.
#
# 1. It refuses a job that is not our own code: only a `push` to this repository, or a
#    `pull_request` whose head repository is this repository, may run here, and never one that
#    Dependabot wrote or started. ci/jobs/route.sh is the first line of defense (it picks the
#    runner label); this is the second, on the machine, for a workflow that names the label itself:
#    a pull request from a fork can edit its own workflow files. The event comes from GitHub's
#    payload file (GITHUB_EVENT_PATH, which the runner writes), not from anything a job can set,
#    and the hook is in the image, not in the workspace.
# 2. It starts every job clean, with no stray containers and an empty workspace.
#
# A hook that exits non-zero fails the job, but that does not stop it: the runner still runs every
# later step whose condition is `always()` (or `failure()`), and a refused pull request chooses its
# own steps. So when the hook ends in any way but reaching its last line, it kills the job's
# Runner.Worker process, the parent that starts the steps. With the worker gone no step can start,
# and the runner reports the job as failed. If it finds no worker it kills the Runner.Listener
# instead (the whole runner goes down and the container restarts it); if it finds neither, or a
# kill fails, it says so and the job fails with its later steps able to run. SIGKILL of the hook
# itself cannot be caught.
#
# The workspace is emptied by a throwaway container, as root, by ci/runner/clean-workspace.sh: a
# container that a job started through the Docker socket may have left files the runner user cannot
# delete, which would break the next checkout. The container gets the runner's work folder (set by
# runner.sh, never by a job) and checks the folders below it itself, so a link that a job put there
# is removed and never followed. It has no network, never pulls an image and keeps only the
# capabilities that deleting other users' files needs.
#
#   job-started.sh [WORKER [LISTENER]]    # the process names to kill; the runner passes none
set -eu

# Where this runner is registered, and the only repository whose code it may run.
ours=rbonweb/anthology
bot='dependabot[bot]'
# The processes to kill when the hook fails. Only tests pass other names (so that a test run under
# a GitHub-hosted runner's own worker can never kill it). The runner gives the hook no arguments
# and a job cannot add any.
worker=${1:-Runner.Worker}
listener=${2:-Runner.Listener}

# Kills the process named $1 among this shell's parents (Linux: the hook only runs in the runner
# container). Fails when there is none, or when the kill fails.
kill_named() {
    pid=$$
    while [ "$pid" -gt 1 ]; do
        name=$(cat "/proc/$pid/comm" 2>/dev/null) || return 1
        if [ "$name" = "$1" ]; then
            kill -9 "$pid" 2>/dev/null && return 0
            return 1
        fi
        pid=$(awk '/^PPid:/ { print $2 }' "/proc/$pid/status" 2>/dev/null) || return 1
        [ -n "$pid" ] || return 1
    done
    return 1
}

kill_job() {
    kill_named "$worker" && return 0
    echo "job-started: could not kill $worker, trying $listener" >&2
    kill_named "$listener" && return 0
    echo "job-started: could not stop the job: no $worker or $listener among my parents" >&2
    return 1
}

# Set on the last line. Any other way out (a refusal, a failed command under -e, a signal) kills
# the worker. The flag, not `$?`: some shells (bash 3.2 as sh) leave `$?` at 0 in an EXIT trap
# after a failed expansion.
finished=no
on_exit() {
    [ "$finished" != yes ] || return 0
    kill_job || true
    exit 1
}
trap on_exit EXIT
# A signal ends the hook through its EXIT trap too, with status 1.
trap 'exit 1' HUP INT TERM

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
[ "${GITHUB_ACTOR:-}" != "$bot" ] || refuse "$bot started this run"
[ -f "$event_path" ] || refuse "there is no event file to read"
# Anything the script cannot read or does not find is a refusal. The payload is read as JSON, so
# text that a pull request's author controls (a title, a branch name) can never be taken for a
# field. A pull request needs its author's login, and it must not be the bot's.
# shellcheck disable=SC2016 # JavaScript, not shell: $ does not appear in it
node -e '
const fs = require("fs");
const [file, ours, name, bot] = process.argv.slice(1);
const field = (o, ...keys) => keys.reduce((v, k) => (v && typeof v === "object" ? v[k] : undefined), o);
const event = JSON.parse(fs.readFileSync(file, "utf8"));
let ok = field(event, "repository", "full_name") === ours;
if (ok && name === "pull_request") {
    const author = field(event, "pull_request", "user", "login");
    ok = field(event, "pull_request", "head", "repo", "full_name") === ours
        && typeof author === "string" && author !== "" && author !== bot;
}
process.exit(ok ? 0 : 1);
' "$event_path" "$ours" "$event_name" "$bot" 2>/dev/null || refuse "the $event_name is not from $ours, or Dependabot wrote it, or it has no author"

work=${ANTHOLOGY_RUNNER_WORK:-}
image=${ANTHOLOGY_RUNNER_IMAGE:-}
[ -n "$work" ] || refuse "ANTHOLOGY_RUNNER_WORK is not set"
[ -n "$image" ] || refuse "ANTHOLOGY_RUNNER_IMAGE is not set"
case $work in
    /?*) ;;
    *) refuse "'$work' is not an absolute work folder" ;;
esac
case /$work/ in
    */../*) refuse "'$work' has a .. in it" ;;
esac

# A job that was canceled (every push to a pull request cancels the older run) can leave the
# containers it started through the socket running, because their first process ignores the
# signal. Remove the ones that mount this runner's work folder, or a folder below it, which no live
# job owns now. The runners' own containers mount it too, and stay.
# Another runner's container can exit between the listing and the inspect: that is not an error
# (the substitutions end in `|| continue`, and no pipeline can fail the hook under pipefail).
ids=$(docker ps -q)
for id in $ids; do
    name=$(docker inspect -f '{{.Name}}' "$id") || continue
    case $name in
        /anthology-runner-*) continue ;;
    esac
    sources=$(docker inspect -f '{{range .Mounts}}{{.Source}}{{"\n"}}{{end}}' "$id") || continue
    while read -r source; do
        case $source in
            "$work" | "$work"/*)
                docker rm -f "$id" >/dev/null || true
                break
                ;;
        esac
    done <<EOF
$sources
EOF
done

# The eight runners keep their build folders (target volumes) on one disk, and a debug build grows
# a folder by tens of GB. When less than ANTHOLOGY_RUNNER_MIN_FREE_GB (default 25) is free, remove
# the idle build volumes of THIS runner: the ones named by the checksum of its own workspace path
# (scripts/rust-test.sh and ci/jobs/shims-distros.sh name them so). Another runner's volume has no
# container on it between two of that runner's docker runs, so it only looks idle, and so do the
# atl volumes, which every runner shares: neither is touched. Caches (registry, toolchain,
# sccache) and runner registrations never are; a removed build folder is rebuilt by its next job.
min_free_gb=${ANTHOLOGY_RUNNER_MIN_FREE_GB:-25}
free_gb=$(df -Pk "$work" 2>/dev/null | awk 'NR == 2 { print int($4 / 1048576) }') || free_gb=
if [ -n "$free_gb" ] && [ "$free_gb" -lt "$min_free_gb" ]; then
    echo "job-started: ${free_gb} GB free, under ${min_free_gb}: removing this runner's idle build volumes" >&2
    mine=$(printf '%s' "$work/anthology/anthology" | cksum | cut -d' ' -f1)
    volumes=$(docker volume ls -q --filter dangling=true) || volumes=
    while read -r volume; do
        case $volume in
            "anthology-rust-target-$mine" | "anthology-shims-target-$mine")
                docker volume rm "$volume" >/dev/null || true
                ;;
        esac
    done <<EOF
$volumes
EOF
fi

# A link at the first folder still counts: the clean-up removes it. Not `exec`: a failed clean-up
# must reach the trap, which stops the job. DAC_OVERRIDE and FOWNER let root delete files that
# other users own, whatever their mode; nothing else is kept.
if [ -e "$work/anthology" ] || [ -L "$work/anthology" ]; then
    docker run --rm --pull never --network none --security-opt no-new-privileges \
        --cap-drop ALL --cap-add DAC_OVERRIDE --cap-add FOWNER \
        --user 0 --entrypoint /usr/local/bin/anthology-clean-workspace.sh \
        -v "$work":/ws "$image" /ws
fi

finished=yes
