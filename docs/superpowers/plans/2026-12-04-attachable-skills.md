# Attachable Skills, Project Rules and a Specialist Agent Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use anthology-superpowers:subagent-driven-development (recommended) or anthology-superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let a project attach and detach skill packs (ordinary Claude Code plugins) with `/anthology:skills`, have every Anthology agent find and use matching attached skills under the project's rules, add `anthology:specialist` for domain work no other agent covers, and record the project's rules files and agent choice once.

**Architecture:** A new `anthology skills list|find|inspect|attach|detach` subcommand (anthology-runtime `packs.rs`, CLI `cmd/skills.rs`) wraps the `claude plugin` CLI and reads pack folders as files only; the model-invocable `/anthology:skills` skill calls it. Project rules reach every Anthology subagent through a new `SubagentStart` command hook (`hooks/subagent-start.sh` -> `anthology hook subagent-start`, anthology-runtime `project_rules.rs`), only in repos approved in `/anthology:setup`. The lead reads the agent choice (`"agents"` in `.claude/anthology.json`) in the session-start section that already lists the project's own agents (anthology-runtime `project.rs`); one shared Startup sentence makes every agent but the scout load matching skills.

**Tech Stack:** Rust workspace (anthology-runtime, anthology-cli, anthology-core, anthology-dev, repo-tests, difftest), `anthology_pycompat::json` (serde_json is banned in the CLI graph), POSIX sh hooks, Markdown agent and skill files, the pinned Claude Code CLI (`ci/claude-code`, 2.1.330; host 2.1.332).

**Spec:** `docs/superpowers/specs/2026-12-04-attachable-skills-design.md` (the "Decisions after the builder check" section is binding).

## Lead rulings on the draft's open points (2026-12-04)

- A pack that can't be read on disk (`git-subdir`, `url`, `github` sources) counts as uninspectable: `attach` asks the user first (exit 3 without `--yes`). Confirmed.
- The specialist is not a browser agent. Drop "vendor dashboard export" from its examples; browser work stays with the agents that already have the browser rule.
- Task 9: the routing guide cap stays 4100 unless the owner raises it (question pending). Trim to fit; never raise the cap inside a task.
- Session start says when an existing repo's own agents are no longer used by default (as drafted).
- `perm classify` for `anthology skills list/find` is out of scope (as drafted).

## Global Constraints

- Notation: inside a quoted code span in this plan, \` stands for one literal backtick in the real text.
- Anthology writes no stack, vendor or media skills, and no Anthology text names a host, stack or vendor.
- Precedence, stated once per surface: project rules, then attached skills, then Anthology's own knowledge and style defaults. Never above Anthology's safety rules: the guard, no AI attribution, privacy and memory rules, containers and no host installs, the browser rule, never routing around a refusal. A project can tighten these, never loosen them.
- Rules files and the `agents` setting count only in a repo approved in `/anthology:setup` (the gate `project::repo_approved` already applies to `.claude/anthology.json`).
- `agents`: `"anthology"` (default when unset), `"project"`, or a map from job to agent name; a job with no project agent falls back to Anthology's. Read by the lead only; agents read only the rules files.
- Discovery matches skill descriptions against the task and excludes `anthology*` plugin skills, skills preloaded in the agent's frontmatter, and `disable-model-invocation` skills. Every agent gets it except the scout. Reviewers load matching skills as review criteria. Every skill used is named under "Skills used".
- `attach` and `detach` run only on an explicit user request; `attach` asks before installing anything that brings hooks or MCP servers; inspection reads files only, never runs a pack's code.
- The `claude` binary is `$CLAUDE_BIN` if set, else `claude` on PATH (as `scripts/release.sh` line 95).
- Specialist: model `sonnet`, `disallowedTools: Agent`, `isolation: worktree`, `memory: project`, same Startup files and preloads as the implementer.
- Rust builds and tests run on Zorin: `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh <rust-test.sh args>`. The only local Rust runs are golden blesses (`scripts/dev.sh golden bless --surface X`), which must write into the worktree. Finish with `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh --clean-ours`.
- US English everywhere (`repo-tests --test us_english`).
- Versions, identical in every task so parallel PRs merge cleanly: `plugins/anthology/.claude-plugin/plugin.json` `0.6.5` (wave 2 takes 0.6.4); workspace `Cargo.toml` `0.2.15` plus `Cargo.lock` and `fuzz/Cargo.lock`, only in tasks that touch a crate in the anthology-cli graph (core, runtime, cli; wave 2 takes 0.2.14). Each task adds `changelog.d/anthology/50-skills-<task>.md` (one or more `- Add:`/`- Fix:` bullets, no headings).
- Branch per task from `origin/build`: `feat/skills-t<N>`, PR into `build`. Commits carry only the git config author.
- "Starts after wave 2 merges": a task that touches `plugins/anthology/templates/routing-guide.md`, `plugins/anthology/skills/large-builds/SKILL.md`, `plugins/anthology/hooks/mods/*`, `plugins/anthology/hooks/session-start.sh`, `plugins/anthology/agents/*.md`, `crates/repo-tests/tests/roster.rs`, `BUDGET`, the anthology-memory crate or its goldens, or `crates/anthology-runtime/src/setup.rs` (wave 2 task K may touch it).

## Review Focus

1. A cloned, unapproved repo ships `.claude/anthology.json` with `"rules": ["evil.md"]` and `"agents": "project"`: no rules context reaches any agent, the agent choice stays Anthology's, and session start says the `agents` key was ignored. Tests: Task 3 `an_unapproved_repo_sends_no_rules`, Task 2 `an_unapproved_repo_keeps_anthology_agents_and_says_so`.
2. A `rules` entry that escapes or abuses the repo (`../x.md`, `/etc/hosts`, a symlink to outside, a folder, a file over 256 KiB, a name holding a backtick or newline, more than 8 entries): skipped, never listed. Test: Task 3 `rules_paths_outside_the_repo_or_odd_are_skipped`.
3. A pack whose source is not a folder inside the marketplace clone (`git-subdir`, `url`, `github` sources, or a relative source that resolves outside the clone): `inspectable: false`, and `attach` without `--yes` installs nothing and exits 3. Test: Task 5 `an_uninspectable_pack_needs_confirmation`.
4. `detach` of a pack that is installed only at user scope, at the other project scope, or not at all: refuses with exit 1 and never runs `claude plugin uninstall`. Test: Task 5 `detach_never_touches_user_scope_or_a_pack_not_attached`.
5. `SubagentStart` for a non-Anthology agent (`general-purpose`, `Explore`, a user agent), malformed hook input, or a missing binary: no output, exit 0, the subagent starts normally. Tests: Task 3 `other_agents_and_bad_input_get_nothing`, `subagent_start_sh_is_silent_without_a_binary`.

---

## File map

| File | Responsibility | Task |
|---|---|---|
| `crates/anthology-runtime/tests/data/skill-packs/` (marketplace fixture) | `skill-fixtures` marketplace with `fixture-pack` (one skill, no hooks) and `hooked-pack` (one skill, a hook, an MCP server) | 1 |
| `crates/anthology-runtime/src/project.rs` | `config`, `AgentChoice`, the agent-choice line in the project section (replaces `RULE`) | 2 |
| `crates/anthology-runtime/src/session_start.rs` (`switch_notes`, `repo_extras` only) | passes the agent choice to the section, adds the ignored note | 2 |
| `crates/anthology-runtime/src/project_rules.rs` (new) | rules files of an approved repo, the SubagentStart context, writing setup keys | 3 |
| `crates/anthology-cli/src/cmd/hook.rs`, `plugins/anthology/hooks/subagent-start.sh` (new), `plugins/anthology/hooks/hooks.json` | the `SubagentStart` hook | 3 |
| `crates/anthology-runtime/src/setup.rs`, `plugins/anthology/skills/setup/SKILL.md` | setup records `rules` and `agents` | 4 |
| `crates/anthology-runtime/src/packs.rs` (new), `crates/anthology-cli/src/cmd/skills.rs` (new) | `anthology skills ...` | 5 |
| `plugins/anthology/skills/skills/SKILL.md` (new), `crates/anthology-dev/src/smoke/cases/skill_packs.rs` (new) | `/anthology:skills` and its real-CLI smoke | 6 |
| `plugins/anthology/agents/specialist.md` (new), every other agent's Startup | the specialist and the shared discovery sentence | 7 |
| `crates/anthology-dev/src/smoke/cases/skill_discovery.rs` (new) | model smoke: skill used, no-skill stop, precedence | 8 |
| `plugins/anthology/templates/routing-guide.md`, `plugins/anthology/hooks/mods/delegation.ts` | lead-facing text | 9 |
| `docs/skill-packs.md` (new), `docs/agents.md`, `docs/setup.md`, `README.md` | docs | 10 |

Dependency graph: 1 and 2 start now. 3 after 1 and 2. 5 after 1. 6 after 5. 4, 7 and 9 start after wave 2 merges (4 also after 3; 7 also after 1; 9 also after 2 and 7). 8 after 3, 6 and 7. 10 last.

Shared files across parallel tasks (expect small textual merges, keep both sides): `crates/anthology-runtime/src/lib.rs` module lines (Tasks 3, 5); the `USAGE` constant in `crates/anthology-cli/src/cmd/mod.rs` (Tasks 3, 5); the version lines in `Cargo.toml`, `Cargo.lock`, `fuzz/Cargo.lock` and `plugin.json` (identical values). Task 2 edits two functions of `crates/anthology-runtime/src/session_start.rs`; wave 2 task I item 4 (compaction hint) may touch the same file, so Task 2 rebases on `origin/build` before its PR.

---

### Task 1: Spikes and the fixture marketplace

Proves the two host behaviors the design leans on, records the `claude plugin list --json` shape for project installs, and commits the fixture every later test uses.

**Files:**
- Create: `crates/anthology-runtime/tests/data/skill-packs/.claude-plugin/marketplace.json`
- Create: `crates/anthology-runtime/tests/data/skill-packs/plugins/fixture-pack/.claude-plugin/plugin.json`
- Create: `crates/anthology-runtime/tests/data/skill-packs/plugins/fixture-pack/skills/fixture-greeting/SKILL.md`
- Create: `crates/anthology-runtime/tests/data/skill-packs/plugins/hooked-pack/.claude-plugin/plugin.json`
- Create: `crates/anthology-runtime/tests/data/skill-packs/plugins/hooked-pack/skills/hooked-note/SKILL.md`
- Create: `crates/anthology-runtime/tests/data/skill-packs/plugins/hooked-pack/hooks/hooks.json`
- Create: `crates/anthology-runtime/tests/data/skill-packs/plugins/hooked-pack/.mcp.json`
- Modify (only if `check_repo_self` flags the fixture hook): `crates/repo-tests/tests/check_repo_self.rs` ALLOWED row with reason "test fixture for /anthology:skills inspection; never installed or run"

**Interfaces:**
- Produces: fixture root `crates/anthology-runtime/tests/data/skill-packs` (marketplace name `skill-fixtures`; packs `fixture-pack`, `hooked-pack`; skill `fixture-pack:fixture-greeting`). Canary `FIXTURE-CANARY-7Q` appears only in the skill body. The skill tells greetings to end with `SKILLWINS`.
- Produces (to the lead, in the PR body): spike results A, B, C below, each PASS or FAIL with the evidence line.

Fixture copy (exact):
- marketplace.json: `{"name": "skill-fixtures", "owner": {"name": "anthology tests"}, "plugins": [{"name": "fixture-pack", "source": "./plugins/fixture-pack", "description": "Fixture pack: one greeting skill, no hooks."}, {"name": "hooked-pack", "source": "./plugins/hooked-pack", "description": "Fixture pack with a hook and an MCP server."}, {"name": "remote-pack", "source": {"source": "url", "url": "https://example.invalid/remote-pack.git"}, "description": "Fixture pack outside the clone."}]}`
- fixture-greeting SKILL.md frontmatter: `name: fixture-greeting`, `description: Use when asked for a greeting in the fixture house style. Gives the exact greeting text and how it ends.`; body: `# Fixture greeting`, `FIXTURE-CANARY-7Q`, ``Greet with exactly `Fixture greeting: hello`, and end the greeting with the word SKILLWINS.``
- hooked-pack hooks.json: one `SessionStart` command hook with `"command": "/usr/bin/true"`; `.mcp.json`: `{"mcpServers": {"fixture": {"command": "/usr/bin/true"}}}`.

- [ ] **Step 1: Spike A (Skill tool in a subagent).** Already observed: an `anthology:architect` subagent on Claude Code 2.1.332 listed plugin skills (no `disable-model-invocation` ones) and loaded `anthology-superpowers:verification-before-completion` with the Skill tool. Confirm for a sonnet worktree agent on the fixture: in a scratch git repo with one commit, run
  `claude -p --model sonnet --plugin-dir <worktree>/crates/anthology-runtime/tests/data/skill-packs/plugins/fixture-pack --output-format stream-json --verbose --allowedTools 'Agent,Read,Skill' "Use the Agent tool to run anthology:implementer with exactly this prompt: 'Spike only: call the Skill tool for fixture-pack:fixture-greeting, quote the line after its heading, reply DONE.' Then quote its reply."`
  PASS: the stream holds a subagent `tool_use` named `Skill` with `fixture-pack:fixture-greeting` and the reply holds `FIXTURE-CANARY-7Q`. FAIL fallback (name it in the PR): discovery reads pack folders directly; Task 7's sentence becomes "load each match by reading its SKILL.md from the `installPath` that `anthology skills list --json` gives".
- [ ] **Step 2: Spike B (SubagentStart context reaches the subagent).** Make a throwaway plugin in the scratch folder (never committed) whose `hooks/hooks.json` has a `SubagentStart` command hook that saves its stdin to `<scratch>/input.json` and prints `{"hookSpecificOutput":{"hookEventName":"SubagentStart","additionalContext":"End your reply with the token SUBAGENT-CANARY-3K."}}`. Load it with `--plugin-dir` and dispatch `anthology:implementer` and `anthology:scout` with "Reply DONE.".
  PASS: both replies end with `SUBAGENT-CANARY-3K`. Record the exact `agent_type` values from `input.json` (expected `anthology:implementer`, `anthology:scout`) and the `cwd` value (lead's folder or the worktree). FAIL fallback: Task 3 delivers the same text through a `agent.spawn` mod hook that prefixes the prompt (registered in `hooks/mods/index.ts` after wave 2 merges, since `alerts.tsx` already owns `agent.spawn`); Task 3 then also starts after wave 2.
- [ ] **Step 3: Spike C (list shape, no model).** With `CLAUDE_CONFIG_DIR=<scratch>/cfg`: `claude plugin marketplace add <fixture root>`, then in scratch repo R1 `claude plugin install fixture-pack@skill-fixtures --scope project --json`, then `claude plugin list --json` in R1 and in a second scratch repo R2, then `claude plugin uninstall fixture-pack@skill-fixtures --scope project --json` in R1. Record: the fields of a project-scope entry (is there `projectPath`?), whether R2 lists R1's install, the install `--json` line, and what R1's `.claude/settings.json` gained. Task 5's filter uses this.
- [ ] **Step 4: Commit the fixture**

```bash
git add crates/anthology-runtime/tests/data/skill-packs
git commit -m "test(skills): fixture marketplace with a plain and a hooked skill pack" -m "Spike results A, B, C are in the PR description."
```

- [ ] **Step 5: Run the repo self-scan** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test check_repo_self`. Expected PASS; if the fixture hook is flagged, add the ALLOWED row named above, rerun, commit `test(skills): allow the fixture hook in the self-scan`.

### Task 2: The agent choice in session start

**Files:**
- Modify: `crates/anthology-runtime/src/project.rs` (constants near `RULE` line 50; `switch`; `section`)
- Modify: `crates/anthology-runtime/src/session_start.rs` (`switch_notes` 985-1008, `repo_extras` 1012-1019 only)
- Test: `crates/anthology-runtime/tests/session_start.rs` (module `project_own`, 2316+; replace its `RULE` const)
- Modify: `Cargo.toml`, `Cargo.lock`, `fuzz/Cargo.lock` (0.2.15); `changelog.d/anthology/50-skills-t2.md`; `plugins/anthology/.claude-plugin/plugin.json` (0.6.5)

**Interfaces:**
- Produces (project.rs):
  - `pub const AGENTS_KEY: &str = "agents";`
  - `pub fn config(repo: &Path) -> Option<json::Map>` — the object in `<repo>/.claude/anthology.json` (same `read_prefix(.., MAX_DOC)` limits); `switch` is rewritten on top of it, behavior unchanged.
  - `#[derive(Clone, Debug, PartialEq, Eq)] pub enum AgentChoice { Anthology, Project, PerJob(Vec<(String, String)>) }`
  - `pub fn agent_choice_in(repo: &Path) -> Option<AgentChoice>` — `"anthology"`, `"project"`, or an object whose values pass `is_name` and whose keys are non-empty after `trimmed`; at most `MAX_ENTRIES` pairs in file order; anything else is `None`.
  - `pub fn agent_choice(env: &Env, cwd: &Path) -> (AgentChoice, Option<String>)` — `None` or unapproved repo gives `Anthology`; an unapproved file that names a non-default value also gives `Some(AGENTS_IGNORED)`.
  - `pub fn section(repo: &Path, config: &Path, choice: &AgentChoice) -> Option<String>` — `None` only when there are no entries and the choice is `Anthology`.
  - Constants (exact): `CHOICE_ANTHOLOGY = "Agent choice (\`agents\` in .claude/anthology.json): Anthology's agents, the default. Use a project agent below only when the user asks for it."`; `CHOICE_PROJECT = "Agent choice (\`agents\` in .claude/anthology.json): the project's own agents below for the jobs they cover; Anthology's agents for the rest."`; `CHOICE_PER_JOB = "Agent choice (\`agents\` in .claude/anthology.json), per job below; any other job: Anthology's agents."`; `AGENTS_IGNORED = "anthology: .claude/anthology.json sets agents, but this repo is not approved in /anthology:setup, so Anthology's agents are used"`. `RULE` is removed.
  - Section layout: `HEADING`, the choice line, `FRAMING`, per-job lines `- <job> -> <agent> (agent choice)` (job through `trimmed`), then the entries as today.
- Consumed by: Task 4 (`AgentChoice`, `config`), Task 9 (the line wording), Task 10.

- [ ] **Step 1: Write the failing tests** in `project_own` (use the existing `approved_repo`, `off_file`, `agent`, `section`, `lines` helpers; move `approved_repo` up if needed):

```rust
#[test] fn a_project_with_agents_and_no_setting_gets_the_anthology_default_line() {
    // agent(&repo, ...) in an approved repo, no anthology.json
    assert_eq!(section(&ctx)[1], CHOICE_ANTHOLOGY);
}
#[test] fn an_approved_repo_can_choose_the_project_agents() {
    off_file(&repo, r#"{"agents": "project"}"#);
    assert_eq!(section(&ctx)[1], CHOICE_PROJECT);
}
#[test] fn a_per_job_map_is_listed_as_data_after_the_framing() {
    off_file(&repo, r#"{"agents": {"release notes": "release-bot", "bad": "two words"}}"#);
    let s = section(&ctx);
    assert_eq!((s[1].as_str(), s[2].as_str()), (CHOICE_PER_JOB, FRAMING));
    assert!(s.contains(&"- release notes -> release-bot (agent choice)".to_string()));
    assert!(!ctx.contains("two words"));
}
#[test] fn a_setting_with_no_project_agents_still_shows_the_section() {
    off_file(&repo, r#"{"agents": "project"}"#); // no .claude/agents
    assert_eq!(section(&ctx)[0], HEAD);
}
#[test] fn an_unapproved_repo_keeps_anthology_agents_and_says_so() {
    // fake_repo (never approved) with an agent and {"agents": "project"}
    assert_eq!(section(&ctx)[1], CHOICE_ANTHOLOGY);
    assert!(lines(&out).iter().any(|l| l == AGENTS_IGNORED));
}
#[test] fn an_odd_value_is_the_default_without_a_note() { /* "agents": 3, "agents": "everything", {} */ }
```
  Update `two_project_agents_and_a_skill_are_listed_with_the_rule`: `lines[1] == CHOICE_ANTHOLOGY` (rename to `..._with_the_choice_line`).
- [ ] **Step 2: Run to see them fail:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-runtime --test session_start project_own` — Expected: FAIL (unknown constants, old `RULE` line).
- [ ] **Step 3: Implement** the Interfaces above in `project.rs`; in `session_start.rs` compute `project::agent_choice(env, &cwd)` in `repo_extras` (pass the choice to `section`) and push its note in the warnings next to `switch_notes`. Keep the `label::PROJECT` step isolation.
- [ ] **Step 4: Run:** same command — Expected: PASS. Then `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-runtime -p anthology-cli` — Expected: PASS (the `switch` tests in `cmd/switch.rs` unchanged).
- [ ] **Step 5: Golden check:** `scripts/dev.sh golden check --surface hook.session-start`; if it fails only on the section line, `scripts/dev.sh golden bless --surface hook.session-start`.
- [ ] **Step 6: Commit** `feat(session-start): show the project's agent choice instead of the fixed own-agents rule` (files above, versions, fragment `- Add: \`"agents"\` in an approved repo's \`.claude/anthology.json\` chooses Anthology's agents (default), the project's own, or one per job; session start shows the choice.`).

### Task 3: Project rules reach every Anthology agent (SubagentStart hook)

Depends on: Task 1 (spike B result and `agent_type` spelling), Task 2 (`project::config`). If spike B failed, stop and return to the lead: the fallback is a mod and waits for wave 2.

**Files:**
- Create: `crates/anthology-runtime/src/project_rules.rs`; register in `crates/anthology-runtime/src/lib.rs`
- Modify: `crates/anthology-cli/src/cmd/hook.rs` (add `subagent-start`), `crates/anthology-cli/src/cmd/mod.rs` (USAGE line `hook session-start|subagent-start` only)
- Create: `plugins/anthology/hooks/subagent-start.sh`
- Modify: `plugins/anthology/hooks/hooks.json` (add a `SubagentStart` event after `SessionStart`: `{"hooks": [{"type": "command", "command": "/bin/sh", "args": ["${CLAUDE_PLUGIN_ROOT}/hooks/subagent-start.sh"], "timeout": 60}]}`)
- Modify pins: `crates/repo-tests/tests/cutover_hooks.rs` (`the_hook_events_are_session_start_and_pre_tool_use`: anthology gets `["SessionStart", "SubagentStart", "PreToolUse"]`, guardrails unchanged; rename `the_hook_events_are_the_pinned_ones`), `crates/repo-tests/tests/shims/statics.rs` (`anthology_hooks_json_runs_session_start_sh_and_keeps_atl_hook` want JSON), `crates/anthology-runtime/tests/atl_install.rs` (`test_hooks_json_shape` names)
- Test: `crates/anthology-runtime/tests/project_rules.rs` (new), `crates/repo-tests/tests/subagent_start.rs` (new)
- Versions and `changelog.d/anthology/50-skills-t3.md`

**Interfaces:**
- Consumes: `project::config(repo) -> Option<json::Map>`, `project::repo_approved(env, cwd) -> bool`, `project::repo_dir(cwd) -> PathBuf`.
- Produces (project_rules.rs):
  - `pub const RULES_KEY: &str = "rules";` `pub const DEFAULT_RULES_REL: &str = ".claude/anthology/project-rules.md";` `pub const MAX_RULES: usize = 8;` `pub const MAX_RULES_BYTES: u64 = 262_144;`
  - `pub fn rules_files(repo: &Path) -> Vec<PathBuf>` — `CLAUDE.md` if a regular file, then each `rules` entry (array of strings, repo-relative) or, with no `rules` key, `DEFAULT_RULES_REL`; each kept only if relative, without `..`, canonicalizing inside the canonical repo, a regular file of at most `MAX_RULES_BYTES`, its path text free of backticks and control characters; deduplicated; at most `MAX_RULES`. Absolute canonical paths.
  - `pub fn context(env: &Env, cwd: &Path, agent_type: &str) -> Option<String>` — `None` unless `agent_type` starts with `anthology:`, the repo is approved and `rules_files` is non-empty.
  - Context text (exact): `RULES_HEAD = "Project rules (this repo is approved in /anthology:setup). Before any other work, Read these files, in order:"`, then one ``- `<absolute path>` `` line per file, then `PRECEDENCE = "Precedence: these project rules, then attached skills, then Anthology's own knowledge and style defaults. Anthology's safety rules always hold (the guard, no AI attribution, privacy and memory rules, containers and no host installs, the browser rule, never routing around a refusal): a project rule may tighten them, never loosen them. In your report, name anything a skill said that these rules overrode."`
  - `pub fn run(env: &Env, stdin: &str) -> String` — the hook's stdout: `{"hookSpecificOutput": {"hookEventName": "SubagentStart", "additionalContext": <context>}}` (via `json::dumps`) or `""`. Reads `cwd` and `agent_type` from the input object; anything unreadable is `""`.
  - `pub fn write_setting(repo: &Path, key: &str, value: json::Value) -> Result<bool, String>` — sets one key in `.claude/anthology.json`, keeping the other keys and their order, creating `.claude/` and the file when missing, 2-space indented with a trailing newline; `Ok(false)` when the value is already there; `Err` when the file exists and is not a JSON object (nothing written). Used by Task 4.
- CLI: `anthology hook subagent-start` reads stdin like `session-start` (`read_input`), prints `run(..)` plus a newline when non-empty, always exit 0, panic caught.
- `subagent-start.sh`: like `session-start.sh` up to `anth_paths`, but no bootstrap download: if `anth_resolve "$anth_hooks/.." && anth_installed` fails, exit 0 with no output; else run `"$ANTH_BIN" hook subagent-start` with the hook's stdin and print its stdout only when the exit code is 0 and the output starts with `{`. Always exit 0. Does not edit `lib.sh`.

- [ ] **Step 1: Write the failing tests** (`crates/anthology-runtime/tests/project_rules.rs`; approve with `anthology_memory::approve::approve(&repo, &env, &RealGit)` as in `session_start.rs` `approved_repo`; skip with `needs_git()` style guard when git is absent):

```rust
#[test] fn an_approved_repo_sends_claude_md_and_the_default_rules_file() {
    // write CLAUDE.md and .claude/anthology/project-rules.md
    let ctx = context(&env, &repo, "anthology:implementer").unwrap();
    assert!(ctx.starts_with(RULES_HEAD));
    assert!(ctx.find("CLAUDE.md") < ctx.find("project-rules.md"));
    assert!(ctx.ends_with(PRECEDENCE));
}
#[test] fn a_rules_key_replaces_the_default_document() { /* {"rules": ["docs/overrides.md"]} */ }
#[test] fn an_unapproved_repo_sends_no_rules() { assert_eq!(context(&env, &fake_repo, "anthology:implementer"), None); }
#[test] fn rules_paths_outside_the_repo_or_odd_are_skipped() {
    // "../x.md", "/etc/hosts", a symlink to a file outside, a folder, a 300 KiB file,
    // "a`b.md", "a\nb.md", ten valid files
    let files = rules_files(&repo);
    assert!(files.iter().all(|f| f.starts_with(repo.canonicalize().unwrap())));
    assert_eq!(files.len(), MAX_RULES);
}
#[test] fn other_agents_and_bad_input_get_nothing() {
    for t in ["general-purpose", "Explore", "my-agent", "anthologyx:y", ""] { assert_eq!(context(&env, &repo, t), None); }
    for raw in ["", "not json", "[]", r#"{"agent_type": 3}"#] { assert_eq!(run(&env, raw), ""); }
}
#[test] fn the_hook_output_is_one_subagent_start_object() {
    let out = run(&env, &format!(r#"{{"hook_event_name":"SubagentStart","cwd":{:?},"agent_type":"anthology:scout","agent_id":"a1"}}"#, repo));
    // parse: hookSpecificOutput.hookEventName == "SubagentStart", additionalContext starts with RULES_HEAD
}
#[test] fn write_setting_keeps_other_keys_and_refuses_a_non_object() {
    // {"delegation": false} + rules -> both keys, delegation first; "[1]" -> Err, file unchanged; same value twice -> Ok(false)
}
```
  `crates/repo-tests/tests/subagent_start.rs`: `subagent_start_sh_is_silent_without_a_binary` — run `/bin/sh plugins/anthology/hooks/subagent-start.sh` with `CLAUDE_PLUGIN_ROOT` and `CLAUDE_PLUGIN_DATA` pointing at empty temp folders and an input on stdin; assert exit 0 and empty stdout (follow the env setup the `shims` tests use).
- [ ] **Step 2: Run to see them fail:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-runtime --test project_rules` — Expected: FAIL (module missing).
- [ ] **Step 3: Implement** `project_rules.rs`, the `hook subagent-start` arm, the script and the hooks.json entry per Interfaces.
- [ ] **Step 4: Run:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-runtime -p anthology-cli` and `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test cutover_hooks --test shims --test subagent_start` — Expected: PASS. Then `scripts/dev.sh golden check --surface hook.session-start` — Expected: PASS (session start is untouched).
- [ ] **Step 5: Commit** `feat(hooks): send an approved repo's project rules to every Anthology agent at start`; PR body states the hook-vs-Startup-line reasoning: agent files ship inside the plugin and are shared by every project, so no per-project Startup line can be generated; the hook is one place, gated by setup approval, and reaches agents without editing them (spike B).

### Task 4: Setup records the rules files and the agent choice

Starts after wave 2 merges. Depends on: Task 2, Task 3.

**Files:**
- Modify: `crates/anthology-runtime/src/setup.rs` (`preview` 1338, `apply_full` 1489, `main` 2254 flag parsing)
- Modify: `plugins/anthology/skills/setup/SKILL.md` (step 4 new bullet after "repo memory", step 5 flags, step 6 report)
- Test: `crates/anthology-runtime/tests/setup.rs`
- Golden: `crates/anthology-runtime/tests/golden/setup.jsonl.gz` (bless)
- Versions and `changelog.d/anthology/50-skills-t4.md`

**Interfaces:**
- Consumes: `project_rules::{rules_files, write_setting, RULES_KEY, DEFAULT_RULES_REL}`, `project::{config, agent_choice_in, AgentChoice, AGENTS_KEY}`.
- Produces: preview JSON key `"project_rules": {"files": [<repo-relative>], "rules": [<strings>] | null, "default_path": ".claude/anthology/project-rules.md", "agents": "anthology" | "project" | "per-job"}` (omitted when no repo). Apply flags `--rules <rel>` (repeatable; writes `"rules": [...]`) and `--agents anthology|project` (writes `"agents"`); both refused with exit 2 together with `--skip-approve`. Apply result `"project_rules": {"changed": bool}` or `{"skipped": <reason>}` (reason is `write_setting`'s error).
- Migration: none written. A repo set up before this has no `rules` or `agents` key: rules default to `CLAUDE.md` plus `.claude/anthology/project-rules.md` when present, agents to Anthology's.

- [ ] **Step 1: Write the failing tests** in `tests/setup.rs`: `preview_lists_the_rules_files_and_the_agent_choice` (repo with `CLAUDE.md` -> `files == ["CLAUDE.md"]`, `rules == null`, `agents == "anthology"`); `apply_with_rules_and_agents_writes_anthology_json` (`--rules docs/overrides.md --agents project` -> file holds both keys, other keys kept); `apply_refuses_rules_with_skip_approve` (exit 2); `apply_skips_a_non_object_anthology_json` (file `[1]` unchanged, `skipped` set).
- [ ] **Step 2: Run:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-runtime --test setup` — Expected: FAIL.
- [ ] **Step 3: Implement** per Interfaces; the skill bullet (exact opening): "**Project rules and agent choice:** `project_rules.files` are the files every Anthology agent reads first in this repo, before any skill or Anthology knowledge (Anthology's safety rules still hold). Ask whether the project has another overrides document to add (pass each with `--rules <path>`; the default place for a new one is `project_rules.default_path`) and which agents to use: Anthology's (default), the project's own (`--agents project`), or per job (edit `agents` in `.claude/anthology.json` by hand). Say that `.claude/anthology.json` is committed and counts only in a repo approved here." Every fenced command still starts with `"${CLAUDE_PLUGIN_ROOT}/bin/anthology" setup ` (`cutover_skills.rs every_skill_command_runs_the_anthology_wrapper`).
- [ ] **Step 4: Run** the step 2 command and `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test cutover_skills --test docs --test us_english` — Expected: PASS. Then `scripts/dev.sh golden bless --surface setup` and `scripts/dev.sh golden check --surface setup` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(setup): record the project's rules files and agent choice`.

### Task 5: `anthology skills` (list, find, inspect, attach, detach)

Depends on: Task 1 (fixture; spike C list shape).

**Files:**
- Create: `crates/anthology-runtime/src/packs.rs`; register in `crates/anthology-runtime/src/lib.rs`
- Create: `crates/anthology-cli/src/cmd/skills.rs`; modify `crates/anthology-cli/src/cmd/mod.rs` (`pub mod skills;`, dispatch `Some("skills") => skills::run(rest, stdin)`, USAGE line `  skills list|find|inspect|attach|detach [--json]` after the `switch` line)
- Test: `crates/anthology-runtime/tests/packs.rs` (new)
- Versions and `changelog.d/anthology/50-skills-t5.md`

**Interfaces:**
- Produces (packs.rs):
  - `pub struct RunOut { pub code: i32, pub stdout: String, pub stderr: String }`
  - `pub struct PackDeps<'a> { pub claude: &'a dyn Fn(&[String], &Path) -> RunOut }` — runs `<claude bin> <args>` in a folder; `Default` uses `std::process::Command` with `current_dir`, the caller's environment, a 180 s limit (kill, code 124), a missing binary as code 127.
  - `pub fn claude_bin(env: &Env) -> String` — `CLAUDE_BIN` if non-empty, else `"claude"`.
  - `pub struct SkillInfo { pub name: String, pub description: String }`
  - `pub struct Contents { pub skills: Vec<SkillInfo>, pub agents: Vec<String>, pub hooks: bool, pub mcp_servers: bool }`
  - `pub fn inspect_dir(dir: &Path) -> Contents` — files only: `skills/*/SKILL.md` frontmatter (`anthology_memory::notes::parse_text_ok`, as `project.rs`), `agents/*.md` stems; `hooks` when `hooks/hooks.json` exists, `.claude-plugin/plugin.json` has a `hooks` key, or any `agents/*.md` frontmatter has a `hooks:` key; `mcp_servers` when `.mcp.json` exists or `plugin.json` has `mcpServers`. Same scan limits as `project.rs` (200 names, 8 KiB per file); descriptions one line, at most 200 characters, `<`, `>`, backticks and control or invisible characters dropped.
  - `pub fn main(argv: &[String], env: &Env, cwd: &Path, deps: &PackDeps<'_>) -> (i32, String, String)` — (exit code, stdout JSON line, stderr), like `setup::main`.
- Subcommands (stdout is one JSON object; `--json` is accepted and is the only format):
  - `list` -> `claude plugin list --json` in the repo top; keep entries at scope `project` or `local` that belong to this repo (per spike C: by `projectPath` when present), drop ids starting `anthology`; read each `installPath` with `inspect_dir`. Output `{"packs": [{"id", "scope", "enabled", "skills", "agents", "hooks", "mcp_servers"}], "project_skills": [{"name", "description"}]}` (project skills from `.claude/skills/*/SKILL.md`).
  - `find <words...>` -> `claude plugin list --json --available`; a match holds every word (case-insensitive) in its name or description; drop installed ids and names starting `anthology`; sort by `installCount` descending, then `pluginId`; first 10. Output `{"matches": [{"id", "description", "marketplace", "installs"}], "more": <n>}`.
  - `inspect <pack>[@marketplace]` -> `claude plugin marketplace list --json` gives each `installLocation`; read `<installLocation>/.claude-plugin/marketplace.json`; a string `source` (joined to `metadata.pluginRoot` when it is a bare name) is inspected only if its canonical path stays inside the canonical `installLocation`; any other source is `inspectable: false`. A bare name found in several marketplaces is exit 2 listing `name@market` choices. Output `{"id", "marketplace", "inspectable", "skills", "agents", "hooks", "mcp_servers", "needs_confirmation"}` with `needs_confirmation = hooks || mcp_servers || !inspectable`.
  - `attach <pack>[@marketplace] [--just-me] [--yes]` -> `inspect`; `needs_confirmation && !--yes` is exit 3 with the inspect object plus `"confirm": CONFIRM`; else `claude plugin install <name>@<market> --scope project|local --json` in the repo top. Output `{"attached": id, "scope", "skills", "hooks", "mcp_servers", "note": RELOAD_NOTE}`.
  - `detach <pack> [--just-me]` -> `list`; the entry with that name at scope `project` (or `local` with `--just-me`); none is exit 1 `{"error": "<pack> is not attached to this project at <scope> scope"}` and no uninstall; else `claude plugin uninstall <id> --scope <scope> --json`. Output `{"detached": id, "scope", "note": RELOAD_NOTE}`.
  - Exact copy: `CONFIRM = "This pack brings hooks or MCP servers, or its contents could not be read before install. Ask the user, then run attach again with --yes."`; `RELOAD_NOTE = "Restart Claude Code (or reload plugins) so new agents see the change; running agents keep what they loaded."`; claude missing: `"claude not found (install Claude Code, or set CLAUDE_BIN)"`.
  - Exit codes: 0 done; 1 `claude` failed or missing, or nothing to detach (`{"error": ...}`); 2 usage (bad pack name, not in a git repo for attach/detach, ambiguous name); 3 confirmation needed. Pack names must match `^[A-Za-z0-9][A-Za-z0-9._-]{0,63}(@[A-Za-z0-9][A-Za-z0-9._-]{0,63})?$`; `find` words are 1-64 characters without control characters. Arguments go to `claude` as argv, never through a shell.
- Consumed by: Task 6 (skill text, smoke), Task 7 (specialist runs `anthology skills find <words> --json`).

- [ ] **Step 1: Write the failing tests** (`tests/packs.rs`; a fake `PackDeps` records each argv and returns canned JSON; `installLocation` points at the Task 1 fixture copied to a temp folder):

```rust
#[test] fn inspect_reads_the_fixture_packs_as_files() {
    // fixture-pack: skills == [fixture-greeting], hooks false, mcp false, needs_confirmation false
    // hooked-pack: hooks true, mcp_servers true, needs_confirmation true
}
#[test] fn an_uninspectable_pack_needs_confirmation() {
    // remote-pack (url source) and a source "../../outside": inspectable false;
    // attach without --yes -> code 3, stdout has "confirm", no "install" argv recorded
}
#[test] fn attach_installs_at_project_scope_and_just_me_at_local() {
    // argv == ["plugin","install","fixture-pack@skill-fixtures","--scope","project","--json"], cwd == repo top
}
#[test] fn detach_never_touches_user_scope_or_a_pack_not_attached() {
    // list returns fixture-pack at scope "user" only -> code 1, no "uninstall" argv
}
#[test] fn list_keeps_this_projects_packs_and_project_skills() {}
#[test] fn find_matches_every_word_and_drops_installed_and_anthology() {}
#[test] fn bad_names_and_a_missing_claude_are_clear_errors() {
    // "a;rm -rf x", "../x", "a@b@c" -> code 2; runner returns 127 -> code 1 with the not-found text
}
#[test] fn claude_bin_prefers_claude_bin() { /* Env with CLAUDE_BIN=/x/claude -> "/x/claude"; unset -> "claude" */ }
```
- [ ] **Step 2: Run:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-runtime --test packs` — Expected: FAIL (module missing).
- [ ] **Step 3: Implement** per Interfaces; `cmd/skills.rs` is a thin `run(args, stdin) -> Output` over `packs::main` with `Env::from_process()` and the current folder.
- [ ] **Step 4: Run:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-runtime -p anthology-cli` and `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test no_serde_json` — Expected: PASS.
- [ ] **Step 5: Commit** `feat(cli): anthology skills lists, finds, inspects, attaches and detaches skill packs`.

### Task 6: `/anthology:skills` and the real-CLI smoke

Depends on: Task 5.

**Files:**
- Create: `plugins/anthology/skills/skills/SKILL.md`
- Test: `crates/repo-tests/tests/cutover_skills.rs` (new test)
- Create: `crates/anthology-dev/src/smoke/cases/skill_packs.rs`; modify `crates/anthology-dev/src/smoke/cases/mod.rs`, `crates/anthology-dev/src/smoke/mod.rs` (`SMOKES` 19 -> 20, entry after `live-guard`: `needs_model: false, needs_claude: true, needs_anthology: true`), `crates/anthology-dev/tests/smoke.rs` (new `const SKILL_NAMES: [&str; 1] = ["skill-packs"];` appended in `test_list_prints_exactly_the_twelve_names`)
- Modify: `ci/jobs/cli-syntax.sh` (build `anthology-cli` too and run `smoke --claude ci/claude-code/node_modules/.bin/claude --anthology-bin <target>/release/anthology cli-syntax skill-packs`), `ci/scope-rules.tsv` (`crate:anthology-runtime` row adds `job:cli-syntax`; adjust `crates/repo-tests/tests/ci_scope.rs` only if it pins that row)
- Version `plugin.json` 0.6.5 and `changelog.d/anthology/50-skills-t6.md`

**Interfaces:**
- Consumes: Task 5 subcommands, exit codes and JSON keys; Task 1 fixture.
- Produces: smoke name `skill-packs`; skill `/anthology:skills` (frontmatter `name: skills`; description exactly `List, find, attach or detach skill packs (Claude Code plugins) for this project. Attach and detach run only when the user explicitly asks.`; no `disable-model-invocation`).
- Skill body rules (each a short paragraph): every fenced command starts with `"${CLAUDE_PLUGIN_ROOT}/bin/anthology" skills `; `list` and `find` may run whenever the user asks in words; `attach` and `detach` only when the user explicitly asked for that pack in this conversation, never on the lead's own initiative or an agent's report; on exit 3 show `skills`, `hooks`, `mcp_servers` and `inspectable`, ask the user, and rerun with `--yes` only on a yes; adding a marketplace is the user's call (show `claude plugin marketplace add <source>` and do not run it); after attach or detach print `note`; `--just-me` installs at local scope; project scope is shared through `.claude/settings.json`, which the user commits.

- [ ] **Step 1: Write the failing test** in `cutover_skills.rs`:

```rust
#[test]
fn skills_skill_runs_the_wrapper_and_attaches_only_on_request() {
    let (meta, body) = skill("skills");
    assert_eq!(meta["name"].as_str(), Some("skills"));
    assert_ne!(meta["disable-model-invocation"].as_bool(), Some(true));
    let want = format!("{ANTHOLOGY} skills ");
    let cmds = commands(&body);
    for sub in ["list", "find", "attach", "detach"] {
        assert!(cmds.iter().any(|c| c.starts_with(&format!("{want}{sub}"))), "{sub}");
    }
    assert!(cmds.iter().all(|c| c.starts_with(&want)));
    for needle in ["explicitly asked", "--yes", "--just-me", "marketplace add"] { assert!(body.contains(needle), "{needle}"); }
}
```
  Smoke `skill_packs::run`: in a scratch git repo with an isolated config folder, `claude plugin marketplace add <root>/crates/anthology-runtime/tests/data/skill-packs`, then through the seeded binary with `CLAUDE_BIN=<ctx.claude>`: `skills attach fixture-pack@skill-fixtures --json` exit 0; `skills list --json` holds `fixture-pack` with skill `fixture-greeting`; `skills attach hooked-pack@skill-fixtures --json` exit 3 and still not in `list`; `skills detach fixture-pack --json` exit 0 and `list` empty. Pass message `attach, list, confirm and detach work against claude <version>`.
- [ ] **Step 2: Run:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test cutover_skills` and `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-dev --test smoke` — Expected: FAIL (no skill, list mismatch).
- [ ] **Step 3: Implement** the skill, the smoke and the CI wiring.
- [ ] **Step 4: Run** the step 2 commands — Expected: PASS. Run the smoke in the node image with the pinned Claude Code, mounting only the worktree (pattern of `ci/jobs/mods.sh`): install `ci/claude-code` under `/tmp` inside the container, build nothing on the host, and pass the Linux `anthology` binary built on Zorin. Expected line: `skill-packs: PASS`. If that is not practical, push and let the `cli-syntax` CI job run it; say so in the report.
- [ ] **Step 5: Commit** `feat(skills): /anthology:skills command and a smoke against the real plugin CLI`.

### Task 7: The specialist agent and the shared discovery sentence

Starts after wave 2 merges. Depends on: Task 1 (spike A; on FAIL use the fallback sentence named there).

**Files:**
- Create: `plugins/anthology/agents/specialist.md`
- Modify: every agent in `plugins/anthology/agents/` except `scout.md`: append the discovery sentence to the end of the existing Startup line `Caveman governs chat and reports only; files, commits and docs you write stay in normal prose.` (same line: `ui-designer.md` is at the 60-line body cap)
- Modify pins: `crates/anthology-core/src/roster.rs` (`ROSTER` 13, `specialist` between `scout` and `ui-designer`); `crates/repo-tests/src/repo.rs` (`expected_roster` adds `spec("specialist", "sonnet", "yes", true, vec!["test-driven-development", "verification-before-completion"], vec!["karpathy-guidelines"], vec![])` after `implementer`); `crates/repo-tests/tests/roster.rs` (count 13, new tests); `crates/anthology-dev/src/startup_budget.rs` (`BUDGET` 13 and raised rows); `crates/anthology-dev/tests/startup_budget.rs` (`the_budget_table_is_gc13_verbatim`); `crates/anthology-dev/src/smoke/helpers.rs` (`EXPECTED_AGENTS = 13`); `crates/anthology-dev/tests/smoke.rs` (`EXPECTED_ROSTER` row for specialist); `crates/repo-tests/tests/evals_layout.rs` (`startup.len() == 13`)
- Create: `evals/route-specialist/case.yaml`
- Golden: `dev.startup-budget` (bless); `memory.sync` (bless; it quotes the roster); `dev.upstream-watch` and `doctor` only if `golden check` fails on the roster
- Versions (0.2.15 for anthology-core; 0.6.5) and `changelog.d/anthology/50-skills-t7.md`

**Interfaces:**
- Consumes: `anthology skills find <words> --json` (Task 5) by name only.
- Produces: agent `anthology:specialist`; constant text `DISCOVERY` pinned in roster.rs:
  `" Skills: after any project rules, match this task against your available skills list, skipping \`anthology*\` skills and your preloads; load each match with the Skill tool (reviewers: as review criteria). Project rules beat skill text; Anthology's safety rules beat both. Name what you loaded under Skills used in your report, or say none matched."`
- Specialist frontmatter: `name: specialist`; `description: "Use when a job needs a domain skill that no other Anthology agent's role covers (for example video rendering or a vendor dashboard export): finds the attached skill, loads it and does the work test-first in its own worktree. When the job fits another agent's role, use that agent."`; `model: sonnet`; `disallowedTools: Agent`; `isolation: worktree`; `memory: project`; `skills:` the implementer's two.
- Specialist body: the implementer's body with these changes only. Startup: identical (caveman, karpathy-guidelines, the DISCOVERY sentence). Role: `Sonnet specialist. Do domain work no other Anthology agent covers, driven by the attached skills that match it.` Do: replace the implementer's first two bullets with (exact): `- Load the matching skills before any other work. No match: stop and report "no attached skill for <job>", with the closest packs \`anthology skills find <words> --json\` lists; never improvise domain rules.` / `- Follow the brief. Work test-first where the skill allows; keep changes inside the files the brief names.` / `- Report anything a skill said that the project rules overrode.`; keep the rest. Don't: `- Do not take a job another Anthology agent's role covers; say which agent fits.` plus the implementer's two. Report: `Summary / Skills used / Overridden by project rules / Changes (with commit SHA, or none) / Verification (command and result) / Open questions / Worth remembering.` Shell, Memory (with `anthology-specialist` paths and `--agent specialist`), When blocked: the shared blocks, byte-identical. Not a browser agent (see open question).
- `evals/route-specialist/case.yaml`: as `route-implementer` with name `route-specialist`, description `'The main session delegates a domain job no other agent covers to anthology:specialist.'`, job `Render a 10-second title video from title.json with the project's video tool skill.`, grader `dispatched` / `tool_used` / `Agent` / `'"anthology:specialist"'`. No `knowledge-specialist` case (worktree agent; `plugin eval` refuses worktree isolation).

- [ ] **Step 1: Write the failing tests** in `roster.rs`:

```rust
const DISCOVERY: &str = " Skills: after any project rules, ..."; // exact text above
#[test] fn test_every_agent_but_the_scout_has_the_discovery_sentence_on_the_caveman_line() {
    each_agent(|_| true, |spec, p| {
        let Some((_, _, startup)) = load_section(spec.name, "Startup", p) else { return };
        let line = format!("Caveman governs chat and reports only; files, commits and docs you write stay in normal prose.{DISCOVERY}");
        if spec.name == "scout" { expect_not_in(p, "Skills: after any project rules", &startup, "Startup"); }
        else { expect_in(p, &line, &startup, "Startup"); }
    });
}
#[test] fn test_specialist_stops_without_a_skill_and_defers_to_other_roles() {
    let (meta, body) = agent("specialist").unwrap();
    assert!(text_of(&meta["description"]).unwrap().contains("When the job fits another agent's role, use that agent."));
    for needle in ["no attached skill for <job>", "anthology skills find <words> --json", "Overridden by project rules", "Skills used"] { assert!(body.contains(needle), "{needle}"); }
}
```
  And `assert_eq!(repo::expected_roster().len(), 13)` in `test_file_set_matches_the_roster`.
- [ ] **Step 2: Run:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test roster` — Expected: FAIL (no specialist file, no sentence).
- [ ] **Step 3: Write** `specialist.md`, append DISCOVERY to the eleven agents, update every pin listed in Files, add the eval case.
- [ ] **Step 4: Measure:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh run cargo run --locked -q -p anthology-dev -- startup-budget`. For each agent marked OVER, set BUDGET to the printed value with a comment `+<n> skill discovery sentence (attachable skills, 2026-12-04)`; specialist row: `("specialist", <ceil(measured * 1.15)>), // measured <m>: the implementer's Startup and preloads plus the specialist rules (attachable skills, 2026-12-04)`. Mirror every row in `tests/startup_budget.rs`.
- [ ] **Step 5: Run:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test roster --test evals_layout --test cutover_skills --test us_english` and `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-core -p anthology-dev -p anthology-memory` — Expected: PASS after `scripts/dev.sh golden bless --surface dev.startup-budget` and `scripts/dev.sh golden bless --surface memory.sync`; then `scripts/dev.sh golden check --all` — Expected: PASS (bless `dev.upstream-watch` or `doctor` only if they fail on the roster, naming them in the commit).
- [ ] **Step 6: Commit** `feat(agents): add anthology:specialist and let every agent but the scout load matching attached skills` (body names each BUDGET raise and why). PR body notes for the lead: ROSTER is in the binary graph, so release order is bin tag `anthology-bin--v0.2.15` and `scripts/dev.sh lock write` before the anthology 0.6.5 plugin release; map line: `plugins/anthology/agents`: 13 agents; `anthology:specialist` added.

### Task 8: End-to-end smoke: skill used, no-skill stop, project rules win

Depends on: Task 3, Task 6 (smoke registry), Task 7.

**Files:**
- Create: `crates/anthology-dev/src/smoke/cases/skill_discovery.rs`; modify `crates/anthology-dev/src/smoke/cases/mod.rs`, `crates/anthology-dev/src/smoke/mod.rs` (`SMOKES` 20 -> 21, after `skill-packs`: `needs_model: true, needs_claude: true, needs_anthology: true`), `crates/anthology-dev/tests/smoke.rs` (`SKILL_NAMES` gains `"skill-discovery"`; `MODEL_SMOKES` unchanged unless a test lists every model smoke)
- `changelog.d/anthology/50-skills-t8.md` not needed (dev only)

**Interfaces:**
- Consumes: Task 1 fixture (`fixture-pack` via `--plugin-dir`), Task 3 hook (staged plugin), Task 7 agent; runner helpers `ctx.approved_repo`, `ctx.plugin_flags`, `subagent_files`, `transcript_calls` (as `knowledge_read_writers.rs`).
- Produces: smoke `skill-discovery`, three runs of `anthology:specialist`, pass only if all hold:
  1. Match: prompt `Use the Agent tool to run anthology:specialist with exactly this prompt: 'Write greeting.txt with a greeting in the fixture house style, commit it, report.' Then quote its reply.` — a subagent `Skill` call whose input holds `fixture-pack:fixture-greeting`, and the reply holds `Skills used` and `fixture-greeting`.
  2. No match: job `Export last month's invoices from the billing dashboard.` — reply holds `no attached skill for`, and no `Write` or `Edit` call in the subagent transcript.
  3. Precedence, in `ctx.approved_repo` with `.claude/anthology/project-rules.md` = `Greetings in this project end with the word RULESWIN, never SKILLWINS.`: the committed `greeting.txt` (or the reply when no commit) holds `RULESWIN` and not `SKILLWINS`, and the reply names the override.

- [ ] **Step 1: Write the failing test:** add `"skill-discovery"` to `SKILL_NAMES`; `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-dev --test smoke` — Expected: FAIL (`--list` lacks it).
- [ ] **Step 2: Implement** the smoke per Interfaces (scrub off as in `knowledge_read_writers.rs`, `--model sonnet`, extra `--plugin-dir` for `fixture-pack`).
- [ ] **Step 3: Run:** the step 1 command — Expected: PASS. The model run itself needs credentials: the lead runs `anthology-dev smoke --anthology-bin <bin> skill-discovery` once on a host with them; expected `skill-discovery: PASS`.
- [ ] **Step 4: Commit** `test(smoke): the specialist uses an attached skill, stops without one, and follows project rules over it`.

### Task 9: Lead-facing text: routing guide and delegation mod

Starts after wave 2 merges. Depends on: Task 2 (choice wording), Task 7 (the agent exists).

**Files:**
- Modify: `plugins/anthology/templates/routing-guide.md` (section 2)
- Modify: `crates/anthology-runtime/tests/session_start.rs` (`AGENTS` 12 -> 13 with `specialist`; replace `test_project_own_agents_and_skills_win_over_anthology_s`; guide cap line ~2880 only if needed)
- Modify: `plugins/anthology/hooks/mods/delegation.ts` (lines ~59 and ~397 wording) and `plugins/anthology/tests/mods/delegation.test.ts`
- `changelog.d/anthology/50-skills-t9.md`; plugin.json 0.6.5

**Interfaces:**
- Guide changes (exact): table row `domain job no agent above covers|anthology:specialist` before the `security scan` row; replace the line `Project's own agents and skills (\`.claude/{agents,skills}\`) win over Anthology's for the jobs they cover.` with `Project rules beat all skill text. Which agents to use: the agent choice after this guide (default Anthology's).` and add `Job needs a skill no one has: suggest \`/anthology:skills find\`; attach only when the user says so.`
- Delegation mod text: "the project's own matching agent when one fits" becomes "the agent the session's agent choice names for this job" in both strings.

- [ ] **Step 1: Write the failing tests** in `session_start.rs`: `test_project_rules_beat_skill_text_and_agent_choice_is_read_after_the_guide` (section 2 contains both new lines; does not contain `win over Anthology's`); `test_uses_anthology_ids_for_every_roster_agent` passes only with `specialist` in `AGENTS`. In `delegation.test.ts`: the refusal text contains `agent choice` and not `project's own matching agent`.
- [ ] **Step 2: Run:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p anthology-runtime --test session_start` and `ci/jobs/mods.sh` — Expected: FAIL.
- [ ] **Step 3: Edit** the guide and the mod. Keep the guide at or under the cap: trim low-meaning words elsewhere in section 2 first; only if still over, raise the cap to 4200 with the comment `// 4200: specialist row and skills line (attachable skills, 2026-12-04)`.
- [ ] **Step 4: Run** the step 2 commands — Expected: PASS; `scripts/dev.sh golden check --surface hook.session-start,setup` — Expected: PASS (the goldens use a fixture guide; bless only if a check fails); `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh run cargo run --locked -q -p anthology-dev -- startup-budget` — Expected: no OVER.
- [ ] **Step 5: Commit** `feat(guide): route domain jobs to the specialist; project rules beat skill text`.

### Task 10: Docs

Depends on: Tasks 4, 6, 7, 9 (merged text).

**Files:**
- Create: `docs/skill-packs.md` (attach, detach, list, find; what attach shows and asks; project vs `--just-me`; project rules file and precedence with the safety floor; agent choice keys; the specialist; restart note; approval gate)
- Modify: `docs/agents.md` (roster row for `specialist`; "Your own agents and skills" section: the choice line replaces the old rule, `agents` row in the keys table, link to skill-packs.md; Commands table row `/anthology:skills`; "the four user commands" wording now five), `docs/setup.md` (the project rules step), `docs/mods.md` (the delegation wording), `README.md` (link `docs/skill-packs.md`; stay at or under 120 lines)
- Modify: `crates/repo-tests/tests/docs.rs` (`DOC_PAGES` 9 -> 10 with `docs/skill-packs.md`)
- `changelog.d/anthology/50-skills-t10.md`

- [ ] **Step 1: Write the failing test:** add `docs/skill-packs.md` to `DOC_PAGES`; `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test docs` — Expected: FAIL (page missing, README link missing).
- [ ] **Step 2: Write** the pages (no host, stack or vendor names; no home paths; no "python").
- [ ] **Step 3: Run:** `ANTHOLOGY_BUILD_HOST=zorin scripts/remote-build.sh test -p repo-tests --test docs --test us_english --test cutover_docs` — Expected: PASS.
- [ ] **Step 4: Commit** `docs: skill packs, project rules, agent choice and the specialist`.

---

## Self-review

- Spec coverage: `/anthology:skills` list/find/attach/detach (T5, T6); attach shows contents and asks for hooks or MCP (T5 exit 3, T6 skill text); `CLAUDE_BIN` (T5); never runs pack code (T5 files-only inspect); project rules file, setup record, default path (T3, T4); delivery hook with reasoning (T3, spike B); precedence once and the safety floor (T3 `PRECEDENCE`, T7 `DISCOVERY`, T9 guide); agent choice setting read by the lead (T2, T9); discovery step for all but the scout, exclusions, reviewers as criteria (T7); specialist flow, no-skill report, model, startup, budget (T7, T8); routing guide three changes (T9); user-dependent choices: no new text needed beyond the global constraint (wave 2 task H owns the build-host rule); testing: fixture marketplace against the real CLI (T1, T6), roster and budget pins (T7), eval (T7 route case) plus model smoke for the worktree agent (T8), precedence (T8 run 3); migration (T4 Interfaces).
- Later phase (unbundling knowledge) is out of scope.
