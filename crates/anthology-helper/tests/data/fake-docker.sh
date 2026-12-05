#!/bin/sh
# A stand-in for `docker` in the job runner tests. It logs each call, and the Docker variables it
# was given, to $HOME/fake-docker.log (the runner gives it the test's own HOME).
#
# `ps` names two containers, and the listing right after names none (the check that the kill
# worked). The file $HOME/fake-docker.mode changes that:
#   stuck    `ps` always names the two containers (the kill does not take);
#   killfail `kill` exits 1 and the containers stay (`ps` always names them);
#   raced    `kill` exits 1, but the containers are gone by the next `ps` (they ended on their
#            own between the list and the kill).
{
  echo "$@"
  echo "env DOCKER_HOST=${DOCKER_HOST-unset} DOCKER_CONTEXT=${DOCKER_CONTEXT-unset} PATH=$PATH"
} >> "$HOME/fake-docker.log"
mode=$(cat "$HOME/fake-docker.mode" 2>/dev/null)
case "$1" in
  ps)
    if [ "$mode" = stuck ] || [ "$mode" = killfail ]; then
      echo abc123; echo def456
    elif [ -e "$HOME/fake-docker.listed" ]; then
      rm -f "$HOME/fake-docker.listed"
    else
      : > "$HOME/fake-docker.listed"
      echo abc123; echo def456
    fi ;;
  kill)
    { [ "$mode" = killfail ] || [ "$mode" = raced ]; } && exit 1 ;;
esac
exit 0
