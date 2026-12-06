# ATL Documentation — Interface Contract

This directory contains user-facing documentation for the ATL website.
It feeds `rtk-ai/rtk-website` via the `prepare-docs.mjs` pipeline.

**Scope**: `docs/guide/` is website content only. Technical and contributor documentation
lives in the codebase (distributed, co-located pattern):
- `ARCHITECTURE.md` — System design, ADRs, filtering strategies
- `CONTRIBUTING.md` — Design philosophy, PR process, TOML vs Rust
- `SECURITY.md` — Vulnerability policy
- `src/*/README.md` — Per-module implementation docs
- `hooks/README.md` — Hook system and agent integrations

## Structure

```
docs/
  guide/         -> User-facing documentation (website "Guide" tab)
    index.md
    getting-started/   installation, quick-start, supported-agents, configuration
    analytics/         gain, discover
    pipelines/         the engine: overview, writing-pipelines, conditions, methods,
                       directives, tasks, reference-pipelines, commands, errors, plugins
    proxy/             the ATL Proxy daemon: overview, compression, configuration
    resources/         what-atl-covers, savings-explained, troubleshooting, telemetry,
                       editions, agent-coverage
```

Engine and proxy user documentation lives here, not in `engine/README.md` or
`proxy/README.md` — those are short crate READMEs that point into `guide/`.
Links stay inside `guide/`: a relative link that leaves it (`../../../engine/…`)
has no page on the website.

## Frontmatter (required on every .md)

Every markdown file under `docs/guide/` must include:

```yaml
---
title: string          # Page title (used in sidebar + search)
description: string    # One-line summary for search results and SEO
sidebar:
  order: number        # Position within the sidebar group (1 = first)
---
```

The `prepare-docs.mjs` pipeline validates this at build time and fails fast
if frontmatter is missing or malformed.

## Conventions

- **Filenames**: kebab-case, `.md` only
- **Subdirectories**: become sidebar groups in Starlight
- **Internal links**: relative (`./foo.md`, `../configuration.md`)
- **Diagrams**: Mermaid in fenced code blocks
- **Code samples**: always specify the language (`rust`, `toml`, `bash`)
- **Language**: English only
- **No `atl <cmd>` syntax**: users never type `atl` — hooks rewrite commands transparently.
  Only `atl gain`, `atl init`, `atl verify`, and `atl bypass` appear as user-typed commands.
