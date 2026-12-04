#!/bin/sh
# Entry point of the dedicated runner image (ci/runner/Dockerfile), as the image's non-root user.
#
#   register NAME   read a one-time registration token from stdin, register this container's
#                   runner with this repository as NAME (anthology-runner-1 to -9), and keep the
#                   three files that registration makes in /state (a volume)
#   run             bring those files back and run the runner
#
# The token comes from `gh api -X POST repos/<repo>/actions/runners/registration-token` on the
# operator's machine, over ssh to the docker run's stdin (docs/ci-runners.md). It reaches config.sh
# in its environment, not on a command line, and nothing here writes it anywhere. It is good for
# one registration and an hour.
set -eu

home=${RUNNER_HOME:-/home/runner}
state=${RUNNER_STATE:-/state}
repository=rbonweb/anthology
files=".runner .credentials .credentials_rsaparams"

fail() {
    echo "runner: $1" >&2
    exit 1
}

case ${1:-} in
    register)
        name=${2:-}
        case $name in
            anthology-runner-[1-9]) ;;
            *) fail "register needs a name from anthology-runner-1 to anthology-runner-9" ;;
        esac
        IFS= read -r token || true
        [ -n "$token" ] || fail "register reads the registration token from stdin"
        cd "$home"
        # The work folder is the host path ci/runner/runner.sh mounts at the same path.
        ACTIONS_RUNNER_INPUT_TOKEN=$token ./config.sh --unattended --replace \
            --url "https://github.com/$repository" \
            --name "$name" \
            --labels anthology \
            --work "/srv/$name/work"
        for f in $files; do
            cp -p "$home/$f" "$state/$f"
            chmod 600 "$state/$f"
        done
        echo "runner: $name is registered"
        ;;
    run)
        [ -f "$state/.runner" ] || fail "this runner is not registered: run register first"
        for f in $files; do
            cp -p "$state/$f" "$home/$f"
        done
        # The hook empties the workspace before every job, whatever a job left in it.
        export ACTIONS_RUNNER_HOOK_JOB_STARTED=/usr/local/bin/anthology-job-started.sh
        cd "$home"
        exec ./run.sh
        ;;
    *) fail "usage: entrypoint.sh register NAME | run" ;;
esac
