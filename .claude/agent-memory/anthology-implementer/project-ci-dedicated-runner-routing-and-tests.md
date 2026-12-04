---
name: 'Dedicated CI runner: routing rule, scripts and how to test them'
description: 'ci/jobs/route.sh decides hosted vs dedicated; ci/runner holds the image and scripts; traps found building it'
metadata:
  type: project
  modified: 2026-12-04
---

ci/jobs/route.sh is the only file naming the runner labels; ci.yml jobs in DEDICATED (ci_runner.rs) use runs-on fromJSON(needs.route.outputs.runner) and need route. ci_scope.rs and rust_test_jobs.rs accept needs [route, rust-scope]; deny needs route alone. Rust cache steps in rust-test-linux-shard are gated on runner.environment == github-hosted. ci/runner: Dockerfile (official runner image pinned by digest), entrypoint.sh (register reads the token from stdin, keeps registration files in /state; run sets the job-started hook), job-started.sh (removes stray containers mounting the work folder, empties the workspace as root), runner.sh (start/stop/status, run on the machine via sh -s). The work folder is /srv/anthology-runner-N/work mounted at the same path so docker run -v $PWD works through the host socket. Why: jobs start sibling containers through the socket, so paths must match the host. Traps: the runner refuses a job hook whose path does not end in .sh, .ps1 or .js (the job fails at Set up runner); a docker stub in repo-tests records calls; tar for the remote scratch copy needs COPYFILE_DISABLE=1 and --no-xattrs or ._ files break tests that read every workflow; the repo-tests atl_rename no_rtk test fails on the remote copy (no git history) by design; the us_english guard bans the British spelling of canceled, in notes too; a PR that conflicts with build gets no CI, merge origin/build first.
