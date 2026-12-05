#!/bin/sh
# A stand-in for `docker` whose `run` never ends by itself. It logs each call to
# $HOME/fake-docker.log and answers `rm` at once.
echo "$@" >> "$HOME/fake-docker.log"
[ "$1" = rm ] && exit 0
sleep 30
