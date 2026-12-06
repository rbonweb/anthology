# Kilo Code Hooks

> Part of [`hooks/`](../README.md)

## Specifics

- Prompt-level guidance only (no programmatic hook) -- relies on Kilo Code reading custom instructions
- Installs `../atl-awareness-full.md` (shared, agent-neutral): the instruction to prefix external programs with `atl`, leaving shell builtins, keywords and the ATL-shadowed `env` unprefixed, plus meta commands. No hook, so the `full` level is always used regardless of `awareness.level`
- Installed to `.kilocode/rules/atl-rules.md` (project-local) by `atl init --agent kilocode`
