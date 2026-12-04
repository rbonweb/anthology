# Dedicated CI runners

Pull request CI runs the Rust jobs on one dedicated machine with warm caches instead of on fresh GitHub-hosted runners. The machine runs four runners, each in a Docker container, and only ever runs this repository's own code.

## The trust rule

This repository is public, and a self-hosted runner executes whatever a job tells it to. So a job goes to the dedicated runner only when its code is ours:

- a `push` to this repository, or
- a `pull_request` whose head branch is in this repository.

A fork pull request, `pull_request_target`, a manual or scheduled run, any other event, and a run in another repository stay on GitHub-hosted runners. `ci/jobs/route.sh` is the one place that decides, and the only file that names the runner's labels. The `route` job of `ci.yml` runs it and every dedicated job takes its answer with `runs-on: ${{ fromJSON(needs.route.outputs.runner) }}`. `crates/repo-tests/tests/ci_runner.rs` fails the build if any job names a runner label itself, if another workflow can reach the runner, or if any workflow uses `pull_request_target`.

That test guards against a mistake, not against a malicious pull request: a pull request changes `ci.yml` along with everything else. The protection against that is the repository setting for fork pull request workflows. It must require approval for all outside collaborators (`all_external_contributors`), so a person reads the workflow change before anything runs:

```sh
gh api -X PUT repos/rbonweb/anthology/actions/permissions/fork-pr-contributor-approval -f approval_policy=all_external_contributors
```

Read the changes to `.github/` and `ci/` before approving a fork pull request's workflow run: an approved run uses the pull request's own `ci.yml`, so it could ask for the dedicated label.

The machine holds no GitHub token. A runner has only its own registration, in a Docker volume. Jobs that need Docker use the host's Docker socket, which gives them root on the machine. That is acceptable only because of the rule above.

## What runs where

On the dedicated runner (`DEDICATED` in `ci_runner.rs`): `rust-test-linux-shard`, `rust-lint`, `ledger`, `shims-distros`, `startup-budget` and `atl-test`. These build or test Rust in the pinned image and are the long ones, so they gain from the warm caches.

On GitHub-hosted runners:

- `route`, `rust-scope` and the two gates `rust-test-linux` and `rust-test-macos`.
- The macOS jobs.
- `plugin-validate`, `gitleaks` and `shellcheck`.
- The short jobs `version-bump`, `memory-diff`, `vendor-check`, `lock-fresh`, `mods` and `deny`. Each takes about a minute on GitHub, off the critical path, and on the dedicated runner would only take a slot from a shard.
- `cli-syntax` and `fuzz-build`, which run cargo, rustup and npm on the host, and the runner image carries none of them.
- The release, scheduled and manual workflows.

Moving a job is a one-line change to its `runs-on` (and its `needs`, which gains `route`) plus the `DEDICATED` list in the test.

## The fallback switch

If the machine is down, jobs for the runner wait in the queue. Send everything back to GitHub-hosted runners with one repository variable:

```sh
gh variable set ANTHOLOGY_CI_RUNNER --body github
```

Delete it, or set it to anything else, to return to the dedicated runner:

```sh
gh variable delete ANTHOLOGY_CI_RUNNER
```

The variable is read when a run starts, so re-run the checks of a pull request that already queued. A hosted run saves and restores the Rust cache with `actions/cache`; the dedicated runner uses its Docker volumes instead.

## The runners

Each runner is a container of the image built from `ci/runner/Dockerfile` (the official runner image, pinned by digest, plus node and npm), named `anthology-runner-<n>`, with the labels `self-hosted`, `linux`, `x64` and `anthology`. It runs as the image's non-root user, restarts unless stopped, and gets a quarter of the machine: 4 CPUs and 7 GB. The container limit covers the runner and its steps. The Rust containers that `scripts/rust-test.sh` starts through the socket are siblings, not children, so the same share reaches them as `ANTHOLOGY_DOCKER_CPUS` and `ANTHOLOGY_DOCKER_MEMORY`, and cargo as `CARGO_BUILD_JOBS`.

The machine's CPUs are slower than GitHub's, so the runner container also sets `ANTHOLOGY_PERF_FACTOR=2`. The timing tests (`assert_quick` in `crates/anthology-guard/tests/rule_table.rs` and the linear-time test in `crates/anthology-pycompat/src/re.rs`) multiply their bounds by it. It is a whole number, 1 when unset, which is what GitHub-hosted and local runs use. `scripts/rust-test.sh` passes it on into the container.

One host setting is not in the image: `net.core.fb_tunnels_only_for_init_net=2`, kept in `/etc/sysctl.d/90-anthology-ci.conf` on the machine. Without it every new network namespace holds tunnel devices (`tunl0`, `gre0` and others) besides `lo`, and `scripts/atl-net-test.sh`, which runs a container with no network and expects only `lo`, fails. Set it again if the machine is rebuilt.

Run these from a checkout, with `<machine>` standing for whatever shell access you have to it. Nothing but Docker is used on the machine.

Build the image (the build context goes over stdin):

```sh
tar -C ci/runner -c . | <machine> 'docker build -t anthology-ci-runner -'
```

Register runner 1. The one-time token is made on your own machine and goes over stdin to the container. It is never written to a file or a log, and it is good for one registration:

```sh
gh api -X POST repos/rbonweb/anthology/actions/runners/registration-token --jq .token | <machine> 'docker run --rm -i -v anthology-runner-1-state:/state anthology-ci-runner register anthology-runner-1'
```

Start it (`ci/runner/runner.sh` runs where Docker is, so it goes over stdin as well):

```sh
<machine> 'sh -s -- start 1' < ci/runner/runner.sh
```

`gh api repos/rbonweb/anthology/actions/runners` lists the runners and whether they are online. `<machine> 'sh -s -- status' < ci/runner/runner.sh` shows the containers and the disk.

To add a runner, repeat with the next number (the number is 1 to 9; mind the share of the machine: set `ANTHOLOGY_RUNNER_CPUS` and `ANTHOLOGY_RUNNER_MEMORY` when you start more than four).

To remove runner `n`, stop its container, remove it from the repository, then remove its volumes:

```sh
<machine> 'sh -s -- stop n' < ci/runner/runner.sh
gh api -X DELETE repos/rbonweb/anthology/actions/runners/<runner id>
<machine> 'docker volume rm anthology-runner-n-state'
```

To update the runner, change the `FROM` line of `ci/runner/Dockerfile`, build again and start each runner again. The registration survives, because it lives in the state volume. A runner also updates itself when GitHub asks it to.

## Caches

Everything slow to rebuild lives in named Docker volumes on the machine, so it stays warm between jobs and between pull requests:

- `anthology-cargo` (the cargo registry), `anthology-rustup-<digest>` (the toolchain of `rust-toolchain.toml`) and `anthology-sccache` (what the dependencies compiled), shared by both runners. Cargo locks the registry, and only this repository's code ever writes to them.
- `anthology-rust-target-<n>`: the build directory of one checkout path. Each runner has one fixed work folder, so each keeps its own target volume and builds incrementally.
- The pinned Docker images (Rust, node, gitleaks, alpine, debian, ubuntu) stay in the machine's image store.

Each job starts from an empty workspace: a job-started hook (`ci/runner/job-started.sh`) empties it with a throwaway container, so nothing a job left behind, owned by any user, reaches the next one. The same hook removes containers that a canceled job left running (every push to a pull request cancels the older run, and a container's first process ignores the signal): the ones that mount the runner's work folder.

A cache is only speed. If one goes bad or the disk fills, remove the volume (`docker volume rm`) and the next job rebuilds it. Watch the disk with the `status` command.

Four runners keep four target volumes on one 100 GB disk, and a debug build with full debug info grew each one past 30 GB (the first four-runner run failed with "No space left on device"). Two things keep that in check. The runner container sets `CARGO_PROFILE_DEV_DEBUG=0`, which `scripts/rust-test.sh` passes on to cargo, so the target folders hold no debug info. And the job-started hook removes the build volumes that no container uses (`anthology-rust-target-*`, `anthology-shims-target-*`, `anthology-atl-target`, `anthology-atl-release`) whenever less than 25 GB of the disk is free (`ANTHOLOGY_RUNNER_MIN_FREE_GB`). A removed build folder only costs its next job a rebuild; the registry, toolchain and sccache volumes are never removed.
