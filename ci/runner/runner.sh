#!/bin/sh
# Starts and stops the dedicated CI runners (docs/ci-runners.md). Runs where Docker is: the
# runner machine, and nowhere else. Each runner is one container of the image built from
# ci/runner/Dockerfile (tag anthology-ci-runner), named anthology-runner-<n>, restarted by Docker
# unless it was stopped, running as the image's non-root user.
#
#   sh runner.sh start N    # (re)create runner N from the image; it must be registered first
#   sh runner.sh stop N     # remove runner N's container (its caches and registration stay)
#   sh runner.sh status     # the runner containers and the disk the caches live on
#
# Registration is separate, because it takes a one-time token that must never be written down:
# see docs/ci-runners.md. The token is read by the image's entrypoint from stdin.
#
# A runner holds no GitHub credential but its own registration (in the volume
# anthology-runner-<n>-state). Jobs that need Docker use the host's socket, which is acceptable
# only because ci/jobs/route.sh sends nothing but this repository's own code here.
#
# The share of the machine: eight runners, each 4 CPUs and 3500 MB, so every shard has a runner of
# its own (the 16 vCPUs are shared, as on GitHub's hosted machines). Never fewer than 4 CPUs: a 2
# CPU cap made the shard that is bound by process spawns three times slower. The container's own
# limit covers the runner and its steps; the Rust containers that scripts/rust-test.sh starts
# through the socket are the machine's siblings, not its children, so the same share reaches them
# as ANTHOLOGY_DOCKER_CPUS and ANTHOLOGY_DOCKER_MEMORY, and cargo as CARGO_BUILD_JOBS.
set -eu

image=${ANTHOLOGY_RUNNER_IMAGE:-anthology-ci-runner}
cpus=${ANTHOLOGY_RUNNER_CPUS:-4}
memory=${ANTHOLOGY_RUNNER_MEMORY:-3500m}
# The machine's CPUs are slower than GitHub's: the timing tests multiply their bounds by this.
perf_factor=${ANTHOLOGY_PERF_FACTOR:-2}

usage() {
    echo "usage: sh runner.sh start N | stop N | status    (N is 1 to 9)" >&2
    exit 2
}

number() {
    case ${1:-} in
        [1-9]) ;;
        *) usage ;;
    esac
}

case ${1:-} in
    start)
        [ "$#" -eq 2 ] || usage
        number "$2"
        name=anthology-runner-$2
        work=/srv/$name/work
        # The work folder is on the host at the same path the runner sees, because the containers
        # that jobs start through the socket mount it by that path. A throwaway container makes it
        # and hands it to the runner user (uid 1001), so nothing is installed or run as root here.
        docker run --rm --user 0 --entrypoint sh -v /srv:/srv "$image" \
            -c "mkdir -p $work && chown 1001:1001 /srv/$name $work"
        docker rm -f "$name" >/dev/null 2>&1 || true
        socket_group=$(stat -c %g /var/run/docker.sock)
        docker run -d --name "$name" --restart unless-stopped \
            --cpus "$cpus" --memory "$memory" \
            --security-opt no-new-privileges \
            --group-add "$socket_group" \
            -v /var/run/docker.sock:/var/run/docker.sock \
            -v "$name-state:/state" \
            -v "$work:$work" \
            -e "ANTHOLOGY_RUNNER_WORK=$work" \
            -e "ANTHOLOGY_RUNNER_IMAGE=$image" \
            -e "CARGO_BUILD_JOBS=$cpus" \
            -e "ANTHOLOGY_DOCKER_CPUS=$cpus" \
            -e "ANTHOLOGY_DOCKER_MEMORY=$memory" \
            -e "ANTHOLOGY_PERF_FACTOR=$perf_factor" \
            -e CARGO_PROFILE_DEV_DEBUG=0 \
            "$image" run
        ;;
    stop)
        [ "$#" -eq 2 ] || usage
        number "$2"
        docker rm -f "anthology-runner-$2"
        ;;
    status)
        [ "$#" -eq 1 ] || usage
        docker ps -a --filter name=anthology-runner- --format 'table {{.Names}}\t{{.Status}}'
        docker system df
        ;;
    *) usage ;;
esac
