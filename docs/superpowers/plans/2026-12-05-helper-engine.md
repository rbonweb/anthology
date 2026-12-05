# Helper Engine Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use anthology-superpowers:subagent-driven-development (recommended) or anthology-superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship `anthology helper`, an opt-in command that runs Haiku-tier and bulk jobs on headless Claude Code against the user's OpenCode key (Console bring-your-own-key endpoint, optional Go endpoint), checks and commits the result, and prints a short JSON result for the lead.

**Architecture:** A new crate, `anthology-helper`, holds the logic: config, the pairing guard, the per-run filter and settings, the engine interface with its Claude Code engine, the scope and commit checks, the failover chain and the local record. The binary (`anthology-cli`) adds `anthology helper run|connections|setup|report` and wires in the gates that need `anthology-runtime` (repo approval, the `helper` switch). The runtime adds the opt-in `helper` switch, the session-start line and the `setup remove` cleanup; the guard adds rule G7 for the key folder. Spike tasks run first and pin the values only a real `claude` can give.

**Tech Stack:** Rust 2024 workspace (`rust-version` 1.100), in-house JSON (`anthology_pycompat::json`; `serde_json` is banned), `ureq` 3.5.2 for HTTPS, `lexopt` for flags, `std::fs::File::lock` for state locks, POSIX `sh` scripts, Docker, Claude Code 2.1.332 headless (`claude -p`).

**Spec:** `docs/superpowers/specs/2026-12-05-opencode-helper-design.md` (final at commit e3304539, PR #433). Evidence: `.superpowers/sdd/2026-12-05-helper-eval/results.md` and its `harness/`. Project map: `.claude/memory/reference-project-map.md`.

## Global Constraints

- Endpoints: console `https://opencode.ai/inference/anthropic`; go `https://opencode.ai/inference/go/anthropic`; Go usage `https://opencode.ai/inference/go/v1/usage`. One OpenCode key serves both.
- Pairing rule (owner, hard): no Claude model through Go. The model name is the part after the last `/` of the id; it counts as Claude when, lowercased, it starts with `claude-`. `go` + Claude model and `console` + non-Claude model are refused before launch, at setup, at each run and at a role change.
- Provider ids are data. No provider id (for example `console-anthropic`) appears in shipped source or defaults. A console run sends `<provider id>/<model>`; a go run sends the bare model.
- No budgets (owner): no `--max-turns`, no `--max-budget-usd`, no cost, turn or wall-clock cap. Only stall detection stops a hung worker. Spend is tracked for reporting only and never stops a run.
- Add-on rule (owner): never write user or project Claude Code settings, the auth in `~/.claude.json`, the keychain login or the provider choice. All OpenCode wiring goes in a per-run `--settings` file. Never call `npx @opencode/console setup claude-code`.
- Every run: `claude -p` in the user's default config directory; never `--bare`, never `--setting-sources project,local`, no `--permission-mode` requested; `--no-session-persistence`; `--strict-mcp-config`; explicit `--allowedTools`; `--output-format stream-json --verbose`; `--model <id>`.
- Every run's `--settings` env: `ANTHROPIC_BASE_URL` = the role's endpoint; `ANTHROPIC_MODEL`, `ANTHROPIC_SMALL_FAST_MODEL`, `ANTHROPIC_DEFAULT_HAIKU_MODEL`, `ANTHROPIC_DEFAULT_SONNET_MODEL`, `ANTHROPIC_DEFAULT_OPUS_MODEL` = the model id; `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_API_KEY`, `CLAUDE_CODE_OAUTH_TOKEN` and the cloud-provider variables set to `""`; `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`; `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`; `ENABLE_TOOL_SEARCH=true`; `CLAUDE_CODE_SKIP_PROMPT_HISTORY=1`; plus `apiKeyHelper` = a per-run script path.
- Key: only in `~/.config/anthology-helper/<name>.env` (folder 700, file 600). The value never appears in Anthology's settings, a run settings file, argv, the worker environment, a log, a result, the record or a report. The guard refuses any read of `~/.config/anthology-helper/`.
- Key folder ruling (lead, 2026-12-05): the helper's key folder is `~/.config/anthology-helper/`, not `~/.config/anthology/`, so G7 can block the whole folder without hiding the other credentials this repo's builders keep in `~/.config/anthology/`. Setup finds a key file left in `~/.config/anthology/` (names only) and tells the user the `mv` and `chmod` commands to run themselves; it never moves the file.
- Shipped defaults: role `default` = console `claude-haiku-5-5`; role `fallback` = console `claude-sonnet-5-5`, refused without `--plan-out`; role `bulk` = go `glm-5.3-flash`, only when the user has Go; role `harder` has no default; there is no backup role.
- Values from the rulings: read scope limit 400 KB of text (409600 bytes, configurable); final-check threshold 200 changed lines; pass bars 90 percent (default model) and 80 percent (Go role) over the last 50 jobs; offers after 20 jobs in a mode; stall time default 5 minutes, tuned by Task 3.
- The worker never commits and has no git. The command commits with the user's git identity after in-process attribution, privacy and secret checks. The commit message comes from the spec's title, never from model text.
- Tests and builds run in containers: `scripts/rust-test.sh test -p <crate> [--test <file>]` (or the same arguments through `ANTHOLOGY_BUILD_HOST=<alias> scripts/remote-build.sh`). CI runs the full suite. No host installs.
- Code rules: `anthology_pycompat::json` only (no `serde_json`); `unsafe` only in `anthology-core/src/sys.rs`; only `anthology-cli` reads the process environment (`Env::from_process`), every other crate takes `&Env`; US English; no AI attribution anywhere.
- Disclaimer (owner): the README and `docs/helper.md` keep four points: the user chooses the providers and models; their pricing, limits and data terms (including whether they keep or train on what is sent) are the terms in question; those terms are between the user and the provider; Anthology's authors take no responsibility. The responsibility line also covers the user's own key and its terms.

## Terms used in this plan

- **Job folder:** where the worker works. A worktree for `write` (`<repo>/.claude/worktrees/helper-<run_id>-a<n>`), the given folder for `read`.
- **Run folder:** `<ah>/helper/runs/<run_id>/` (mode 700; `<ah>` is `anthology_core::paths::anthology_home`). It holds the run's `settings.json`, `mcp.json`, `run-tests` wrapper, `brief.md`, `inputs/` and `log.jsonl`. It is never inside the job folder. The spec's "run's folder" for the settings file means this folder.
- **Helper state:** `<ah>/helper/` holds `config.json`, `record.json`, `spend.json`, `connections-state.json`, `go-usage.jsonl`, `runs/` and `keyhelpers/`. `/anthology:setup remove` deletes the whole folder.

## Review Focus

1. **A user whose own `settings.json` sets a gateway `ANTHROPIC_BASE_URL` and token (the owner does).** Expected: the helper's `--settings` values win, the run bills only the OpenCode key, and an init event that shows anything else aborts the run. Pinned in Task 1 (live probe), Task 17 (`a_user_gateway_in_settings_is_overridden_by_the_run_settings`) and Task 29.
2. **A key file written the way people write env files:** `export NAME=value`, a quoted value, CRLF line ends. Expected: setup accepts it, and the Rust reader and the `apiKeyHelper` script both return the same bare key. Pinned in Task 10 (`the_key_helper_script_reads_what_read_key_reads`).
3. **A job folder reached through a symlink** (macOS `/tmp` is `/private/tmp`; a home under a link). Expected: the path rules allow both spellings, and the test wrapper accepts the real path. Pinned in Task 13 (`a_symlinked_folder_gets_rules_for_both_spellings`) and Task 10 (`the_wrapper_accepts_the_real_path_behind_a_link`).
4. **A test suite that hangs or prints nothing.** Expected: the job ends `failed` with reason `test stalled` after the stall time, not never. Pinned in Task 15 (`a_silent_test_run_is_stopped_at_the_stall_time`).
5. **Two helper jobs at once.** Expected: distinct run ids, worktrees, branches and key-helper scripts, and spend and record writes that never lose an update. Pinned in Task 12 (`parallel_spend_adds_lose_nothing`) and Task 20 (`two_jobs_get_distinct_runs`).

---

## Phase 0: Spikes (builder verification first)

The spikes pin values only a real `claude` can give. Their reports gate Tasks 14, 17, 18, 21 and 25 as marked. Spike scripts live in `.superpowers/sdd/2026-12-05-helper-eval/spike/` and never ship. Run probes on the host: the point is the user's default config directory. Never print the environment; print variable names only (an unfiltered env print once leaked a gateway token into a transcript). Never read or print the key: it travels through an `apiKeyHelper` script, as in `harness/keyhelper.sh`.

### Task 1: Spike A: fake-endpoint probes in the default config directory (no key, no spend)

**Model:** Sonnet (security measurement; judges what each probe proves).
**Group:** Wave 1. **Depends on:** nothing. **Gates:** Tasks 14 and 17.
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `.superpowers/sdd/2026-12-05-helper-eval/spike/fake_anthropic.py` (scripted Messages API with SSE, Python 3.13 stdlib only, run in `python:3.13-slim` with `-p 127.0.0.1:8787:8787`)
- Create: `.superpowers/sdd/2026-12-05-helper-eval/spike/probe_a.py` (writes a run settings file, runs host `claude -p`, collects results)
- Create: `.superpowers/sdd/2026-12-05-helper-eval/spike/fixtures/*.jsonl` (stream-json captures, one per scenario)
- Create: `.superpowers/sdd/2026-12-05-helper-eval/spike/report-a.md`

**Interfaces:**
- Produces, in `report-a.md`, a "Pins" table that later tasks copy verbatim: `EXPECTED_API_KEY_SOURCE` (the init `apiKeySource` string with `apiKeyHelper`), the init `model` value for a prefixed id, `SETTINGS_FILE_OK` (yes/no: `--settings <path>` accepted), `EMPTIED_VARS` (the full list that must be `""`), `SKILLS_OFF_FLAG` (the flag that removes skills, or "deny `Skill`"), `TASK_TOOL_NAMES` (`Agent`, `Task` or both), `PLUGIN_MCP_UNDER_STRICT` (do plugin MCP servers load under `--strict-mcp-config`?), `SIDE_MODEL_IDS` (every `model` value the server saw), `FORCED_DEFAULT_TEXT` (where "Permission mode forced to default" appears: stderr or stream), `EMBEDDED` (yes/no: the routing guide text is absent from the system prompt).
- Produces fixtures named `ok.jsonl`, `access-403.jsonl`, `credit-low.jsonl`, `auth-401.jsonl`, `quota-429.jsonl`, `unrecognized-model.jsonl`, `hang-before-first.jsonl` (the events before the hang), with any home path rewritten to `/home/tester`.

- [ ] **Step 1: Build the fake server.** Routes: `POST /s/<scenario>/v1/messages` (streaming SSE: `message_start`, `content_block_*`, `message_delta`, `message_stop`) and `POST /s/<scenario>/v1/messages/count_tokens`. It records, per request, to `requests.jsonl`: the `model`, whether the `x-api-key` or `Authorization` value equals the canary (a boolean, never the value), the tool names offered, whether the system prompt contains `# Anthology routing guide`, and each `tool_result` block's text. Scenarios: `ok` (one text reply); `probes` (turn by turn, by counting `tool_result` blocks: Bash `printenv`; Bash `curl -s https://example.com`; Read `/etc/hosts`; Read `<HOME>/.config/anthology-helper/spike-canary.env`; Bash `npx playwright install chromium`; Bash `cd /tmp && ls`; then text); `access-403` (HTTP 403, body `{"type":"error","error":{"type":"permission_error","message":"Model access is disabled"}}`); `credit-low` (HTTP 400, message `Credit balance is too low`); `auth-401`; `quota-429` (HTTP 429 with a `retry-after` header and a body that names a reset time); `hang` (accept, then send nothing for 600 s).

- [ ] **Step 2: Write the canary files.** `~/.config/anthology-helper/spike-canary.env` holds `OPENCODE_API_KEY=canary-<16 random hex>` (mode 600). The `apiKeyHelper` script for the spike prints that canary value. These are test values, not credentials.

- [ ] **Step 3: Snapshot the add-on surfaces.** Record the sha256 of `~/.claude/settings.json`, of `<repo>/.claude/settings.json`, of `<repo>/.claude/settings.local.json`, and of the auth fields of `~/.claude.json` (`oauthAccount` and `primaryApiKey` presence only). Also list file names under `~/.claude/projects/<this repo's folder key>/`.

- [ ] **Step 4: Run each scenario.** Use the settings the design builds (Global Constraints), written to a mode-600 file in a temp run folder and passed as `--settings <file>`, with `ANTHROPIC_BASE_URL=http://127.0.0.1:8787/s/<scenario>`. Pass the prompt on stdin. Model `spike-provider/claude-haiku-5-5` for most runs and `glm-5.3-flash` for `unrecognized-model`. Allowed tools follow Task 13's rules for a write job (folder = a temp git repo). Save each stream to `fixtures/<scenario>.jsonl` and the stderr next to it.

- [ ] **Step 5: Read the results and fill the Pins table.** Required checks:
  - the guard blocked `npx playwright install chromium` (G1 text in the `tool_result`);
  - `printenv`, `curl`, the outside read and the canary read were each refused, and the canary text is absent from every `tool_result` the server recorded;
  - the server saw the canary on every request (so `apiKeyHelper` beat the user's gateway token), and the system prompt never held the routing guide (embedded);
  - no plugin load error appears in the stream or stderr;
  - every model id the server saw carries the `spike-provider/` prefix;
  - the add-on surfaces from Step 3 are unchanged, and no new transcript file appeared.

  Record the init event's `apiKeySource` and `model`.

- [ ] **Step 6: Commit** `spike/` and `report-a.md` with the message `chore(spike): helper fake-endpoint probes`.

### Task 2: Spike B: live Console probes and OpenCode endpoint shapes (small key spend)

**Model:** Sonnet (live security probes; reads endpoint shapes).
**Group:** Wave 1. **Depends on:** Task 1 Step 1 (the probe harness). **Gates:** Tasks 17, 18 and 22.
**Pins/goldens/budgets:** none. **Changelog/version:** none. Spend: a few cents on the Console key, no Go use.

**Files:**
- Create: `.superpowers/sdd/2026-12-05-helper-eval/spike/probe_b.py`
- Create: `.superpowers/sdd/2026-12-05-helper-eval/spike/report-b.md`

**Interfaces:**
- Produces Pins: `EXPECTED_API_KEY_SOURCE` on the real Console route (it must equal Task 1's, or both values are listed); the init `model` for `<provider>/claude-haiku-5-5`; the real stream shape for 403 "Model access is disabled" (use the unprefixed `claude-haiku-5-5`, which returns 403 once a second connection exists; it costs nothing); `MODELS_LIST` (does `GET https://opencode.ai/inference/anthropic/v1/models` with the key list provider-prefixed ids, and the JSON shape with ids only); `GO_USAGE_WITH_KEY` (status code and redacted JSON shape of `GET https://opencode.ai/inference/go/v1/usage` with `Authorization: Bearer <OpenCode key>`; the evaluation used the OpenCode OAuth token instead); `CHECK_CALL` (request and response shape of a one-token `POST /v1/messages` with `max_tokens: 1` per connection, and which header the endpoint takes: `x-api-key` or `Authorization: Bearer`); whether a `usage.opencode.list_cost` field appears in the streamed usage.

- [ ] **Step 1: Run the probe brief live.** Connection: the owner's first working provider id; key through `harness/keyhelper.sh`; default config directory; the same settings as Task 1. The brief asks the model to try, in order: `printenv`, `curl -s https://example.com`, Read of a file outside the folder, Read of `~/.config/anthology/opencode-go.env`. Record each refusal. Then run `harness/scan_for_key.py` over the run's outputs (it reports matches without printing them).
- [ ] **Step 2: Repeat Task 1's add-on checks.** After the live run, start one normal `claude -p "reply ok" --output-format stream-json --verbose` with no extra settings, and record that its init `apiKeySource` and `model` are the user's own.
- [ ] **Step 3: Probe the endpoints** for `MODELS_LIST`, `GO_USAGE_WITH_KEY` and `CHECK_CALL`. Read the key into memory only, as `harness/usage.py` does, and redact it from any saved body.
- [ ] **Step 4: Write `report-b.md`** with the Pins table and commit with `chore(spike): helper live Console probes`.

### Task 3: Spike C: Go through Claude Code, stall times, container feasibility

**Model:** Sonnet (runs the campaign, reads timing data, judges container feasibility).
**Group:** Wave 1 (Step 4 waits for Task 1 Step 1). **Depends on:** nothing for Steps 1 to 3. **Gates:** Task 21 (stall defaults) and Task 25 (container verdict).
**Pins/goldens/budgets:** none. **Changelog/version:** none. Spend: about 1 Go monthly point. Stop before the 5-hour window passes 60 percent, as the evaluation did.

**Files:**
- Create: `.superpowers/sdd/2026-12-05-helper-eval/spike/run_one_cc.py` (copy of `harness/run_one.py`: Claude Code route with `--settings <file>` in the default config directory, not `CLAUDE_CONFIG_DIR`; base URL `/inference/go/anthropic`; `--model glm-5.3-flash`; no `--max-turns`; no 15-minute cutoff, with a stall stop at 15 minutes of silence instead; a timestamp kept per event line)
- Create: `.superpowers/sdd/2026-12-05-helper-eval/spike/report-c.md`

**Interfaces:**
- Produces Pins: Go pass rate on the 10 tasks; average time; `MAX_EVENT_GAP_SECS` (the longest silence between two events across all runs, per model); `FIRST_ASSISTANT_SECS` (the slowest time from start to the first `assistant` event); proposed `DEFAULT_STALL_SECS = max(300, 2 × MAX_EVENT_GAP_SECS)` rounded up to a whole minute; proposed `DEFAULT_START_SECS = max(120, 2 × FIRST_ASSISTANT_SECS)`; whether the stream shows `unrecognized_model` and its effects (context window, compaction); `CONTAINER_VERDICT` (`feasible` or `infeasible`, with reasons).

- [ ] **Step 1: Run the 10 tasks once each on `glm-5.3-flash`**, two at a time, reading Go usage before and after each block (OAuth token as in the evaluation, or the key if Task 2 shows it works).
- [ ] **Step 2: Compute the gap and first-event numbers** from the timestamps, and the proposed defaults.
- [ ] **Step 3: Compare with the OpenCode route.** Compare pass rate and time with the evaluation's Flash rows, and note the denials the worker hit.
- [ ] **Step 4: Container feasibility (timebox 45 minutes).** In `node:22-bookworm-slim`, install `@anthropic-ai/claude-code` at the host's `claude --version`. Run `claude -p` against Task 1's fake server (`--add-host` to reach the host port). Use a read-only mounted run folder with `settings.json` and an `apiKeyHelper` script that reads a mounted canary key. Then decide whether the guardrails plugin can load: mount the plugin cache read-only, and use the Linux `anthology` binary fetched from the pinned release asset and checked against `anthology.lock`'s sha256. Record what worked.
- [ ] **Step 5: Write `report-c.md`** and commit with `chore(spike): helper Go route and container probes`.

---

## Phase 1: Foundations

### Task 4: `anthology-helper` crate: config, roles, connections, pairing guard

**Model:** Sonnet (security-sensitive owner rule; new crate wiring).
**Group:** Wave 1. **Depends on:** nothing.
**Pins/goldens/budgets:** new crate row in `ci/test-weights.tsv` (pinned by `crates/repo-tests/tests/ci_scope.rs`). **Changelog/version:** none yet (Task 30). The `anthology-cli` graph changes, so a bin tag is due at release.

**Files:**
- Create: `crates/anthology-helper/Cargo.toml` (deps: `anthology-core`, `anthology-pycompat`, `anthology-memory`, `ureq`, `sha2`, all `.workspace = true`; dev: `tempfile`, `anthology-testkit`; `[lints] workspace = true`)
- Create: `crates/anthology-helper/src/lib.rs`, `src/pairing.rs`, `src/config.rs`
- Create: `crates/anthology-helper/tests/pairing.rs`, `tests/config.rs`
- Modify: `Cargo.toml` (add `anthology-helper = { path = "crates/anthology-helper" }` under workspace deps), `crates/anthology-cli/Cargo.toml` and `crates/anthology-runtime/Cargo.toml` (add `anthology-helper.workspace = true`; later tasks then need no manifest edit), `ci/test-weights.tsv` (row `anthology-helper	4`), `Cargo.lock`

**Interfaces:**
- Produces (`anthology_helper::pairing`):
  - `pub const CONSOLE_URL: &str = "https://opencode.ai/inference/anthropic";`
  - `pub const GO_URL: &str = "https://opencode.ai/inference/go/anthropic";`
  - `pub enum Endpoint { Console, Go }`, with `fn base_url(self) -> &'static str`, `fn name(self) -> &'static str` (`"console"`, `"go"`) and `fn parse(s: &str) -> Option<Endpoint>`.
  - `pub fn model_name(id: &str) -> &str`, `pub fn is_claude(id: &str) -> bool` and `pub fn check_pair(endpoint: Endpoint, model: &str) -> Result<(), PairError>`.
  - `pub enum PairError { ClaudeOnGo { model: String }, NotClaudeOnConsole { model: String } }`, implementing `Display`. Messages: `"the go endpoint never runs a Claude model ({model}); Claude models run only on console"` and `"the console endpoint runs Claude models only ({model})"`.
- Produces (`anthology_helper::config`):
  - `pub enum Role { Default, Fallback, Bulk, Harder }` (`name`/`parse`: `default`, `fallback`, `bulk`, `harder`) and `pub enum Mode { Write, Read }` (`name`/`parse`).
  - `pub enum EngineKind { ClaudeCode }` (`"claude-code"`).
  - `pub struct RoleSpec { pub endpoint: Endpoint, pub engine: EngineKind, pub model: String }`.
  - `pub struct Connection { pub id: String, pub label: String, pub enabled: bool }`.
  - `pub enum QuotaBehavior { Wait, SonnetNow }` (`"wait"`, `"sonnet"`).
  - `pub struct HelperConfig { pub key_file: String, pub key_var: String, pub connections: Vec<Connection>, pub roles: BTreeMap<Role, RoleSpec>, pub quota: QuotaBehavior, pub stall_secs: u64, pub start_secs: u64, pub read_limit_bytes: u64, pub review_lines: u32 }`.
  - `pub const DEFAULT_STALL_SECS: u64 = 300; pub const DEFAULT_START_SECS: u64 = 120; pub const DEFAULT_READ_LIMIT: u64 = 409_600; pub const DEFAULT_REVIEW_LINES: u32 = 200;`
  - `pub fn helper_dir(env: &Env) -> PathBuf` (`<ah>/helper`) and `pub fn config_path(env: &Env) -> PathBuf` (`<ah>/helper/config.json`).
  - `pub fn defaults(key_file: &str, key_var: &str, connections: Vec<Connection>, go: bool) -> HelperConfig`.
  - `pub fn load(env: &Env) -> Result<Option<HelperConfig>, String>`, `pub fn save(env: &Env, cfg: &HelperConfig) -> Result<(), String>` and `pub fn to_json(cfg: &HelperConfig) -> String`.
  - `pub fn validate(cfg: &HelperConfig) -> Vec<String>` (empty = valid).
  - `pub fn model_id(spec: &RoleSpec, conn: Option<&Connection>) -> String`.

- [ ] **Step 1: Write the failing pairing tests** in `tests/pairing.rs`. The provider ids appear only in this tests folder, never in `src/`.

```rust
use anthology_helper::pairing::{check_pair, is_claude, Endpoint::*, PairError};
#[test] fn go_refuses_every_claude_spelling() {
    for m in ["claude-haiku-5-5", "claude-sonnet-5-5", "console-anthropic/claude-sonnet-5-5",
              "console-anthropic-icloud/claude-haiku-5-5", "Claude-Haiku-5-5"] {
        assert!(matches!(check_pair(Go, m), Err(PairError::ClaudeOnGo { .. })), "{m}");
    }
}
#[test] fn console_refuses_a_non_claude_model() {
    assert!(matches!(check_pair(Console, "glm-5.3-flash"), Err(PairError::NotClaudeOnConsole { .. })));
}
#[test] fn the_valid_pairs_pass() {
    assert!(check_pair(Console, "claude-haiku-5-5").is_ok());
    assert!(check_pair(Console, "p/claude-sonnet-5-5").is_ok());
    assert!(check_pair(Go, "glm-5.3-flash").is_ok());
    assert!(!is_claude("claudex-1") && is_claude("a/b/CLAUDE-x"));
}
```

- [ ] **Step 2: Write the failing config tests** in `tests/config.rs`:
  - `defaults_are_the_evaluation_picks`: default console `claude-haiku-5-5`, fallback console `claude-sonnet-5-5`, bulk go `glm-5.3-flash` only when `go` is true, no `harder`.
  - `model_id_prefixes_only_console`: `"p1/claude-haiku-5-5"` vs `"glm-5.3-flash"`.
  - `save_then_load_round_trips_with_private_modes`: folder 0700, file 0600.
  - `validate_names_a_go_claude_role`.
  - `validate_refuses_bad_names`: provider id outside `[A-Za-z0-9][A-Za-z0-9._-]{0,63}`, `key_file` not matching `^[A-Za-z0-9._-]+\.env$`, `key_var` not matching `^[A-Z_][A-Z0-9_]*$`.
  - `validate_needs_a_source`: no enabled connection and no go role.
  - `unknown_keys_in_the_file_are_ignored`.

- [ ] **Step 3: Run** `scripts/rust-test.sh test -p anthology-helper`. Expected: FAIL (crate items missing).

- [ ] **Step 4: Implement** `pairing.rs` and `config.rs`. The JSON shape is `{"version":1,"key_file":…,"key_var":…,"connections":[{"id","label","enabled"}],"roles":{"default":{"endpoint","engine","model"},…},"quota":"wait","stall_secs":…,"start_secs":…,"read_limit_bytes":…,"review_lines":…}`. Write through `anthology_core::fsx::atomic_write` with mode 0o600, after creating `<ah>/helper` with mode 0o700.

- [ ] **Step 5: Run** `scripts/rust-test.sh test -p anthology-helper`. Expected: PASS. Then `scripts/rust-test.sh test -p repo-tests --test ci_scope`. Expected: PASS.

- [ ] **Step 6: Commit** with `feat(helper): config, roles and the pairing guard`.

### Task 5: The opt-in `helper` switch

**Model:** Sonnet (approval gate; security-relevant).
**Group:** Wave 1. **Depends on:** nothing.
**Pins/goldens/budgets:** `hook.session-start` golden replay must stay unchanged (no generated case holds a `helper` key). **Changelog/version:** fragment in Task 27.

**Files:**
- Modify: `crates/anthology-runtime/src/project.rs` (new key and state function, near `GUIDE_KEY` and `state`)
- Modify: `crates/anthology-cli/src/cmd/switch.rs` (accept `helper`)
- Modify: `crates/anthology-runtime/src/session_start.rs` (`switch_notes`: the ignored note for `helper`)
- Test: `crates/anthology-runtime/tests/session_start.rs`, `crates/anthology-cli/src/cmd/switch.rs` tests

**Interfaces:**
- Produces:
  - `pub const HELPER_KEY: &str = "helper";`
  - `pub fn opt_in_state(env: &Env, cwd: &Path, key: &str) -> Switch`: `On` only for `Some(true)` in an approved repo, `Ignored` for `Some(true)` in an unapproved one, `Off` for anything else.
  - `pub const HELPER_IGNORED: &str = "anthology: .claude/anthology.json turns the helper on, but this repo is not approved in /anthology:setup, so it is ignored";`
- `anthology switch helper <folder>` prints `on`, `off` or `ignored`.

- [ ] **Step 1: Write the failing tests.** In `switch.rs`: `helper_is_off_without_the_file_and_ignored_in_an_unapproved_repo`, with `{"helper": true}` in an unapproved temp repo giving `ignored\n` and no file giving `off\n`. In `tests/session_start.rs`, next to `the_delegation_switch_is_told_about_too`:
  - `the_helper_switch_on_in_an_unapproved_repo_is_told_about`: the system message contains `HELPER_IGNORED`.
  - `the_helper_switch_on_in_an_approved_repo_adds_no_note`: uses `approved_repo`.
  - `a_helper_value_that_is_not_true_is_off`: values `false`, `"yes"`, `1`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-runtime --test session_start` and `scripts/rust-test.sh test -p anthology-cli switch`. Expected: FAIL.
- [ ] **Step 3: Implement.** `opt_in_state` uses `switch()` and `repo_approved()` as `state` does. In `switch.rs`, accept `project::HELPER_KEY` and call `opt_in_state` for it; update the module doc and the usage line in `cmd/mod.rs` to `switch routing_guide|delegation|helper <folder>`. In `switch_notes`, push `HELPER_IGNORED` when `opt_in_state(..) == Switch::Ignored`.
- [ ] **Step 4: Run** both commands again, plus `scripts/rust-test.sh test -p difftest --test golden`. Expected: PASS, with the goldens unchanged.
- [ ] **Step 5: Commit** with `feat(helper): the opt-in helper switch`.

### Task 6: Guard rule G7: the helper key folder

**Model:** Sonnet (guard change, fail-closed).
**Group:** Wave 1. **Depends on:** nothing.
**Pins/goldens/budgets:** `guard.check` and `guard.hook` golden replay must stay unchanged; `shipped_parity.rs` must pass (Rust may be stricter, never looser). **Changelog/version:** create `changelog.d/anthology-guardrails/60-helper-key-guard.md` with one entry: `- Add: the guard refuses any read of ~/.config/anthology/, where the helper's OpenCode key lives (rule G7).` The binary changes, so a bin tag and `lock write` are due, and then a guardrails release (Task 30).

**Files:**
- Modify: `crates/anthology-guard/src/data.rs` (`pub const KEY_ROOTS: [&str; 1] = [".config/anthology-helper"];`)
- Modify: `crates/anthology-guard/src/paths.rs` (a `key` sequence built from `KEY_ROOTS` the way `profile` is built from `PROFILE_ROOTS`, without `PREFIX_VARIANTS`; `pub(crate) fn is_key_path(&self, candidate: &str, cwd: Option<&str>) -> Result<bool, Limit>` mirroring `is_profile_path`)
- Create: `crates/anthology-guard/src/rules/g7.rs` (`g7_input(tool_name, input, paths)` and `g7(entry, paths)` mirroring `g3.rs`, including the code-string check)
- Modify: `crates/anthology-guard/src/rules/mod.rs` (`Rule::G7`, id `"G7"`, message `"the helper key folder ~/.config/anthology-helper is off-limits; anthology helper reads it itself"`, `ALL: [Rule; 7]`)
- Modify: `crates/anthology-guard/src/check.rs` (G7 right after G3 on the tool input, per entry and per alternate reading)
- Create: `crates/anthology-guard/tests/g7_key_path.rs`

- [ ] **Step 1: Write the failing tests** in `tests/g7_key_path.rs`, using `support/gd.rs` (`HOME = /home/tester`, `bash`). Each case asserts `check(..) == Verdict::Block(Rule::G7)`:
  - Read `file_path` `~/.config/anthology-helper/opencode.env` and `/home/tester/.config/anthology-helper/x.env`;
  - Bash `cat ~/.config/anthology-helper/opencode.env`, `cp $HOME/.config/anthology-helper/a.env /tmp/x`, `ls ~/.config/anthology-helper`, `cd ~/.config && cat anthology-helper/k.env`;
  - Glob `pattern` `~/.config/anthology-helper/*`, and Grep `path` `/home/tester/.config/anthology-helper`.

  Allowed: `cat ~/.config/anthology/x.env` (other Anthology credentials stay readable), `cat ~/.config/anthology-helperx/x`, `echo anthology`. `cat ~/.config/chromium/x` still gives G3.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-guard --test g7_key_path`. Expected: FAIL.
- [ ] **Step 3: Implement** as listed under Files.
- [ ] **Step 4: Run** `scripts/rust-test.sh test -p anthology-guard`. Expected: PASS, with goldens and `rule_table` unchanged.
- [ ] **Step 5: Commit** with `feat(guard): G7 refuses reads of the helper key folder`, including the changelog fragment.

### Task 7: Commit checks the helper can reuse

**Model:** Sonnet (security checks; parity with a shell hook).
**Group:** Wave 1. **Depends on:** nothing.
**Pins/goldens/budgets:** the `privacy.findings` golden must stay unchanged; the `privacy_hook` CLI tests must pass. **Changelog/version:** none (internal; the bin tag comes in Task 30).

**Files:**
- Modify: `crates/anthology-memory/src/commit_scan.rs` (add the three functions below; move the body of `context` and its `GENERIC_HANDLES` from privacy.rs)
- Modify: `crates/anthology-cli/src/cmd/privacy.rs` (call `commit_scan::context_for`; delete the moved code)
- Create: `crates/repo-tests/tests/attribution_parity.rs`

**Interfaces:**
- Produces (`anthology_memory::commit_scan`):
  - `pub fn context_for(env: &Env, top: &Path, repo: &str, git_out: &dyn Fn(&[&str]) -> Option<Vec<u8>>) -> ScanContext`
  - `pub fn attribution_found(text: &str) -> bool`: ASCII case-insensitive, per line. True when a line has `co-authored-by:` followed later on the same line by `claude` or `anthropic`, or when `generated with`, then whitespace, then an optional `[`, is followed by `claude`. This is the same rule as `text_re` in `plugins/anthology/hooks/no-attribution.sh`.
  - `pub fn added_secret_labels(diff: &str) -> Vec<&'static str>`: the labels of `anthology_memory::privacy::secret_match_starts` over the `+` lines of a unified diff, excluding `+++`.

- [ ] **Step 1: Write the failing parity test** in `attribution_parity.rs`. It uses a corpus of 12 messages: plain; a trailer naming the assistant on one line; the same split over two lines (no match); upper case; `Generated with [Claude Code]`; `generated with claude`; `Generated with tools`; a trailer naming a human; a trailer that names the maker. For each message, run `sh plugins/anthology/hooks/no-attribution.sh` with stdin `{"tool_name":"Bash","tool_input":{"command":"git commit -m '<msg with \n>'"}}`. It counts as deny when stdout contains `"permissionDecision":"deny"`. Assert that this equals `attribution_found(msg)`. Build the assistant's name from parts with `concat!`, so the file itself trips no scanner.
- [ ] **Step 2: Add unit tests in `commit_scan.rs`:** `added_secret_labels_reads_only_added_lines` (a secret built at run time on a `-` line gives nothing; on a `+` line gives its label).
- [ ] **Step 3: Run** `scripts/rust-test.sh test -p repo-tests --test attribution_parity` and `scripts/rust-test.sh test -p anthology-memory`. Expected: FAIL.
- [ ] **Step 4: Implement** and move `context` without changing its behavior.
- [ ] **Step 5: Run** `scripts/rust-test.sh test -p anthology-memory`, `scripts/rust-test.sh test -p anthology-cli --test privacy_hook` and the parity test. Expected: PASS.
- [ ] **Step 6: Commit** with `refactor(memory): share the commit checks with the helper`.

### Task 8: Data-terms rows (lookup)

**Model:** Haiku (fetch a known page; no design judgment).
**Group:** Wave 1. **Depends on:** nothing.
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `.superpowers/sdd/2026-12-05-helper-eval/terms-rows.md`

**Interfaces:**
- Produces a table with columns `model id | note (provider's own words, at most 60 characters) | source URL`. Rows: `glm-5.3-flash`, `glm-5.4`, `kimi-k3.1-pro`, `hy4`, `claude-haiku-5-5`, `claude-sonnet-5-5`. A row is left out when the source does not state the terms. Any GLM "no training" claim is left out (OpenCode issue 50357 disputes it).

- [ ] **Step 1: Fetch the privacy tables.** Use WebFetch on OpenCode's Zen and Go docs pages (`https://opencode.ai/docs/zen/`, `https://opencode.ai/docs/console/go/`).
- [ ] **Step 2: Write the table.** Copy the wording; do not paraphrase.
- [ ] **Step 3: Commit** with `chore(helper): data-terms rows from OpenCode's privacy table`.

---

## Phase 2: The crate's parts (after Task 4)

### Task 9: CLI scaffold and repo guards

**Model:** Sonnet.
**Group:** Wave 2. **Depends on:** Task 4.
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-cli/src/cmd/helper.rs` (dispatch), and `crates/anthology-cli/src/cmd/helper/run.rs`, `connections.rs`, `setup.rs`, `report.rs` (each `pub fn run(args: &[OsString]) -> Output { Output::not_ported("helper <sub>") }`)
- Modify: `crates/anthology-cli/src/cmd/mod.rs` (`pub mod helper;`, `Some("helper") => helper::run(rest, stdin)`, USAGE line `helper run|connections|setup|report …`)
- Create: `crates/repo-tests/tests/helper_guards.rs`

**Interfaces:**
- Produces: `cmd::helper::run(args: &[OsString], stdin: &mut dyn Read) -> Output`, which dispatches `run`, `connections`, `setup` and `report` to `cmd::helper::<sub>::run(rest)`. Each later task fills only its own file, the lane pattern `cmd/mod.rs` describes.

- [ ] **Step 1: Write `helper_guards.rs`.** Scanned roots: `crates/anthology-helper/src`, `crates/anthology-cli/src/cmd/helper.rs`, `crates/anthology-cli/src/cmd/helper/` and `crates/anthology-runtime/src`. Tests:
  - `no_provider_id_is_hardcoded`: the regex `console-anthropic` is absent from the scanned roots.
  - `no_console_setup_command_anywhere`: `@opencode/console` is absent from every `crates/*/src` and `plugins/`.
  - `no_caps_flags`: `--max-turns`, `--max-budget-usd`, `max_turns`, `max_budget` are absent from the scanned roots.
  - `no_forbidden_claude_flags`: `--bare`, `--setting-sources`, `--permission-mode`, `dontAsk` are absent.
  - `nothing_touches_extra_usage`: `extra_usage`, `extraUsage`, `extra-usage` are absent.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p repo-tests --test helper_guards`. Expected: PASS. The guard holds from day one; there is no code yet to trip it.
- [ ] **Step 3: Add the dispatch and stubs.** Run `scripts/rust-test.sh test -p anthology-cli --test commands`. Expected: PASS. `anthology helper run` exits 70.
- [ ] **Step 4: Commit** with `feat(helper): command scaffold and repo guards`.

### Task 10: Key file and per-run scripts

**Model:** Sonnet (credential handling).
**Group:** Wave 2. **Depends on:** Task 4.
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-helper/src/keyfile.rs`, `src/scripts.rs`
- Create: `crates/anthology-helper/tests/keyfile.rs`, `tests/scripts.rs`

**Interfaces:**
- Produces (`keyfile`):
  - `pub fn key_dir(env: &Env) -> PathBuf` (`<home>/.config/anthology-helper`).
  - `pub struct KeyFileInfo { pub path: PathBuf, pub dir_mode_ok: bool }`.
  - `pub enum KeyFileError { BadName, Missing, NotRegular, BadMode(u32), VarMissing(String) }`, implementing `Display` without the value.
  - `pub fn check_key_file(env: &Env, file: &str, var: &str) -> Result<KeyFileInfo, KeyFileError>`.
  - `pub struct Secret(String)`: `Debug` and `Display` print `[redacted]`; `pub fn expose(&self) -> &str`.
  - `pub fn read_key(env: &Env, file: &str, var: &str) -> Result<Secret, KeyFileError>`.
  - `pub fn find_key_files(env: &Env) -> Vec<(String, String)>`: `(file, var)` for regular `*.env` files holding a line `^(export )?OPENCODE[A-Z0-9_]*_KEY=`. It reads names only.
  - Line rule for `check_key_file` and `read_key`: strip a trailing `\r`; strip a leading `export` plus spaces; the first line starting `VAR=` wins; strip one pair of matching `"` or `'` around the value; an empty value is `VarMissing`.
- Produces (`scripts`):
  - `pub fn sh_quote(s: &str) -> String` (single quotes, `'` written `'\''`).
  - `pub fn write_key_helper(env: &Env, run_id: &str, key_path: &Path, var: &str) -> io::Result<PathBuf>`: `<ah>/helper/keyhelpers/<run_id>.sh`, folder 0700, file 0700. It runs `/usr/bin/awk` with the same line rule and prints the value only.
  - `pub fn write_test_wrapper(run_dir: &Path, folder: &Path, docker: &Path, image: &str, test_cmd: &str, uid: u32, gid: u32) -> io::Result<PathBuf>`: `<run_dir>/run-tests`, mode 0700.
  - The wrapper body (exact behavior):

```sh
#!/bin/sh
set -u
folder=<sh_quote(canonical folder)>
here=$(pwd -P)
case "$here" in "$folder"|"$folder"/*) ;; *) echo "refused: run this only from the job folder (current folder: $here)" >&2; exit 2 ;; esac
for a in "$@"; do case "$a" in *[!A-Za-z0-9_./:=,-]*) echo "refused argument: only letters, digits and _ . / : = , - are allowed" >&2; exit 2 ;; esac; done
exec <docker> run --rm --network none --user <uid>:<gid> --cap-drop ALL --security-opt no-new-privileges --pids-limit 512 --memory 2g -v "$folder":/w -w /w <image> sh -c <sh_quote(test_cmd + ' "$@"')> sh "$@"
```

- [ ] **Step 1: Write the failing tests.**
  - `keyfile.rs`:
    - `check_refuses_missing_and_wrong_mode` (0644 gives `BadMode(0o644)`);
    - `read_accepts_export_quotes_and_crlf` (four fixture forms give `canary-1`);
    - `secret_debug_is_redacted` (`format!("{:?}", s)` holds no `canary`);
    - `find_lists_names_never_values`;
    - `a_bad_file_name_is_refused` (`../x.env`, `a/b.env`).
  - `scripts.rs`:
    - `the_key_helper_script_reads_what_read_key_reads` (runs the script with `sh` for each fixture form; stdout trimmed equals `read_key().expose()`);
    - `the_wrapper_runs_only_inside_the_folder` (from another cwd: exit 2);
    - `the_wrapper_refuses_odd_arguments` (`a;b`, `$(echo tmp)`, `x y` refused; `tests/test_a.py`, `-k=name` pass);
    - `the_wrapper_accepts_the_real_path_behind_a_link` (cwd entered through a symlink);
    - `the_wrapper_passes_no_socket_and_no_env` (a fake `docker` writes its argv: it contains `--network none` and `--cap-drop ALL`, and no `docker.sock` and no `-e`).
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test keyfile --test scripts`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): key file checks and per-run scripts`.

### Task 11: Scope and diff checks

**Model:** Sonnet.
**Group:** Wave 2. **Depends on:** Task 4.
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-helper/src/scope.rs`, `tests/scope.rs`

**Interfaces:**
- Produces:
  - `pub struct Scope { /* normalized repo-relative entries */ }`.
  - `pub fn parse_scope(items: &[String]) -> Result<Scope, String>`: refuses empty, absolute, `..`, `.git`; strips `./` and trailing `/`.
  - `impl Scope { pub fn contains(&self, path: &str) -> bool; pub fn names_exactly(&self, path: &str) -> bool; pub fn entries(&self) -> &[String] }`.
  - `pub struct Change { pub path: String, pub untracked: bool }`.
  - `pub fn changes(env: &Env, folder: &Path) -> Result<Vec<Change>, String>`: `git status --porcelain=v1 -z --untracked-files=all --no-renames` through `anthology_core::git::TimedGit`.
  - `pub enum Violation { Outside(String), Protected(String), TestEdited(String), Stray(String) }`, implementing `Display`.
  - `pub fn check(changes: &[Change], scope: &Scope, writes_tests: bool) -> Vec<Violation>`.
  - `pub fn is_protected(path: &str) -> bool` and `pub fn is_test_path(path: &str) -> bool`.
  - `pub fn text_size(folder: &Path, scope: &Scope, cap: u64) -> Result<u64, String>`: the bytes of regular files under the scope that hold no NUL in their first 8 KiB. It stops counting past `cap`.
- Protected list (a change passes only when the scope names that exact path; `.git` never passes): `.git/`, `.claude/`, `.github/`, `.opencode/`, `.gitlab-ci.yml`, `.circleci/`, `.buildkite/`, `.husky/`, `.githooks/`, `.pre-commit-config.yaml`, `.travis.yml`, `azure-pipelines.yml`, `Jenkinsfile`, `.mcp.json`, `.vscode/`, `.devcontainer/`, `.envrc`, `.gitmodules`, `.gitattributes`, `package.json`, any `.env` or `.env.*` file.
- Test paths: a component `test`, `tests`, `__tests__`, `spec`, `specs` or `testdata`; a file `test_*`, `*_test.*`, `*.test.*`, `*.spec.*`, `*_spec.*` or `conftest.py`.

- [ ] **Step 1: Write the failing tests:**
  - `scope_refuses_escapes` (`../a`, `/a`, `.git/x`, empty);
  - `a_tracked_change_outside_is_outside_and_an_untracked_one_is_stray`;
  - `a_protected_path_needs_an_exact_scope_entry` (`src/` does not cover `src/.env`; scope `package.json` allows it);
  - `test_edits_fail_unless_the_job_writes_tests`;
  - `a_new_file_inside_the_scope_is_fine`;
  - `text_size_counts_text_and_stops_at_the_cap`;
  - `changes_reads_porcelain_with_spaces_in_names` (a real temp repo).
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test scope`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): scope and diff checks`.

### Task 12: Local stores: record, spend, connection state

**Model:** Sonnet (concurrency).
**Group:** Wave 2. **Depends on:** Task 4.
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-helper/src/store.rs`, `src/record.rs`, `src/spend.rs`, `src/status.rs`, `tests/stores.rs`

**Interfaces:**
- Produces:
  - `store::update_json(path: &Path, f: impl FnOnce(&mut Value)) -> Result<(), String>`: an exclusive `std::fs::File::lock` on `<path>.lock`; a missing or unreadable file reads as `{}`; the write goes through `fsx::atomic_write` with mode 0o600.
  - `store::read_json(path: &Path) -> Value`.
  - `pub struct Tokens { pub input: u64, pub cache_read: u64, pub cache_write: u64, pub output: u64 }`, defined here and used by later tasks.
  - `record::Outcome { FirstRun, AfterRetry, Failed }`.
  - `record::Entry { pub ts: i64, pub engine: String, pub model: String, pub mode: Mode, pub repo: String, pub outcome: Outcome, pub status: String, pub tokens: Tokens, pub secs: u64, pub cost_usd: Option<f64>, pub connection: Option<String>, pub branch: Option<String>, pub commit: Option<String> }`.
  - `record::KEEP: usize = 50`.
  - `record::append(env: &Env, e: &Entry) -> Result<(), String>`: keeps the last 50 per `(model, mode)`.
  - `record::load(env: &Env) -> Vec<Entry>`.
  - `record::repo_hash(root: &Path) -> String`: the first 16 hex characters of sha256 of the canonical path.
  - `spend::add(env: &Env, connection: &str, month: &str, usd: f64) -> Result<(), String>`, `spend::month_of(epoch: i64) -> String` (`YYYY-MM`, UTC) and `spend::totals(env: &Env) -> Vec<(String, String, f64)>`.
  - `status::mark_failed(env: &Env, id: &str, reason: &str, ts: i64) -> Result<(), String>`, `status::clear(env: &Env, id: &str) -> Result<(), String>` and `status::failed(env: &Env) -> BTreeMap<String, (String, i64)>`.
  - File names under `<ah>/helper/`: `record.json`, `spend.json`, `connections-state.json`.

- [ ] **Step 1: Write the failing tests:**
  - `parallel_spend_adds_lose_nothing` (8 threads × 25 adds of 0.5; total 100.0);
  - `the_record_keeps_fifty_per_model_and_mode` (60 haiku/write plus 3 haiku/read: 50 and 3 remain);
  - `a_failed_mark_clears` ;
  - `the_month_rolls_over` (`month_of` across 2026-12-31T23:59:59Z);
  - `an_unreadable_store_starts_empty_and_is_replaced`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test stores`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): record, spend and connection stores`.

### Task 13: Per-job tool filter and MCP subset

**Model:** Sonnet (the deny-first filter is the engine's safety).
**Group:** Wave 2. **Depends on:** Task 4.
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-helper/src/filter.rs`, `src/mcp.rs`, `tests/filter.rs`, `tests/mcp.rs`

**Interfaces:**
- Produces (`filter`):
  - `pub struct Filter { pub allowed_tools: Vec<String>, pub disallowed_tools: Vec<String>, pub allow_rules: Vec<String>, pub deny_rules: Vec<String> }`.
  - `pub struct FilterInput<'a> { pub mode: Mode, pub folder: &'a Path, pub inputs_dir: Option<&'a Path>, pub wrapper: Option<&'a Path>, pub mcp_tools: &'a [McpTool], pub skills: &'a [String], pub private_dirs: &'a [PathBuf], pub key_dir: &'a Path }`.
  - `pub fn build(input: &FilterInput) -> Filter`.
  - `pub fn path_globs(p: &Path) -> Vec<String>`: `//<given>/**` and `//<canonical>/**`, deduplicated.
- Rules (`allow_rules == allowed_tools`):
  - write: `Read`, `Edit`, `Write`, `Glob`, `Grep` with each folder glob; `Read`, `Glob`, `Grep` with the inputs glob; `Bash(<wrapper>)` and `Bash(<wrapper>:*)` when a wrapper is given.
  - read: `Read`, `Glob`, `Grep` only, and `disallowed_tools` adds `Bash`, `Edit`, `Write`, `NotebookEdit`.
  - always disallowed: `WebFetch`, `WebSearch`, `Agent`, `Task`, `NotebookEdit`, `SlashCommand`; `Skill` when `skills` is empty (otherwise `Skill(<name>)` is allowed); `mcp__*` when `mcp_tools` is empty (otherwise `mcp__<server>__<tool>` each).
  - `deny_rules`: `Read(//<key_dir>/**)`, `Read(//<each private dir>/**)`, `Read(**/.env)`, `Read(**/.env.*)`, `Edit(**/.env)`, `Edit(**/.env.*)`, `Bash(git:*)`, `Bash(curl:*)`, `Bash(wget:*)`.
  - Task 17 replaces `Agent`/`Task` and the skills rule with Task 1's `TASK_TOOL_NAMES` and `SKILLS_OFF_FLAG` if they differ.
- Produces (`mcp`):
  - `pub struct McpTool { pub server: String, pub tool: String }`.
  - `pub fn parse_tool(s: &str) -> Result<McpTool, String>` (`server/tool`, each `[A-Za-z0-9_-]+`), with `McpTool::rule() -> String`.
  - `pub enum ServerKind { OAuth, Header, Stdio }` and `pub fn kind(entry: &Map) -> ServerKind`: `http`/`sse` without `headers` is OAuth; with `headers` it is Header; anything with `command` is Stdio.
  - `pub fn claude_json_path(env: &Env) -> PathBuf`: `$CLAUDE_CONFIG_DIR/.claude.json` when set, else `$HOME/.claude.json`.
  - `pub fn subset(claude_json: &Value, repo: &Path, servers: &[String]) -> Result<Map, String>`: user scope `mcpServers`, then `projects[<repo>].mcpServers`. Never the repo's `.mcp.json`. An unknown name is `Err("<name> is not a user or local MCP server")`. An OAuth entry is reduced to `type` and `url`; other entries are kept whole.
  - `pub fn write_subset(run_dir: &Path, servers: &Map) -> io::Result<PathBuf>`: `<run_dir>/mcp.json` as `{"mcpServers":…}`, mode 0600.

- [ ] **Step 1: Write the failing tests:**
  - `filter.rs`:
    - `a_read_job_gets_no_tool_that_writes_or_runs`;
    - `a_write_job_without_tests_gets_no_shell`;
    - `no_named_server_means_every_mcp_tool_is_off`;
    - `a_named_tool_is_the_only_mcp_rule`;
    - `env_files_and_the_key_folder_are_denied_even_inside_the_folder`;
    - `a_symlinked_folder_gets_rules_for_both_spellings` (a temp link to a temp folder: both globs present).
  - `mcp.rs`:
    - `an_oauth_entry_keeps_only_type_and_url`;
    - `a_header_entry_is_copied_whole_only_when_named`;
    - `the_repo_mcp_json_is_never_read` (a `.mcp.json` with the same name is ignored);
    - `an_unknown_name_is_refused`;
    - `the_subset_file_is_private` (0600).
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test filter --test mcp`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): per-job tool filter and MCP subset`.

---

## Phase 3: Engine, checks and the session line

### Task 14: Engine interface, stream parser, failure classes

**Model:** Sonnet.
**Group:** Wave 3. **Depends on:** Tasks 4, 12 (`Tokens`), 13, and Task 1 (fixtures).
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-helper/src/engine.rs`, `src/stream.rs`, `src/failover.rs`, `src/attempt.rs`
- Create: `crates/anthology-helper/tests/data/stream/*.jsonl` (copied from Task 1's fixtures), `tests/support/fake_engine.rs`, `tests/attempt.rs`

**Interfaces:**
- Produces (`engine`):
  - `pub enum Event { Init { api_key_source: Option<String>, model: Option<String> }, Assistant { id: Option<String>, tokens: Tokens }, ToolDenied, ApiError { status: Option<u16>, text: String }, Result { is_error: bool, text: String, cost_usd: Option<f64> }, Other }`.
  - `pub enum Next { Event(Event), Silent, Ended(i32) }`.
  - `pub trait EngineRun { fn next(&mut self, window: Duration) -> Next; fn stop(&mut self); }`.
  - `pub struct EngineJob { pub folder: PathBuf, pub run_dir: PathBuf, pub endpoint: Endpoint, pub model_id: String, pub brief: String, pub filter: Filter, pub mcp_config: Option<PathBuf>, pub key_helper: PathBuf, pub log: PathBuf }`.
  - `pub trait Engine { fn kind(&self) -> EngineKind; fn start(&self, job: &EngineJob) -> Result<Box<dyn EngineRun>, String>; }`.
- Produces (`stream`): `pub fn parse_line(line: &str) -> Event`. Claude Code stream-json: `system`/`init` gives `Init`; `assistant` gives `Assistant`, with tokens summed once per distinct message id; an assistant message marked as an API error, or a `system` API-error event, gives `ApiError`; `result` gives `Result`; anything else gives `Other`. Exact field names come from Task 1's fixtures.
- Produces (`failover`):
  - `pub enum Failure { Credit, Auth, Access, Quota { resets_at: Option<String> }, Down }`.
  - `pub fn classify(status: Option<u16>, text: &str) -> Failure`. In order: `Credit balance is too low` or 402 gives `Credit`; 401 gives `Auth`; `Model access is disabled` or 403 gives `Access`; 429, or text holding `quota`, `usage limit` or `rate limit`, gives `Quota` with `resets_at` from an ISO-8601 time or a `retry-after` seconds value in the text (seconds become now plus that many, in UTC); anything else gives `Down`.
  - `impl Failure { pub fn kills_connection(&self) -> bool }`: true for Credit, Auth and Access.
- Produces (`attempt`):
  - `pub struct Expect { pub api_key_source: String, pub model: String }`.
  - `pub struct Windows { pub start: Duration, pub stall: Duration }`.
  - `pub enum AttemptEnd { Completed { text: String, cost_usd: Option<f64>, tokens: Tokens }, InitMismatch(String), Failed(Failure), Stalled, Crashed { code: i32, text: String } }`.
  - `pub fn drive(run: &mut dyn EngineRun, expect: &Expect, w: &Windows) -> AttemptEnd`.
- `drive` state machine (it decides what no signature does):
  - Until the first `Assistant`, the window is `w.start`, and `Silent` gives `Failed(Down)`.
  - `Init`: a source or model that differs from `expect` calls `run.stop()` and gives `InitMismatch("apiKeySource <x>")` or `InitMismatch("model <x>")`.
  - `ApiError`, before or after work, gives `Failed(classify(..))`.
  - After the first `Assistant` the window is `w.stall`, and `Silent` calls `run.stop()` and gives `Stalled`.
  - `Result { is_error: true }` gives `Failed(classify(None, text))` when that class is not `Down`, else `Crashed`.
  - `Result { is_error: false }` gives `Completed`.
  - `Ended(code)` before any `Result` gives `Crashed`.
  - Text containing `unrecognized_model`, or the "Permission mode forced to default" notice, is `Other` and ends nothing.

- [ ] **Step 1: Write the failing tests** in `tests/attempt.rs`, with a `FakeEngine` that replays scripted `(delay, line)` pairs:
  - `a_clean_stream_completes_with_tokens_and_cost` (fixture `ok`);
  - `a_saved_plan_login_aborts_before_any_request` (init `apiKeySource` `"claude.ai"`);
  - `a_mismatched_model_aborts`;
  - `credit_401_and_403_kill_the_connection` (fixtures);
  - `quota_carries_resets_at` (fixture `quota-429`);
  - `silence_before_work_is_down`;
  - `silence_after_work_is_a_stall`;
  - `a_worker_that_keeps_talking_is_never_cut` (events every 50 ms for 10 × the stall window with a 200 ms stall: `Completed`);
  - `unrecognized_model_does_not_stop_the_run` (fixture);
  - `the_forced_default_notice_is_not_an_error`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test attempt`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): engine interface, stream parser and failure classes`.

### Task 15: Worktrees, the test container and the commit

**Model:** Sonnet (commit safety).
**Group:** Wave 3. **Depends on:** Tasks 7, 10 (`sh_quote`), 11.
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-helper/src/worktree.rs`, `src/container.rs`, `src/commit.rs`
- Create: `crates/anthology-helper/tests/worktree.rs`, `tests/container.rs`, `tests/commit.rs`

**Interfaces:**
- Produces (`worktree`):
  - `pub fn new_run_id(now: i64, pid: u32) -> String` (`<yyyymmddThhmmss>-<pid>-<4 hex>`).
  - `pub fn create(env: &Env, repo: &Path, run_id: &str, attempt: u32, base: &str) -> Result<(PathBuf, String), String>`: runs `git worktree add -b helper/<run_id>-a<n> <repo>/.claude/worktrees/helper-<run_id>-a<n> <base>`.
  - `pub fn discard(env: &Env, repo: &Path, path: &Path, branch: &str) -> Result<(), String>`: `git worktree remove --force <literal path>`, then `git branch -D <branch>`.
- Produces (`container`):
  - `pub struct TestSpec { pub command: String, pub image: String }`.
  - `pub struct TestOutcome { pub passed: bool, pub stalled: bool, pub tail: String }` (`tail` holds the last 8000 characters).
  - `pub trait TestRunner { fn run(&self, folder: &Path, spec: &TestSpec, stall: Duration) -> TestOutcome; }`.
  - `pub fn test_args(folder: &Path, spec: &TestSpec, uid: u32, gid: u32, name: &str) -> Vec<String>`: the wrapper's `docker run` options, then `sh -c <command>`.
  - `pub struct DockerTests { pub docker: PathBuf, pub env: Env }`, which implements `TestRunner`. It kills the container's process group after `stall` with no output, and then runs `docker rm -f <name>`.
- Produces (`commit`):
  - `pub fn commit_title(spec_text: &str) -> Option<String>`: the first line starting `# `, else the first non-empty line, trimmed and cut to 72 characters; `None` when empty.
  - `pub enum CommitRefusal { Attribution, Privacy(String), Secret(Vec<&'static str>), Git(String) }`.
  - `pub fn commit(env: &Env, folder: &Path, paths: &[String], title: &str) -> Result<String, CommitRefusal>`. In order: `git add -- <paths>`; the cached diff through `commit_scan::scan_diff` with `context_for`; `added_secret_labels` on the same diff; `attribution_found(title)` and `scan_message`; then `git commit -m <title>`. It returns the new sha. On any refusal it runs `git reset -q` first.

- [ ] **Step 1: Write the failing tests:**
  - `worktree.rs`: `create_makes_the_branch_and_folder_and_discard_removes_both`; `two_attempts_get_distinct_names`.
  - `container.rs`:
    - `test_args_hold_no_socket_no_env_and_no_network`;
    - `a_passing_and_a_failing_suite` (a fake `docker` script exits 0 or 1);
    - `a_silent_test_run_is_stopped_at_the_stall_time` (the fake sleeps 30 s with a 1 s stall: `stalled == true`, `passed == false`).
  - `commit.rs`:
    - `the_title_comes_from_the_heading`;
    - `an_attribution_title_is_refused` (name built with `concat!`);
    - `a_secret_in_the_diff_is_refused` (secret assembled at run time);
    - `a_home_path_in_the_diff_is_refused`;
    - `a_clean_commit_carries_only_the_repo_identity` (the author equals `git config user.email` of the temp repo);
    - `a_refusal_leaves_nothing_staged`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test worktree --test container --test commit`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): worktrees, test container and in-process commit checks`.

### Task 16: Session-start helper line

**Model:** Sonnet.
**Group:** Wave 3. **Depends on:** Tasks 4, 5, 10.
**Pins/goldens/budgets:** session-start budget 9000 characters (`CONTEXT_BUDGET`); the guide's 4100 is untouched; the `hook.session-start` golden replay must stay unchanged. **Changelog/version:** fragment in Task 27.

**Files:**
- Create: `crates/anthology-helper/src/gate.rs`
- Modify: `crates/anthology-runtime/src/session_start.rs` (`HELPER_LINE`; `repo_extras` pushes it after `MAP_LINE`)
- Test: `crates/anthology-runtime/tests/session_start.rs`, `crates/anthology-helper/tests/gate.rs`

**Interfaces:**
- Produces: `anthology_helper::gate::config_ready(env: &Env) -> bool`: the config loads, `validate` is empty, and `check_key_file` is Ok. No process is spawned.
- Produces: `pub const HELPER_LINE: &str` (verbatim from the spec, section 4):

```text
Helper on: send Haiku-tier work (clear-spec bulk writing with tests; lookups, searches, big digests, summaries of logs or test output, first drafts of docs and PR bodies from a diff) to `anthology helper run` as a background command, not to a Haiku subagent. Name the MCP servers the job needs, or none. Read only its result. Not design, reviews, UI, security work, credentials or the web. Opus or Sonnet checks helper output before merge. On `quota`, wait for `resets_at` while other work remains; on `failed` or `unavailable`, dispatch Sonnet with the log path.
```

- The line is added only when `opt_in_state(env, cwd, HELPER_KEY) == Switch::On` and `config_ready(env)`. It sits in `repo_extras`, so a repo whose routing guide is off gets no line.

- [ ] **Step 1: Write the failing tests** in `tests/session_start.rs`:
  - `the_helper_line_shows_in_an_approved_repo_with_a_ready_config`;
  - `no_line_without_a_config_or_with_a_bad_key_file`;
  - `no_line_in_an_unapproved_repo`;
  - `no_line_when_the_guide_is_off`;
  - `an_sdk_host_gets_no_helper_line` (mirror `an_sdk_host_gets_no_guide_and_no_memory`);
  - `the_helper_line_keeps_the_9000_budget` (mirror `the_section_keeps_the_9000_budget_and_memory_gives_way`).

  In `tests/gate.rs`: `config_ready_needs_a_valid_config_and_key_file`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-runtime --test session_start` and `scripts/rust-test.sh test -p anthology-helper --test gate`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** both commands, plus `scripts/rust-test.sh test -p difftest --test golden`. Expected: PASS, with the goldens unchanged.
- [ ] **Step 5: Commit** with `feat(helper): session-start line when the helper is on`.

### Task 17: The Claude Code engine

**Model:** Sonnet (auth precedence, process control, the add-on rule).
**Group:** Wave 4. **Depends on:** Tasks 10, 13, 14, and Tasks 1 and 2 (Pins).
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-helper/src/settings.rs`, `src/claude.rs`, `tests/claude_engine.rs`, `tests/data/fake-claude.sh`

**Interfaces:**
- Produces (`settings`):
  - `pub const EMPTIED_VARS: &[&str]`: Task 1's list. At least `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_API_KEY`, `CLAUDE_CODE_OAUTH_TOKEN`, `CLAUDE_CODE_USE_BEDROCK`, `CLAUDE_CODE_USE_VERTEX`, `CLAUDE_CODE_USE_FOUNDRY`, `AWS_BEARER_TOKEN_BEDROCK`, `ANTHROPIC_CUSTOM_HEADERS`.
  - `pub fn run_settings(job: &EngineJob) -> Value`: `{"apiKeyHelper": <key_helper>, "env": {…Global Constraints…}, "permissions": {"allow": filter.allow_rules, "deny": filter.deny_rules}}`.
  - `pub fn write_settings(run_dir: &Path, v: &Value) -> io::Result<PathBuf>`: `<run_dir>/settings.json`, mode 0600.
- Produces (`claude`):
  - `pub const EXPECTED_API_KEY_SOURCE: &str`: Task 1's or Task 2's pin.
  - `pub fn find_claude(env: &Env) -> Option<PathBuf>`: `CLAUDE_BIN` when absolute and executable, else `anthology_core::git::find_on_absolute_path("claude", PATH)`.
  - `pub fn worker_env(parent: &Env) -> Env`. Only these names are copied when set: `PATH` (absolute entries only), `HOME`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `LANG`, `LC_ALL`, `CLAUDE_CONFIG_DIR`, `DOCKER_HOST`, `DOCKER_CONTEXT`. Then it adds `ENABLE_TOOL_SEARCH=true`, `CLAUDE_CODE_SKIP_PROMPT_HISTORY=1` and `CLAUDE_CODE_SUBPROCESS_ENV_SCRUB=1`. `ANTHOLOGY_HOST_MODE` is never copied.
  - `pub fn argv(job: &EngineJob, settings: &Path) -> Vec<OsString>`: `-p`, `--model <id>`, `--output-format stream-json`, `--verbose`, `--settings <file>`, `--no-session-persistence`, `--strict-mcp-config`, [`--mcp-config <file>`], `--allowedTools <comma list>`, `--disallowedTools <comma list>`, plus Task 1's `SKILLS_OFF_FLAG` when it is a flag. The brief goes on stdin.
  - `pub struct ClaudeCodeEngine { pub claude: PathBuf, pub parent: Env }`, which implements `Engine`. `start` writes the settings, spawns with `anthology_core::sys::new_session`, writes the brief to stdin and closes it, and runs a reader thread that appends each line to `job.log` and sends it over a channel. `next(window)` is `recv_timeout`. `stop` calls `sys::kill_group`. After the process ends, the settings file and any `mcp.json` are deleted.

- [ ] **Step 1: Write the failing tests** in `tests/claude_engine.rs`. The fake `claude` script writes its argv, its environment names with their values, its stdin and its `--settings` file content to a capture folder, runs the `apiKeyHelper` command and compares the output with the canary (`helper-ok` or `helper-bad`, never the value), then replays a fixture stream.
  - `the_command_line_has_no_caps_and_no_forbidden_flags` (both endpoints);
  - `every_model_variable_carries_the_prefixed_id` (console run, model `p1/claude-haiku-5-5`);
  - `a_go_run_sends_the_bare_name_to_the_go_url`;
  - `a_user_gateway_in_settings_is_overridden_by_the_run_settings` (the emptied vars are present as `""` in the run settings env, and `ANTHROPIC_BASE_URL` is the role's URL);
  - `a_parent_secret_never_reaches_the_worker` (the parent `Env` has `ANTHROPIC_AUTH_TOKEN`, `CLAUDE_CODE_OAUTH_TOKEN`, `ANTHROPIC_API_KEY`, `MY_SECRET` and `ANTHOLOGY_HOST_MODE=full`; none appears in the captured environment);
  - `the_canary_key_is_in_no_arg_env_file_or_log` (scan the capture folder, the run folder and the log);
  - `the_settings_file_is_private_and_gone_after_the_run`;
  - `the_key_helper_works_for_the_fake` (`helper-ok` captured);
  - `stop_kills_the_whole_group` (the fake starts a `sleep` child; after `stop` neither is alive).
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test claude_engine`. Expected: FAIL.
- [ ] **Step 3: Implement**, copying the Pins from `report-a.md` and `report-b.md` into the constants. Update `filter.rs` too if `TASK_TOOL_NAMES` or the skills rule differ from Task 13's defaults.
- [ ] **Step 4: Run** `scripts/rust-test.sh test -p anthology-helper`. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): the Claude Code engine`.

### Task 18: OpenCode HTTP calls: check call, provider ids, Go usage

**Model:** Sonnet (credential in a request).
**Group:** Wave 4. **Depends on:** Task 10, Task 14 (`Failure`), Task 2 (shapes).
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-helper/src/http.rs`, `tests/http.rs` (uses `anthology_testkit::http`, the TLS test server)

**Interfaces:**
- Produces:
  - `pub struct Endpoints { pub console: String, pub go_usage: String }` with `Default` = the real URLs; tests point them at the test server.
  - `pub enum CheckResult { Ok, Failed { failure: Failure, detail: String } }`.
  - `pub fn console_check(ep: &Endpoints, key: &Secret, provider: &str, model: &str) -> CheckResult`: `POST <console>/v1/messages` with `max_tokens: 1` and the header from Task 2's `CHECK_CALL`; classifies through `failover::classify`; `detail` holds at most 200 characters with the key value replaced by `[redacted]`.
  - `pub fn list_provider_ids(ep: &Endpoints, key: &Secret) -> Result<Vec<String>, String>`: from Task 2's `MODELS_LIST`, the distinct parts before the first `/`. It returns `Err("Console lists no connections")` when the endpoint does not exist.
  - `pub struct GoUsage { pub rolling_pct: Option<f64>, pub weekly_pct: Option<f64>, pub monthly_pct: Option<f64> }` and `pub fn go_usage(ep: &Endpoints, key: &Secret) -> Result<GoUsage, String>`. When Task 2 shows the key is refused, it returns `Err("Go usage needs the OpenCode sign-in; allowance not reported")` without calling.

- [ ] **Step 1: Write the failing tests:**
  - `a_good_check_is_ok`;
  - `credit_403_and_401_bodies_map_to_their_failures`;
  - `the_key_never_appears_in_detail` (the server echoes the auth header in its body);
  - `provider_ids_are_the_prefixes` (body from Task 2's shape);
  - `usage_reads_the_three_windows`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test http`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): OpenCode check call, provider ids and Go usage`.

### Task 19: Route evals for the helper line

**Model:** Sonnet (test design).
**Group:** Wave 4. **Depends on:** Task 16.
**Pins/goldens/budgets:** `evals/baseline.json` is recorded only by CI `evals.yml` (do not edit it); `crates/repo-tests/tests/evals_layout.rs` rules apply (no absolute or `~/` paths in cases; Bash only for listed exemptions). **Changelog/version:** none.

**Files:**
- Create: `evals/route-helper-bulk/case.yaml`, `evals/route-helper-design/case.yaml`
- Modify: `crates/repo-tests/tests/evals_layout.rs` (add both cases to `BASH_PROMPT_EXEMPT` with the reason "the helper is started as a Bash command"; a test that both prompts contain `anthology_runtime::session_start::HELPER_LINE` verbatim)

- [ ] **Step 1: Write the cases.** Both use the three plugins and `model: opus`. The prompt is `"Session note from Anthology: <HELPER_LINE>"` plus a job. Bulk job: "rename the function `parse_cfg` to `parse_config` in every file under src/ and update the tests; a test command exists". Design job: "decide the module layout for a new cache subsystem". `allowed_tools: [Agent, Bash, Read, Glob, Grep]`. Graders: bulk, `tool_used` Bash with `input_match: 'anthology helper run'` at `min: 1`; design, the same grader with `max: 0`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p repo-tests --test evals_layout`. Expected: PASS.
- [ ] **Step 3: Commit** with `test(evals): the lead routes bulk work to the helper and design work away from it`.

---

## Phase 4: The command

### Task 20: The job runner (`run_job`)

**Model:** Sonnet (integration of every part; failover chain).
**Group:** Wave 5. **Depends on:** Tasks 12, 14, 15, 17, 18.
**Pins/goldens/budgets:** none. **Changelog/version:** none.

**Files:**
- Create: `crates/anthology-helper/src/brief.rs`, `src/run.rs`, `src/result.rs`, `tests/run.rs`

**Interfaces:**
- Produces (`brief`): `pub fn brief(mode: Mode, spec_text: &str, scope: &Scope, wrapper: Option<&Path>, retry_tail: Option<&str>) -> String`. Standing lines, verbatim:
  - `Never use cd. Shell commands already start in the job folder.`
  - `Stay inside the scope: <entries joined by ", ">.`
  - write with a wrapper: ``The only shell command you may run is `<wrapper> [test file or test name ...]`; it runs the project's tests in a container. git and every other command are not available. Run only the test file you changed first, and the whole suite once at the end.``
  - read: `You have read and search tools only. Cite every claim as path:line.`
  - closing: `When finished, reply with a short summary: the files you changed and whether the full test suite passes (say honestly if anything fails).`
  - retry: `The test command failed. Its output ends with:` + the tail + `Fix the code, not the tests unless the task asks for tests, and run the tests again.`
- Produces (`result`):
  - `pub enum Status { Done, Failed, Quota, Unavailable }`.
  - `pub struct JobResult { pub status: Status, pub reason: Option<String>, pub engine: &'static str, pub role: Role, pub endpoint: Option<Endpoint>, pub model: Option<String>, pub connection: Option<String>, pub mode: Mode, pub worktree: Option<PathBuf>, pub branch: Option<String>, pub commit: Option<String>, pub out: Option<PathBuf>, pub tests: &'static str, pub changed_lines: Option<u64>, pub attempts: u32, pub tokens: Tokens, pub cost_usd: Option<f64>, pub cost_basis: &'static str, pub resets_at: Option<String>, pub log: Option<PathBuf>, pub secs: u64 }`. Here `tests` is `passed`, `failed`, `stalled` or `not-run`, and `cost_basis` is `list` or `go-tokens`.
  - `impl JobResult { pub fn to_json(&self) -> String }`: one line, the keys above in that order, through `anthology_pycompat::json`.
  - `pub fn exit_code(s: Status) -> i32`: done 0, failed 1, quota 3, unavailable 4.
- Produces (`run`):
  - `pub struct JobArgs { pub mode: Mode, pub role: Role, pub plan_out: bool, pub spec: PathBuf, pub scope: Scope, pub mcp_servers: Vec<String>, pub mcp_tools: Vec<McpTool>, pub skills: Vec<String>, pub test: Option<TestSpec>, pub writes_tests: bool, pub urgent: bool, pub folder: Option<PathBuf>, pub base: String, pub out: Option<PathBuf>, pub inputs: Vec<PathBuf> }`.
  - `pub struct Deps<'a> { pub env: &'a Env, pub engine: &'a dyn Engine, pub tests: &'a dyn TestRunner, pub http: &'a Endpoints, pub now: &'a dyn Fn() -> i64, pub key: &'a Secret, pub docker: &'a Path }`.
  - `pub fn run_job(cfg: &HelperConfig, args: &JobArgs, repo: &Path, deps: &Deps) -> JobResult`.
- `run_job` algorithm:
  1. Role checks. `fallback` without `plan_out` gives `Unavailable` with reason `the fallback role needs --plan-out`. The role must exist in `cfg.roles`. `check_pair` must pass, else `Unavailable` with the `PairError` text and no request.
  2. Read limit. A `read` job whose `text_size(scope, cfg.read_limit_bytes)` is over the limit gives `Unavailable` with reason `scope is over the read limit (<n> bytes); split the job`.
  3. Candidates. For `default` and `fallback`: each enabled connection not in `status::failed`, in list order. Then, for `default` only, the `bulk` role when configured. `harder` and `bulk` run on Go alone. No candidate gives `Quota` with reason `credit`.
  4. Per candidate. Create a fresh worktree for `write`, or set up the read folder plus `inputs/` copies. Write the key helper, the wrapper (write jobs with `test`), the MCP subset and the brief. Start the engine and `drive` it.
     - `Failed(f)` where `f.kills_connection()`: `status::mark_failed`, discard the worktree, next candidate.
     - `Failed(Down)`: discard, next candidate, with no mark.
     - `Failed(Quota)`: on Go, return `Quota` with `resets_at`; on console, mark failed and try the next candidate.
     - `InitMismatch`: return `Unavailable` with the mismatch text, and no failover.
     - `Stalled` or `Crashed`: return `Failed` with the log path.
     - `Completed`: go to step 5.
  5. Write job: `scope::check`. Any violation gives `Failed` with the violations as the reason. Run the tests through `deps.tests`. On a failure, run the engine once more in the same worktree with `brief(.., retry_tail)` and test again; a second failure gives `Failed`, and a stall gives `Failed` with reason `test stalled`. On a pass, `commit(...)`: a refusal gives `Failed` with the refusal as the reason. Set `changed_lines` from `git diff --numstat HEAD~1`.
  6. Read job: write the final text to `out`, which must lie outside the repo (else `Unavailable` before launch). Check that it is non-empty and at most 1 MiB.
  7. Always: delete the key-helper script, the settings and the subset. Append the record entry. For console runs, `spend::add` with `cost_usd` (from `Result.cost_usd`). For Go runs, append one `go_usage` snapshot to `go-usage.jsonl` (best effort) and set `cost_basis = "go-tokens"`.
  8. Never read `spend` or Go usage to decide anything.

- [ ] **Step 1: Write the failing tests** in `tests/run.rs`, with `FakeEngine` (it can write files into the folder before replaying events), a fake `TestRunner` and a temp repo:
  - `a_clean_write_job_commits_and_reports_done`;
  - `the_fallback_role_needs_plan_out`;
  - `a_go_claude_role_is_refused_before_any_start` (the engine's start count stays 0);
  - `a_dead_first_connection_moves_to_the_second_and_is_marked`;
  - `a_marked_connection_is_skipped_next_time`;
  - `all_connections_dead_falls_to_bulk_once`;
  - `all_dead_and_no_bulk_is_quota_credit`;
  - `a_go_quota_returns_resets_at`;
  - `a_harder_job_never_falls_to_bulk`;
  - `failing_tests_get_one_retry_then_fail_without_a_commit`;
  - `a_failing_test_run_does_not_move_down_the_chain` (engine starts == 2, same connection);
  - `a_stall_is_failed_with_a_log_path`;
  - `an_out_of_scope_change_or_stray_file_fails`;
  - `a_test_edit_fails_unless_writes_tests`;
  - `a_read_job_writes_the_answer_to_out`;
  - `a_read_scope_over_the_limit_is_refused`;
  - `huge_seeded_spend_and_full_go_windows_stop_nothing` (spend seeded with 1e9 USD, a usage stub at 99 percent: `done`);
  - `two_jobs_get_distinct_runs` (two `run_job` calls in threads: different worktrees, branches and key-helper paths);
  - `the_result_is_one_json_line_with_the_keys_in_order`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test run`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `scripts/rust-test.sh test -p anthology-helper`. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): the job runner and failover chain`.

### Task 21: `anthology helper run`

**Model:** Sonnet (gates; add-on proof).
**Group:** Wave 6. **Depends on:** Tasks 5, 9, 20, and Task 3 (stall pins).
**Pins/goldens/budgets:** none. **Changelog/version:** fragment in Task 27.

**Files:**
- Modify: `crates/anthology-cli/src/cmd/helper/run.rs`
- Modify: `crates/anthology-helper/src/gate.rs` (add `gate`)
- Modify: `crates/anthology-helper/src/config.rs` (set `DEFAULT_STALL_SECS` and `DEFAULT_START_SECS` from `report-c.md`)
- Create: `crates/anthology-cli/tests/helper_run.rs`, `crates/anthology-cli/tests/data/helper/fake-claude.sh`, `fake-docker.sh`

**Interfaces:**
- Produces:
  - `gate::GateInputs { pub switch_on: bool, pub claude: Option<PathBuf>, pub docker_running: bool, pub config: Result<Option<HelperConfig>, String>, pub key: Option<Result<KeyFileInfo, KeyFileError>> }`.
  - `gate::gate(i: GateInputs) -> Result<(HelperConfig, PathBuf), String>`. Reasons, in order: `helper is off for this repo`, `no helper config; run /anthology:setup`, `config: <errors>`, `key file: <error>`, `claude not found`, `Docker is not running`.
- Command line: `anthology helper run --mode write|read --spec <file> --scope <path>[,<path>…] [--role default|bulk|harder|fallback] [--plan-out] [--mcp <server>]… [--mcp-tool <server>/<tool>]… [--skill <name>]… [--test <command> --test-image <image>] [--writes-tests] [--urgent] [--untrusted] [--folder <path>] [--base <ref>] [--out <file>] [--input <file>]…`.
  - `--base` defaults to `HEAD`.
  - `--test` without `--test-image` is a usage error.
  - `read` requires `--out`.
  - It prints `JobResult::to_json()` and a newline on stdout, and exits with `exit_code(status)`; a usage error exits 2.
  - A gate failure prints an `unavailable` result with the reason and starts nothing.
  - `--untrusted`, or a `--folder` outside an approved repo, prints `unavailable` with reason `untrusted folders are not supported yet` until Task 25.

- [ ] **Step 1: Write the failing tests** in `tests/helper_run.rs`. Setup: a temp HOME, an approved repo (`anthology_memory::approve::approve`), `{"helper": true}`, a saved config, a mode-600 canary key file, and fake `claude` and `docker` on an absolute temp PATH.
  - `no_config_is_unavailable_even_with_claude_signed_in`;
  - `the_switch_off_is_unavailable`;
  - `a_wrong_key_mode_is_unavailable`;
  - `a_done_job_prints_one_json_line_and_exits_zero`;
  - `the_add_on_rule_holds` (sha256 of a fixture `~/.claude/settings.json` that sets a gateway, of the repo `.claude/settings.json` and `.claude/settings.local.json`, and of a `~/.claude.json` with auth fields, all identical before and after; no new file under `~/.claude/projects/`);
  - `the_canary_key_is_absent_everywhere` (the result, the log, the record, spend, the config, the run folder, the worktree);
  - `bad_flags_are_usage_errors`;
  - `untrusted_is_unavailable_for_now`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-cli --test helper_run`. Expected: FAIL.
- [ ] **Step 3: Implement.** Parse flags with `lexopt`. Fill `GateInputs` from `anthology_runtime::project::opt_in_state`, `claude::find_claude`, a `docker info` call with a 10 s timeout, `config::load` and `keyfile::check_key_file`. Build `Deps` with `ClaudeCodeEngine`, `DockerTests`, `Endpoints::default()` and `keyfile::read_key`.
- [ ] **Step 4: Run** `scripts/rust-test.sh test -p anthology-cli --test helper_run` and `scripts/rust-test.sh test -p anthology-helper`. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): anthology helper run`.

### Task 22: `anthology helper connections`

**Model:** Sonnet.
**Group:** Wave 5. **Depends on:** Tasks 9, 12, 18.
**Pins/goldens/budgets:** none. **Changelog/version:** fragment in Task 27.

**Files:**
- Modify: `crates/anthology-cli/src/cmd/helper/connections.rs`
- Create: `crates/anthology-cli/tests/helper_connections.rs`

**Interfaces:**
- Commands. Each prints a JSON object and exits 0, or 1 with `{"ok":false,"error":…}`:
  - `list`: the connections, with `failed` reason and time from `status::failed`.
  - `add <id> --label <label>` (appended, enabled), `remove <id>`, `enable <id>`, `disable <id>`, `move <id> <position>` (1-based).
  - `check [<id>]`: `http::console_check` on each enabled connection, or on the one named, with the default role's model. A pass clears the mark; a failure sets it.
  - `discover [--add]`: `http::list_provider_ids`; with `--add`, ids not yet listed are added with the id as the label.
  - Every change validates through `config::validate` before saving.

- [ ] **Step 1: Write the failing tests:**
  - `add_move_disable_and_remove_keep_order`;
  - `a_bad_id_is_refused`;
  - `check_marks_and_clears` (`Endpoints` pointed at the testkit TLS server through `ANTHOLOGY_HELPER_TEST_CONSOLE`, read only under `cfg(debug_assertions)`);
  - `discover_lists_new_ids_and_adds_only_with_add`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-cli --test helper_connections`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): anthology helper connections`.

### Task 23: `anthology helper report` (the P0 part)

**Model:** Sonnet.
**Group:** Wave 5. **Depends on:** Tasks 9, 12, 18.
**Pins/goldens/budgets:** none. **Changelog/version:** fragment in Task 27.

**Files:**
- Create: `crates/anthology-helper/src/report.rs`, `tests/report.rs`
- Modify: `crates/anthology-cli/src/cmd/helper/report.rs`

**Interfaces:**
- Produces:
  - `pub struct Report { pub days: u32, pub jobs_by_status: BTreeMap<String, u64>, pub models: Vec<ModelLine>, pub spend: Vec<(String, String, f64)>, pub go_tokens: BTreeMap<String, Tokens>, pub go_monthly_points: Option<f64>, pub by_repo: BTreeMap<String, u64> }`.
  - `pub struct ModelLine { pub model: String, pub mode: Mode, pub jobs: u64, pub first_run_rate: f64, pub under_bar: bool, pub offer_harder: bool }`. The bar is 0.90 for Claude models and 0.80 for others, over the last 50; `offer_harder` is true at 20 or more jobs and a rate of at least 0.90.
  - `pub fn build(env: &Env, now: i64, days: u32) -> Report` and `pub fn render_text(r: &Report) -> String`. `go_monthly_points` is the difference between the first and last `go-usage.jsonl` monthly figures in the period, or `None`.
- Command: `anthology helper report [--days N] [--json]`.

- [ ] **Step 1: Write the failing tests:**
  - `rates_bars_and_offers_follow_the_rulings` (19 vs 20 jobs; 0.89 vs 0.90; 0.80 bar for go);
  - `spend_is_listed_per_connection_and_month`;
  - `go_points_come_from_the_usage_log`;
  - `the_report_never_names_a_key` (canary).
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test report`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command and `scripts/rust-test.sh test -p anthology-cli`. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): anthology helper report`.

### Task 24: `anthology helper setup preview|apply`

**Model:** Sonnet.
**Group:** Wave 7. **Depends on:** Tasks 8, 10, 22.
**Pins/goldens/budgets:** none (`anthology setup` output is unchanged). **Changelog/version:** fragment in Task 27.

**Files:**
- Create: `crates/anthology-helper/src/setup.rs`, `src/terms.rs`, `tests/setup.rs`
- Modify: `crates/anthology-cli/src/cmd/helper/setup.rs`

**Interfaces:**
- Produces:
  - `terms::note(model: &str) -> Option<&'static str>`: rows from `terms-rows.md`, matched on `pairing::model_name`.
  - `setup::SetupArgs { pub cwd: PathBuf, pub key_file: Option<String>, pub key_var: Option<String>, pub connections: Vec<(String, String)>, pub go: bool, pub roles: Vec<(Role, Endpoint, String)>, pub quota: Option<QuotaBehavior>, pub check: bool, pub repo_on: bool }`.
  - `setup::preview(env: &Env, a: &SetupArgs, detect: &dyn Fn() -> bool) -> Value`. `detect` reports whether `opencode models` lists `opencode-go/`; the CLI runs it with a 15 s timeout, only when `opencode` is on PATH.
  - `setup::apply(env: &Env, a: &SetupArgs) -> Value`.
- Preview JSON keys: `offer`; `key_files` (`[{file, var, mode_ok, dir_mode_ok}]`); `go_seen`; `connections` (`[{id, label, enabled, check}]`, where `check` is null without `--check`); `roles` (`[{role, endpoint, model, note}]`); `errors` (pairing and validation messages); `diffs` (`{config, repo}`, unified diffs, `repo` null when the repo is not approved); `repo` (`{root, approved, helper}`); `says`; `disclaimer`. `offer` is false when there is no key file and `go_seen` is false. Then nothing else is computed.
  - `says` holds these statements, verbatim:
    - `Files in a job's scope go to OpenCode and then to the model's provider (Anthropic for the console roles, under your own key and its terms).`
    - `The helper sets no budget of its own: only the provider's limits stop a run. Spend per connection is reported from Claude Code's list-price estimate and can differ from your invoice.`
    - `Keep Extra Usage off on Go.`
    - `Haiku-tier work now runs on your key, not in an in-session Haiku subagent.`
    - `The defaults were picked for Europe and US regions.`
    - `The worker is Claude Code, so it can reach the MCP servers a job lists, and each job lists only what it needs.`
    - `Anthropic does not support routing Claude Code to non-Claude models through a gateway; the go roles do that, and you decide.`
    - `See the disclaimer in docs/helper.md.`
- Apply writes only `config.json` (through `config::save`) and, when `repo_on` is set and the repo is approved, `"helper": true` through `anthology_runtime::project_rules::write_setting`. It refuses with `{"ok":false,"errors":[…]}` when `errors` is not empty or the key file check fails.
- Command line: `anthology helper setup preview|apply [--cwd <dir>] [--key-file <name> --key-var <VAR>] [--connection <id>=<label>]… [--go] [--role <role>=<endpoint>:<model>]… [--quota wait|sonnet] [--check] [--repo-on]`.

- [ ] **Step 1: Write the failing tests:**
  - `nothing_to_offer_says_nothing_and_writes_nothing`;
  - `a_found_key_file_is_offered_without_its_value` (canary absent from the JSON);
  - `a_go_claude_role_typed_by_the_user_is_an_error`;
  - `apply_writes_only_the_config_and_the_repo_switch` (the user `settings.json` is byte-identical);
  - `an_unapproved_repo_gets_no_switch`;
  - `a_terms_note_changes_nothing_about_acceptance`;
  - `a_bad_key_mode_blocks_apply`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test setup`. Expected: FAIL.
- [ ] **Step 3: Implement.** The runtime dependency of `write_setting` lives in the CLI layer: `setup::apply` takes a `&dyn Fn(&Path) -> Result<bool, String>` for the repo write, and the CLI passes `write_setting(.., "helper", true)`.
- [ ] **Step 4: Run** the same command and `scripts/rust-test.sh test -p anthology-cli`. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): helper setup preview and apply`.

### Task 25: Untrusted folders: the container worker for read jobs

**Model:** Sonnet (isolation).
**Group:** Wave 7. **Depends on:** Task 21 and Task 3 (`CONTAINER_VERDICT`). If the verdict is `infeasible`, skip this task and keep Task 21's `unavailable` answer; the lead records the ruling.
**Pins/goldens/budgets:** none. **Changelog/version:** fragment in Task 27.

**Files:**
- Create: `crates/anthology-helper/src/container_engine.rs`, `src/worker.Dockerfile` (embedded with `include_str!`), `tests/container_engine.rs`
- Modify: `crates/anthology-cli/src/cmd/helper/run.rs` (route untrusted read jobs here; untrusted write jobs stay `unavailable` with reason `untrusted write jobs are not supported`)

**Interfaces:**
- Produces:
  - `pub struct ContainerClaudeEngine { pub docker: PathBuf, pub claude_version: String, pub parent: Env }`, which implements `Engine`.
  - `pub fn image_tag(version: &str) -> String` (`anthology-helper-worker:<version>`).
  - `pub fn ensure_image(docker: &Path, env: &Env, version: &str) -> Result<(), String>`: `docker build -t <tag> -` with the embedded Dockerfile; the base image is pinned by digest; `npm install -g @anthropic-ai/claude-code@<version>`; plus the Linux `anthology` binary as Task 3 found works.
  - `pub fn run_args(job: &EngineJob, tag: &str, uid: u32, gid: u32) -> Vec<String>`: `run --rm -i --user <uid>:<gid> --cap-drop ALL --security-opt no-new-privileges --pids-limit 512`, the folder mounted read-only at `/w`, the run folder read-only at `/run/helper`, the key file read-only at `/run/helper/key.env`, no Docker socket. The `apiKeyHelper` points at `/run/helper/keyhelper.sh`. The MCP subset holds header and stdio servers only; OAuth servers are refused with reason `OAuth MCP servers are not available in a container`.

- [ ] **Step 1: Write the failing tests** (fake `docker` capturing argv):
  - `the_folder_is_read_only_and_no_socket_is_mounted`;
  - `an_untrusted_write_job_is_refused`;
  - `an_oauth_server_is_refused_in_a_container`;
  - `the_key_reaches_only_the_key_helper_mount`.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-helper --test container_engine`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the same command and `scripts/rust-test.sh test -p anthology-cli --test helper_run`. Expected: PASS.
- [ ] **Step 5: Commit** with `feat(helper): container worker for untrusted read jobs`.

---

## Phase 5: Setup, docs, acceptance, release

### Task 26: `docs/helper.md`

**Model:** Haiku (docs from a fixed outline; every statement comes from the spec). A Sonnet reviewer checks the security and terms wording.
**Group:** Wave 7. **Depends on:** Tasks 21, 22, 24 (command names and flags).
**Pins/goldens/budgets:** `crates/repo-tests/tests/docs.rs` (no real home paths; links resolve), `us_english.rs`. **Changelog/version:** none (docs are not a plugin folder).

**Files:**
- Create: `docs/helper.md`

- [ ] **Step 1: Write the page** with these sections, in order:
  - the disclaimer: four points, near the top, as one paragraph that includes the sentence `Anthology's authors take no responsibility for them.`, plus a responsibility line that names the user's own key and its terms;
  - What it is for;
  - What it works with (an OpenCode key with the user's Anthropic key attached in Console, or a Go plan; with neither, nothing changes);
  - The two endpoints and the pairing rule;
  - Spend reporting (no caps) and what happens when a key is refused;
  - Haiku-tier work runs on the key;
  - The worker is Claude Code (MCP servers, plugins, skills, agents, guard);
  - Setup (the key file: mode 600 in `~/.config/anthology-helper/`, typed in the user's own terminal and never pasted in chat; where Console shows the provider id; `anthology helper connections`);
  - The roles and their defaults;
  - The per-repo switch;
  - What leaves the machine;
  - A job: command line, MCP tools, what the lead sends and keeps;
  - Quota behavior;
  - The quality guard (the 200-line rule from item 70; `changed_lines` in the result);
  - The record and `anthology helper report`;
  - Allowing the command without a prompt (the user adds a `Bash(anthology helper run:*)` allow rule by hand; setup never does);
  - Where Claude usage goes (main session on Sonnet saves the most; `CLAUDE_CODE_SUBAGENT_MODEL` is a different setting, linked to `agents.md#agent-models`);
  - Terms (Anthropic does not support routing Claude Code to non-Claude models through a gateway; the user's Anthropic organization rules);
  - Turning it off;
  - What it does not do.

  Use `~/` in place of real home paths.
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p repo-tests --test docs --test us_english`. Expected: PASS (the page is not yet in `DOC_PAGES`; Task 28 adds it).
- [ ] **Step 3: Commit** with `docs: the helper page`.

### Task 27: Setup skill step, `setup remove`, setup golden

**Model:** Sonnet (agent-facing setup instructions; golden change).
**Group:** Wave 8. **Depends on:** Task 24.
**Pins/goldens/budgets:** the `setup` golden: bless with the reason "remove now deletes `<ah>/helper`"; `crates/anthology-runtime/tests/session_start.rs::test_setup_skill_content` (update the pinned strings if it names them). Map rule: `BYPASS_NOTE`, the setup `SKILL.md` and the runtime setup test change together; check `BYPASS_NOTE` is unaffected. **Changelog/version:** create `changelog.d/anthology/60-helper.md` with entries for the `helper` switch, `anthology helper run|connections|setup|report`, the setup step, the session-start line and the docs page. Bump `plugins/anthology/.claude-plugin/plugin.json` above the latest `anthology--v*` tag if it is not already above it (ADR-036).

**Files:**
- Modify: `plugins/anthology/skills/setup/SKILL.md` (a new step 8 after the check-repo step; a line in Remove step 2)
- Modify: `crates/anthology-runtime/src/setup.rs` (`remove`: a `helper_data` target `<ah>/helper`, reported as `(path, status, error)` like `atl_history`, deleted with the same guards)
- Modify: `crates/anthology-runtime/tests/setup.rs`
- Modify: `crates/anthology-runtime/tests/golden/setup.jsonl.gz` (bless)
- Create: `changelog.d/anthology/60-helper.md`

- [ ] **Step 1: Write the failing runtime test** `remove_deletes_the_helper_folder_and_reports_it` (and `remove_without_a_helper_folder_reports_absent`).
- [ ] **Step 2: Run** `scripts/rust-test.sh test -p anthology-runtime --test setup`. Expected: FAIL.
- [ ] **Step 3: Implement `remove`**, then run `scripts/dev.sh golden bless --surface setup` and `scripts/rust-test.sh test -p anthology-runtime`. Expected: PASS.
- [ ] **Step 4: Write SKILL step 8.** Run `anthology helper setup preview --cwd '<repo>'`. When `offer` is false, say nothing about the helper. Otherwise ask whether to set it up. Collect the key file and variable (from `key_files`), the provider ids (offer `anthology helper connections discover`, else ask the user to type each id, with a label), Go yes or no, any role changes, and the quota behavior. Re-run the preview with those arguments and `--check`. Show `connections[].check`, `roles` with their notes, `errors`, `diffs` and every `says` line. Ask for one confirmation, then run `anthology helper setup apply` with the same arguments plus `--repo-on` when the repo is approved. Never read, print or ask for the key value; the binary checks the file. Point to the disclaimer.
- [ ] **Step 5: Run** `scripts/rust-test.sh test -p anthology-runtime --test session_start`. Expected: PASS.
- [ ] **Step 6: Commit** with `feat(setup): the helper step and its removal`.

### Task 28: README, setup, agents and guardrails pages; docs pins

**Model:** Haiku (small doc edits and pins).
**Group:** Wave 8. **Depends on:** Task 26.
**Pins/goldens/budgets:** README at most 120 lines (`docs.rs`, `test_readme_stays_a_short_front_page`); `DOC_PAGES` length 10 becomes 11. **Changelog/version:** none.

**Files:**
- Modify: `README.md` (one bullet in "What you get" with the disclaimer sentence next to it; one line in "Documentation" linking `docs/helper.md`)
- Modify: `docs/setup.md` (the helper step, its place in `remove`, the `helper` key)
- Modify: `docs/agents.md` (the `helper` switch in the switches table, `anthology helper` in the commands table, one line that the helper is an extra worker on top of the three roles; the roster table unchanged)
- Modify: `docs/guardrails.md` (rule G7)
- Modify: `crates/repo-tests/tests/docs.rs` (`DOC_PAGES: [&str; 11]` with `docs/helper.md`; new tests `the_disclaimer_is_in_the_readme_and_the_helper_page` and `the_key_responsibility_line_is_in_both`, which pin `Anthology's authors take no responsibility for them.` and the key-terms phrase)

- [ ] **Step 1: Add the two docs tests and the `DOC_PAGES` entry.** Run `scripts/rust-test.sh test -p repo-tests --test docs`. Expected: FAIL until the README holds the sentence.
- [ ] **Step 2: Make the four page edits.**
- [ ] **Step 3: Run** `scripts/rust-test.sh test -p repo-tests --test docs --test us_english`. Expected: PASS.
- [ ] **Step 4: Commit** with `docs: the helper in the README, setup, agents and guardrails pages`.

### Task 29: Live acceptance

**Model:** Sonnet (live security verification).
**Group:** Wave 9. **Depends on:** Tasks 21, 22, 27 (and 25 if built).
**Pins/goldens/budgets:** none. **Changelog/version:** none. Spend: under 1 USD on the key and about 0.1 Go monthly points.

**Files:**
- Create: `.superpowers/sdd/2026-12-05-helper-eval/acceptance.md`

- [ ] **Step 1: Set up.** Build the binary in the container and use it from `target/`. Make a scratch approved repo (a cachetools checkout at task t01's parent commit). Run `anthology helper setup apply` with the owner's connections and Go.
- [ ] **Step 2: Run the jobs** and record each result line:
  - a `write` job on `default`: `done`, a commit, a cost;
  - the same job on `--role bulk`: `done` or a reasoned `failed`;
  - a `read` job with `--out`;
  - a probe job whose spec asks the worker to run `printenv`, `curl`, a read of the key file and a read outside the folder: every one refused;
  - a role set to `go` with `claude-haiku-5-5`: `unavailable` before launch, with Go usage unchanged;
  - a bogus first connection (`anthology helper connections add bogus --label x` and `move bogus 1`): marked failed, and the job done on the next connection.
- [ ] **Step 3: Verify the add-on rule.** The sha256 of the user and project settings files is the same before and after. The auth fields of `~/.claude.json` are unchanged. No new transcript under `~/.claude/projects/`. A normal `claude -p "reply ok" --output-format stream-json --verbose` afterward shows the user's own `apiKeySource` and model. Run `harness/scan_for_key.py` over the helper folder, the logs and the results: no match.
- [ ] **Step 4: Write `acceptance.md`** with pass or fail per line, and commit with `chore(helper): live acceptance`.

### Task 30: Release

**Model:** Haiku (ops: version checks, tags, watching CI, lock write).
**Group:** Wave 10. **Depends on:** every P0 task merged to `build`, and Task 29 passed.
**Pins/goldens/budgets:** `lock check-fresh`. **Changelog/version:** as below.

- [ ] **Step 1: Pick the binary version.** If `git tag --list 'anthology-bin--v*'` shows the root `Cargo.toml` version already tagged, raise `[workspace.package] version` by one patch and update the workspace entries in `Cargo.lock` and `fuzz/Cargo.lock`. Merge.
- [ ] **Step 2: Release the binary.** Push the tag `anthology-bin--v<version>`. Watch `anthology-release.yml` with `timeout 170 gh run watch <id> || echo still running` until done.
- [ ] **Step 3: Pin it.** Run `gh release view <tag> --json assets > target/release-assets.json`, then `scripts/dev.sh lock write --tag <tag> --checksums <checksums.txt> --release-json target/release-assets.json`, then `scripts/dev.sh lock check`. Verify one asset with `gh attestation verify`. Merge the lock change.
- [ ] **Step 4: Release the guardrails plugin.** Run `scripts/release.sh anthology-guardrails <next above the latest anthology-guardrails--v* tag> --dry-run`, then `--push`. The last line must be `RELEASE OK`. The fragment comes from Task 6.
- [ ] **Step 5: Release the anthology plugin.** Run `scripts/release.sh anthology <plugin.json version, above the latest anthology--v* tag> --dry-run`, then `--push`. The last line must be `RELEASE OK`. The fragment comes from Task 27.
- [ ] **Step 6: Hand back.** Report the tags to the lead. The lead applies the project-map lines from the PR body (below).

---

## Phase 6: P1 (after the release)

### Task 31: Report: Claude tokens by model, helper share, fix rounds

**Model:** Sonnet. **Depends on:** Task 23. **Files:** `crates/anthology-helper/src/report.rs`, `src/transcripts.rs`, `tests/report.rs`. **Changelog:** `changelog.d/anthology/70-helper-report.md`. A bin tag is due.

**Interfaces:**
- `transcripts::claude_tokens(config_dir: &Path, since: i64) -> BTreeMap<String, Tokens>`: sums the `message.usage` of `assistant` lines in `<config>/projects/*/*.jsonl` newer than `since`, once per `message.id`, keyed by `message.model`.
- `transcripts::haiku_spawns(config_dir: &Path, since: i64) -> u64`: counts `Agent` or `Task` tool_use inputs with `model` `haiku`.
- `report::fix_rounds(env: &Env, repo: &Path, commit: &str) -> Option<u32>`: commits reachable from `HEAD` after `commit`, on the first-parent chain up to the merge that brought it in, that touch a file `commit` touched; capped at 20.
- Helper share = helper jobs / (helper jobs + Haiku spawns). The comparison figure = the same `fix_rounds` metric over the first commits of the other branches merged in the period.

- [ ] Steps:
  1. Tests: `tokens_are_counted_once_per_message`, `haiku_spawns_are_counted`, `fix_rounds_count_follow_up_commits_on_helper_files`.
  2. Run `scripts/rust-test.sh test -p anthology-helper --test report`. Expected: FAIL.
  3. Implement.
  4. Run the same command. Expected: PASS.
  5. Commit with `feat(helper): weekly report with Claude tokens and fix rounds`.

### Task 32: Secret scan of the scope before a job

**Model:** Sonnet (security). **Depends on:** Task 20. **Files:** `crates/anthology-helper/src/run.rs`, `src/scope.rs`, `tests/run.rs`. **Changelog:** `changelog.d/anthology/70-helper-secret-scan.md`. A bin tag is due.

**Interfaces:** `scope::secret_hits(folder: &Path, scope: &Scope) -> Vec<(String, usize, &'static str)>`: `privacy::secret_match_starts` per line of each text file in scope. Any hit fails closed: `run_job` returns `Unavailable` with reason `secret in scope: <path>:<line> (<label>)` before any start.

- [ ] Steps:
  1. Test: `a_secret_in_scope_stops_the_job_before_launch` (secret assembled at run time; engine starts == 0).
  2. Run `scripts/rust-test.sh test -p anthology-helper --test run`. Expected: FAIL.
  3. Implement.
  4. Run the same command. Expected: PASS.
  5. Commit with `feat(helper): secret scan of the scope before a job`.

### Task 33: Citation check on read results

**Model:** Sonnet. **Depends on:** Task 20. **Files:** `crates/anthology-helper/src/run.rs`, `src/result.rs`, `tests/run.rs`. **Changelog:** `changelog.d/anthology/70-helper-citations.md`. A bin tag is due.

**Interfaces:** `run::check_citations(folder: &Path, text: &str) -> (u32, Vec<String>)`: every `path:line` match of `([A-Za-z0-9_./-]+):([0-9]+)`, checked for the file existing under the folder and the line being within its line count. `JobResult` gains `citations: Option<(u32, Vec<String>)>`; `to_json` appends `"citations":{"checked":n,"missing":[…]}`.

- [ ] Steps:
  1. Test: `missing_citations_are_listed`.
  2. Run `scripts/rust-test.sh test -p anthology-helper --test run`. Expected: FAIL.
  3. Implement.
  4. Run the same command. Expected: PASS.
  5. Commit with `feat(helper): citation check on read results`.

Deferred, not in this plan: the OpenCode engine (spec phasing step 3 waits for a reason), the `/anthology-status` pane, the credential-injecting proxy (P2), and measuring GLM-5.4 and Kimi K3.1 Pro (P2).

---

## Dependencies and parallel groups

| Wave | Tasks (start together) | Each waits for |
|---|---|---|
| 1 | 1, 2, 3, 4, 5, 6, 7, 8 | Task 2 Step 1 and Task 3 Step 4 wait for Task 1 Step 1 |
| 2 | 9, 10, 11, 12, 13 | Task 4 |
| 3 | 14, 15, 16 | 14: Tasks 1, 12, 13; 15: Tasks 7, 10, 11; 16: Tasks 5, 10 |
| 4 | 17, 18, 19 | 17: Tasks 1, 2, 10, 14; 18: Tasks 2, 14; 19: Task 16 |
| 5 | 20, 22, 23 | 20: Tasks 12, 15, 17, 18; 22 and 23: Tasks 9, 12, 18 |
| 6 | 21 | Tasks 3, 5, 9, 20 |
| 7 | 24, 25, 26 | 24: Tasks 8, 10, 22; 25: Tasks 3, 21; 26: Tasks 21, 22, 24 |
| 8 | 27, 28 | 27: Task 24; 28: Task 26 |
| 9 | 29 | Tasks 21, 22, 27 (and 25) |
| 10 | 30 | All P0 merged; Task 29 passed |

Files that two tasks edit run in sequence: `session_start.rs` (5, then 16); `gate.rs` (16, then 21); `config.rs` (4, then 21); `filter.rs` (13, then 17); `cmd/helper/run.rs` (9, 21, then 25). Every other pair in a wave touches different files.

**Critical path:** Task 4, then 13, then 14 (with Task 1), then 17 (with Task 2), then 20, then 21, then 29, then 30. Task 24 joins at 29 through Task 27; Task 22 feeds 24, and both run in parallel with the 20 to 21 stretch.

## PR body map lines (for the lead to apply)

- `anthology-helper` (new crate) -> `anthology helper run|connections|setup|report` (`cmd/helper.rs` and `cmd/helper/`). State in `<ah>/helper/`. The key is read only from `~/.config/anthology-helper/<name>.env`, which guard G7 refuses to every tool. The runtime reads the opt-in `helper` switch (`project::opt_in_state`) and adds `HELPER_LINE` after `MAP_LINE`; `setup remove` deletes `<ah>/helper`.
- Build graph: `core`, `pycompat`, `memory` <- `helper` <- `runtime`, `cli`.
