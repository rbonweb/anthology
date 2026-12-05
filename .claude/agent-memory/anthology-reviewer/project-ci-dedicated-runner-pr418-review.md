---
name: 'Dedicated CI runner (PR 418) security review findings'
description: 'Head 134681bc: route.sh and runs-on hold for honest code; a fork PR can still name the label itself, so approval is the only boundary'
metadata:
  type: project
  modified: 2026-12-04
---

Head 134681bc, build base. route.sh fails closed (null or empty head repo, other repo, other events all hosted; default off). Every routed job needs route with an implicit success(), so a failed route skips them; rust-test-linux gate fails when shards are skipped but run_linux is true. Open: pull_request workflows come from the merge commit, so a fork PR can edit ci.yml, route.sh, the lint test or any pull_request workflow (release workflows too) and ask for the label; only the repo fork approval policy (all_external_contributors, verified via gh api actions/permissions/fork-pr-contributor-approval) stops it. Runners are not ephemeral, registered with config.sh without --ephemeral, hold the docker socket, and the container is long-lived. Hook job-started.sh runs find -delete as root on a workspace path a job can replace with a symlink. Why it matters: the label exposure exists as soon as runners are registered, whether or not the ANTHOLOGY_CI_RUNNER variable is set. Fix idea: route the label only from push-triggered workflow files, or make runners ephemeral without the socket.
