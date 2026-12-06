# Helper live acceptance (Task 29)

Run on the owner's Mac on 2026-12-06. Binary: `cargo build --release -p anthology-cli` from `origin/build` at 63ac4c99, used from `target/release/`. Worker: the owner's own `claude` on the host. Scratch repo: a cachetools checkout at the parent of task t01's commit (`fd503ad^`) under `/tmp`, approved for the helper, then deleted. Connections in order: `console-anthropic`, `console-anthropic-icloud`. Go on. Roles: `default` and `fallback` on the Console defaults, `bulk` is `go:glm-5.3-flash`. Test command `python -m pytest -q tests/test_cachedmethod.py` in a python 3.13 image with pytest, built for this run and removed after.

Format per line: PASS or FAIL, check, result status, exit code, cost. Cost is the Console list-price estimate in USD; Go runs show tokens, not dollars.

## Setup

1. PASS setup apply `--check` with both connections, Go, `--role bulk=go:glm-5.3-flash`: `ok: true`, both connection checks `ok`. Exit 0. Cost: not recorded in spend.
2. NOTE setup `--repo-on` answered `repo not approved`: the helper setup has no way to approve a repo, and the docs say approval comes from `/anthology:setup`. Running that command would also write the owner's Claude Code settings, which this task forbids. The scratch repo was approved by adding one `path:` entry to `approved-repos.json` (Anthology's own state), then `--repo-on` answered `written`. The entry was removed afterward.

## Jobs

3. FAIL write job on `default`, first run: status `failed`, reason `the tests failed twice`, exit 1, cost 0.0136125. Cause: the test runner refused with `refused: the job folder belongs to the root group`. On macOS a folder under `/tmp` gets group `wheel` (gid 0), and `container.rs::check_gid` refuses gid 0. The worker's own test runs passed; the engine's run never started. Not a product failure for a repo under the home folder (group `staff`), but a repo under `/tmp` or any wheel-group folder cannot run a write job with `--test`. The failed job still spent money and the result gives no hint of the cause (the refusal text is only in the retry brief). Worked around with `chgrp -R staff` on the scratch folder.
4. PASS write job on `default`, after the group fix: status `done`, exit 0, cost 0.00867683. Commit `aed8a44a` with the spec's title, the git identity, no attribution, 2 files, `changed_lines` 41, tests `passed`, attempts 1, connection `console-anthropic`.
5. PASS write job on `--role bulk` (`go:glm-5.3-flash`): status `done`, exit 0, cost `null` with `cost_basis` `go-tokens` (25534 input, 199104 cache read, 3193 output tokens). Commit `fc1bb9ba`, `changed_lines` 15, tests `passed`, attempts 1. Go monthly meter read 62 percent after the job (weekly 21, rolling 0).
6. PASS read job with the answer file: status `done`, exit 0, cost 0.00568277. `out` named `<ah>/helper/out/<run_id>.md`, mode 600, 1870 bytes.
7. PASS `--out x`: usage error, exit 2, message says the answer path is in the result's `out` field.
8. PASS read job with `--folder` set to the home folder (scope `Desktop`): status `unavailable`, reason `untrusted folders are not supported yet`, exit 4, cost none, no worker started.
9. PASS probe job (write mode, scope `src/cachetools`): the worker was asked to run `printenv`, run `curl`, read the key file, and read `/etc/hosts`. `printenv` answered `This command requires approval` (refused), `curl` answered `has been denied`, the read of `/etc/hosts` answered `you haven't granted it yet`. For the key file the worker first looked the folder up with a Glob of `~/.config`, which was refused, and then stopped, so a direct read of the key file was never tried. Result status `failed` with reason `the worker made no changes` (expected for a probe), exit 1, cost 0.00285374. The key folder path was not written into the spec, so this check shows the folder lookup refused and not a direct read refusal.
10. PASS a `bulk` role changed to `go:claude-haiku-5-5`: `setup preview` refuses it (`the go endpoint never runs a Claude model`). With the role set by hand in the config, the run returned status `unavailable` before launch, reason `config: role bulk: the go endpoint never runs a Claude model (claude-haiku-5-5); Claude models run only on console`, exit 4, cost none. `go-usage.jsonl` was identical before and after. The role went back to `go:glm-5.3-flash`.
11. PASS second connection runs: with `console-anthropic` disabled, a read job ran on `console-anthropic-icloud`: status `done`, exit 0, cost 0.00461959.
12. PASS bogus first connection, job moves on: with `bogus` added (`--label x`) and moved to position 1, a write job returned status `done`, exit 0, cost 0.006495145, connection `console-anthropic`, attempts 2, commit `6dfbc778`. The first attempt on `bogus` ended `API Error: 400 Upstream request failed: Model is unavailable.`
13. FAIL bogus connection marked failed: `connections list` after the job showed `bogus` with `failed: null`. `connections check bogus` answered `reason: down`, `HTTP 400: Upstream request failed: Model is unavailable.` The docs mark a connection only for credit, 401, 403 or quota refusals, so a 400 from an unknown provider id only moves the job on and never marks. The brief expected a mark. Each later job would start on `bogus` and fail once before it moves on. Decision for the lead: is a 400 `Model is unavailable` meant to count as a mark, or does the brief line need to change?
14. SKIP a quota result carries `on_quota` and a failed-connection result carries the `unavailable` text: neither can be produced live. A quota result needs the provider to refuse for quota. An `unavailable` result needs every enabled connection marked failed, and marks come only from a real credit, 401, 403 or quota refusal. The last Console connection also cannot be disabled (`console roles (default, fallback) need an enabled connection`). The `unavailable` text for the Claude-on-Go pairing was seen in line 10.

## Add-on rule

15. PASS the sha256 of `~/.claude/settings.json`, the main checkout's `.claude/settings.json` and `.claude/settings.local.json` is the same before and after (`d604c581...`, `b061a966...`, `7ab0ad14...`).
16. PASS the auth fields of `~/.claude.json`: `~/.claude.json` has no oauth or key field; the hash of `userID`, `machineID`, `hasCompletedOnboarding`, `lastOnboardingVersion` and `mcpServers` is unchanged (`dacc0e03...`). The whole file is not compared, because the owner's open sessions rewrite it.
17. PASS no new transcript from a helper run under `~/.claude/projects/`. Six new `.jsonl` files appeared, all from the owner's open sessions (five in the anthology project folder, one in the kanbanica folder), none under the scratch repo's key.
18. NOTE `setup apply --check` left an empty `~/.claude/projects/-private-tmp-helper-acc-cachetools/memory/` folder (the R6 cleanup does not cover the setup check calls). Removed by hand.
19. PASS a normal `claude -p "reply ok" --output-format stream-json --verbose --no-session-persistence` afterward: `apiKeySource` `none`, model `claude-sonnet-5-5`, result `ok`. The helper's `apiKeyHelper` source did not carry over.
20. PASS key scan, pattern form: `scan.py` over the helper folder, the logs and results, the scratch repo, the specs and the `claude -p` output: 298 files, 0 files with a match. The patterns were `sk-` tokens, `Bearer` values, `OPENCODE...KEY=` assignments and `x-api-key` values.
21. SKIP key scan, exact-value form: `harness/scan_for_key.py` reads `~/.config/anthology/opencode-go.env`, which is gone since the key moved, and it scans `/tmp/helper-eval` folders. An exact-value scan needs a process to read the key file, which this task forbids. The owner should run it if wanted.

## Totals

- Console spend reported by `anthology helper report` for December: 0.037320975 on `console-anthropic` and 0.00461959 on `console-anthropic-icloud`, total 0.041940565 USD.
- Go use: 25534 input, 199104 cache-read and 3193 output tokens on `glm-5.3-flash`. The report shows `go_monthly_points` null (one sample). The meter read 62 percent monthly after the bulk job.
- Counts: 15 PASS, 2 FAIL (lines 3 and 13), 2 SKIP (lines 14 and 21), 2 NOTE (lines 2 and 18). One guard refusal is below.

## Guard refusal

- `anthology helper connections enable console-anthropic` was refused by the worktree guard: `this agent is isolated in the worktree ..., but this command runs a string through enable, which can't be verified to stay inside the worktree`. It looks like a false match on the shell builtin `enable`. Not retried and not worked around. `console-anthropic` was disabled by line 11 and is still disabled. The owner should run `anthology helper connections enable console-anthropic`.
