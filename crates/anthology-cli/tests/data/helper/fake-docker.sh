#!/bin/sh
# A stand-in for `docker`, for tests/helper_run.rs. The test links it as `docker` in a folder of
# its own and this script reads that folder through $0:
#   docker-down   when this file exists, `docker info` fails as it does with no daemon
#   docker-block  when this file exists, `docker run` writes run-started and then waits to be
#                 killed, as a test run that never ends does
#   docker-slow-ps  when this file exists, `docker ps` takes 30 s once the test run has started
#   calls         every call is appended here, one line each
#   killed        written by `docker kill`; `docker ps` names no container after it
# `docker ps` names one container, as a label search would; any other call succeeds. `docker run`
# (the test container) otherwise prints one line and succeeds.
here=$(dirname "$0")
echo "$*" >> "$here/calls"
case "$1" in
    info)
        if [ -e "$here/docker-down" ]; then
            echo "Cannot connect to the Docker daemon" >&2
            exit 1
        fi
        echo "fake docker"
        ;;
    ps)
        if [ -e "$here/docker-slow-ps" ] && [ -e "$here/run-started" ]; then
            sleep 30
        fi
        # The runner lists again after `docker kill` to check that it took: nothing is left then.
        if [ ! -e "$here/killed" ]; then
            echo abc123
        fi
        ;;
    kill)
        echo killed > "$here/killed"
        ;;
    run)
        if [ -e "$here/docker-block" ]; then
            echo started > "$here/run-started"
            sleep 300
        fi
        echo "all tests passed"
        ;;
esac
exit 0
