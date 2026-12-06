---
title: Directives
description: Text ATL puts in front of the agent — shipped directives, your own, how they land in the instruction file and what they cost
sidebar:
  order: 5
---

# Directives

A directive is text ATL writes in front of the agent. It is how ATL reaches what no transform can touch: how the agent writes, which commands it uses.

```toml
[[directive]]
use = "terse-output"

[[directive]]
name = "house-rules"
file = ".atl/directives/house-rules.md"

[[directive]]
use   = "atl-awareness"
level = "default"
```

| Key | Notes |
|---|---|
| `use` / `text` / `file` | exactly one: a shipped directive, inline text, or a file relative to the pipeline file |
| `name` | defaults to `use` |
| `channel` | `awareness_file` (default): ATL's instruction file, present every turn |
| `enabled` | |
| module options | `level` for `atl-awareness` |

## Shipped

| Directive | Ships | What it does |
|---|---|---|
| `atl-awareness` | on | the awareness levels (`default` · `high` · `full`); `[awareness]` in `config.toml` still applies |
| `terse-output` | off | terse prose; code, paths, commands and errors are never abbreviated, and destructive-action warnings stay full sentences |
| `route-tasks` | generated | written whenever a task has an upstream: tells the agent the exact `atl <task>` syntax |

A file containing nothing but a directive is a valid pipeline and leaves `atl:default` intact — see [`atl:terse`](./reference-pipelines.md#atlterse--terse-prose).

## How they land

All enabled directives are rendered and joined in declaration order into one block, written once between ATL's markers in the agent's instruction file. Re-running `atl init` rewrites that block and nothing else.

## What they cost

A directive sits in context every turn. `atl gain` shows directives as *net* — output tokens saved minus the standing cost.

## Trust

A directive changes the agent's behaviour. `atl pipeline show` prints every directive verbatim, and `atl init` shows a project's directives in full before asking to trust the file.
