# ATL Plugin for OpenClaw

Transparently rewrites shell commands executed via OpenClaw's `exec` tool to their ATL equivalents, so filtered output reaches the LLM context.

## How it works

The plugin registers a `before_tool_call` hook that intercepts `exec` tool calls. When the agent runs a command like `git status`, the plugin delegates to `atl rewrite` which returns the optimized command (e.g. `atl git status`). The compressed output enters the agent's context window, saving tokens.

All rewrite logic lives in ATL itself (`atl rewrite`). This plugin is a thin delegate -- when new filters are added to ATL, the plugin picks them up automatically with zero changes.

## Installation

### Prerequisites

ATL must be installed and available in `$PATH`:

```bash
brew install atl
# or
curl -fsSL https://raw.githubusercontent.com/rtk-ai/rtk/refs/heads/master/install.sh | sh
```

### Install the plugin

```bash
# Copy the plugin to OpenClaw's extensions directory
mkdir -p ~/.openclaw/extensions/atl-rewrite
cp openclaw/index.ts openclaw/openclaw.plugin.json ~/.openclaw/extensions/atl-rewrite/

# Restart the gateway
openclaw gateway restart
```

### Or install via OpenClaw CLI

```bash
openclaw plugins install ./openclaw
```

## Configuration

In `openclaw.json`:

```json5
{
  plugins: {
    entries: {
      "atl-rewrite": {
        enabled: true,
        config: {
          enabled: true,    // Toggle rewriting on/off
          verbose: false     // Log rewrites to console
        }
      }
    }
  }
}
```

## Permissions

ATL keeps the deny gate. OpenClaw owns approval.

The plugin runs `atl rewrite` with `ATL_REWRITE_HOST=openclaw`. That tells ATL this host applies its own exec policy -- `tools.exec.mode`, `security`, `ask` -- to whatever the `before_tool_call` hook returns, so ATL does not prompt for a command that matched **no** rule.

Without it, ATL evaluates every command against Claude Code's four settings files (`.claude/settings.json`, `.claude/settings.local.json`, and the two under `~/.claude/`) and returns "ask" for anything they do not explicitly allow. The plugin turned that into a blocking approval that denied on timeout, so a host running `tools.exec.mode=full` still stopped on every rewritable command, waiting on a decision derived from another agent's config file. See [#3908](https://github.com/rtk-ai/rtk/issues/3908).

What does **not** change:

- A command matching a `permissions.deny` rule in those Claude Code settings files is still refused, and the plugin blocks the tool call. As in Claude Code, a rule matches the command as written rather than every way of invoking the program — `Bash(git push *)` does not stop `git -C . push` — so a deny rule is not a security boundary.
- A command matching a `permissions.ask` rule **you wrote** still prompts when ATL rewrites it: ATL returns exit 3 and the plugin raises its approval request. Only the *default* ask -- no rule matched -- is relaxed. A command ATL does not rewrite passes through to OpenClaw's own policy unchanged.
- A command containing a command substitution (`` ` ``, `$(...)`) or a redirect to a file is never rewritten, on any host.

What does change: the plugin no longer prompts for a command that matched no rule. Any approval prompt you still see comes from OpenClaw itself, or from an explicit `ask` rule.

### Writing exec rules

The plugin replaces `params.command` in `before_tool_call`, and OpenClaw carries hook adjustments forward into the parameters it passes to the exec tool. The tool therefore receives `atl git push`, not `git push`, and the checks the exec tool runs on its own parameters -- `tools.exec.mode`, `tools.exec.security`, `tools.exec.ask`, and the exec-approvals allowlist -- match against the `atl` form. Write those rules against the `atl` form. This was already true before the permission change.

One gate runs earlier and sees the original command: a trusted tool policy registered with `api.registerTrustedToolPolicy(...)`. OpenClaw runs trusted policies before ordinary `before_tool_call` hooks, so such a policy is shown `git push`, not `atl git push`. Only the exec tool's own checks see the rewritten string.

### Upgrading from an earlier build

An `atl` older than `ATL_REWRITE_HOST` cannot collapse the default ask, so it
prompts for more commands than a current one; the plugin keeps treating exit 3
as "rewrite it, require approval", and upgrading is what removes the redundant
prompt. Nothing else changes on upgrade.

### atl version

No minimum. `ATL_REWRITE_HOST` travels in the environment rather than in argv precisely so that an atl which does not know it simply ignores it: you get the previous behaviour, a prompt on exit 3, rather than a gate that silently stops matching. The exit-code table in `src/hooks/README.md` lists what each exit means for a delegate.

## What gets rewritten

Whatever `atl rewrite` rewrites; the plugin has no guards of its own. See [what ATL covers](https://www.rtk-ai.app/docs/resources/what-atl-covers/) for the commands, and [How command rewriting works](https://github.com/rtk-ai/rtk/blob/develop/src/discover/README.md#how-command-rewriting-works) for what stays raw (pipeline stages, heredocs, commands already using `atl`, commands without a filter).

## License

Apache 2.0 -- same as ATL.
