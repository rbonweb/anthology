#!/bin/sh
# A stand-in for `docker`, for tests/helper_run.rs. The test links it as `docker` in a folder of
# its own and this script reads that folder through $0:
#   docker-down  when this file exists, `docker info` fails as it does with no daemon
#   calls        every call is appended here, one line each
# `docker run` (the test container) prints one line and succeeds.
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
    run)
        echo "all tests passed"
        ;;
esac
exit 0
