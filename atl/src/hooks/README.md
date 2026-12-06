# Hook System

> See also [docs/contributing/TECHNICAL.md](../../docs/contributing/TECHNICAL.md) for the full architecture overview | [hooks/](../../hooks/README.md) for deployed hook artifacts

## Scope

The **lifecycle management** layer for LLM agent hooks: install, uninstall, verify integrity, audit usage, and manage trust. This component creates and maintains the hook artifacts that live in `hooks/` (root), but does **not** execute rewrite logic itself — that lives in `discover/registry`.

Owns: `atl init` installation flows (Claude Code by default, `--agent <AgentTarget>` for the other enum agents, `--gemini`, `--codex` and `--copilot` for the agents outside the enum, `-g --opencode` for the OpenCode plugin), SHA-256 integrity verification, hook version checking, audit log analysis, `atl rewrite` CLI entry point, and TOML filter trust management.

Does **not** own: the deployed hook scripts themselves (that's `hooks/`), the rewrite pattern registry (that's `discover/`), or command filtering (that's `cmds/`).

Boundary notes:
- `decision.rs` is the single place ATL decides what a hook should do with a command — deny, defer, rewrite-and-allow, or rewrite-and-ask. All three entry points route through it: the in-process `atl hook <agent>` hosts (`hook_cmd.rs`), the `atl rewrite` subprocess path (`rewrite_cmd.rs`), and the `atl hook check` diagnostic (`main.rs`). Add a gate there, not in a caller.
- `rewrite_cmd.rs` is a thin CLI bridge — it exists to serve hooks (hooks call `atl rewrite` as a subprocess) and renders `decision.rs`'s verdict as the exit codes those delegates branch on.
- `trust.rs` gates project-local TOML filter execution. It lives here because the trust workflow is tied to hook-installed filter discovery, not to the core filter engine.

## Purpose
LLM agent integration layer that installs, validates, and executes command-rewriting hooks for AI coding assistants. Hooks intercept raw CLI commands (e.g., `git status`) and rewrite them to ATL equivalents (e.g., `atl git status`) so that LLM agents automatically benefit from token savings without explicit user configuration.

## Installation Modes

`atl init` supports these installation flows:

| Mode | Command | Creates | Patches |
|------|---------|---------|----------|
| Default (global) | `atl init -g` | Hook, SHA-256 hash, ATL.md | settings.json, CLAUDE.md |
| Hook only | `atl init -g --hook-only` | Hook, SHA-256 hash | settings.json |
| Claude-MD (legacy) | `atl init --claude-md` | 134-line ATL block | CLAUDE.md |
| Windsurf | `atl init -g --agent windsurf` | `.windsurfrules` | -- |
| Cline | `atl init --agent cline` | `.clinerules` | -- |
| Codex | `atl init --codex` | ATL.md + `.codex/hooks.json` (local) or `$CODEX_HOME/hooks.json` (global) | AGENTS.md + `PreToolUse` hook |
| Cursor | `atl init -g --agent cursor` | Cursor hook | hooks.json |
| Trae | `atl init --agent trae` (project) or `atl init -g --agent trae` (global) | Native `atl hook trae` registration | `.trae/hooks.json`; global also patches existing `~/.trae-cn/hooks.json` |
| Google Antigravity | `atl init --agent antigravity` / `atl init -g --agent antigravity` | Antigravity Plugin in `plugins/atl/` | plugin.json, hooks.json, rules/AGENTS.md (awareness) |
| Pi | `atl init --agent pi` | `.pi/extensions/atl.ts` | -- |
| Oh My Pi (OMP) | `atl init --agent omp` | `.omp/extensions/atl.ts` (shared Pi extension) | -- |
| Hermes | `atl init --agent hermes` | Python plugin in `~/.hermes/plugins/atl-rewrite/` | `config.yaml` `plugins.enabled` |


## Integrity Verification

The integrity system prevents unauthorized hook modifications:

1. At install: `integrity::store_hash()` computes SHA-256 of the hook file, writes to `~/.claude/hooks/.atl-hook.sha256` (read-only 0o444)
2. At runtime: `integrity::runtime_check()` re-computes hash and compares; blocks execution if tampered
3. On demand: `atl verify` prints detailed verification status (PASS/FAIL/WARN/SKIP)

Five integrity states:
- **Verified**: Hash matches stored value
- **Tampered**: Hash mismatch (blocks execution)
- **NoBaseline**: Hook exists but no hash stored (old install)
- **NotInstalled**: No hook, no hash
- **OrphanedHash**: Hash file exists, hook missing

## PatchMode Behavior

Controls how `atl init` modifies agent settings files:

| Mode | Flag | Behavior |
|------|------|----------|
| Ask (default) | -- | Prompts before settings changes, protected Pi/OMP overwrites, and definitively shared uninstalls; defaults to No if stdin not terminal |
| Auto | `--auto-patch` | Patches without prompting and approves protected Pi/OMP extension updates; for CI/scripted installs |
| Skip | `--no-patch` | Protected Pi/OMP actions leave files unchanged and exit nonzero; settings changes print manual instructions and succeed |

## Atomicity and Safety

All file operations use atomic writes (tempfile + rename) to prevent corruption on crash. Settings files are backed up to `.bak` before modification. All operations are idempotent -- running `atl init` multiple times is safe.

## Permission Model

ATL enforces a permission precedence that matches Claude Code's least-privilege default:

```
Deny > Defer > Ask > Allow (explicit) > Default (ask)
```

Rules are loaded from all Claude Code `settings.json` files (project + global, including `.local` variants). Only `Bash(...)` rules are extracted; other scopes (Read, Write) are ignored.

Quoted `sh -c`, `bash -c`, `zsh -c` and `fish -c` scripts add a
second command-parsing boundary. ATL checks deny rules against both the outer
wrapper and the parsed inner segments, including a wrapper behind a prefix the
rewrite strips (`env bash -c '…'`, `timeout 5 sh -c '…'`, a configured
`transparent_prefixes` entry — `registry::shell_wrapper_positions`). A shell
name that is merely an argument (`grep -rn bash -c src`) is not a wrapper. A
deny rule matching an inner segment yields `Defer`: ATL neither rewrites nor
decides, so the host sees the command exactly as typed.
A wrapper at the start of a segment is never auto-allowed: its strongest ATL
verdict is `Ask`. A wrapper behind a prefix is only checked for deny rules and
otherwise keeps the outer command's verdict, as on master. Ask-capable hosts
prompt, while other hosts retain their existing native permission flow.
Unsupported or ambiguous wrapper syntax is left unchanged for the host to
evaluate. Line continuations are joined before the check, as the rewrite joins
them.

Deny and ask rules also read a line holding a continuation as bash joins it and
as the rewrite joins it. A deny on either gives the verdict it gives on the line
as written: `Deny`, or `Defer` inside a shell wrapper. An ask on either, from a
rule or from a construct that is never auto-allowed, yields `Defer` when the line
as written does not already ask.

Unambiguously-fish scripts (a fish-only keyword such as `end`, `begin`,
`switch`, `and`, `or`, or `not` at command position, with no POSIX
disambiguator anywhere, comments excluded before anything is classified) can
be rewritten to `atl run --shell fish -c '<script>'`
(`discover/fish_script.rs`), with the script's own commands rewritten inside
the wrap so it costs no savings. **Off unless `hooks.wrap_fish_scripts =
true`**, and skipped anyway without a resolvable `fish` binary or on Windows;
those cases take the decision path they always did.

**Every wrap ATL builds carries `"permissionDecision": "ask"`.** Without it, Claude Code
runs its own permission check on what the hook returned — and what it sees is
one `atl run` command, not the script's. An allow rule matching `atl` would
run the whole script unprompted, and a rule naming one of the script's own
commands would match nothing. That is also why the feature is opt-in: some of
Claude Code's rule sources never reach the hook at all (`--settings`,
`--disallowedTools`, managed settings, and the project directory the agent has
`cd`'d away from), so a rule in one of those becomes a prompt rather than a
refusal. The user docs say so.

The decision records a wrap it built as an `AskRewrite` whose `AskOwner` is
`Hook`, and only that carries the explicit ask. A command the user typed as
`atl run --shell fish -c ...` that the rules only rewrote around keeps its
normal permission decision, also when the rewrite drops a leading line
continuation; the hook does not infer wrap ownership from the resulting string.

**It is offered only on `atl hook claude`** (`DenyRules` and
`check_claude_hook_command` in `permissions.rs`), and only when every Claude Code
settings file ATL reads parsed and none of them has a deny rule. Once the
script reaches a fish, ATL's own view of it stops describing what runs: fish
starts a command where the bash-shaped segmenter does not look — the condition
of an `if` or a `while`, the right side of `and`/`or`/`not` — and resolves
words at run time, through variables, globs, aliases, functions and escapes
whose expansion differs between fish versions. The wrap also puts *every*
command of the script inside one quoted argument, which is what separates it
from an ordinary rewrite: a host's own rule on a command ATL never rewrites
still fires today, and would not fire on the wrapped form. So the wrap needs a
host whose rule files ATL reads and whose hook can ask for the wrap explicitly,
and Claude Code's hook is the only one:

- Gemini's loader reads `tools.allowed` and `tools.confirmationRequired` only
  and never yields a deny rule, so its exclude lists are invisible here;
- Droid's built-in defaults are deliberately not mirrored, so an empty
  `commandDenylist` says nothing about what Droid refuses;
- Cursor's loader reads the global `cli-config.json`, while the host also
  applies the project's;
- Copilot resolves to `Host::Claude` for its verdict but judges the returned
  command with its own allowlist flow, so it is `AgentPath::InProcess`, not
  `AgentPath::ClaudeHook`;
- OpenCode re-evaluates its own patterns against the string ATL returns, with
  the rule set resolved per agent at run time;
- Codex, Trae, Vibe and Antigravity have no ATL-side rule source at all;
- `atl rewrite` reads Claude's rules, but the delegates that shell out to it
  apply exit 3 without prompting (`hooks/pi/atl.ts`,
  `hooks/hermes/atl-rewrite`) and OpenClaw matches its own exec checks against
  the returned string;
- a rules-file install (`AgentPath::RulesOnly`) has no hook at all, so
  `atl hook check` must not show it a wrap nothing would ever emit.

The cost is deliberate and belongs in the user docs: a user with any deny rule
keeps the behaviour they had before the wrap existed.

The Claude hook and `atl hook check --agent claude` share one settings scan for
the verdict and wrap attestation, so a malformed file is not read and warned
about again for a fish command. Attestation uses the scan's raw deny entries and
read/parse status only after the wrapper's syntax gates and fish probe pass.
Other hosts do not enter the wrapper or perform its probes.

**Why it runs before the unattestable gate.** Every other rewrite refuses a
command the gate could not decompose. The wrap cannot wait for that gate and
still do its job: a host that evaluates the command string with a POSIX layer
fails to parse a fish script *before* ATL is consulted at all, so deferring
means the command is lost rather than merely unrewritten. What it does instead
is refuse everything that gate refuses — command and process substitution,
file-target redirects, and fish's own `(cmd)` substitution, which the shared
bash lexer reads as a subshell — reading the same comment-stripped text the
classification uses, so a quote in a comment cannot blind it. It also refuses
fish's `&|` pipe, which that lexer reads as a background `&` plus a pipe and
the rewrite re-emits spaced, a form fish rejects outright. The only scripts
that reach the wrap are ones whose sole unattestable property is fish control
flow (`; and`, `if … end`), which the shared segmenter cannot split into
commands. For those:

- the script travels inside one quoted argument and ATL decides nothing about
  its contents beyond the rewrite rules it applies to them — those rules are
  the one edit it makes, so the argument carries the same commands rather than
  the same bytes;
- the decision is `Ask`, never `Allow`, and the hook says so explicitly rather
  than leaving it to the host's own check;
- the residual exposure is the rule sources ATL cannot read, listed above.
  `hooks.wrap_fish_scripts` (default `false`) is the switch for a user who
  does not want that trade.

| Verdict | Trigger | rewrite_cmd exit | Hook behavior |
|---------|---------|-----------------|---------------|
| Deny | `permissions.deny` rule matched | 2 | Passthrough — host tool handles denial |
| Ask | `permissions.ask` rule matched | 3 | Rewrite + let host tool prompt user |
| Allow | `permissions.allow` rule matched | 0 | Rewrite + auto-allow |
| Default | No rule matched | 3 | Rewrite + let host tool prompt user |
| Defer | `permissions.deny` rule matched inside a shell wrapper, or an ask seen only once a line continuation is joined | 1 | Passthrough — command runs as without ATL |

A deny or ask rule is matched against each segment as written, without the grammar a split leaves (`{`, `!`, `(`), and past each leading assignment or wrapper in turn (`registry::matching_readings`): `env HUSKY=0 git push` is read as `HUSKY=0 git push` and as `git push`, as Claude Code reads it. A reading need not be what the shell runs (`nohup HUSKY=0 git push` makes nohup look for a program named `HUSKY=0`), so it can only make a verdict stricter. Past 32 prefixes the command behind them is unread, and where a deny or ask rule exists the verdict is at least Ask. An allow rule matches the segment as written only, so a wrapper never inherits the allow of the command it runs.

A delegate that shells out to `atl rewrite` and applies its own exec policy to
the result can set `ATL_REWRITE_HOST=<agent>` on that subprocess. For an agent
whose `AgentPath` records it as owning approval — OpenClaw is the only one —
`Default` renders as exit 0 instead of 3, because a `Default` verdict means no
rule matched and ATL asking as well would be a second gate sourced from Claude
Code's settings the runtime never opted into (#3908). An explicit `Ask` rule is
the user's own instruction, so it still renders as exit 3 and the host still
prompts. The verdict source is unchanged, and `Deny` still renders as exit 2 for
every delegate, so naming a host can never relax an explicit deny or discard an
explicit ask. An unknown or unset value keeps the table above — and a caller
that does *not* own approval should scrub the variable before invoking `atl
rewrite`, since it is inherited by every child process. See `decision.rs`'s
`ApprovalOwner`.

### Per-tool support

| Tool | ask support | Behavior on Default |
|------|------------|-------------------|
| Claude Code (atl-rewrite.sh) | Yes | `permissionDecision: "ask"` — user prompted |
| Copilot VS Code (atl hook copilot) | Yes | `permissionDecision: "ask"` — user prompted |
| Cursor (atl hook cursor) | Ready | `permission: "ask",` — users will be prompted when Cursor enforces the permission; in the meantime, allow |
| Gemini CLI (atl hook gemini) | No (allow/deny only) | allow (limitation — no ask mode in Gemini) |
| Copilot CLI (atl hook copilot) | No updatedInput | deny-with-suggestion (unchanged) |
| Codex (`atl hook codex`) | Native approval runs after rewrite | Emit required protocol `allow` with `updatedInput`; Codex then evaluates the rewritten command normally |
| Trae (`atl hook trae`) | Host-owned approval | Return only `updatedInput`; omit `permissionDecision` |
| Mistral Vibe (atl hook vibe) | No native ask surface | passthrough — Vibe's own approval prompt fires on the rewritten command |
| OpenClaw (`openclaw/index.ts` → `atl rewrite`) | Host-owned approval (`ATL_REWRITE_HOST=openclaw`) | Rewrite with no ATL prompt when no rule matched; an explicit `Ask` still exits 3 and the plugin prompts. OpenClaw's `tools.exec.mode`/`security`/`ask` decide. A `Deny` still exits 2 and the plugin blocks the call |
| Google Antigravity (atl hook antigravity) | Native approval runs after rewrite | allow with overwrite.CommandLine — Antigravity evaluates permissions after hook |

### Implementation

- `permissions.rs` — loads deny/ask/allow rules, evaluates precedence, returns `PermissionVerdict`
- `rewrite_cmd.rs` — maps verdict to exit code (consumed by shell hook)
- `hook_cmd.rs` — maps decisions to each agent's JSON protocol, including Codex `updatedInput`
- `discover/shell_wrapper.rs` — shares conservative script-span parsing between rewrite and permission checks
- `anthology_gate.rs` — Anthology fork (C1), Claude hook only: Claude Code judges the text the hook returns and the install allows `Bash(atl *)`, so a deny or ask rule that names what an `atl ...` prefix or a `sh -c` wrapper runs, and `Read()` deny rules, are enforced in the hook. A deny prints an explicit `permissionDecision: "deny"`; an ask prints `"ask"`. It also reads managed settings and `CLAUDE_PROJECT_DIR`. ATL never widens permissions: a typed `atl` line (`atl bypass`, `proxy`, `run`, `err`, `test`, `summary`, `atl <tool>`, atl's own writing subcommands, in any shape: a path to atl, `env`, `&&`, `;`, a pipe, a script) is judged as the command it runs, so the deny, ask and `Read()` rules apply to it, and the hook asks, even with no rule anywhere, unless that command is read-only or the user's allow rules cover it (`atl_use`, `without_atl`); a subcommand word that is not literal text always asks. `Bash(atl *)` never approves it. The module doc lists what a hook cannot see
- `read_only_proof.rs` — Anthology fork, Claude hook only, applied after the gate (`decision::decide_for_claude_hook_in`): keeps a rewrite, and drops the gate's ask for a typed `atl` line, only when the original is covered, that is shown read-only by `anthology perm classify` (every path read must lie under `CLAUDE_PROJECT_DIR`, else the git top level of the cwd, else the cwd) or allowed by the user's own allow rules (`user_allow.rs`, Claude Code's matching; the blanket `Bash(atl *)` never counts). Otherwise a rewrite is replaced by no decision (the host judges the original) and the ask stays. Never for a line a deny, ask or `Read()` rule concerns or whose subcommand word is not literal (`atl bypass git log -5` is not asked about, `atl bypass rm -rf x` is); and, with `permission_mode` `auto` in the payload, rewrites nothing. The classifier is found through `ATL_PERM_CLASSIFY`, which `bin/atl-hook` sets; without it nothing is proven and the ask stays.

## Exit Code Contract

Hook processors in `hook_cmd.rs` must return `Ok(())` on every path — success, no-match, parse error, and unexpected input. Returning `Err` propagates to `main()` and exits non-zero, which blocks the agent's command from executing. This violates the non-blocking guarantee documented in `hooks/README.md`.

## Adding New Functionality
To add support for a new AI coding agent: (1) add the hook installation logic to `src/hooks/init/` following the existing agent patterns, (2) if the agent requires a custom hook protocol (like Gemini's `BeforeTool` or Vibe's `pre_tool`), add a processor function in `hook_cmd.rs` and a matching `HookCommands::<Agent>` variant + `AgentTarget::<Agent>` enum entry in `main.rs`, (3) if the agent has installable permission surfaces (denylist / allowlist), wire them into `permissions.rs::check_command_for` via a new `Host::<Agent>` variant, and (4) update `integrity.rs` with the expected hash for the new hook file. Add an `is_configured()` probe to the agent's init module that covers every scope its `atl init` writes (global and project), make it reachable from `hook_check` (the module is `pub(crate)` in `init/mod.rs`), and list it in `hook_check.rs::AGENT_PROBES`, so that `atl gain` and the daily reminder stop reporting a missing hook for users of that agent. Only the Claude Code hook has an outdated-hook warning path. Test by running `atl init` in a fresh environment and verifying the hook rewrites commands correctly in the target agent.
