#!/bin/sh
# A stand-in for `docker` in the job runner tests. It logs each call, and the Docker variables it
# was given, to $HOME/fake-docker.log (the runner gives it the test's own HOME). `ps` answers with
# two container ids.
{
  echo "$@"
  echo "env DOCKER_HOST=${DOCKER_HOST-unset} DOCKER_CONTEXT=${DOCKER_CONTEXT-unset} PATH=$PATH"
} >> "$HOME/fake-docker.log"
case "$1" in
  ps) echo abc123; echo def456 ;;
esac
exit 0
