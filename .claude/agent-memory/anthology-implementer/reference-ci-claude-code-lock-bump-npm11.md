---
name: 'Bumping the ci/claude-code pin: use npm 11 or the lock loses libc fields'
description: 'npm 10 in the node:22 image drops the libc keys from package-lock.json; npm 11 keeps them as Dependabot does'
metadata:
  type: reference
  modified: 2026-12-06
---

Edit the version in ci/claude-code/package.json, then run npx -y npm@11 install --package-lock-only inside the node image from ci/images/node.Dockerfile (docker run with the worktree mounted, --user set, HOME=/tmp/home). Plain npm 10.9 in that image rewrites the lock without the libc arrays on the linux packages (84 lines changed instead of 72). Why: ci/jobs/mods.sh picks the first claude-code-linux-* native binary, so the libc filter keeps musl and glibc builds apart. ci/jobs/mods.sh (node image) and ci/jobs/mods.sh tsc are the local checks for a Claude Code or node image bump; both pass on node 26.14 with 2.1.333.
