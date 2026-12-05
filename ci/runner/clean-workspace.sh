#!/bin/sh
# Empties the runner's workspace for this repository, <root>/anthology/anthology. It runs in a
# throwaway container, as root (ci/runner/job-started.sh starts it with the runner's work folder
# mounted at <root>): a container that a job started through the Docker socket may have left files
# the runner user cannot delete, which would break the next checkout.
#
#   clean-workspace.sh ROOT
#
# A job can replace either folder with a link, for example to the machine's root. A link is removed
# and never followed: the folders are checked here, inside the container, where a link can only
# lead into the throwaway container's own files, and `find` does not follow the links below them.
set -eu

root=${1:?usage: clean-workspace.sh ROOT}
top=$root/anthology
ws=$top/anthology

# A link, or a file where a folder belongs, is taken out as it is.
if [ -L "$top" ] || { [ -e "$top" ] && [ ! -d "$top" ]; }; then
    rm -f "$top"
fi
if [ -L "$ws" ] || { [ -e "$ws" ] && [ ! -d "$ws" ]; }; then
    rm -f "$ws"
fi
if [ -d "$ws" ]; then
    # -xdev: nothing mounted below the workspace is emptied with it.
    find "$ws" -xdev -mindepth 1 -delete
fi
