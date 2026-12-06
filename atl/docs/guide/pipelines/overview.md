---
title: Pipelines
description: Compose what ATL does with one pipeline.toml — upgrading is a no-op, everything beyond today is opt-in
sidebar:
  order: 1
---

# The ATL pipeline

ATL saves tokens by intercepting what your coding agent reads and sends. In v1.0 what it does is a **pipeline**: a file that says *when* ATL acts, *on what*, and *what it does*. Every built-in behaviour is written in that same grammar, so you can read it (`atl pipeline show atl:default`), change one line of it, or replace it.

The file is agent-agnostic. You write `shell`, `read`, `before_tool`; ATL translates to Claude Code, Cursor, Gemini CLI or whatever you set up with `atl init`. A pipeline written on one machine works on another.

:::note[Full edition only]
The pipeline engine is absent from the Apache-2.0 edition. See [Editions and Licensing](../resources/editions.md).
:::

## What it provides

ATL can act in two places, and a pipeline can add two more kinds of things.

| Where | What ATL can do there | Needs |
|---|---|---|
| **`hook`** — inside your agent, around each tool call | *before* a tool runs: rewrite a shell command through `atl`, refuse a call, or hand the work to a cheaper model. *After* a tool runs: compress its output before the agent reads it. | `atl init` (installs the hooks) |
| **`proxy`** — between your agent and the model provider | compress blocks already in the conversation and place the cache breakpoint | the [ATL Proxy](../proxy/overview.md) running |
| **directives** | text ATL puts in front of the agent: how to behave, what commands to use | nothing |
| **tasks** | commands the agent can run that delegate work to a cheaper model — `atl bulk-read`, `atl code-write` | a model key you provide |

## Three files you might write

**Nothing.** Upgrade, run `atl init`, and you have `atl:default` — ATL exactly as it worked before: the shell-command rewrite, the awareness file, your `filters.toml`, your `config.toml`. No new hooks are registered, nothing changes.

**Turn on more.** Output compression after every tool call, and the proxy's cache layer, are [reference pipelines](./reference-pipelines.md) you opt into — `atl init` offers the proxy one; `atl:posthook` you add by hand, as below.

```toml
# ~/.config/atl/pipeline.toml
[pipeline]
extends = ["atl:posthook", "atl:proxy"]
```

**Tune one thing.**

```toml
[pipeline]
extends = "atl:delegate-reads"

[override.shunt-large-read]
when.file_lines_gt = 500
```

This raises the threshold of the inherited `shunt-large-read` rule from 350 lines; the rest of its `when` is kept.

**Adopt a behaviour and supply what only you can.**

```toml
[pipeline]
extends = "atl:delegate-reads"

[upstream.flash]
provider = "google"
model = "gemini-2.5-flash"
api_key_env = "GEMINI_API_KEY"

[task.bulk-read]
upstream = "flash"
[task.code-write]
upstream = "flash"
```

## Where to go next

| Page | What it covers |
|---|---|
| [Writing a Pipeline](./writing-pipelines.md) | where files live, the rule tree, actions, routing, overrides |
| [Conditions and Judges](./conditions.md) | every `when` key, the call context, and AI classifiers (judges) |
| [Methods](./methods.md) | the transforms rules chain together, your own chains and filters |
| [Directives](./directives.md) | text ATL puts in front of the agent |
| [Tasks and Upstreams](./tasks.md) | delegating work to a cheaper model |
| [Reference Pipelines](./reference-pipelines.md) | the six built-ins, as literal files |
| [Pipeline Commands](./commands.md) | show, validate, explain, shadow, share, adopt |
| [Errors and Warnings](./errors.md) | every diagnostic code, and the engine's limits |
| [Plugins](./plugins.md) | new methods and task kinds in Rust |

## Where things land on disk

| What | Where |
|---|---|
| user pipeline | `~/.config/atl/pipeline.toml`, `~/.config/atl/pipelines/*.toml` |
| project pipeline (trust-gated) | `.atl/pipeline.toml`, `.atl/pipelines/*.toml` |
| load problems (hooks never print) | `~/.local/share/atl/pipeline-status.json` → `atl pipeline status`, `atl gain` |
| opt-in decision log | `~/.local/share/atl/pipeline.log` → `atl pipeline log tail` |

Paths use the Linux spelling; on macOS the user directory is `~/Library/Application Support/atl/`, on Windows `%APPDATA%\atl\`.

Hooks are registered for the events and tools your pipeline uses at the time of `atl init`. After adding a rule for a new tool or event, run `atl init -g` again — `atl pipeline validate` prints `hook needed: …` until you do.

## Version skew: what degrades, what refuses

Pipelines travel — between machines, atl versions, and (via `atl pipeline share`) between people. The validator's contract is split by what a rule can do:

- **Transform rules fail open.** A compression rule naming a method or condition this atl does not know gets a warning (`W014`/`W015`), that rule is skipped, and the rest of the file stays active. A newer pipeline on an older atl loses an optimization, never the whole file.
- **Control rules fail closed.** A rule with an `action` (deny, route, rewrite, passthrough) must validate completely — an unknown condition or task kind is a hard error for that file. A protection can never *look* installed while being silently inert.

## Upgrading from ATL ≤ 0.51

Nothing to do. `atl:default` is the ATL you had; there is no migration command.

| You had | In v1.0 |
|---|---|
| `filters.toml` (user or project) | unchanged — still the home of custom command filters, read by the rewrite as before |
| `[hooks] exclude_commands`, `transparent_prefixes` | unchanged, in `config.toml` |
| `[awareness] level` | unchanged; equivalent to `[override.atl-awareness] level = …` if you prefer it in the pipeline |
| `PreToolUse` hook | unchanged; `PostToolUse` is registered only if you enable `atl:posthook` |
