# Dedicated CI runners

A dedicated machine with warm caches can run part of the Rust CI jobs instead of fresh GitHub-hosted runners. It is switched off by default (see [the switch](#the-fallback-switch)). The machine runs eight runners, each in a Docker container, and only ever runs this repository's own code.

## The trust rule

This repository is public, and a self-hosted runner executes whatever a job tells it to. So a job goes to the dedicated runner only when its code is ours:

- a `push` to this repository, or
- a `pull_request` whose head branch is in this repository, and which Dependabot neither wrote nor started.

A fork pull request, `pull_request_target`, a manual or scheduled run, any other event, and a run in another repository stay on GitHub-hosted runners. So do Dependabot's pull requests: they come from a branch of this repository, but they build and test a new version of a dependency that nobody here has read. `route.sh` sends a run to hosted when the actor (`github.actor`) or the pull request's author is `dependabot[bot]`, so a person re-running its checks changes nothing.

Three lines of defense stand between a fork pull request and the machine:

1. **The route job.** `ci/jobs/route.sh` is the one place that decides, and the only file that names the runner's labels. The `route` job of `ci.yml` runs it and every dedicated job takes its answer with `runs-on: ${{ fromJSON(needs.route.outputs.runner) }}`. `crates/repo-tests/tests/ci_runner.rs` fails the build if any job names a runner label itself, if another workflow can reach the runner, or if any workflow uses `pull_request_target`. That guards against a mistake, not against a malicious pull request: a pull request changes `ci.yml` along with everything else, and could ask for the label directly.
2. **The runner itself.** The job-started hook (`ci/runner/job-started.sh`) runs before the first step of every job on the machine. It refuses the job unless the event is a `push` to this repository or a `pull_request` whose head repository is this repository, and Dependabot neither wrote nor started it. It reads the event from the payload file that the runner writes (`GITHUB_EVENT_PATH`), as JSON, so text that a pull request's author controls, such as a title or a branch name, is never taken for a field. It refuses on anything it cannot read. The hook is part of the runner image and not of the workspace, and a job cannot change the hook's environment.

   A hook that exits non-zero fails the job, **but it does not stop the job**: the runner still runs every later step whose condition is `always()` or `failure()`, and a pull request that names the label itself chooses its own steps. So when the hook ends in any way but reaching its last line (a refusal, a command in it that fails, or a HUP, INT or TERM signal) it kills the job's `Runner.Worker` process, the parent that starts the steps, found by name among the hook's own parents. With the worker gone, no step of the job can start, whatever its condition, and the runner reports the job as failed.

   What was checked: on the machine, a `workflow_dispatch` run (an event the hook refuses) that named the label and had a step with `if: always()` printed from that step before the kill was added, and never started the step after it (the job ended with no steps and no log). In `crates/repo-tests/tests/ci_runner.rs` the hook runs under a stand-in worker, for each refusal, for failures of the hook, and for TERM and HUP, under three shells: `bash -e` (how the runner, v2.338.2, starts a `.sh` hook, ignoring the shebang), the stricter `bash --noprofile --norc -e -o pipefail`, and `sh`.

   What does not hold: if the hook finds no `Runner.Worker` among its parents it kills the `Runner.Listener` instead, which takes the whole runner down (the container restarts it). If it finds neither, or a kill fails, it says so and exits non-zero, and later `always()` steps could still run. A SIGKILL of the hook itself (the out-of-memory killer, for example) cannot be caught, with the same result. A runner release that renamed these processes would need the names changed in the hook.

   Two side effects. The listener fallback leaves a window of a few milliseconds in which a live worker could start a step before the runner goes down; it matters only if the worker's name ever changes, and the fallback has never run on the machine (only in the tests). And a job canceled while the hook runs now shows as failed, not canceled, because the hook ends in a kill.
3. **The repository setting for fork pull request workflows.** It must require approval for all outside collaborators (`all_external_contributors`), so a person reads the workflow change before anything runs:

```sh
gh api -X PUT repos/rbonweb/anthology/actions/permissions/fork-pr-contributor-approval -f approval_policy=all_external_contributors
```

Read the changes to `.github/` and `ci/` before approving a fork pull request's workflow run: an approved run uses the pull request's own `ci.yml`, so it could ask for the dedicated label.

The machine holds no GitHub token. A runner has only its own registration, in a Docker volume. Jobs that need Docker use the host's Docker socket, which gives them root on the machine. That is acceptable only because of the rules above.

### Why the runners are not ephemeral

An ephemeral runner takes one job and is registered again for the next, and every registration needs a one-time token. Only an identity with admin rights on the repository can make one (`gh api -X POST repos/rbonweb/anthology/actions/runners/registration-token`, or a just-in-time runner configuration), so something on the machine would have to hold a long-lived GitHub token or App key to register a fresh runner after every job. The rule for this machine is that it holds none. So the runners are persistent, and the job-started hook is what keeps one job's leftovers from the next: it removes the containers a canceled job left running, frees idle build volumes when the disk is nearly full, and empties the workspace. What a job could leave behind outside the workspace (the runner's home folder, its volumes) is only ever our own code's, because of the three lines above. If the machine were ever given a way to register a runner without a stored token, ephemeral runners would be the next step.

## What runs where

The routing is a hybrid, so that no job waits for a slot and CI is not slower than all-hosted. On the dedicated runner (`DEDICATED` and `DEDICATED_SHARDS` in `ci_runner.rs`):

- `ledger`, `startup-budget` and `shims-distros`, where it measured at least as fast as GitHub.
- `atl-test`, which needs the host sysctl below.
- Four of the eight Linux shards: `plain-rest-2`, `all-rest-2`, `plain-rest-3` and `all-rest-3`, the lightest four. The other four (`plain-rest-1`, `all-rest-1`, `plain-replay` and `all-replay`) run on GitHub-hosted runners, in parallel with them. The list is in the `runs-on` of `rust-test-linux-shard` in `ci.yml`; a shard name that is not listed is hosted.

The latest measurement (eight runners, opt-level 1, the same commit run twice, wall time from the first job's start to the end of the `rust-test-linux` gate): **12 min 39 s with the routing on and 10 min 0 s all-hosted**. Per job, dedicated against hosted: `plain-rest-2` 215 s against 250 s, `all-rest-2` 227 s against 237 s, `plain-rest-3` 305 s against 300 s, `all-rest-3` 249 s against 324 s, `ledger` 206 s against 254 s, `startup-budget` 191 s against 269 s, `shims-distros` 280 s against 204 s, `atl-test` 388 s against 394 s. The dedicated jobs are about as fast as hosted ones, not faster, and the gate waits on `plain-rest-1` and `all-rest-1`, which are hosted in both runs and take about 500 s, so moving other jobs does not shorten the critical path. The routed run's gate time includes about 4 minutes that GitHub took to start its hosted shards (`plain-rest-1` began 241 s after the first job, against 9 s in the hosted run), so the gate times are mostly queue luck: take the per-job times as the comparison, and expect the same gate time either way. Opt-level 1 is what made the machine usable at all: before it, a shard that is 134 s there took 619 s.

Earlier, with four runners and opt-level 0: the machine has 16 vCPUs at 2.1 GHz, about four GitHub-hosted runners, and a full run has eight shards that GitHub runs at once. In the full run measured with four runners (shards on 4 CPUs each) the shards took 6.3 to 13.2 minutes against 3.1 to 8.4 on GitHub, `rust-lint` 98 s against 81 s, and the Linux gate finished 33.6 minutes after the run began. `ledger` (160 s against 212 s), `startup-budget` (111 s against 120 s) and `shims-distros` (224 s against 228 s) were as fast or faster.

On GitHub-hosted runners:

- `route`, `rust-scope` and the two gates `rust-test-linux` and `rust-test-macos`.
- `rust-lint` (98 s on the dedicated runner, 81 s on GitHub) and the other four Linux shards.
- The macOS jobs.
- `plugin-validate`, `gitleaks` and `shellcheck`.
- The short jobs `version-bump`, `memory-diff`, `vendor-check`, `lock-fresh`, `mods` and `deny`. Each takes about a minute on GitHub, off the critical path, and on the dedicated runner would only take a slot from a shard.
- `cli-syntax` and `fuzz-build`, which run cargo, rustup and npm on the host, and the runner image carries none of them.
- The release, scheduled and manual workflows.

Moving a job is a one-line change to its `runs-on` (and its `needs`, which gains `route`) plus the `DEDICATED` list in the test.

## The fallback switch

**The default is GitHub-hosted.** The routing above is switched off unless the repository variable `ANTHOLOGY_CI_RUNNER` is exactly `dedicated`. The machine stays registered and idle. The reason: the machine is not faster. At opt-level 1 with eight runners the routed run's Linux gate took 12 min 39 s against 10 min 0 s all-hosted (numbers above), and before opt-level 1 it was worse (15.2 minutes against about 8.5). Turn it on when you want to try it, for example when hosted runners are queued or busy:

```sh
gh variable set ANTHOLOGY_CI_RUNNER --body dedicated
```

To turn it off again (any other value, or none, is off):

```sh
gh variable delete ANTHOLOGY_CI_RUNNER
```

If the machine is down while it is on, jobs for the runner wait in the queue: delete the variable, which sends everything to GitHub-hosted runners.

The variable is read when a run starts, so re-run the checks of a pull request that already queued. A hosted run saves and restores the Rust cache with `actions/cache`; the dedicated runner uses its Docker volumes instead.

## The runners

Each runner is a container of the image built from `ci/runner/Dockerfile` (the official runner image, pinned by digest, plus node and npm), named `anthology-runner-<n>`, with the labels `self-hosted`, `linux`, `x64` and `anthology`. It runs as the image's non-root user, restarts unless stopped, and gets an eighth of the machine's memory and 4 CPUs: `--cpus 4 --memory 3500m`. Eight runners add up to twice the machine's 16 vCPUs, which is how GitHub-hosted runners share their hosts too, and a runner is rarely busy on all four at once. Never give a runner fewer than 4 CPUs: with 2, the shard that runs the `repo-tests` crate, which is bound by process spawns, took 610 s where 4 CPUs took 395 s. The container limit covers the runner and its steps. The Rust containers that `scripts/rust-test.sh` starts through the socket are siblings, not children, so the same share reaches them as `ANTHOLOGY_DOCKER_CPUS` and `ANTHOLOGY_DOCKER_MEMORY`, and cargo as `CARGO_BUILD_JOBS`.

CI builds the test code at `opt-level` 1 (`CARGO_PROFILE_DEV_OPT_LEVEL=1`, set in the shard, `startup-budget` and `atl-test` steps of `ci.yml`, on hosted and dedicated runners alike, and passed through `env -i` by `scripts/rust-test.sh` and `scripts/atl-test.sh`). The machine's vCPUs predict indirect calls and returns badly, which unoptimized Rust is full of: the same test binary took 117 s there against 23 s on a GitHub-hosted runner, and the slowest shard went from 619 s to 134 s at opt-level 1. Limits, disk, cache and memory were ruled out, and a RAM disk for the target folder gave nothing. The dev profile keeps debug assertions and overflow checks, and `ci_runner.rs` fails if `ci.yml` turns either off.

The machine's CPUs are slower than GitHub's, so the runner container also sets `ANTHOLOGY_PERF_FACTOR=2`. The linear-time test in `crates/anthology-pycompat/src/re.rs` multiplies its bound by it. The guard's timing tests (`assert_grows_slowly` in `crates/anthology-guard/tests/support/gd.rs`) and the shell crate's (`crates/anthology-shell/tests/support/growth.rs`) do not: they bound how much the cost grows when the input is 4 times larger, so the speed of the machine cancels out. It is a whole number, 1 when unset, which is what GitHub-hosted and local runs use. `scripts/rust-test.sh` passes it on into the container.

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

To add a runner, repeat with the next number (the number is 1 to 9; mind the share of the machine: set `ANTHOLOGY_RUNNER_CPUS` and `ANTHOLOGY_RUNNER_MEMORY` when you start more than eight, and keep each at 4 CPUs or more).

To remove runner `n`, stop its container, remove it from the repository, then remove its volumes:

```sh
<machine> 'sh -s -- stop n' < ci/runner/runner.sh
gh api -X DELETE repos/rbonweb/anthology/actions/runners/<runner id>
<machine> 'docker volume rm anthology-runner-n-state'
```

To update the runner, change the `FROM` line of `ci/runner/Dockerfile`, build again and start each runner again. The registration survives, because it lives in the state volume. A runner also updates itself when GitHub asks it to.

## Caches

Everything slow to rebuild lives in named Docker volumes on the machine, so it stays warm between jobs and between pull requests:

- `anthology-cargo` (the cargo registry), `anthology-rustup-<digest>` (the toolchain of `rust-toolchain.toml`) and `anthology-sccache` (what the dependencies compiled), shared by all runners. Cargo locks the registry, and only this repository's code ever writes to them.
- `anthology-rust-target-<n>`: the build directory of one checkout path. Each runner has one fixed work folder, so each keeps its own target volume and builds incrementally.
- The pinned Docker images (Rust, node, gitleaks, alpine, debian, ubuntu) stay in the machine's image store.

Each job starts from an empty workspace: a job-started hook (`ci/runner/job-started.sh`) empties it with a throwaway root container that runs `ci/runner/clean-workspace.sh`, so nothing a job left behind, owned by any user, reaches the next one. The container gets the runner's whole work folder, and the script checks the two folders below it itself: a job can replace either with a link (to the machine's root, say), and a link is removed and never followed. That container has no network, never pulls an image and keeps only the two capabilities that deleting other users' files needs (`DAC_OVERRIDE` and `FOWNER`). The same hook removes containers that a canceled job left running (every push to a pull request cancels the older run, and a container's first process ignores the signal): the ones that mount the runner's work folder.

A cache is only speed. If one goes bad or the disk fills, remove the volume (`docker volume rm`) and the next job rebuilds it. Watch the disk with the `status` command.

Eight runners keep eight target volumes on one 100 GB disk, and a debug build with full debug info grew each one past 30 GB (the first four-runner run failed with "No space left on device"). Two things keep that in check. The runner container sets `CARGO_PROFILE_DEV_DEBUG=0`, which `scripts/rust-test.sh` passes on to cargo, so the target folders hold no debug info. And the job-started hook removes this runner's own idle build volumes whenever less than 25 GB of the disk is free (`ANTHOLOGY_RUNNER_MIN_FREE_GB`): the two named by the checksum of the runner's own workspace path (`anthology-rust-target-<n>` and `anthology-shims-target-<n>`, as `scripts/rust-test.sh` and `ci/jobs/shims-distros.sh` name them). It never removes another runner's volume, which has no container on it between two docker runs of a job that is still live, nor the atl volumes that every runner shares. A removed build folder only costs its next job a rebuild; the registry, toolchain and sccache volumes are never removed.

## CI runner tool preflight

A project can list the tools a CI run needs in its own `.claude/anthology.json`, under `ci_tools`:

```json
{
  "ci_tools": ["<tool-one>", "<tool-two>"]
}
```

`anthology doctor --ci-runners` reads that list from the git root of the working folder and looks up each name on `PATH`. It reports the tools that are missing and exits 1 when any is absent or a name is not a plain tool name. It never runs the tools, never installs them, and never names a tool of its own: the list belongs to the project, so a repository that needs a different tool adds it there without a change to Anthology. With no list, an empty list or an unreadable file, the check is `n/a` and the exit code is 0. With `--json` the report has one `ci_runners` check.

This is separate from the dedicated runners above. It is a local preflight you can run before pushing, or as an early CI step, so a build fails with the names of the tools to install instead of a tool-not-found error deep in a job. The full list of doctor checks and the meaning of each result are in [Doctor](doctor.md#ci-runner-tool-preflight).
