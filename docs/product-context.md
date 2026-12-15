# Product context

Anthology ships six product context templates in `plugins/anthology/templates/product/`. They are starting points for the files a project keeps about its product, for people and agents to read before planning, designing, writing or building. They are templates only: no agent reads them at startup, and the plugin never copies them into your repo.

## The templates

| Template | What it holds |
|---|---|
| `product.md` | Name, one-line pitch, problem, stage, 90-day goal, business model, differentiator, constraints and links |
| `audience.md` | Primary user, job to be done, where they spend time, their words, objections, buyers, evidence |
| `brand.md` | Personality, colors, type, assets, imagery style, design references and things to avoid |
| `stack.md` | Language and framework, data, hosting, commands, conventions, env variable names, integrations |
| `voice.md` | Tone, reader, do and don't habits, product terms and real samples |
| `status.md` | Current stage, newest-first decisions, open questions and artifact paths |

## Copy them into your repo

Copy the six files into `.agents/product/` at the repo root:

```sh
mkdir -p .agents/product
cp plugins/anthology/templates/product/*.md .agents/product/
```

When you install the plugin through Claude Code, the template folder is under its install path; copy from there. Keep the files in your repo so worktrees and teammates see them.

Fill `product.md` first. Every other template and every role treats it as the first thing to read, and its stage and 90-day goal decide which other files matter. Replace every `<...>` placeholder; write `unknown` rather than leaving a blank. Update `status.md` as decisions are made.

In `stack.md`, list env variable names only, never values. Values belong in the project's env files, never in a committed template, a doc or an agent report.

## Wire them into the agents

By default the agents read only `CLAUDE.md` and the rules files recorded in `.claude/anthology.json`. To make the product files every agent's project rules, pass each file with `--rules` to `/anthology:setup` (setup accepts up to seven rules entries, so all six product files fit):

```text
/anthology:setup --rules .agents/product/product.md --rules .agents/product/audience.md --rules .agents/product/brand.md --rules .agents/product/stack.md --rules .agents/product/voice.md --rules .agents/product/status.md
```

Setup writes the whole `rules` list each time, so include any file already listed when you add another. The rules files are read before any skill or Anthology knowledge, and they rank above attached skills, while Anthology's safety rules hold above all of them. Commit `.claude/anthology.json` and the files: agents in worktrees read the rules from their own checkout. See [Project rules and agent choice](setup.md#project-rules-and-agent-choice).

If you wire only some files, pass `product.md` first. You can also pass the path to a single combined rules file instead, or edit `.claude/anthology.json` by hand.

## Provenance

These templates are a first-party copy in Anthology of the six product templates from [rbonweb/agents](https://github.com/rbonweb/agents) at commit `4657506b55f31d08c24ef785a541b42571400545` (`.agents/product/*.md`). The Anthology owner cleared licensing for the copy; the files ship under the plugin's Apache-2.0 license. They are not vendored: no `vendor/sources.json` entry targets them, and `anthology-dev vendor` never touches them.

Changes from the source: they are packaged as plugin templates with documentation and no Startup wiring, and the routing instructions here differ from that repo's agent setup.
