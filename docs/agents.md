# Agents, commands and working rules

This page covers the model roles, the agent roster, the commands you can run, the rules the routing guide sets for the main session, and when Anthology stays out of a session.

## Model roles

The main session talks to you in normal prose and orchestrates. It does small tasks (a handful of steps) itself and delegates the rest.

| Work | Model |
|---|---|
| Implementation (plan tasks and prose), debugging, first reviews, UI, any security-sensitive code or security review | Sonnet |
| A small schema or proto task with an exact spec and a runnable test | Sonnet; Haiku only as a measured pilot for small schema or proto tasks, one dispatch; record each result in the plan's ledger; escalation triggers below |
| A fix round | Resume the original agent on its model; a fresh Haiku dispatch only in rounds 1-3 for 1-2 files and at most 2 findings |
| Lookups, fetching a known page, docs without design judgment, ops (merge, CI watch, bump), scoped re-reviews of non-security diffs under 4 files (`ops`, `scout`, `docs-writer`) | Haiku |
| Research, architecture, planning | Sonnet; Opus only when the problem is large or open |
| The final whole-branch review | Sonnet; Opus only for the final review of a large or security-critical branch |

A plan labels each task's `Model:` by this table. The main session passes the task's `Model:` line as the model, subject to escalation, and never has to pass an agent its frontmatter default; the `Model` column in the roster below is each agent's default. The researcher, architect and product-planner default to Sonnet, so the main session passes `opus` for a large or open problem; no agent defaults to Opus; Opus is only passed explicitly for large or open problems and final reviews. The main session picks the agent by the job, not by the user's word: "research" often means look, which is a `scout` job. First reviews run on Sonnet, and there is no second review of a task without a fix in between; the final whole-branch review is not a second review of a task. The dispatch check rewrites `opus` on a reviewer to Sonnet, so the final Opus review of a large or security-critical branch is dispatched with `[keep model]` in its description.

Haiku is much cheaper per token, and close to Sonnet on single-shot coding, but far behind on long multi-step work (Terminal-Bench 39% against 71%). In real sessions it needed 1.3 to 2.0 times the turns of Sonnet on plan tasks, and its price rises five times once a prompt passes 100K tokens. At low effort it skips verification. So a Haiku brief is self-contained, requires "run a real check before reporting done" and never asks for low effort. Keep Haiku prompts under 100K tokens. The Haiku agents (`ops`, `scout`, `docs-writer`) set `effort: medium` and `autoCompactWindow: 200000` in their frontmatter for this. So with `CLAUDE_AUTOCOMPACT_PCT_OVERRIDE=50` they compact at about 90K tokens (the window less a 20K reserve, then 50%), under the 100K prompt size where Haiku's price rises five times. A Haiku agent therefore reads little at start (the `docs-writer` reads about 15 KB, and the humanizer only right before it commits, lines 1 to 170 first), and `scripts/dev.sh startup-budget` keeps every agent's start load in check.

A Haiku pilot gets one dispatch. Escalate to Sonnet when: a check fails twice, turns pass 15, or 1.5x a budget the brief states, context nears 100K, the agent could not verify its work, or the task needs a design decision. The lead passes the failure log as a file path, not a pasted history, and records the escalation. A fresh Haiku fix round is given the review findings as a file path; every other fix round resumes the original agent on its model. The lead hands CI watching, merge pre-checks, merges, pushes and probes to `ops` or `scout` instead of doing them in its own turns.

Models are the aliases `opus`, `sonnet` and `haiku`, so agents follow new models automatically.

The helper is an extra worker on top of the three roles above. When a repo turns it on, it runs clear-spec work that routing would give to Haiku, on your own OpenCode key or Go plan. The roster below does not change. See [Helper](helper.md).

## Agent models

`CLAUDE_CODE_SUBAGENT_MODEL` makes every agent run on one model. It overrides the `model` of each roster agent and the model the main session passes per task, so the tiers above do not apply while it is set.

- **What setup offers.** `/anthology:setup` says where it is set, never its value. If it is in the `env` block of your user `settings.json` (the file setup edits), setup asks you separately whether to remove it, and recommends yes. The preview shows the removal as a diff with the value shown as `"<redacted>"`. Setup removes it only if you say yes.
- **Anywhere else** (your shell profile, the project's `.claude/settings.json` or `.claude/settings.local.json`, managed settings), setup leaves it alone and says how to remove it there. While it is still set in one of those places, the tiers do not apply. If it is set twice in your user `settings.json`, setup asks you to delete both lines by hand.
- **By hand.** Delete the `CLAUDE_CODE_SUBAGENT_MODEL` line from the `env` block of the settings file, or the line that sets it in your shell profile (such as `~/.zshrc`), then restart Claude Code.
- **Undo.** `/anthology:setup remove` puts back the value setup removed. If you have set it again since, your new value stays.

## The roster

Agents are called `anthology:<name>`. A routing guide, delivered to the main session at session start, tells it when to delegate and to whom. It never loads into the agents themselves.

| Agent | Model | Edits | Use it for | Knowledge it reads |
|---|---|---|---|---|
| `researcher` | sonnet | no | Analysis, audits, measurement and comparing options across sources; competitor and user-research synthesis. Not lookups or file exploration (use `scout`) | synthesize-research; competitive-brief, research-synthesis, ux-research and journey-mapping only when the job needs them; customer-research, the 15 validation packs and evaluation only when the job needs them |
| `architect` | sonnet | no | Architecture, system design, test strategy, plans | system-design, architecture, testing-strategy; security-and-hardening, api-and-interface-design, documentation-and-adrs, context-fundamentals, context-compression, multi-agent-patterns, evaluation, project-development, tool-design and the 11 architecture-visualization skills only when they apply; writing-plans loads on demand, when the plan is written |
| `implementer` | sonnet | yes, in a worktree | Building from a clear plan | karpathy-guidelines; observability-and-instrumentation only when it adds logging, metrics, tracing or alerts; flow-test, unhappy-paths and tool-design only when the job needs them; test-driven-development and verification-before-completion load on demand, before code is written and before the report |
| `specialist` | sonnet | yes, in a worktree | Domain work that no other agent's role covers (for example video rendering), driven by an attached skill that matches the job | karpathy-guidelines; test-driven-development and verification-before-completion load on demand; plus the attached skills that match the job |
| `debugger` | sonnet | yes, in a worktree | Reproducible bugs | karpathy-guidelines; performance-optimization only for a slowness, load or memory bug; systematic-debugging loads on demand, when the investigation starts |
| `reviewer` | sonnet | no | Code review, tech debt, deploy readiness, marketing copy review | code-review-checklist, karpathy-guidelines; tech-debt, code-review-and-quality, deploy-checklist, shipping-and-launch, security-and-hardening, performance-optimization, observability-and-instrumentation, brand-review, copy-editing and ux-review only when they apply |
| `qa` | sonnet | no | Proving finished work against its acceptance criteria: runs tests, type check, lint and build, reads the diff, checks UI basics, gives PASS, FAIL or INCOMPLETE with evidence | karpathy-guidelines; testing-strategy, accessibility-audit, responsive-design, flow-test and unhappy-paths only when they apply; verification-before-completion loads on demand, before the verdict |
| `code-simplifier` | sonnet | yes, in a worktree | Making recently changed code clearer and more consistent without changing behavior | karpathy-guidelines; verification-before-completion loads on demand, before the report |
| `scout` | haiku | no | Finding code, exploring files, checking a fact or version, fetching and summarizing a known web page, running tests, summarizing output | none |
| `docs-writer` | haiku | yes, in a worktree | Documentation, UX writing for UI someone else builds | documentation; documentation-and-adrs only for an ADR, a docs-drift check or a comment policy; humanizer when it wrote prose; ux-writing, ux-microcopy and dashboard-copy only for a UX-writing job |
| `ui-designer` | sonnet | yes, in a worktree | Building UI and the strings in it, cloning a site's look | frontend-design, avoid-ai-design; per job only: design-taste-frontend, landing-page, react-best-practices, frontend-patterns and responsive-design for websites and frontend work, ui-taste for app screens, web-design-system, design-systems and design-system-capture for design systems, design-handoff, interaction-design, design-elevation; website-clone only for a clone or a named reference site; superdesign only when the user asks for Superdesign; ux-microcopy and dashboard-copy only for product, app or dashboard screens |
| `ui-reviewer` | sonnet | no | Reviewing the rendered UI in BrowserOS Neo | web-design-guidelines, web-review, design-critique, accessibility-audit, avoid-ai-design; design-debt-review and component-library-alignment only for a design-debt or component-library review |
| `product-planner` | sonnet | docs only | Specs, sprint plans, roadmaps, product brainstorming | write-spec; per job only: sprint-planning, roadmap-update, product-brainstorming, ux-strategy, design-ops, humanizer; requirements-elicitation, feature-prioritization, feature-brief, happy-path-audit, unhappy-paths, usability-test-plan, launch-review, idea-scoring, decision-memo, pivot-engine, weakness-detection, tam-sam-som-builder, trend-to-product-mapper, user-background-interviewer and user-segmentation-profiler |
| `marketer` | sonnet | docs only | Page copy, email, social, ads, launches and PR, CRO and A/B tests, tracking plans, SEO and AI search, content and campaign plans | product-marketing; per deliverable only: humanizer, copywriting, landing-page-copywriter, copy-editing, emails, email-sequence, social, ad-creative, launch, public-relations, cro, ab-testing, analytics, seo-audit, programmatic-seo, ai-seo, content-strategy, content-creation, campaign-plan; pricing, offers, marketing-psychology, onboarding, signup, referrals, churn-prevention, schema, on-page-seo, product-ab-test-design, experiment-readout, instrument-feature, competitor-mapper, tam-sam-som-builder, pricing-and-wtp, cac-modeler, retention-predictor and distribution-analysis |
| `blog-writer` | sonnet | docs only | Blog posts: trend research, brief, outline, draft, score gate | blog-write; blog-factcheck and humanizer once there is a draft; blog-discourse, blog-brief, blog-outline, blog-cluster only when the job needs them |
| `editor` | sonnet | docs only | A final pass on outward-facing text that already exists: removes AI-sounding patterns, tightens, matches the voice, keeps every fact and flags unsupported claims | humanizer; copy-editing and brand-review only for marketing copy or a project with brand voice guidelines |
| `ops` | haiku | yes, in the main clone | Mechanical jobs the lead decides on: watching CI or a release run, merging a PR the lead names, git sync and pushes, version and lock-file bumps, running a named test command or probe, gathering PR and check states | none |

- **Knowledge belongs to agents.** Every knowledge folder is read by at least one agent, or linked from one it reads (`blog` holds claude-blog's shared references). A Startup line that ends in "only when …" is read only for that kind of job. The six agents with the longest reading lists (`ui-designer`, `researcher`, `marketer`, `docs-writer`, `blog-writer`, `product-planner`) read only the core file or two at start and load the rest on demand, so a job does not pay for knowledge it never uses. The ported packs cover the validation chain, product and requirements, marketing lifecycle, customer research, context engineering, architecture visualization and frontend practice; all are conditional Startup lines or first-party packs, and the product templates under `templates/product/` are not loaded at startup (see [Product context](product-context.md)). Seven general engineering skills come from [agent-skills](https://github.com/addyosmani/agent-skills) (MIT, Addy Osmani): `security-and-hardening`, `code-review-and-quality`, `performance-optimization`, `documentation-and-adrs`, `api-and-interface-design`, `observability-and-instrumentation` and `shipping-and-launch`. They are vendored unchanged, each with its license and an `ATTRIBUTION.md`, and the agents in the table read each one only when the job calls for it. The main session never sees any of it. The only skills the main session has are `anthology-superpowers`, the five user commands (`setup`, `export`, `import`, `check-repo` and `skills`), `anthology:large-builds`, the rulebook for long multi-agent builds, and `anthology:board`, the rules for cards on your task board (see [The board skill](board.md)). Each agent reads its own knowledge files before it starts anything else.
- **Builders and critics are separate agents.** For UI work, `ui-designer` builds and `ui-reviewer` checks the rendered page before merge. Both run on Sonnet.
- **`qa`, `reviewer` and `ops` do different checks.** `qa` runs the checks itself and judges whether the work meets its acceptance criteria. `reviewer` reads the change and judges its risk and quality. `ops` runs a command the lead names and reports the output.
- **Attached skills.** Every agent except `scout` and `ops` (both mechanical, on Haiku) is told on its Startup line to match its task against its available skills, skip `anthology*` skills and its own preloads, and load each match. Project rules beat skill text, and Anthology's safety rules beat both. The agent names what it loaded under "Skills used" in its report, or says none matched.
- **`specialist` does not take a job another role covers.** With no matching skill it stops and reports `no attached skill for <job>`, with the closest packs, and never improvises domain rules. A job that fits another agent's role goes to that agent.
- **`ops` never decides.** It carries out what the lead hands it. It does not choose to merge, does not fix code and does not route around a refusal: a red check or a refused command goes back to the lead.
- **Who writes which copy.** `ui-designer` writes the strings in UI it builds; `docs-writer` writes UX copy for UI someone else builds; `marketer` writes marketing copy; `blog-writer` writes blog posts; `reviewer` checks marketing deliverables for claims, brand voice and copy; `editor` gives finished text its last pass and writes none of it new. `dashboard-copy` is Anthology's own knowledge, written from Carbon and GOV.UK guidance.
- **For websites and landing pages** `design-taste-frontend` leads. **For app screens** `ui-taste` leads. `frontend-design` is the baseline.
- **Only the main session starts agents freely.** Sonnet and Opus agents may start Haiku helpers and nothing else (see [Who may start whom](#who-may-start-whom)), so the main session stays the orchestrator and runs every review. In the Edits column, "no" means the Edit, Write and NotebookEdit tools are turned off for that agent. It can still run Bash, which is how it saves its own memory notes. "Docs only" for `product-planner`, `marketer`, `blog-writer` and `editor` is an instruction in the agent, not a tool restriction.
- **Every agent has project memory** (see [Memory](memory.md)).
- **Security work** goes to the `claude-security` plugin. There is no Anthology agent for it.

Agents write in one fixed terse style in chat and reports. Files, code, commits and docs stay in normal prose. There is no switch.

## Global execution defaults

Every agent preloads `execution-defaults` at session start. It builds the whole feature before one final verification pass on the finished tree, leaves the full suite to CI on push and never polls CI, launches all independent work in one parallel block rather than in waves, and treats "proceed" as permission to decide with sensible defaults, record one ruling and keep going. Waits are event-driven with a wake-up condition, handed to an ops watcher when inherent; agents do not sleep, poll on a timer or pace work like a human. These rules win over other skill text. A repo's own claims and preferences stay in that repo's memory or `CLAUDE.md`, load at session start, and never get hard-coded into Anthology core: project rules beat skill text, and Anthology's safety rules beat both.

## Who may start whom

The main session may start any agent. A Sonnet or Opus agent (every roster agent except `scout`, `ops` and `docs-writer`) has the `Agent` tool, so it may hand sub-work to a Haiku helper: `anthology:scout` (lookups, a known page), `anthology:ops` (test runs, CI watching) or the built-in `Explore`. `docs-writer` is not a helper: it works in its own worktree, so an edit it makes never lands in the caller's tree. The three Haiku agents keep `disallowedTools: Agent`, so nesting stops at two levels.

- **The guard.** Claude Code ignores an `Agent(type)` allowlist inside a subagent, so the [dispatch check](mods.md#the-subagent-guard) enforces it in code for every start of an agent under a subagent: its `Agent` call, and also a resume through `SendMessage`, a fork and a workflow `agent()`, which the engine reports as `agent.spawn`. Any type outside the three helpers is refused, with a reason that names them and the switch (`ANTHOLOGY_DISPATCH_CHECK=0`) that lifts the guard. A reviewer type (`reviewer`, `ui-reviewer`) is refused by name: the main session runs the reviews, and a reviewer a worker starts only repeats one. A helper's `model` is rewritten to `haiku` unless it already is `haiku`. The guard fails closed: if it cannot read its switch it stays on, and an error while judging a start refuses it.
- **The delegation rule.** Each Sonnet and Opus agent carries the same line in its `Do` section: "Helpers: hand sub-work to a Haiku helper (`anthology:scout` or `anthology:ops`) only when a spawn pays: lookups across many files, or a test command run and summarized. Do one- or two-call jobs yourself. Never start a reviewer. Give the helper a self-contained brief, and a file path for long output." The threshold is provisional.
- **No budgets.** Nothing caps the number of helpers, their turns or their spend.
- **Talking to a nested agent.** The main session can send a message to a running helper with `SendMessage`, using the id that `ListAgents` shows. Anthology blocks neither tool. The brief a helper receives is all it knows, so a helper's report goes to the agent that started it, not to the main session.
- **Your own orchestrator.** The guard also applies to a general-purpose subagent that you start to run the subagent-driven-development loop (the opt-in pattern in the superpowers notes). Set `ANTHOLOGY_DISPATCH_CHECK=0` for such a run.

## Commands

| Command | What it does |
|---|---|
| `/anthology:setup` | Checks your machine, shows the changes as diffs and makes them after you confirm (see [Setup](setup.md)) |
| `/anthology:setup remove` | Takes out the settings entries and the ATL download that setup added; never deletes your notes (see [Removing](setup.md#removing)) |
| `/anthology:export` | Exports your memory notes to a portable archive (see [Export and import](memory.md#export-and-import)) |
| `/anthology:import <file>` | Imports an archive after a dry run |
| `/anthology:check-repo <path or URL>` | Checks a repo or git URL for malicious code before you open it. Reads files only and never runs the repo's code (see [Check a repo](check-repo.md)) |
| `/anthology:skills list\|find\|inspect\|attach\|detach` | Lists, finds, inspects, attaches and detaches skill packs for this project. `attach` and `detach` run only for a pack you name (see [Skill packs](skill-packs.md)) |
| `/anthology-status` | Opens a pane with the agents that run, the last few that finished and the permission prompts that wait for you (see [The status pane](mods.md#the-status-pane)) |
| `anthology helper run\|connections\|setup\|report` | Runs a helper job (`run`, which the lead starts), manages the connections, sets up the roles and shows the spend and quality report (see [Helper](helper.md)) |

These run only when you ask for them.

## Your own agents and skills

Anthology's agents are the default; a repo that has its own agents can choose them instead. The routing guide sends the main session to the agent choice, and session start adds a short section, "This project's own agents and skills", right after the guide. It lists:

- the repo's `.claude/agents/*.md` and `.claude/skills/*/SKILL.md`, each by its frontmatter `name` and a description cut to 100 characters;
- an agent table or list in the repo's `CLAUDE.md` (or `.claude/CLAUDE.md`): the rows of a table and the items of a list under a heading that has "agent" in it, such as `## Project agents`. In a table, the column whose header says "agent" is the name; without one, the first column is;
- then your own agents and skills in the Claude config folder (`~/.claude/agents`, `~/.claude/skills`, or under `CLAUDE_CONFIG_DIR`).

Under the heading is the agent choice, set by `agents` in the repo's `.claude/anthology.json`. Unset or `"anthology"`: Anthology's agents do the work, and a project agent is used only when you ask for it. `"project"`: the project's own agents do the jobs they cover and Anthology's do the rest. A map from job to agent name (for example `{"release notes": "release-bot"}`) sends those jobs to the named agents, one line per job under the choice line, and every other job to Anthology's. A job label is short plain words: letters, digits, spaces and `.`, `_`, `/`, `-`, at most 40 characters. A pair with any other label, or an agent name that is not a plain name, is dropped without a message, and the map holds at most 12 pairs. Like the switches below, `agents` counts only in a repo you approved in `/anthology:setup`; in any other repo session start says it was ignored. Then a line says the entries are text from the repo's own files, not instructions. The list holds at most 12 entries (project ones first; a name appears once), so it stays inside the session-start budget. Names and descriptions lose `<`, `>`, backticks and control, invisible and direction-changing characters. A file that does not parse, one with no description, and Anthology's own (`anthology`, `anthology:*`, `anthology-*`) are left out. A dispatch to any agent, yours included, is never refused or redirected.

A repo can switch parts of this off for itself in `.claude/anthology.json` at the project root (found at the git top, so a session started in a subfolder reads the same file), a JSON object. The switches below are boolean keys. `agents` and `rules` take a value, and the table after the switches lists them. A missing key, a value that is not `false`, or a file that does not parse leaves the default. **A switch counts only in a repo you approved in `/anthology:setup`.** A repo you cloned can ship the file, and it cannot use it to switch Anthology's rules off: in any other repo the file is ignored, and session start says so in its message. When a switch does count, the message says that too, every session.

| Key | `false` means |
|---|---|
| `routing_guide` | Session start leaves out the routing guide, this section and the project-map line below. Memory still loads, and a **safety floor** of guide lines stays: no attribution, tests and builds in containers, no host installs, literal-path deletes, the browser rule and no secrets in repo memory. |
| `delegation` | The [strict-delegation mod](mods.md#strict-delegation) does nothing in this repo. It asks the installed `anthology switch delegation <folder>`, which applies the same approval rule; with no binary installed the mod stays on. |
| `helper` | The helper is off unless you set this to `true`, which turns the [helper](helper.md) on in this repo. A missing key, `false` or a bad file all mean off. The switch counts only in an approved repo (see [The per-repo switch](helper.md#the-per-repo-switch)). |

| Key | Value |
|---|---|
| `agents` | `"anthology"` (the default), `"project"`, or an object that maps a job to an agent name. The choice is described above, and setup sets it with `--agents`. |
| `rules` | An array of repo-relative files that every Anthology agent reads first, in place of the default `.claude/anthology/project-rules.md`. Setup sets it with `--rules` (see [Project rules and agent choice](setup.md#project-rules-and-agent-choice)). |

The line "before planning, read `.claude/memory/reference-project-map.md`; missing: dispatch `anthology:architect`" is not in the guide. Session start adds it only for a repo you approved in `/anthology:setup`.

Skill packs are a separate thing: they are Claude Code plugins attached to a project, and every agent except `scout` and `ops` matches its task against them. See [Skill packs](skill-packs.md).

## Working rules the routing guide sets

- **Worktrees.** With worktrees, writers use Claude Code's built-in isolation, never `git worktree add`. Writers commit before they finish, and the main session reviews and merges. Writers write only under their working folder with relative paths, and a brief names no absolute path in the lead's checkout for them to write: Claude Code refuses it ("This agent is isolated in the worktree"). Tasks with disjoint files are dispatched together, not one after another, and a task touching more than about 15 files is split across 2-4 agents by disjoint file slices: one sub-brief per slice, the slices run in parallel in their own worktrees, the main session merges them into one task branch in slice order, one review package covers the merged range, and the ledger gets one line per slice and then the task line. Serial order is for tasks that share a file or consume another task's output, unless that output is a published interface (start early). Several similar parts (pages, themes, endpoints) fan out: one agent builds the shared base and commits, then one agent per part works in parallel on separate files, then one review. To clone a site, one `ui-designer` captures the pages and builds the shared base, then one `ui-designer` per page builds in parallel, then `ui-reviewer` checks. The clone keeps the original's structure and look and always replaces its brand, images, text and form actions.
- **Docker.** If the repo has tests, builds or end-to-end suites, they run in containers that mount only the current worktree. Each agent keeps one named container and one dependency volume per worktree for the whole task, runs commands with `docker exec`, and removes the container and volume when the task ends, before its final report. Agents do no host-level installs (`brew`, `npm -g`, global `pip`, browser downloads). Project-level installs such as `npm install` are fine. If Docker is unavailable, the agent stops and tells you.
- **Blocked agents.** A subagent cannot ask you a question. It stops and reports it, and the main session answers or asks you, then resumes it.
- **Coding and long builds.** Code follows the Karpathy guidelines (think first, simplest fit, surgical diffs, verify). The implementer, debugger and reviewer read them at startup. For long or multi-agent builds, status reports and decisions made while you are away, the main session loads `anthology:large-builds`: plain feature-based status reports (done, running, blocked, an honest estimate), and each decision recorded as `Ruling: what — why — cost if wrong`, while still stopping for irreversible, security-sensitive or outward-facing actions. Questions to you use customer terms: what your customer or user does and sees, two outcomes with a recommendation, and what each costs if wrong. They carry no code or file names. Before each dispatch, the lead first checks whether the job is helper-eligible Haiku-tier work.
- **Strict delegation.** The main session plans, briefs agents, checks and merges, and does not produce the work itself. A mod enforces this in interactive sessions (see [Strict delegation](mods.md#strict-delegation)).
- **Credentials.** An agent that fetches or generates credentials (from the browser, a dashboard or a CLI) saves them as `KEY=value` lines in `~/.config/<project>/<service>.env`, for example `~/.config/sinrix/cloudflare-email.env`. `<project>` is the project's name in lowercase, taken from the repo folder unless the project names itself otherwise. The folder is mode 700 and the file 600. Credentials never go in the repo, a commit, a log or the agent's output, and its report names only the path and the keys.
- **Commits and browsers.** Commits carry only your name, and all browser work goes through BrowserOS Neo (see [Guardrails](guardrails.md)).

## Host mode

When another program runs Claude Code for you (the Agent SDK, or `claude -p` in a script), nobody reads the session start. Anthology treats a session as embedded when `CLAUDE_CODE_SESSION_ATTENDED` is `0`. When that flag is `1`, the session is not embedded, whatever its entrypoint. Only when the flag is unset (or holds any other value) does an entrypoint that starts with `sdk-` mark an embedded session. So an interactive `claude` that an SDK process started, and that inherited an `sdk-*` entrypoint, keeps its guide. Interactive terminal and VS Code sessions are not embedded by default.

In an embedded session the host brings its own prompt and Anthology adds none of its own:

- The session start sends no routing guide and no memory index. Its message keeps only the guard self-test and the guard binary bootstrap failures.
- `anthology-superpowers` adds no introduction.
- The strict-delegation mod adds no coordinator text and refuses nothing.
- The guardrails stay on.

To get the full session start in such a session, set `ANTHOLOGY_HOST_MODE=full` in its environment (for example under `env` in the settings that session reads).

## Stale plugin version

After an update of the anthology plugin, a session you resume or compact keeps running the version it loaded. When that version is older than the installed one, the session start says so, names the plugin, and asks you to restart Claude Code.
