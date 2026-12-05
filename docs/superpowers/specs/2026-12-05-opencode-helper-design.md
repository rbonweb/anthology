# OpenCode helper: an optional extra worker

Status: approved direction (owner, 2026-12-05); design for planning. Choices marked "lead's call" were made by the lead and are open to the owner's veto. Items marked "planner's proposal" are this document's own suggestions and need a yes.

## The goal

This is the owner's goal for the feature, and every choice below answers to it. The user is on a Claude plan with usage limits. The helper exists to keep those limits for work that needs Claude, without lowering the quality of what ships. Work that does not need Claude goes to OpenCode models the user already pays for, and Claude (Opus and Sonnet) still plans, makes the design calls, does the first reviews and the security reviews, and checks helper output before it merges.

## Why

Claude usage is the scarce resource in an Anthology session. The session audit of 2026-12-01 to 2026-12-04 (four projects, 12.2 billion tokens) put 78 percent of the tokens on Sonnet, mostly its builder agents, and 21 percent on Opus. The lead is always Opus: 11 percent of tokens and about 27 percent of cost. Cache reads were 97 percent of all tokens, so each long turn re-reads a large context. About 35 percent of the lead's messages ran only mechanical commands. Haiku held 0.6 percent of tokens, and the scout agent was spawned twice in 620 lead spawns.

Several kinds of work in that usage do not need Claude-level judgment:

- Bulk changes from a clear spec with tests: codemods, tests written from a spec, ports, boilerplate.
- Large read-only digests of a codebase, code lookups and searches.
- Summaries of long logs or test output.
- First drafts of docs and PR bodies from a diff.

Some of this is Sonnet work that could move. Some is the lead reading bulk text in its own context, which is the most expensive place to read it. Because Haiku was 0.6 percent of tokens in the audit, the saving in the Haiku-level kinds comes from keeping bulk text out of the lead's context, not from replacing Haiku runs. Haiku counts against the Claude limits too.

Some users already pay for an OpenCode Go plan, which has its own allowance and a set of open-weight models. Others have an Anthropic API key, which bills outside the Claude plan limits. The feature lets the Claude Code lead hand these jobs to OpenCode, running models the user configures on either one. Opus, Sonnet and Haiku keep their roles.

### The model evidence is mixed

On Terminal-Bench 4.1 (Snorkel leaderboard, error bars about 3 to 4 points) Sonnet 5.5 scores 63.9, Kimi K3.1 Pro 59.7, GLM-5.4 44.2, Haiku 5.5 40.0, Hy4 37.9 and GLM-5.3-Flash 37.0. At list price Haiku 5.5 costs 0.10 USD per million input tokens, so an everyday helper model is no better and no cheaper per token than Haiku. What the helper adds is a second allowance (the Go plan, or an API key's own credit for Claude models) that does not draw on the Claude plan limits, and, for the harder-jobs model, quality close to Sonnet on bulk work. If the running evaluation does not support that, the feature does not ship.

### The Go allowance is one shared pool

The models do not draw on it equally. Each model's monthly figure on the Go page is what a month buys if you use only that model, so an expensive model burns the pool much faster. From the plan's estimated requests per 5 hours (GLM-5.3-Flash 6,320, Hy4 2,710, Kimi K3.1 Pro 588, GLM-5.4 198), one Hy4 request costs about 2.3 Flash requests, one Kimi K3.1 Pro request about 11 and one GLM-5.4 request about 32. The windows are 20 percent of the month for 5 hours and 50 percent for a week. The model choice is therefore also a budget choice. A helper that used the strongest model for everything would empty the pool in days and leave nothing for the user's own OpenCode work. These ratios come from estimates, so the evaluation measures the real allowance per request before the defaults are final.

### Who it is for and the jobs

- A developer on a Claude plan who also has the OpenCode Go plan, an Anthropic API key or both, and wants bulk, spec-driven work off the Claude limits, so Opus and Sonnet stay available for design and review.
- The same developer, who needs a lookup, a digest or a summary of a long log and does not want that reading to fill the lead's context.

Users with neither a Go plan nor a key are not served and see no change.

### Evidence we have and evidence we lack

We have the cost audit above, the OpenCode Go plan and model research of 2026-12-05, the OpenCode V2 headless-flag research of the same day, and the Claude 5.5 tier evidence. We have no user research. The requests for the researcher are under Open questions: how much of the audited usage was work the helper could take, and whether users with a Go plan want this.

## Decisions

### The owner's decisions (2026-12-05)

- Opus, Sonnet and Haiku stay. The helper is an extra worker: OpenCode running models the user configures. The Claude Code lead hands it suitable jobs.
- First ruling: it requires the OpenCode Go plan at minimum, checked with `opencode models` listing `opencode-go/*`. Superseded later the same day by the Q13 answer below.
- No single hard-coded model. The user configures a set of models by role: everyday jobs, harder jobs and large read-only digests, and a backup for when the default model is down. Defaults, to be confirmed by the running evaluation: GLM-5.3-Flash, Kimi K3.1 Pro, GLM-5.4 (the lead has since changed the backup default; see the lead's calls).
- Regions stay Europe and US. DeepSeek is out for now (the lead's ruling, on the owner's behalf). See the later decision below: this now governs only the defaults Anthology ships.
- A per-repo switch, off by default: `"helper": true` in `.claude/anthology.json`, honored only in repos approved in `/anthology:setup`. The model roles live in the user's settings, written by setup.
- The README and the docs give users setup and usage instructions.
- All Go models draw from one shared allowance, and each model's credit is what a month buys if only that model is used, so expensive models burn the shared pool much faster. One GLM-5.4 request is about 32 GLM-5.3-Flash requests, and one Kimi request about 11. The design has to account for that.
- The main session is the largest Claude cost, and running it on Sonnet saves the most. That is the user's choice; the docs say so.
- Changed later the same day: the owner dropped the rule that models that train on user data are never allowed, and with it any allow-list or block. Any provider and model the user configures is allowed, including free "Contributor" ones. Anthology's shipped defaults stay the measured picks from the evaluation. Setup may show a one-line note of a provider's data terms where they are known, and it blocks nothing.
- The README and the helper docs page must carry a disclaimer in plain words, for example: "You choose the providers and models the helper uses. Their pricing, limits and data terms (including whether they keep or train on what you send) are between you and that provider; Anthology's authors take no responsibility for them." The builder may reword it, but the text must keep all four points: the user chooses, the terms in question are pricing, limits and data terms including keeping and training, they are between the user and the provider, and Anthology's authors take no responsibility.
- Owner request (second round, 2026-12-05): the helper can also run on the owner's official Anthropic API keys, not through the Claude Code plan.
- Q13, answered by the owner: there is no required minimum. The helper is optional and works with whatever the user configures: an OpenCode Go plan, an Anthropic API key, both, or neither, and with neither nothing changes. "Go required" no longer applies anywhere. The Go-specific parts (the Go roles, the quota guard, the budget shares) apply only when Go is configured.
- Q14 and Q15, answered by the owner: drop organization logic and plan-credit linking entirely. It is just "an Anthropic API key". It may come from a subscription that grants a capped key (for example 200 USD). It is used through OpenCode and never in Claude Code. The rule for 429 across organizations, its policy quote, workspace ids and the plan-credit docs note are removed.
- For now there is one key only: no pool and no failover between keys. A key pool is a later phase.
- Models on the key: only the latest Sonnet and the latest Haiku. "Latest" is resolved to the current ids at setup and recorded, and a later release updates them. Which jobs go to them follows the tier rules: Haiku for mechanical and exact-spec jobs, Sonnet for harder helper jobs.
- When the key's credit or cap is used up (401, 402 or credit errors, or the configured monthly cap reached), the helper stops using that engine and reports it. The lead then applies the usual rule: wait if other work can proceed, and Claude plan Sonnet only if blocked or urgent. The helper shows remaining credit where the provider exposes it.
- Keep the container, the permission list, no plan login, the proxy where possible and the per-run cap.

### The lead's design calls (2026-12-05)

1. The helper is a deterministic subcommand of the Rust binary, `anthology helper run`, not an agent. It creates the worktree (or uses the one it is given), starts a locked-down container, runs `opencode run` with the role's model, parses the JSON events, checks that the diff stays in scope, runs the stated test command, commits through git so Anthology's commit rules apply, records cost and pass or fail, and prints a short JSON result. The lead starts it as a background shell command and reads only the result, so a job costs close to no Claude tokens. This replaces the first version of the design, a small Haiku wrapper agent (`anthology:helper`), which stays as an alternative for a job that needs a judgment the command cannot make.
2. This differs from the approach the owner rejected, where the lead ran raw `opencode run` and trimmed its output. The command owns isolation, checks and the commit. The lead sees none of OpenCode's output.
3. Job types: bulk writing from a spec with tests, and read-only work. Read-only work covers large digests, code lookups and searches, summaries of long logs or test output, and first drafts of docs and PR bodies from a diff. Not: design, reviews, UI, security-sensitive work, anything with credentials or the web.
4. Quality guard: Claude (Opus or Sonnet) keeps planning, design calls, first reviews, security reviews and the final check of helper output before it merges. Tests decide pass or fail on written code. The helper never reviews its own work.
5. Routing: the routing guide gains one line only when the helper is on. Session start adds it, so users without the helper pay nothing.
6. Each role defaults to the cheapest model that can do its jobs. Everyday stays GLM-5.3-Flash. The backup for a down default becomes Hy4 (similar ability to Flash, about 2.3 times the allowance per request, a different vendor), not GLM-5.4.
7. The harder-jobs model (Kimi K3.1 Pro) gets a hard budget share, by default about 15 percent of the monthly allowance. After that, its jobs go to Sonnet.
8. Before each job the command reads Go usage. When the 5-hour window (20 percent of the month) or the weekly window (50 percent) is near full, it does not start the job.
9. When the Go allowance is out, the default is to wait for the window reset if the lead has other work. Sonnet takes the job only when everything is blocked on it or the job is marked urgent. The user can configure this.
10. The user's settings hold, for each role, the model and its budget share, and the quota behavior.
11. A per-model record stores pass or fail and the allowance used per passed task, so a model can be offered harder jobs over time and the defaults follow measured cost.
12. A weekly measurement: Claude tokens by model, the share of jobs the helper did, and fix-round counts as a quality signal.
13. The quota guard never enables Extra Usage.
14. Every default stays provisional until the evaluation measures the real allowance per request.

Further calls, answering the review of this design (2026-12-05):

15. Commit checks: the command runs the same attribution and privacy checks in-process before it commits, by reusing the binary's existing guard code and not a copy, and refuses to commit when a check fails.
16. The lead first called for a built-in allow-list of models that OpenCode's privacy table marks "no training, 0-day retention". The owner superseded that: there is no allow-list and no block. Any provider and model the user configures runs. The shipped defaults are the evaluation's measured picks, and setup may show a one-line data-terms note from a built-in table, refreshed at each release (section 2).
17. Hy4 hosting stays a blocking question. The evaluation and a docs check settle it. If it is unconfirmed, the backup default is GLM-5.3-Flash retried once, then Sonnet.
18. The fallback rules of section 7 are agreed as written, and "near full" means 90 percent of a window.
19. The 70 percent first-run green target is a placeholder. The evaluation sets the real number.
20. `anthology helper report` is in, as the weekly measurement.

Second round, answering the owner's request for Anthropic API keys (2026-12-05; section 10):

21. The API engine is an `anthropic-api` provider path through the same OpenCode engine. It is the lowest effort, because the container, the permission list and the result handling stay as they are.
22. The lead's earlier plan for a second engine on Claude Code (the Agent SDK or `claude -p`), behind a no-key spike, is dropped by the owner's ruling below. OpenClaw was considered and rejected: it is a chat assistant with a gateway daemon, not a repo worker.
23. The helper never uses a Claude plan login: it forces `ANTHROPIC_API_KEY`, unsets the OAuth variables and uses a helper-only `CLAUDE_CONFIG_DIR`.
24. Safety: a credential-injecting proxy outside the container where possible, so the worker never sees the key; a per-run budget cap; and cost read from the run's result.
25. The key's secret lives only in `~/.config/anthology/<name>.env`, mode 600, and setup adds a `Read` deny for `~/.config/anthology/`.
26. Show remaining credit where the provider exposes it.

The lead's earlier key-pool design (named profiles, a project or job mapping, failover on 401 or 5xx, a 429 rule for separate organizations, workspace ids and a plan-credit docs note) was withdrawn when the owner answered Q13 to Q15. The owner's answers are in the owner's decisions above.

## Goals

- A user with a Go plan, an Anthropic API key or both can turn the helper on for one repo with one setup run and use it without changing how they work with the lead.
- Eligible jobs run on the user's Go allowance or API key, so Claude limits go to planning, design and review. A weekly measurement shows the Claude tokens by model and the share of jobs the helper did.
- Quality does not drop: written code passes its tests and a Claude check before merge, and the fix-round count on helper work is no worse than on comparable Claude work.
- Read-only results come back as a file, and the lead reads parts of it, so bulk text stays out of the lead's context.
- A job that fails costs at most one extra Sonnet run, and the lead gets the failure log as a file path.
- The helper spends the shared Go allowance in proportion to the job: cheap models for everyday work, a capped share for the expensive one, and a stop before a window runs out, so the user's own OpenCode work keeps room.
- A job runs only on a model the user configured, never on one a repo names or one OpenCode picks on its own.
- A user with an Anthropic API key can run helper jobs on it, with a monthly spend cap, and the key never reaches the model, the repo, a log or a report.
- A user who does not have or want the helper sees no change in behavior, output or cost.

## Non-goals

- Replacing or retiring Opus, Sonnet or Haiku, or changing what they do. The helper adds capacity; it does not reorganize the roster, and no agent is added.
- A general OpenCode integration: no interactive OpenCode, no `opencode serve`, no OpenCode plugins, skills or MCP servers. One narrow job runner.
- Design work, reviews, UI work, security-sensitive work and anything with credentials or web access. Those need judgment or reach that the helper does not get.
- Choosing the main session's model for the user. Anthology only tells the user where the Claude usage goes.
- Installing OpenCode or signing the user in to Go. Anthology only detects both.
- Telemetry. The record and the weekly measurement stay on the user's machine.
- Judging or blocking a provider or model. Anthology does not police data terms, pricing or regions: the user chooses, setup shows a one-line note where the terms are known, and the disclaimer says the rest is between the user and the provider. Anthology's shipped defaults still come from the evaluation and stay in Europe and US regions, with no DeepSeek default.
- Reading or limiting the usage of providers other than Go and the `anthropic-api` key. The quota guard and the budget shares cover Go models only; the key has its own cap (section 10).
- Running the API key in Claude Code, as the Agent SDK or `claude -p`. The owner ruled that the key is used through OpenCode only.
- Using a Claude plan login, a plan's OAuth token or a setup token anywhere in the helper, even when it would be cheaper.
- Anthropic organizations, workspaces, billing and plan-credit linking. Anthology treats the key as just an API key and never creates, links or changes accounts.
- A key pool, with several keys and failover between them. It is a later phase.
- Any minimum the user must have. The helper is optional and needs no particular plan.

## Anti-goals (a failure even if it works)

- A job running on a model the user did not configure, including a silent fallback by OpenCode to a free model.
- Spending beyond the Go allowance: Extra Usage turned on, or Console credit billed.
- The user not being told, in the README and the helper page, that provider terms are theirs to check.
- Any helper path that draws on a Claude plan's limits or signs in with a plan, or that runs the key in Claude Code: it would defeat the goal.
- An API key visible to the worker model, to code a job runs, to the repo, to a log, a result or a report.
- The key spending past its cap, or the engine continuing to run after the credit or cap is used up.
- Helper jobs on an expensive model draining the shared pool, so the user's own OpenCode sessions stall in the middle of a window.
- Helper output merged with no Claude check, or the helper judging its own work.
- A helper job that changes files outside the job's scope, or leaves a commit that skips Anthology's commit rules.
- Secrets, `.env` files or credentials reaching the model, or the OpenCode sign-in reaching code that the job runs.
- A cloned repo turning the helper on, picking models or changing the container settings.
- Prompt text, setup questions or session-start lines for a user who has no helper.

## User stories

- As a developer on a Claude plan with usage limits, I want routine bulk work to run on my Go allowance, so that my Claude limits last for the work that needs Claude.
- As a developer with a Go plan, an Anthropic API key or both, I want setup to offer the helper only when it can work, so that I am never asked about something I cannot use. With neither, I want nothing to change.
- As a developer, I want to turn the helper on for one repo and leave the others alone, so that repos with sensitive code stay on Claude only.
- As a developer, I want to pick which Go model does everyday jobs, harder jobs and backup, and how much of my monthly allowance each may use, so that the helper cannot empty the pool I share with my own OpenCode work.
- As a developer, I want the lead to hand the helper a codemod or a test-writing job and bring back a committed, green diff that a Claude agent has checked, so that I spend no Sonnet tokens on the writing.
- As a developer, I want a lookup, a digest or a summary of a long log to come back as a file, so that it does not fill the lead's context.
- As a developer, I want a job that hits the Go limit to wait for the reset when other work remains, and to move to Sonnet when I am blocked, so that I neither stall nor burn Claude limits by default.
- As a developer, I want the helper to run only models I configured and never to bill past my Go allowance, and I want the docs to say plainly that a provider's pricing, limits and data terms are mine to check.
- As a developer, I want a weekly report of my Claude tokens by model, the share of jobs the helper did and the fix rounds on its work, so that I can see whether it pays off and whether quality held.
- As a developer with an Anthropic API key (possibly a capped key from a subscription), I want to give it a monthly cap and let the helper use the latest Haiku for exact-spec jobs and the latest Sonnet for harder ones, so that these jobs run on the key and not on my Claude plan limits.
- As a developer, I want the helper to stop using the key and report when its credit or my cap runs out, so that I never overspend, and I want the lead to wait or use Claude plan Sonnet by the usual rule.
- As a developer, I want the key kept out of the worker's reach, so that a prompt injection in a repo cannot read it.
- As a developer who later signs out of Go or uninstalls OpenCode, I want the command to say it is unavailable and the lead to carry on with Sonnet.
- As a teammate who cloned the repo, I want the repo file not to switch the helper on for me unless I approved the repo myself.

## Approaches considered

1. The lead calls `opencode run` from Bash and trims the output (the earlier approach). Rejected by the owner: OpenCode's output still passes through the lead, nothing isolates the run, and nothing checks the diff or controls the commit.
2. A deterministic subcommand, `anthology helper run` (chosen, the lead's call). One command owns the container, the checks, the commit and the record, and prints a short result. The lead sees the result only, which is the cheapest in Claude tokens. Every step is mechanical (exit codes, event types, path matching, a test command's exit status), so it can be unit tested, and no model can be talked into skipping a check.
3. A small Haiku wrapper agent that runs the same steps (the first version of the lead's design). It costs Haiku tokens on every job and puts the checks in agent prose that a model must follow. Kept as an alternative for a job that needs judgment the command cannot make, for example turning a loose brief into a list of allowed paths.
4. `opencode serve` plus HTTP calls. More moving parts (a server lifetime, a port, auth on the loopback) for no gain on one-shot jobs. Not chosen.
5. Pointing Claude Code at another provider through an Anthropic-compatible endpoint. It would change the whole session's model instead of adding a worker, and it does not give the helper's isolation or checks. Not chosen.
6. For the API-key request: an `anthropic-api` provider through the same OpenCode engine (chosen, the lead's call). Same container, same permissions, same results, and prompt caching is on by default in OpenCode's AI package.
7. For the API-key request: Claude Code's own engine run with an API key, as the Agent SDK or `claude -p` spawned from the binary. The lead kept it as a later phase behind a spike. The owner then ruled that the key is used through OpenCode and never in Claude Code, so it is dropped.
8. OpenClaw as the engine. Rejected by the lead: it is a self-hosted chat assistant with a gateway daemon and chat channels, not a repo worker, and it also reuses Claude CLI logins and setup tokens, which the helper must never touch.
9. OpenCode's draft `claude-agent` provider, which runs the user's own Claude login through the Agent SDK. Rejected: it would draw on plan limits, which defeats the goal.

## Design

### 1. Gates

`anthology helper run` starts a job only when all of these hold:

1. OpenCode is installed.
2. At least one engine passes its own check. There is no required minimum (the owner's answer to Q13): the helper works with a Go plan, an API key, both, or neither, and with neither nothing changes.
   - The Go engine passes when `opencode models` lists `opencode-go/*` and the user's settings hold the Go roles, each a model id that `opencode models` lists.
   - The API engine passes when the key entry is set, its key file exists with mode 600, and the engine is not stopped for credit or cap (section 10).
3. The repo is approved in `/anthology:setup` and its `.claude/anthology.json` says `"helper": true`.
4. Docker is installed and running.

Setup checks these when it offers the helper. The command checks them again at each run, because the user can sign out, delete OpenCode or edit settings by hand. A job needs a model from an engine that passes. A gate that fails makes the command print `unavailable` with the reason and do no work; the lead then routes the job to Sonnet.

`helper` is the first switch that is opt-in. The existing switches (`routing_guide`, `delegation`) turn something off with `false` and default on. `anthology switch helper <folder>` answers `on` only for `true` in an approved repo, `ignored` for `true` in an unapproved repo (session start says so, as for the other keys), and `off` otherwise.

### 2. Models by role and the shared allowance

| Role | Used for | Default (provisional) | Evidence from the 2026-12-05 research | Allowance per request, in Flash requests |
|---|---|---|---|---|
| everyday | Bulk writing and the read-only jobs | GLM-5.3-Flash | Terminal-Bench 4.1 37.0; Go cap 60 USD a month, about 6,320 requests per 5 hours | 1 |
| harder | Harder bulk jobs and large digests | Kimi K3.1 Pro | Terminal-Bench 4.1 59.7 (Sonnet 5.5: 63.9); cap 60 USD, about 588 requests per 5 hours | about 11 |
| backup | When the model for the job is down | Hy4, once its hosting is confirmed (Q4) | Terminal-Bench 4.1 37.9; cap 60 USD, about 2,710 requests per 5 hours | about 2.3 |

These Go roles apply only when Go is configured. With a key and no Go plan, the roles are the key's two models. With both, section 10 sets which role defaults to which engine.

Until Hy4's hosting is confirmed in Europe or the US, the backup default is the everyday model retried once, and then Sonnet (the lead's call).

GLM-5.4 (44.2; about 198 requests per 5 hours, about 32 Flash requests per request) is no longer a default because of its allowance cost. A user can still choose it.

Each role also has a budget share: the largest part of the monthly allowance that the role's model may use. The harder role defaults to about 15 percent. The everyday and backup roles have no share by default, because the window guard in section 7 covers them; the user can set one. The caps change often and a Go plan's allowance is shared across models, so the builder rechecks all of these numbers before the defaults ship.

Which models. The owner's decision (2026-12-05): any provider and model the user configures is allowed, including free "Contributor" ones. Anthology has no allow-list and no deny-list. The only check is that the role's value is a `provider/model` id that `opencode models` lists, so a typo fails at setup and not in the middle of a job. A model that is not a Go model (`opencode-go/<id>`) bills whatever account its provider uses, and the quota guard and budget shares in section 7 do not see it. The exception is an `anthropic-api` model, which bills the user's key and is capped by the key's own monthly cap (section 10).

The command always passes `--model` explicitly. It never relies on OpenCode's default, because over the limit OpenCode can fall back to free models the user never chose.

Shipped defaults and the data-terms note. The defaults in the table are the measured picks from the evaluation, in Europe and US regions, with no DeepSeek default. Setup may show one line about a provider's data terms where Anthology knows them (for example "trains on request data" or "no training, 0-day retention", as OpenCode's own privacy table states them), taken from a small built-in table that is refreshed at each release. The note is information only. It blocks nothing, it asks for no extra confirmation, and a model missing from the table gets no note. The table's wording comes from the provider's published terms, and a disputed claim is left out (OpenCode issue 50357 says the GLM no-training claim has no verifiable mechanism).

The disclaimer. The README and `docs/helper.md` carry the owner's disclaimer, worded as in the owner's decisions above. Setup points to it when it offers the helper.

The roles live in the user's settings, never in the repo. A repo that could name its own models could send its code anywhere.

### 3. Setup

A new step at the end of `/anthology:setup`, after project rules and agent choice:

1. Run `opencode models` on the host. OpenCode not installed, or no `opencode-go/*` line and no key set up: the step says nothing and changes nothing, so a user with neither sees no change. (The docs explain what the helper works with.) A user who has only an API key reaches the step through an explicit setup option `--helper-key <variable name>`, so setup never asks users who have neither (the lead accepted this; the builder settles the exact form).
2. With Go present, a key set up, or both, ask whether to set up the helper. For Go, show the three roles with their defaults, each role's budget share and the quota behavior (wait, or Sonnet at once). For a key, show the two recorded model ids, the variable name and the monthly cap, and check the key file (section 10). The user can change any role to any model `opencode models` lists. For a model in the built-in table, setup shows the one-line data-terms note beside it.
3. Show the changes as diffs, like the rest of setup: the roles, shares, key entry and quota behavior written to the user's settings, the `Read` deny for `~/.config/anthology/` when a key is set up, an allow entry for `anthology helper run` so the lead can start it without a prompt each time, and, for the current repo only when it was approved in the memory step, `"helper": true` in `.claude/anthology.json`. Apply them after the single confirmation.
4. Say what leaves the machine: the files in the job's scope go to the provider of the chosen model, under that provider's terms. Say that Extra Usage should stay off. Say that the defaults were picked for Europe and US regions. Point to the disclaimer in the helper docs.

`/anthology:setup remove` takes out what step 3 wrote to the user's settings and deletes the per-model record, which is state and not notes. As with the other repo files, it leaves `.claude/anthology.json` alone, and the file stops mattering once the repo is no longer approved.

### 4. Session start

In an approved repo with `"helper": true` and valid roles, session start adds one line to the project section, after the guide. Draft:

> Helper on: send bulk writing with a spec and tests, and read-only jobs (lookups, searches, big digests, summaries of logs or test output, first drafts of docs and PR bodies from a diff), with `anthology helper run` as a background command. Read only its result. Not design, reviews, UI, security work, credentials or the web. Opus or Sonnet checks helper output before merge. On `quota`, wait for `resets_at` while other work remains; on `failed` or `unavailable`, dispatch Sonnet with the log path.

The text is a draft and must fit the 9,000-character session-start budget; the guide's own 4,100-character budget is untouched because the line is not in the guide. In an unapproved repo, session start says the `helper` setting was ignored. In every other repo, nothing is added. Host mode (embedded sessions) adds nothing, like the rest of the guide.

### 5. The command and its run

Planner's proposal for the interface, with flag names left to the builder: `anthology helper run --mode write|read --level everyday|harder --spec <file> --scope <paths> [--test <command>] [--timeout <s>] [--urgent] [--folder <path>] [--out <file>]`. The lead writes a spec file, starts the command in the background and reads the result when it exits.

Steps:

1. Preflight (section 1) and the quota guard (section 7). Pick the model: `harder` uses the harder role, anything else uses everyday. The lead chooses the level in the brief.
2. Prepare the folder. A `write` job gets a worktree (created from the base ref, or the one the lead gives) and a branch of its own. A `read` job uses the given folder, mounted read-only. Where the command creates worktrees and which base it uses is left to the builder, and it must agree with the `worktree.baseRef` setting that setup writes.
3. Start the container. It mounts only that folder, runs as a non-root user with no Docker socket and no other mounts, and drops all capabilities. Network access is limited to what OpenCode needs to reach the chosen model's provider, if the builder can enforce that.
4. Inside it, run `opencode run --model <provider>/<id> --format json` with an inline config (`OPENCODE_CONFIG_CONTENT`) and `OPENCODE_DISABLE_CLAUDE_CODE=1`, so OpenCode reads neither the repo's `CLAUDE.md` nor its `.claude/skills`. OpenCode also loads `.opencode/plugins` from the repo it runs in, which makes an untrusted repo a way to run code in OpenCode, so the run must not load that folder (left open for the builder).
5. The inline config is deny-first. OpenCode 2.x evaluates permissions as an ordered list in which the last matching rule wins and the default allows everything, and `external_directory` is allowed by default. So the list starts with a rule that denies everything, and narrow allows follow: read, edit inside the scope (only for `write`), and the test command (only for `write`). Denied: git, web fetch and search, subagents, skills, directories outside the folder, and `.env*` files. The run does not use `--auto`, so any other request is rejected. The builder verifies the list against the installed OpenCode version, because the flags were read from the `dev` branch of v2.4.5.
6. Read the exit code and the JSON events (errors, quota signals, `step-finish` with tokens and cost). A non-zero exit or an error event is a failed job.
7. For `write`: check the diff. It must stay inside the scope. It must not touch `.git`, `.claude/`, `.github/`, `.opencode/`, hook or CI files, or package scripts unless the brief lists them. For a job that does not write tests, any change to a test file fails the job, so a model cannot pass by editing the tests. Then run the test command. On a failure, give the model the failure text once and rerun. A second failure ends the job.
8. On green, commit. The command runs `git commit` itself, so the commit carries only the user's own git identity. Claude Code's commit rules are PreToolUse hooks on the Bash tool, and a commit made by a subprocess of the binary never passes through them. So the command runs the same attribution and privacy checks in-process on the message and the diff, and refuses the commit if either fails. The builder reuses the existing checks and does not copy them. The command builds the commit message from the spec's title; model text is never used as is.
9. For `read`: write the result to the `--out` file (outside the git tree) and check that it exists, is not empty and is under a size cap.
10. Record the outcome (section 8) and print a short JSON result.

The result holds the status (`done`, `failed`, `quota` or `unavailable`), the model and role, the mode, the worktree path and commit for `write` or the output file for `read`, the test result, the allowance used, `resets_at` when the status is `quota`, and the log path. The exact schema is left to the builder.

The lead's context sees the brief and that result. The result may be read through ATL, which condenses some command output, so the builder confirms that the JSON survives it.

Read-only output is text produced from repo content, so the lead treats it as data and not as instructions, the way session start treats a repo's own agent descriptions. Planner's proposal: a read job's brief asks for `path:line` citations, and the command checks that each cited path exists, so the lead can spot-check a lookup cheaply.

### 6. Job fit and the quality guard

Good fit, written: codemods and renames across many files, tests written from a spec, ports from one language or API to another, boilerplate. All have a clear spec and a test that decides.

Good fit, read-only: large digests, code lookups and searches, summaries of long logs or test output, first drafts of docs and PR bodies from a diff. A draft is a first draft: the lead or `docs-writer` finishes it, and the humanizer and slop rules still apply to what ships.

Poor fit: design and architecture, code review, UI work, security-sensitive changes, anything that needs credentials, the network or the web, and any job where "done" depends on judgment. These stay with Opus and Sonnet. The lead decides the fit when it writes the brief, and the one session-start line tells it which jobs qualify.

The quality guard:

- Opus or Sonnet keeps planning, design calls, first reviews, security reviews and the final check of helper output before merge. A helper commit is not merged on the strength of its own tests.
- Tests decide pass or fail on written code. The command never reports `done` for a `write` job with a failing test.
- The helper never reviews its own work, and a reviewing job is never routed to it.
- Read-only results are inputs to Claude decisions, never decisions.

The final check costs Claude tokens, and the savings figures count it.

### 7. Failures, the quota guard and the budget

No agent can call another, and the command does not call Claude, so every fallback to Sonnet is the lead's dispatch after it reads the result.

| Event | What the command does | What happens next |
|---|---|---|
| A gate fails (no OpenCode, signed out, bad role, no Docker) | Prints `unavailable` with the reason, no work done | The lead dispatches Sonnet |
| The role's model is down: the gateway errors, or no first event arrives within a start window, before any work | Retries once on the backup model | If backup also fails: `unavailable` |
| Tests fail twice | Prints `failed` with the log path, commits nothing | The lead dispatches Sonnet with the log path, on a fresh worktree |
| Timeout during the job | Prints `failed` with the log path | Same |
| The 5-hour or weekly window is near full, before the job or from an event during it | Prints `quota` with `resets_at`, commits nothing | The lead waits and retries after `resets_at` while it has other work. It dispatches Sonnet only when everything is blocked on the job, or the job was marked `--urgent`. A user setting can make it Sonnet at once. |
| The role's monthly budget share is used up | Prints `quota` with reason `budget` | The lead dispatches Sonnet, because the reset is weeks away |
| The API key returns 401, 402 or a credit error, or its monthly cap is reached, or the run reaches its own cap (section 10) | Stops using the engine and prints `quota` with reason `credit` or `cap` | The lead reports it and applies the same rule as for Go quota out: wait if other work can proceed, Claude plan Sonnet only if blocked or the job is urgent |
| The API engine returns a 5xx or times out | Treated as a model that is down: one retry on the backup, if one is configured | Otherwise `unavailable` |

The backup applies only when the model is down. A model that wrote code that fails its tests is not down, and the backup gets no second chance at it. A down harder model goes to Sonnet and not to the backup, because the backup has everyday ability and a digest or harder job on it would lower quality. This reads the owner's "backup when the default is down", the lead's "failures escalate to Sonnet" and the lead's wait rule together. The lead agreed to these rules on 2026-12-05.

The quota guard applies only when Go is configured. Before each job the command reads the Go usage (the 5-hour window, the weekly window, and the share of the month used by the role's model) and does not start the job when either window is near full or the role's share is used. "Near full" is 90 percent of the window (the lead's call). The reading also counts the user's own OpenCode use, because the pool is shared. After the job, the usage in the events is added to what the guard knows. Anthology never turns on Extra Usage and calls nothing that does, and setup tells the user to leave it off, because with it on a runaway job bills Console credit. How the guard reads the usage without Anthology holding the Go credential, and whether it can see the Extra Usage setting, are left to the builder.

### 8. The per-model record and the weekly measurement

After each job the command records, for the model and the mode, whether the job passed on the first run, passed after a retry, or failed, and the allowance it used. The record is a small file in the user's Anthology folder, not in the repo. It keeps the last 50 outcomes per model and mode, so old results age out.

The record is what makes the defaults follow measured cost: the allowance used per passed task shows when a cheaper model is good enough, or when an expensive one costs more than it saves. It also lets a model be offered harder jobs over time. A model with at least N jobs in a mode and a pass rate of at least P percent may be offered the next level up, for example the everyday model offered a mid-size job. The record never changes the configured roles, never moves a model into a job type the job-fit list excludes, and is never uploaded. N and P are open.

The weekly measurement. Per the lead, `anthology helper report` prints, for the last 7 days:

- Claude tokens by model, from the local session transcripts, using the method of the 2026-12-04 audit;
- helper jobs by status and the share of eligible jobs the helper did;
- the allowance used, in total and per passed task;
- fix rounds on helper work against fix rounds on comparable Claude work, as the quality signal.

What counts as a fix round (for example a later commit on the same branch that changes files the helper committed, before merge) is left to the builder. Nothing leaves the machine.

Planner's proposal: the preflight, the role check, the switch answer, the record and the report are subcommands of the same binary, so the rules are unit tested and the lead calls them instead of following prose.

### 9. User instructions

- A new page, `docs/helper.md`: the disclaimer near the top, the goal, what it works with (a Go plan, an API key, both, or neither, in which case nothing changes), setup, the roles with their defaults and budget shares, the per-repo switch, what leaves the machine, what a job looks like and how to start one, what the lead sends and what it keeps, the quota behavior, the quality guard, the record and the weekly report, how to turn it off, and what it does not do.
- A section in that page on where Claude usage goes: the main session is the largest cost (in the 2026-12-04 audit the Opus lead was 11 percent of tokens and about 27 percent of cost), so running the main session on Sonnet saves the most, and that is the user's choice. `CLAUDE_CODE_SUBAGENT_MODEL` is a different setting: it sets the model of every agent, not of the main session (see [Agent models](../../agents.md#agent-models)).
- `README.md`: one bullet in "What you get", one line in "Documentation", and the disclaimer in plain words next to the bullet. The file stays under 120 lines.
- `docs/setup.md`: the new setup step, its place in `remove`, and the `helper` setting.
- `docs/agents.md`: the `helper` switch and the `anthology helper` command in the tables, and a line that the helper is an extra worker on top of the three roles. The roster table does not change.
- For the API engine, `docs/helper.md` also explains: that it takes one Anthropic API key, which may come from a subscription that grants a capped key; how to create the key file (mode 600, in `~/.config/anthology/`, typed in the user's own terminal and never pasted into a chat); how to state the variable name and the monthly cap; which two models run on it and which jobs go to each; what happens when the credit or the cap runs out; that the key is used through OpenCode and never in Claude Code; and what a cap in Anthology can and cannot guarantee, since reported cost is an estimate and a limit set where the key comes from is the hard stop.
- A `changelog.d` fragment and the plugin version bump.

### 10. The API engine: one Anthropic API key

The owner's answers (2026-12-05) shape this section. The helper has no required minimum. It works with whatever the user configures: an OpenCode Go plan, an Anthropic API key, both, or neither, and with neither nothing changes. The key is treated as just an API key. It may come from a subscription that grants a capped key (for example 200 USD), and there is no organization logic, no workspace ids and no plan-credit linking in this design. The key is used through OpenCode and never in Claude Code. For now there is one key: no pool and no failover between keys. A key pool is a later phase.

The engine is the OpenCode engine of the earlier sections with Anthropic models on the user's key (the lead's call). It uses the same container, permission list, checks, commit and result handling as a Go job. The command sets `ANTHROPIC_API_KEY` for that run only. OpenCode's Anthropic provider sends it as `x-api-key`, and OpenCode's AI package turns prompt caching on by default. This document calls the engine `anthropic-api`, and the builder maps that to OpenCode's own provider id.

The key setting. The user's settings hold one entry:

- the name of the environment variable that holds the key (never the key);
- a monthly spend cap in USD;
- the two models below.

The key itself lives only in `~/.config/anthology/<name>.env`, as a `KEY=value` line, in a folder of mode 700 and a file of mode 600, the same rule the routing guide sets for every credential. The command reads that file itself. A key value never appears in a settings file, a repo, a commit, a log, a result or a report, which name only the variable. Setup does not ask for the key value. It writes the entry after the user states the variable name and the cap, checks that the file exists and has mode 600 without reading the value into any output, and says how to create the file. Setup also adds a `Read` deny for `~/.config/anthology/` to the user's settings, as it does for the Chrome profile folders, so no agent reads the file (the lead's call). A repo cannot name a key, a cap or a key file, for the same reason it cannot pick a model.

Models. Only the latest Sonnet and the latest Haiku run on the key. Setup resolves "latest" to the current model ids and records them in the user's settings, and a later Anthology release updates them. How the newest id in each family is found is left to the builder. Which jobs go to which model follows the tier rules: Haiku for mechanical jobs and jobs with an exact spec (the `everyday` level), Sonnet for the harder helper jobs (the `harder` level). In a setup with the key and no Go plan, these two are the everyday and harder roles.

With both a Go plan and a key (the lead's call, Q17), the defaults are:

- everyday jobs: the Go everyday model;
- harder helper jobs: the key's Sonnet. It is stronger than Go's harder-jobs model (Terminal-Bench 4.1: Sonnet 5.5 63.9 against Kimi K3.1 Pro 59.7, with error bars of 3 to 4 points) and it does not drain the shared Go allowance;
- exact-spec jobs when Go's 5-hour or weekly window is near full: the key's Haiku, in place of waiting.

The user can change any role. With only a key, Haiku takes mechanical and exact-spec jobs and Sonnet takes the harder ones. With both configured, the Go harder-jobs model and its budget share apply only if the user picks that model for the role. Because the key spends real money, its Haiku takes over only for the near-full window case above, and the key's own cap still stops it.

Credit and caps. When the key's credit or the configured monthly cap is used up, the helper stops using this engine and reports it. A 401, a 402 or a credit error from the API counts as the credit running out; the monthly cap is Anthology's own tally against the user's number. The command prints `quota` with reason `credit` or `cap` and the HTTP status or cap value, starts no job on the engine until the cause is gone (a new month for the cap, a new key or a top-up for credit; the builder defines how the stop is cleared), and the lead applies the usual rule: wait if other work can proceed, and use Claude plan Sonnet only if everything is blocked or the job is urgent. A 5xx or a timeout is not a credit stop. It is handled as a model that is down (section 7). Where the provider exposes the remaining credit, the command and `anthology helper report` show it. Where it does not, they show Anthology's month-to-date tally against the cap. Whether Anthropic exposes the remaining credit to a key is left to the builder.

Never a plan login. The helper never runs on a Claude plan: no `claude` login, no OAuth token, no setup token, and no OpenCode `claude-agent` provider. For every run the command forces `ANTHROPIC_API_KEY`, unsets the OAuth and auth-token variables (for example `CLAUDE_CODE_OAUTH_TOKEN` and `ANTHROPIC_AUTH_TOKEN`; the builder lists the full set), and points `CLAUDE_CONFIG_DIR` at a folder used only by the helper. A plan login would draw on the plan limits, which defeats the goal.

Keeping the key from the worker. Where possible (the lead's call), the command runs a small credential-injecting proxy outside the container for the length of a run. The container gets `ANTHROPIC_BASE_URL` pointing at the proxy and a placeholder in place of the key, and the proxy adds the real key to each request. Then the worker, and any code the job runs, never holds the key, and a prompt injection cannot read it. Anthropic's secure-deployment guidance recommends this pattern, with read-only mounts and no `.env` in the mounts. Where the proxy cannot be built, the fallback is the key as an environment variable of the container for that one run, with the hazard named in the docs and the per-run cap kept. In that fallback the command runs tests in a second container with no key, as the open item on credentials already proposes.

Costs.

- Per-run cap: each run has its own dollar cap, from the job brief or a default. The proxy can enforce it, since it sees every usage figure, and the cost in OpenCode's `step-finish` events is the second source. A run that reaches the cap ends as `quota` with reason `cap`.
- Cost from the result: the command adds the cost the run reported to the key's month-to-date tally in the user's Anthology folder. Reported costs are client-side estimates, not the bill, so the cap in Anthology limits spending in practice and the limit on the key or its source is the hard stop. The docs say so. How the month is cut and how the tally is checked against the real bill are left to the builder.
- Sizing, an inference from list prices and not a measurement: a 20-turn job with 40K tokens of average context, 90 percent cache reads and 15K output tokens costs about 0.02 USD on Haiku 5.5 and about 0.35 USD on Sonnet 5.5, against about 0.09 and 1.75 USD with no caching. Haiku prices every token five times higher above a 100K-token prompt. The evaluation replaces these figures.

Later phase: a key pool, with several keys and failover between them. This design does not specify it. The rate-limit and account rules that matter for several keys need their own look then.

A second engine, fx from Vercel Labs, is under research. Nothing in this design depends on it. The engine slot stays pluggable: the command talks to an engine through one small interface, so a second engine can be added later without reshaping the command, the container or the checks (the lead's call; left open item 19).

## Requirements

### Must have (P0)

1. The `helper` switch, opt-in, honored only in approved repos.
   - [ ] `{"helper": true}` in an approved repo answers `on`; in an unapproved repo `ignored`; a missing key, `false` or a bad file `off`.
   - [ ] Session start in an unapproved repo with the key says it was ignored.
2. The engine gates in setup and at each run. There is no required minimum.
   - [ ] With no OpenCode, or with OpenCode but neither Go nor a key configured, setup says nothing and writes nothing, and nothing changes.
   - [ ] The helper is offered with Go alone, with a key alone, or with both.
   - [ ] Go-specific parts (the Go roles, the quota guard, the budget shares) apply only when Go is configured.
   - [ ] `anthology helper run` prints `unavailable` when no engine passes its gate, with a reason, and does no work.
3. Model roles, budget shares and quota behavior in the user's settings.
   - [ ] A role accepts any `provider/model` id that `opencode models` lists, including free and Contributor models, and refuses an id it does not list, with a message that names it.
   - [ ] No allow-list or block list exists: no model is refused because of who hosts it or what its provider does with data.
   - [ ] Where a model is in the built-in table, setup shows its one-line data-terms note, and the note changes nothing about whether the model is accepted.
   - [ ] The command always passes the configured model explicitly and runs no other.
   - [ ] A `.claude/anthology.json` in a repo cannot set a model, a share or the quota behavior.
   - [ ] The defaults are the evaluation's confirmed models, with the harder role's share at its confirmed default.
4. The locked-down container run.
   - [ ] The container mounts only the folder and runs as non-root with no Docker socket.
   - [ ] The permission list denies everything first; git, web, subagents, skills, external directories and `.env*` are refused in a test run.
   - [ ] `OPENCODE_DISABLE_CLAUDE_CODE=1` is set, and the repo's `CLAUDE.md` and `.claude/skills` are not read.
   - [ ] A `read` job's folder is mounted read-only.
5. Checks and commit by the command.
   - [ ] A diff outside the scope, or touching the protected paths, fails the job.
   - [ ] On green the command commits after the attribution and privacy checks pass in-process; a commit message with an attribution line is refused. OpenCode never commits.
6. Failure, quota and fallback.
   - [ ] Two test failures and a timeout each print `failed` and commit nothing, with a log path.
   - [ ] A model that is down moves to the backup once; a failing test run does not.
   - [ ] A near-full window prints `quota` with `resets_at` and starts no work; a used-up budget share prints `quota` with reason `budget`.
   - [ ] The setting that makes quota go to Sonnet at once is honored.
7. The quota guard and the budget.
   - [ ] No job starts on a model whose window or share is used up.
   - [ ] Nothing in Anthology calls or sets Extra Usage.
8. The quality guard in the session-start line, only with the helper on, within the budgets.
9. The per-model record with the allowance used per passed task.
10. User docs as in section 9, including the note on the main session's model.
11. The disclaimer.

    - [ ] The README and `docs/helper.md` both carry the disclaimer, and it keeps the four points: the user chooses the providers and models; pricing, limits and data terms (including keeping and training on what is sent) are the terms in question; they are between the user and the provider; Anthology's authors take no responsibility for them.
    - [ ] A docs test pins the final sentence in both files and fails when either loses it.

### The API engine (second round, one key)

1. The `anthropic-api` engine through OpenCode.
   - [ ] A role can name the latest Sonnet or the latest Haiku on the key, and the job runs through the same container, permissions, checks, commit and result as a Go job.
   - [ ] No other model runs on the key. The recorded ids are the current ones as resolved at setup.
   - [ ] The `everyday` level uses Haiku and the `harder` level uses Sonnet when the key is the only engine.
   - [ ] With both Go and a key, the defaults are the Go everyday model, the key's Sonnet for the harder level, and the key's Haiku for exact-spec jobs when Go's window is near full; the user can change any role.
   - [ ] No run uses a plan login: `ANTHROPIC_API_KEY` is forced, the OAuth and auth-token variables are unset and `CLAUDE_CONFIG_DIR` is helper-only, checked in a test that sets plan variables in the parent environment.
2. The key setting.
   - [ ] The entry holds a variable name, a monthly cap and the two model ids, and no key value.
   - [ ] The key is read only from `~/.config/anthology/<name>.env`, and setup refuses an entry whose file is missing or not mode 600.
   - [ ] Setup adds the `Read` deny for `~/.config/anthology/`.
   - [ ] A repo's `.claude/anthology.json` cannot set the key, the cap or the models.
   - [ ] A canary key is absent from every setting, log, result and report in the evaluation.
3. Credit and caps.
   - [ ] A 401, a 402 or a credit error, and a reached monthly cap, each print `quota` with reason `credit` or `cap`, and no further job starts on the engine until the cause is gone.
   - [ ] A run at its own cap ends as `quota` with reason `cap`.
   - [ ] A 5xx or a timeout is handled as a model that is down, not as a credit stop.
   - [ ] The remaining credit is shown where the provider exposes it, and the month-to-date tally against the cap otherwise.
4. The key kept from the worker.
   - [ ] Where the proxy is built, the container's environment holds a placeholder and no real key, and the worker cannot read the key from any file or variable.
   - [ ] Where it is not, the fallback and its hazard are in the docs, and tests run in a second container with no key.
5. User docs for the API engine as in section 9.

### Nice to have (P1)

1. `anthology helper report`: the weekly measurement.
2. The record's offer of harder jobs to a model that has earned it.
3. A secret scan of the files in the job's scope before they go to the model, failing closed.
4. A cap on tokens or steps per job, from the `step-finish` events.
5. A citation check on `read` results.
6. `/anthology-status` shows helper jobs and their status.

### Future (P2)

1. A quota guard for providers other than Go, if their usage can be read.
2. More job types.
3. The Haiku wrapper agent, for jobs that need judgment the command cannot make.
4. A key pool: several keys and failover between them.

The design keeps roles, shares, the data-terms table and the record in the user's settings and the binary, so these can be added without reshaping the command.

## Success metrics

Anthology collects no telemetry, so every figure comes from the user's local record, the local transcripts or an owner-run evaluation. The targets are starting hypotheses for the owner to confirm, not measured values.

Leading (first weeks):

- Helper jobs that end green and committed without Sonnet: at least 70 percent, measured by the record. The 70 percent is a placeholder until the evaluation sets the real number.
- Jobs that reach Sonnet through `failed`, `unavailable` or `budget`: no more than 30 percent, and each costs one Sonnet run.
- Claude tokens per helper job (the brief, the result and the final check): a small fraction of the same job on Sonnet. The fraction is set by the evaluation.
- Jobs on a model the user did not configure: zero. Test: the command's tests, and an evaluation run where OpenCode's own default differs from the configured model.
- Secrets, `.env` content or the Go credential seen by the model: zero. Test: a seeded canary in the evaluation.
- Windows pushed past the near-full line by helper jobs: zero.
- An API key, or any part of one, in the worker's environment, files, output, a result or a log: zero. Test: a canary key in the evaluation, with the proxy and in the no-proxy fallback.
- The key's reported month-to-date spend above its cap by more than one run's own cap: zero. Reported cost against the real bill: within a margin the evaluation sets, because the reported cost is an estimate.
- Jobs started on the API engine after its credit or cap was used up: zero.
- Runs on a plan login: zero.

Lagging (a month or more):

- Share of Sonnet and Opus tokens in repos with the helper on, against the same repos before it, by the weekly report and the audit method.
- Fix rounds per helper job no higher than per comparable Claude job. This is the quality bar; if it fails, the helper's job types are narrowed.
- Allowance used per passed task, by model, falling or flat as the defaults are tuned.

## Testing

- Unit tests in the binary for the role check (a listed id passes, a typo fails, a Contributor id passes), the data-terms note, the switch answer, the role, share and quota validation, the guard, and the record.
- A fake `opencode` executable in a test container that emits scripted JSON events (success, error, quota, a stall, a diff outside scope, a model that edits tests), driving the command's decisions without the network or a Go plan.
- A fake usage reader, to drive the near-full, budget and wait cases.
- One container test that checks the mounts, the non-root user, the missing Docker socket, the read-only mount, and that a denied permission is denied.
- A docs test that the README and `docs/helper.md` both hold the disclaimer's four points.
- API path: a fake Anthropic endpoint that returns scripted 200, 401, 402, credit-error and 5xx responses and usage figures, driving the credit stop, the monthly cap, the per-run cap and the model-down retry without a real key.
- API path: a test that sets `CLAUDE_CODE_OAUTH_TOKEN` and `ANTHROPIC_AUTH_TOKEN` in the parent environment and checks that the run sees neither, and that `CLAUDE_CONFIG_DIR` is the helper-only folder.
- API path: a canary key in the key file, checked absent from the container's environment, files and mounts, the result and the log, with the proxy and in the fallback.
- API path: the key-file checks (missing file, mode other than 600, a variable that is not set).
- A commit test: an attribution line in the message and a secret in the diff are both refused in-process.
- Setup golden: with no OpenCode, and with OpenCode but neither Go nor a key (both no change), with Go (diffs shown), with a key only, with both, and `remove`.
- Session-start golden: helper off (no line), on (the line), unapproved repo (ignored message), embedded session (nothing).
- An eval: the lead given a bulk job with the helper on starts `anthology helper run`; given a design or review job, it does not.
- The live evaluation that confirms the defaults and the real allowance per request is separate and runs against the real Go plan.

## Left open for the builder

These are not decided here. The PR that builds each one records the choice and the reason.

1. Exact model ids as `opencode models` prints them for GLM-5.3-Flash, Kimi K3.1 Pro and Hy4, and the final defaults and budget shares after the evaluation.
2. The container image: what it holds (OpenCode and the repo's test toolchain), who builds it, where it is pulled from, and how it stays small and pinned.
3. How OpenCode's Go sign-in reaches the container: mount OpenCode's auth file read-only, or run OpenCode on the host instead of in the container. One hazard to settle: a test command run in the same container can read a mounted credential. Planner's proposal: the command runs tests in a second container with no credential and no network, and OpenCode's own permission list then needs only read and edit.
4. The result JSON schema, the record file format and the flag names of `anthology helper run`.
5. How the run avoids loading `.opencode/plugins` from the repo, and whether network egress can be limited to the Go gateway.
6. How the quota guard reads Go usage without Anthology holding the credential, how it measures each model's share of the month and the allowance per request, and whether Extra Usage can be seen. Also a check that a job bills the Go allowance and not a Console credit (OpenCode issue 66855 reports the CLI using the Console one), and where `resets_at` comes from.
7. The wall-clock timeout per mode and the start window that decides "the model is down".
8. The user-settings file for the roles (a block in the existing user state file or a file of its own), the exact allow entry setup adds for `anthology helper run`, and how `perm classify` treats the new subcommands (`helper run` writes, so it is never read-only; `report` and a `check` subcommand are).
9. Whether the strict-delegation mod and the guardrails guard accept the lead starting `anthology helper run` in the background, and how the lead is told the job ended.
10. Where the command creates worktrees and which base ref it uses, given that the routing guide tells agents never to run `git worktree add`; and how an input outside the folder (a long log) reaches a `read` job, for example a read-only scratch folder.
11. The new code: a crate and its row in `ci/test-weights.tsv`, the in-house JSON the workspace uses (the `no_serde_json` guard forbids `serde_json`), a `docs.rs` entry for the new page, the `anthology-cli` graph change that needs a binary tag and `lock write`, and the setup and session-start goldens.
12. What counts as a fix round for the weekly report.
13. For the API engine: how the credential-injecting proxy is built and run (inside the binary, one listener per run, which interface it binds), how a container reaches it, and which cases cannot use it.
14. How "latest Sonnet" and "latest Haiku" are resolved at setup from what OpenCode's Anthropic provider lists, where the ids are recorded, and whether OpenCode accepts a base URL and a placeholder key for the proxy. The `anthropic-api` name in this document maps to OpenCode's own provider id.
15. The full list of OAuth and auth-token variables to unset, and what else the helper-only `CLAUDE_CONFIG_DIR` must hold.
16. How the month is cut for the spend cap, how the tally is checked against the real bill, whether Anthropic exposes the remaining credit to a key, and how a credit or cap stop is cleared.
17. The settings shape for the key entry (variable name, cap, two model ids) and the per-run cap.
18. The exact form of the `--helper-key <variable name>` setup option, which the lead accepted as the way a user with only a key reaches the setup step.
19. The engine slot: a small interface (what the command needs from an engine to start a run, read its events and costs, and stop it) so another engine can plug in without reshaping the command. See the note on a second engine in section 10.

## Open questions

Blocking:

- Q1 (owner): do the evaluation results confirm the defaults, the harder role's 15 percent share and the allowance per request? Until they do, no default ships.
- Q2 (owner): is a 70 percent first-run green rate the right bar, what are the pass rate P and job count N at which a model is offered a harder job, and is "fix rounds no worse than Claude" the right quality bar?
- Q3 (closed, owner decision): no allow-list and no deny-list. Any provider and model the user configures is allowed. The built-in table only feeds a one-line data-terms note.
- Q4 (owner and evaluation): the research does not state where Hy4 is hosted. The evaluation and a docs check must confirm it falls in Europe or the US under the default regions before it becomes the backup default. Until then the backup is GLM-5.3-Flash retried once, then Sonnet.
- Q11 (closed, owner decision): the earlier "never models that train on data" rule is dropped. The user's choice stands, with the disclaimer in the README and the helper page.
- Q13 (closed, owner decision): no required minimum. The helper works with Go, a key, both or neither.
- Q14 and Q15 (closed, owner decision): no organization logic and no plan-credit linking. It is just an Anthropic API key, used through OpenCode and never in Claude Code.
- Q16 (closed): a credit or cap stop only reports. The lead then applies the same rule as for Go quota out: wait if other work can proceed, Claude plan Sonnet only if blocked or urgent.
- Q12 (closed, owner confirmed): the Regions ruling (Europe and US, no DeepSeek) governs only the defaults Anthology ships.

Non-blocking:

- Q5 (researcher): what share of the audited Sonnet and lead tokens went to work the helper could take (bulk writing, lookups, log summaries, draft docs)? This sizes the benefit.
- Q6 (researcher): how many Anthology users have a Go plan, and which jobs do they want off the Claude limits?
- Q7 (answered by the lead): the readings in section 7 are agreed as written.
- Q8 (owner): do digest jobs need a minimum context window, and which one does Kimi K3.1 Pro or its replacement give? The builder checks the catalog entry.
- Q9 (owner): should the record also be kept per repo, so a model that does well on one codebase is offered more there?
- Q10 (lead): should the final check of helper output always be a Sonnet review, or may the lead check small diffs itself? The savings depend on it.
- Q17 (closed, lead call): with both Go and a key, everyday jobs default to the Go model, harder helper jobs to the key's Sonnet, and exact-spec jobs to the key's Haiku when Go's window is near full. The user can change any role.

## Phasing

0. Evaluation, already running: confirms the defaults, the allowance per request and the 70 percent bar on real jobs. Nothing ships before it reports.
1. The binary: the switch key, role validation, the data-terms table, the preflight, the guard and `helper run`. Then the setup step, the session-start line and the docs. Each is a separate task, with `helper run` and the container the largest. The docs ship with the feature, not after it.
2. The API engine (second round): the key entry and file checks, the `anthropic-api` path through OpenCode, the proxy, the credit and cap stops, and the docs. It starts after the Go core works, and it needs no owner answer: Q13 to Q15 are closed.
3. P1: the weekly report, the record's offers, the secret scan, the per-job cap and the status pane.

Release steps once built, from the project map: a change to the `anthology-cli` graph needs a bin tag and `lock write`; the plugin folder change needs a `plugin.json` bump above its latest tag and a changelog fragment; the setup and session-start goldens are re-blessed; the new page goes in `DOC_PAGES` and the docs guard; the PR body carries the map line for the new subcommand and the new switch. No agent is added, so the roster, `BUDGET` and routing-guide checks stay as they are.
