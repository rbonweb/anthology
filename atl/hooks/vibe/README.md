# Mistral Vibe Hooks

> Part of [`hooks/`](../README.md)

## Specifics

- Uses the `atl hook vibe` Rust binary (not a shell script) -- no `jq` dependency
- `pre_tool` hook declared in `~/.vibe/hooks.toml` (user-scoped) with `match = "bash"` and `strict = false`
- Reads Vibe's stdin JSON payload (`tool_name`, `tool_input.command`, `hook_event_name`, `session_id`)
- Returns `hook_specific_output.tool_input.command` for transparent rewrite plus a `system_message` for UI visibility
- Non-bash tool / empty command / malformed JSON / ATL-unknown command → passthrough (exit 0, empty stdout)
- ATL permission deny → `{"decision":"deny","reason":"..."}`
- Alongside the hook, a system prompt at `~/.vibe/prompts/atl.md` is installed as a belt-and-suspenders fallback (skip with `--hook-only`); its content follows `awareness.level` in config.toml (`../atl-awareness*.md`)
- Installed globally via `atl init -g --agent vibe`; there is no project-scoped variant

## Notes

- The hook is a subcommand of the ATL binary (`atl hook vibe`); no separate script or plugin file is installed
- Vibe hook contract reference: https://docs.mistral.ai/vibe/code/cli/hooks
