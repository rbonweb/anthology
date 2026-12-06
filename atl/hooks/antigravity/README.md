# Google Antigravity Hooks

> Part of [`hooks/`](../README.md)

## Specifics

- Native programmatic `PreToolUse` lifecycle hook (`atl hook antigravity`) providing transparent command rewriting via `overwrite.CommandLine`
- Supported across all Antigravity surfaces: Antigravity CLI (`agy`), Antigravity IDE, and Antigravity 2.0
- Installs the awareness file selected by `awareness.level` as `rules/AGENTS.md` inside the plugin (plain markdown, applied whenever the plugin is active)
- Uses Antigravity's modular Plugin architecture:
  - Local workspace: `.agents/plugins/atl/`
  - Global scope: `~/.gemini/config/plugins/atl/`
- Full lifecycle support:
  - Setup: `atl init --agent antigravity` (or `atl init -g --agent antigravity`)
  - Preview: `atl init --agent antigravity --dry-run`
  - Uninstallation: `atl init --agent antigravity --uninstall` (or `atl init -g --agent antigravity --uninstall`)

## Permission Evaluation Note

Antigravity evaluates its tool permissions *after* lifecycle hooks rewrite commands. If you maintain strict command allowlists, ensure permitted commands account for `atl` (e.g. `command(atl git status)` or `command(atl *)`).
