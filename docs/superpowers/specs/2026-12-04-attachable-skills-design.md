# Attachable skills, project rules and a skill-finding agent

Status: approved direction (owner, 2026-12-04); design for planning.

## Why

Anthology must stay generic. A session audit (2026-12-04) found a project that had to delete its own eleven skills, because generic skill text fought its rules, and that then asked Anthology for Stripe, Postgres, Next.js, security-review, motion and video skills. The owner's answer: Anthology does not grow a skill for every stack. Skills are attached to a project when it needs them and detached when it doesn't, like plugins. One Anthology agent takes a task, finds the matching attached skill, uses it and does the work. Choices that depend on the user (which machine builds, which servers exist) come from the user's own notes, never from Anthology.

## Goals

- A project can attach and detach skill packs, and see what is attached, with one Anthology command.
- Any Anthology agent uses an attached skill when the task matches it, and says which skills it used.
- A new specialist agent handles work no other Anthology agent covers, driven entirely by attached skills.
- A project's own rules always beat skill text, Anthology's included.
- Which agents a project uses (Anthology's or its own) is the project's choice, recorded once.

## Non-goals

- Anthology writes no stack, vendor or media skills (Stripe, Postgres, Next.js, HyperFrames, ...). Those come from any marketplace as ordinary plugins.
- No Anthology skill registry, downloader or update channel. Claude Code's plugin system is the registry.
- Moving Anthology's own bundled knowledge packs out into attachable packs is a later phase (see the last section), not this work.

## Anti-goals (a failure even if it works)

- Skill text overriding a project's rules.
- An agent silently following a skill: every skill used is named in the report.
- Startup bloat: an agent loads only skills that match its task, never all attached skills.
- Attaching or detaching anything the user did not ask for.
- Anything project-specific (host names, stacks, vendors) written into Anthology.

## Approaches considered

1. **Claude Code plugins as skill packs (chosen).** A skill pack is an ordinary plugin from any marketplace. Attaching is a project-scope install (`claude plugin install <pack>@<marketplace> --scope project`, shared through `.claude/settings.json`, or `--scope local` for one user); detaching is uninstall or disable at that scope. Anthology adds a command over this plus discovery in its agents. Least new machinery; any third-party skill plugin works unchanged; no download or trust code of ours.
2. **Anthology's own registry** (a project file listing skill folders or URLs that Anthology fetches). Rebuilds what plugins already do, and fetching outside code adds a security and update burden. Rejected.
3. **Project `.claude/skills` only.** Zero work, but no catalog, copied per project, and it is what the audited project gave up. Rejected as the main path; project skills still count in discovery.

## Design

### 1. `/anthology:skills` (new command skill in plugins/anthology)
- `list`: the skill packs attached to this project (project and local scope) and the skills each brings, plus project skills in `.claude/skills`.
- `find <words>`: search the marketplaces the user already added for packs whose name or description matches. Adding a new marketplace stays the user's call.
- `attach <pack>[@marketplace] [--just-me]`: project scope by default, local scope with `--just-me`. Shows what the pack contains (skills, agents, hooks, MCP servers) and asks before installing anything that brings hooks or MCP servers. Says that a reload or restart applies it.
- `detach <pack>`: removes it at the scope it was attached.
- It runs the `claude plugin` CLI (found the same way the release tooling finds it, or `CLAUDE_BIN`). It never runs a pack's code itself.

### 2. Project rules file
- `/anthology:setup` records the project's rules files: `CLAUDE.md` plus any overrides document the project names (for example a "project overrides" doc). Default location for a new one: `.claude/anthology/project-rules.md`.
- Every Anthology agent reads the recorded rules files before any other work, and the precedence is stated once, in the same place: project rules, then attached skills, then Anthology's own knowledge.
- Builder's call how it is delivered: a hook that adds it to every agent's start (preferred: one place, no per-agent edits) or a Startup line generated from the setup record.
- The rules file is also where a project says which agents it uses: `agents: anthology` (default when unset), `agents: project` or a per-job list. This replaces the routing guide's fixed "project's own agents win" line.

### 3. Discovery in every agent
- One shared Startup step: after the rules, check the available skills list for skills whose description matches this task; load each match with the Skill tool; name them in the report under "Skills used". No match: carry on with the agent's own knowledge and say so.
- Kept short so the startup budgets hold.

### 4. `anthology:specialist` (new agent)
- For work that needs a domain skill no other Anthology agent covers: a framework, a vendor API, a database, a media or video tool.
- Flow: read the project rules; find attached skills matching the task; load them; do the work in its own worktree, test-first where the skill allows; commit; report the skills used and anything a skill said that the project rules overrode.
- No matching skill: stop and report "no attached skill for <job>", with the closest packs `/anthology:skills find` shows, instead of improvising domain rules. The lead may then attach one (user's call) or re-brief another agent.
- Tools as the implementer (all but Agent); worktree isolation; project memory.

### 5. Routing guide
- Agents table gains "domain work with an attached skill: anthology:specialist".
- The "project's own agents and skills win" line becomes: project rules win over all skill text; which agents to use follows the project rules (default Anthology's).
- One line on attaching: suggest `/anthology:skills find/attach` when a job needs a skill nobody has; attach only when the user says so.

### 6. User-dependent choices
Where heavy work runs, which servers exist, which browser or dev URL to use: the user's notes and the project rules decide; with neither, local and defaults. Anthology text never names a host, stack or vendor. (The lead-rules change for builds ships in the 2026-12-04 fix wave, task H.)

## Decisions after the builder check (lead's calls, 2026-12-04)

1. **Safety floor.** Project rules beat skill text and Anthology's knowledge and style defaults, never Anthology's safety rules: the guard, no AI attribution, privacy and memory rules, containers and no host installs, the browser rule, never routing around a refusal. A project can tighten these, never loosen them. The rules files count only in a repo approved in `/anthology:setup`, the same gate as `.claude/anthology.json`, so a cloned repo can't use one.
2. **Agent choice is a setting, read by the lead.** It lives in `.claude/anthology.json` (approved repos only): `"agents": "anthology"` (default), `"project"`, or a map from job to agent name. A job with no project agent falls back to Anthology's. Session start shows the setting next to the list of the project's agents and skills, and replaces the fixed "use the project's own first" line. Agents themselves read only the rules files.
3. **What discovery matches.** It checks skill descriptions against the task and excludes `anthology*` plugin skills, skills already preloaded in the agent's frontmatter, and `disable-model-invocation` skills. Every agent gets the step except the scout. Reviewers load matching skills as review criteria.
4. **Inspecting a pack.** `attach` reads the pack's manifest and folder from the marketplace clone Claude Code keeps on disk. That means files only, never the pack's code. Hooks count if any of `hooks/hooks.json`, inline `hooks` in `plugin.json`, or `hooks` in agent frontmatter is present. `list` reads installed packs the same way. The command can be model-invoked, so the lead can run it when the user asks in words, but `attach` and `detach` run only on an explicit user request.
5. **Specialist routing and model.** Model sonnet, as the implementer. Every agent already uses matching attached skills, so the specialist is for jobs that fall outside every other agent's role (for example video rendering or a vendor dashboard export). When a job fits another agent's role, that agent takes it and loads the skill. Its description says this in one line.
6. **Specialist startup.** It reads the same shared Startup files as the implementer (Docker, commit and shell blocks included), and the budget grows by that.

## Testing
- A fixture marketplace with a tiny skill pack (one skill, no hooks) drives tests of `list`, `attach`, `detach` against the real `claude plugin` CLI in a container.
- Roster and budget pins for the new agent and the shared Startup step.
- An eval case: the specialist, given a task matching the fixture skill, names it under "Skills used"; with no match, it stops with the no-skill report.
- Precedence: a rules file that contradicts the fixture skill wins in the agent's output.

## Left to the builder
- How the rules file reaches every agent (hook vs generated Startup line), with the reasoning in the PR.
- Whether subagents on this host see the skills list and can call the Skill tool for plugin skills; prove it first. If not, discovery reads the installed pack folders directly.
- The setup record format and migration for repos set up before this.

## Later phase: unbundle Anthology's knowledge
Anthology ships 56 knowledge packs (43 MB) wired into agents by hand. Keep the core (process and writing rules every agent uses) and move domain packs (marketing, blog, SEO, design families) into attachable packs in the Anthology marketplace, loaded through the same discovery. Separate design when this lands.
