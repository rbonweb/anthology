# Helper: an optional extra worker on Claude Code

Status: approved direction (owner, 2026-12-05); design for planning. Choices marked "lead's call" were made by the lead and are open to the owner's veto. Items marked "planner's proposal" are this document's own suggestions and need a yes. Parts marked "Pending" wait on research the lead is still collecting, and the builder does not start on them.

The file name still says OpenCode because the first design used OpenCode as the engine. The owner has since made Claude Code itself the engine (see the decisions log), and OpenCode is an optional alternative.

## The goal

This is the owner's goal for the feature, and every choice below answers to it. The user is on a Claude plan with usage limits. The helper exists to keep those limits for work that needs Claude, without lowering the quality of what ships. Work that does not need Claude-level judgment goes to models on a key or plan the user already pays for, and Claude (Opus and Sonnet) still plans, makes the design calls, does the first reviews and the security reviews, and checks helper output before it merges.

## Why

Claude usage is the scarce resource in an Anthology session. The session audit of 2026-12-01 to 2026-12-04 (four projects, 12.2 billion tokens) put 78 percent of the tokens on Sonnet, mostly its builder agents, and 21 percent on Opus. The lead is always Opus: 11 percent of tokens and about 27 percent of cost. Cache reads were 97 percent of all tokens, so each long turn re-reads a large context. About 35 percent of the lead's messages ran only mechanical commands. Haiku held 0.6 percent of tokens, and the scout agent was spawned twice in 620 lead spawns.

Several kinds of work in that usage do not need Claude-level judgment:

- Bulk changes from a clear spec with tests: codemods, tests written from a spec, ports, boilerplate.
- Large read-only digests of a codebase, code lookups and searches.
- Summaries of long logs or test output.
- First drafts of docs and PR bodies from a diff.

Some of this is Sonnet work that could move. Some is the lead reading bulk text in its own context, which is the most expensive place to read it. Because Haiku was 0.6 percent of tokens in the audit, the saving in the Haiku-level kinds comes from keeping bulk text out of the lead's context, not from replacing Haiku runs. Haiku counts against the Claude limits too.

Some users have an Anthropic API key, which bills outside the Claude plan limits. Some also pay for an OpenCode Go plan, which has its own allowance and a set of open-weight models. The feature lets the Claude Code lead hand these jobs to a worker that is itself Claude Code, run headless on the user's key or, once the gateway research lands, on Go models behind a gateway. Because the worker is Claude Code, it uses the same MCP servers, skills, agents and Anthology guard as the user's own setup, so there is one source of connections and nothing to copy. Opus, Sonnet and Haiku keep their roles.

### The model evidence is mixed

On Terminal-Bench 4.1 (Snorkel leaderboard, error bars about 3 to 4 points) Sonnet 5.5 scores 63.9, Kimi K3.1 Pro 59.7, GLM-5.4 44.2, Haiku 5.5 40.0, Hy4 37.9 and GLM-5.3-Flash 37.0. At list price Haiku 5.5 costs 0.10 USD per million input tokens, so an everyday helper model is no better and no cheaper per token than Haiku. What the helper adds is a second allowance (an API key's own credit for Claude models, or the Go plan) that does not draw on the Claude plan limits, and, for the harder-jobs model, quality close to Sonnet on bulk work. If the running evaluation does not support that, the feature does not ship.

### The Go allowance is one shared pool

The models do not draw on it equally. Each model's monthly figure on the Go page is what a month buys if you use only that model, so an expensive model burns the pool much faster. From the plan's estimated requests per 5 hours (GLM-5.3-Flash 6,320, Hy4 2,710, Kimi K3.1 Pro 588, GLM-5.4 198), one Hy4 request costs about 2.3 Flash requests, one Kimi K3.1 Pro request about 11 and one GLM-5.4 request about 32. The windows are 20 percent of the month for 5 hours and 50 percent for a week. The model choice is therefore also a budget choice. A helper that used the strongest model for everything would empty the pool in days and leave nothing for the user's own OpenCode work. These ratios come from estimates, so the evaluation measures the real allowance per request before the defaults are final.

### Who it is for and the jobs

- A developer on a Claude plan who also has an Anthropic API key, an OpenCode Go plan or both, and wants bulk, spec-driven work off the Claude limits, so Opus and Sonnet stay available for design and review.
- The same developer, who needs a lookup, a digest or a summary of a long log and does not want that reading to fill the lead's context.
- A developer whose repo work needs the MCP servers, skills and agents already set up in Claude Code, and who does not want to configure them a second time for a helper.

Users with neither a key nor a Go plan are not served and see no change.

### Evidence we have and evidence we lack

We have the cost audit above, the OpenCode Go plan and model research of 2026-12-05, the OpenCode V2 headless-flag research of the same day, the research on Anthropic API keys as a helper engine (Agent SDK, OpenCode, OpenClaw, terms and cost) and the Claude 5.5 tier evidence. We have no user research. The requests for the researcher are under Open questions: how much of the audited usage was work the helper could take, and whether users with a key or a Go plan want this. The research on reusing the user's MCP servers and plugins in the worker is still pending.

Two facts are measured, not researched:

- The owner's Anthropic API key works with headless `claude -p` on Haiku 5.5 and on Sonnet 5.5, with the key in `ANTHROPIC_API_KEY`, the OAuth token unset and a separate config directory. Interactive Claude Code refuses the same key. So the key needs no other engine, and the helper can only use it headless.
- Headless `claude -p` 2.1.332 reaches OpenCode Go directly, with no proxy and no gateway: `ANTHROPIC_BASE_URL` set to `https://opencode.ai/inference/go/anthropic`, `ANTHROPIC_AUTH_TOKEN` set to the Go key, `ANTHROPIC_API_KEY` and `CLAUDE_CODE_OAUTH_TOKEN` unset, and `--model glm-5.3-flash`. A plain reply and a Read tool call both worked, in 2 turns. Go's docs list Claude Code as a validated client, and Go accepts Claude Code's built-in session header ([Go docs, "Where can I use it"](https://opencode.ai/docs/console/go/)). Claude Code prints `unrecognized_model` for a Go model name, and its `total_cost_usd` is only a guess for a model it does not know, so the real Go cost is read from `https://opencode.ai/inference/go/v1/usage`.

The research on fx (Vercel Labs) found no cost reporting, probably no prompt caching on the Anthropic path, no validation against Go and a 0.0.x release history that changes often.

## Decisions

This log is kept in order. Where a later decision replaces an earlier one, the earlier line says so and stays.

### The owner's decisions (2026-12-05)

- Opus, Sonnet and Haiku stay. The helper is an extra worker the Claude Code lead hands suitable jobs. (The first version said the worker is OpenCode; superseded by the engine decision at the end of this list.)
- First ruling: it requires the OpenCode Go plan at minimum, checked with `opencode models` listing `opencode-go/*`. Superseded later the same day by the Q13 answer below.
- No single hard-coded model. The user configures a set of models by role: everyday jobs, harder jobs and large read-only digests, and a backup for when the default model is down. Defaults, to be confirmed by the running evaluation: GLM-5.3-Flash, Kimi K3.1 Pro, GLM-5.4 (the lead has since changed the backup default; see the lead's calls).
- Regions stay Europe and US. DeepSeek is out for now (the lead's ruling, on the owner's behalf). See the later decision below: this now governs only the defaults Anthology ships.
- A per-repo switch, off by default: `"helper": true` in `.claude/anthology.json`, honored only in repos approved in `/anthology:setup`. The model roles live in the user's settings, written by setup.
- The README and the docs give users setup and usage instructions.
- All Go models draw from one shared allowance, and each model's credit is what a month buys if only that model is used, so expensive models burn the shared pool much faster. One GLM-5.4 request is about 32 GLM-5.3-Flash requests, and one Kimi request about 11. The design has to account for that.
- The main session is the largest Claude cost, and running it on Sonnet saves the most. That is the user's choice; the docs say so.
- Changed later the same day: the owner dropped the rule that models that train on user data are never allowed, and with it any allow-list or block. Any provider and model the user configures is allowed, including free "Contributor" ones. Anthology's shipped defaults stay the measured picks from the evaluation. Setup may show a one-line note of a provider's data terms where they are known, and it blocks nothing.
- The README and the helper docs page must carry a disclaimer in plain words, for example: "You choose the providers and models the helper uses. Their pricing, limits and data terms (including whether they keep or train on what you send) are between you and that provider; Anthology's authors take no responsibility for them." The builder may reword it, but the text must keep all four points: the user chooses, the terms in question are pricing, limits and data terms including keeping and training, they are between the user and the provider, and Anthology's authors take no responsibility.
- Owner request (second round): the helper can also run on the owner's official Anthropic API keys, not through the Claude Code plan.
- Q13, answered by the owner: there is no required minimum. The helper is optional and works with whatever the user configures: an OpenCode Go plan, an Anthropic API key, both, or neither, and with neither nothing changes. "Go required" no longer applies anywhere. The Go-specific parts (the Go roles, the quota guard, the budget shares) apply only when Go is configured.
- Q14 and Q15, answered by the owner: drop organization logic and plan-credit linking entirely. It is just "an Anthropic API key". It may come from a subscription that grants a capped key (for example 200 USD). The rule for 429 across organizations, its policy quote, workspace ids and the plan-credit docs note are removed. (The same answer said the key is used through OpenCode and never in Claude Code; superseded by the engine decision below.)
- For now there is one key only: no pool and no failover between keys. A key pool is a later phase.
- Models on the key: only the latest Sonnet and the latest Haiku. "Latest" is resolved to the current ids at setup and recorded, and a later release updates them. Which jobs go to them follows the tier rules: Haiku for mechanical and exact-spec jobs, Sonnet for harder helper jobs.
- When the key's credit or cap is used up (401, 402 or credit errors, or the configured monthly cap reached), the helper stops using that engine and reports it. The lead then applies the usual rule: wait if other work can proceed, and Claude plan Sonnet only if blocked or urgent. The helper shows remaining credit where the provider exposes it.
- Keep the container, the permission list, no plan login, the proxy where possible and the per-run cap.
- The engine decision (latest): the helper engine is Claude Code itself, run headless as `claude -p` or the Agent SDK. The helper then uses the same MCP servers, skills, agents and Anthology guard as the user's Claude setup: one source of connections, no copying. The owner left the how to the lead.
- Measured fact, from the lead: the owner's Anthropic API key works with headless `claude -p` (Haiku 5.5 and Sonnet 5.5, key in `ANTHROPIC_API_KEY`, OAuth token unset, a separate config directory), although interactive Claude Code refuses it. So the API-key engine is the Claude Code engine directly, and OpenCode is not needed for the key. No key details are recorded here.
- Measured fact, from the lead: headless `claude -p` 2.1.332 reaches OpenCode Go directly, with no proxy: `ANTHROPIC_BASE_URL=https://opencode.ai/inference/go/anthropic`, `ANTHROPIC_AUTH_TOKEN` set to the Go key (kept in `~/.config/anthology/opencode-go.env`), `ANTHROPIC_API_KEY` and `CLAUDE_CODE_OAUTH_TOKEN` unset, and `--model glm-5.3-flash`. A plain reply and a Read tool call both worked, in 2 turns. No key value is recorded here.

### The lead's design calls (2026-12-05)

Round 1:

1. The helper is a deterministic subcommand of the Rust binary, `anthology helper run`, not an agent. It creates the worktree (or uses the one it is given), starts a locked-down container, runs the engine with the role's model, parses the events, checks that the diff stays in scope, runs the stated test command, commits through git so Anthology's commit rules apply, records cost and pass or fail, and prints a short JSON result. The lead starts it as a background shell command and reads only the result, so a job costs close to no Claude tokens. This replaces the first version of the design, a small Haiku wrapper agent (`anthology:helper`), which stays as an alternative for a job that needs a judgment the command cannot make. (Round 1 named OpenCode as the engine and a container as the run place; round 3 changes both, and the container part is pending.)
2. This differs from the approach the owner rejected, where the lead ran raw `opencode run` and trimmed its output. The command owns isolation, checks and the commit. The lead sees none of the engine's output.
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

Round 1, answering the review of the design:

15. Commit checks: the command runs the same attribution and privacy checks in-process before it commits, by reusing the binary's existing guard code and not a copy, and refuses to commit when a check fails.
16. The lead first called for a built-in allow-list of models that OpenCode's privacy table marks "no training, 0-day retention". The owner superseded that: there is no allow-list and no block. Any provider and model the user configures runs. The shipped defaults are the evaluation's measured picks, and setup may show a one-line data-terms note from a built-in table, refreshed at each release (section 2).
17. Hy4 hosting stays a blocking question. The evaluation and a docs check settle it. If it is unconfirmed, the backup default is GLM-5.3-Flash retried once, then Sonnet.
18. The fallback rules of section 7 are agreed as written, and "near full" means 90 percent of a window.
19. The 70 percent first-run green target is a placeholder. The evaluation sets the real number.
20. `anthology helper report` is in, as the weekly measurement.

Round 2, answering the owner's request for Anthropic API keys:

21. The API key engine was an `anthropic-api` provider path through OpenCode. (Superseded: the key now runs in Claude Code, call 27. OpenCode can still run it as the alternative engine.)
22. The lead's earlier plan for a second engine on Claude Code behind a no-key spike is now the main engine, call 27. OpenClaw was considered and rejected: it is a chat assistant with a gateway daemon, not a repo worker.
23. The helper never uses a Claude plan login: it forces `ANTHROPIC_API_KEY`, unsets the OAuth variables and keeps plan credentials out of the run.
24. Safety: a credential-injecting proxy where possible, so the worker never sees the key; a per-run budget cap; and cost read from the run's result.
25. The key's secret lives only in `~/.config/anthology/<name>.env`, mode 600, and setup adds a `Read` deny for `~/.config/anthology/`.
26. Show remaining credit where the provider exposes it.
27. With both Go and a key, everyday jobs default to the Go model, harder helper jobs to the key's Sonnet (stronger than Go's harder-jobs model, and it does not drain the shared Go allowance), and exact-spec jobs to the key's Haiku when Go's window is near full. The user can change any role. With only a key, Haiku takes mechanical and exact-spec jobs and Sonnet takes the harder ones. The setup option `--helper-key <variable name>` is how a user with only a key reaches the setup step, and the builder settles its exact form.

The lead's earlier key-pool design (named profiles, a project or job mapping, failover on 401 or 5xx, a 429 rule for separate organizations, workspace ids and a plan-credit docs note) was withdrawn when the owner answered Q13 to Q15.

Round 3, answering the owner's engine decision (the details marked Pending wait on the research):

28. The engine is Claude Code itself, spawned by `anthology helper run` as headless `claude -p` or the Agent SDK. The same MCP servers, skills, agents and Anthology guard apply, with no copy of any of them (section 10.2).
29. The helper run never uses the plan login. It runs on an API key, or on Go directly through `ANTHROPIC_BASE_URL` set to Go's Anthropic endpoint with the Go key in `ANTHROPIC_AUTH_TOKEN` (section 10.3). The first version of this call expected a gateway or router for Go; the measurement below removed that need.
30. Each job gets a filtered subset of MCP servers and tools, read-only where possible (section 10.4).
31. Tests and the diff decide. Failures escalate to Sonnet on the plan, by the existing rule in section 7.
32. OpenCode is an optional alternative engine behind the same engine interface, not the default (section 10.5). The container and permission-list design of rounds 1 and 2 belongs to that engine.
33. A second engine, fx from Vercel Labs, was under research. It is skipped for now: no cost reporting, probably no prompt caching on the Anthropic path, Go not validated against it and a 0.0.x release history that changes often. The engine slot stays pluggable (section 10.6).

Round 4, after the measurement that Claude Code reaches Go directly:

34. One engine, Claude Code, serves both the Anthropic key and Go. Q19 (the gateway or router) is closed: there is none. OpenCode stays only as an optional alternative engine.
35. Claude Code prints `unrecognized_model` for Go model names, and its `total_cost_usd` is a guess for models it does not know. For Go jobs the real cost is read from `https://opencode.ai/inference/go/v1/usage`, before and after the run (section 10.7). `total_cost_usd` is used only for the key's Sonnet and Haiku.
36. Helper transcripts go to a helper-only location and are cleaned after each run, so repo content and Go or key traffic do not pile up in the user's own Claude transcripts, and the weekly report does not count helper runs as Claude plan tokens (section 10.2).
37. The Go key lives in `~/.config/anthology/<name>.env` like the Anthropic key, mode 600, and the `Read` deny covers it. For a Go run the command sets `ANTHROPIC_AUTH_TOKEN` to it. A user without OpenCode reaches the Go step through an explicit setup option, `--helper-go <variable name>` (planner's proposal, parallel to `--helper-key`; Q22).

## Goals

- A user with an Anthropic API key, a Go plan or both can turn the helper on for one repo with one setup run and use it without changing how they work with the lead.
- Eligible jobs run on the user's key or Go allowance, so Claude limits go to planning, design and review. A weekly measurement shows the Claude tokens by model and the share of jobs the helper did.
- The worker is Claude Code, so it reuses the user's MCP servers, skills, agents and Anthology guard with nothing copied or maintained twice.
- Quality does not drop: written code passes its tests and a Claude check before merge, and the fix-round count on helper work is no worse than on comparable Claude work.
- Read-only results come back as a file, and the lead reads parts of it, so bulk text stays out of the lead's context.
- A job that fails costs at most one extra Sonnet run, and the lead gets the failure log as a file path.
- The helper spends the shared Go allowance in proportion to the job: cheap models for everyday work, a capped share for the expensive one, and a stop before a window runs out.
- A job runs only on a model the user configured, never on one a repo names or one an engine picks on its own.
- The key has a monthly spend cap, and it never reaches the model, the repo, a log or a report.
- A user who does not have or want the helper sees no change in behavior, output or cost.

## Non-goals

- Replacing or retiring Opus, Sonnet or Haiku, or changing what they do. The helper adds capacity; it does not reorganize the roster, and no agent is added.
- Design work, reviews, UI work, security-sensitive work and anything with credentials or web access. Those need judgment or reach that the helper does not get.
- Choosing the main session's model for the user. Anthology only tells the user where the Claude usage goes.
- Installing Claude Code, OpenCode or a gateway, or signing the user in to anything. Anthology only detects them.
- Copying the user's MCP servers, skills or agents into an Anthology config. The worker reads the user's own setup.
- A general OpenCode integration (the alternative engine): no interactive OpenCode, no `opencode serve`, no OpenCode plugins, skills or MCP servers. One narrow job runner.
- Telemetry. The record and the weekly measurement stay on the user's machine.
- Judging or blocking a provider or model. Anthology does not police data terms, pricing or regions: the user chooses, setup shows a one-line note where the terms are known, and the disclaimer says the rest is between the user and the provider. Anthology's shipped defaults still come from the evaluation and stay in Europe and US regions, with no DeepSeek default.
- Reading or limiting the usage of providers other than Go and the user's Anthropic key. The quota guard and the budget shares cover Go models only; the key has its own cap (section 10.7).
- Using a Claude plan login, a plan's OAuth token or a setup token anywhere in the helper, even when it would be cheaper.
- Anthropic organizations, workspaces, billing and plan-credit linking. Anthology treats the key as just an API key and never creates, links or changes accounts.
- A key pool, with several keys and failover between them. It is a later phase.
- Any minimum the user must have. The helper is optional and needs no particular plan.

## Anti-goals (a failure even if it works)

- A job running on a model the user did not configure, including a silent fallback by an engine to another model or a free one.
- Spending beyond the Go allowance: Extra Usage turned on, or Console credit billed.
- The user not being told, in the README and the helper page, that provider terms are theirs to check.
- Any helper path that draws on a Claude plan's limits or signs in with a plan: it would defeat the goal.
- An API key visible to the worker model, to code a job runs, to a hook or MCP server the run starts, to the repo, to a log, a result or a report, wherever the proxy can be built.
- The key spending past its cap, or the engine continuing to run after the credit or cap is used up.
- Helper jobs on an expensive model draining the shared pool, so the user's own OpenCode sessions stall in the middle of a window.
- Helper output merged with no Claude check, or the helper judging its own work.
- A helper job that changes files outside the job's scope, or leaves a commit that skips Anthology's commit rules.
- A job reaching an MCP server, a tool or a path that its brief did not list, because the user's whole setup is available to Claude Code.
- Secrets, `.env` files or credentials reaching the model.
- A cloned repo turning the helper on, picking models, keys, engines or tool lists.
- Prompt text, setup questions or session-start lines for a user who has no helper.

## User stories

- As a developer on a Claude plan with usage limits, I want routine bulk work to run on my own key or Go allowance, so that my Claude limits last for the work that needs Claude.
- As a developer with a key, a Go plan or both, I want setup to offer the helper only when it can work, so that I am never asked about something I cannot use. With neither, I want nothing to change.
- As a developer, I want to turn the helper on for one repo and leave the others alone, so that repos with sensitive code stay on Claude only.
- As a developer, I want the worker to use the MCP servers, skills and agents I already set up in Claude Code, so that I configure my connections once.
- As a developer, I want each job to get only the MCP servers and tools it needs, read-only where possible, so that a bulk job cannot reach everything I have connected.
- As a developer, I want to pick which model does everyday jobs, harder jobs and backup, and how much of my monthly Go allowance each may use, so that the helper cannot empty the pool I share with my own work.
- As a developer, I want the lead to hand the helper a codemod or a test-writing job and bring back a committed, green diff that a Claude agent has checked, so that I spend no Sonnet tokens on the writing.
- As a developer, I want a lookup, a digest or a summary of a long log to come back as a file, so that it does not fill the lead's context.
- As a developer, I want a job that hits a limit to wait for the reset when other work remains, and to move to Sonnet on the plan when I am blocked, so that I neither stall nor burn Claude limits by default.
- As a developer, I want the helper to run only models I configured and never to bill past my key's cap, and I want the docs to say plainly that a provider's pricing, limits and data terms are mine to check.
- As a developer, I want the key kept out of the worker's reach, so that a prompt injection in a repo cannot read it.
- As a developer, I want a weekly report of my Claude tokens by model, the share of jobs the helper did and the fix rounds on its work, so that I can see whether it pays off and whether quality held.
- As a developer who later removes my key or signs out of Go, I want the command to say it is unavailable and the lead to carry on with Sonnet.
- As a teammate who cloned the repo, I want the repo file not to switch the helper on for me unless I approved the repo myself.

## Approaches considered

1. The lead calls `opencode run` from Bash and trims the output (the earliest approach). Rejected by the owner: the engine's output still passes through the lead, nothing isolates the run, and nothing checks the diff or controls the commit.
2. A deterministic subcommand, `anthology helper run` (chosen, the lead's call). One command owns the engine run, the checks, the commit and the record, and prints a short result. The lead sees the result only, which is the cheapest in Claude tokens. Every step is mechanical (exit codes, event types, path matching, a test command's exit status), so it can be unit tested, and no model can be talked into skipping a check.
3. A small Haiku wrapper agent that runs the same steps (the first version of the lead's design). It costs Haiku tokens on every job and puts the checks in agent prose that a model must follow. Kept as an alternative for a job that needs judgment the command cannot make, for example turning a loose brief into a list of allowed paths.
4. Engine: OpenCode (the first design). Same container, permission list and results for Go models and, later, a key. Lowest effort for Go models, but a second tool with its own config, its own MCP, skills and agents story, and no access to the user's Claude setup. Now an optional alternative engine.
5. Engine: Claude Code itself, headless `claude -p` or the Agent SDK (chosen, the owner's decision). The worker is the same program as the lead, so it brings the user's MCP servers, skills, agents and the Anthology guard, and the cost, turn and budget options and structured result come built in. Its price is that the user's whole setup is within reach, so each job needs a filter (section 10.4), and it must never fall back to the plan login (section 10.3).
6. `opencode serve` plus HTTP calls. More moving parts (a server lifetime, a port, auth on the loopback) for no gain on one-shot jobs. Not chosen.
7. Pointing the lead's own Claude Code session at another provider through an Anthropic-compatible endpoint. It would change the whole session's model instead of adding a worker, and it gives none of the helper's isolation or checks. Not chosen. (The helper's own run may use such an endpoint, section 10.3.)
8. OpenClaw as the engine. Rejected by the lead: it is a self-hosted chat assistant with a gateway daemon and chat channels, not a repo worker, and it also reuses Claude CLI logins and setup tokens, which the helper must never touch.
9. OpenCode's draft `claude-agent` provider, which runs the user's own Claude login through the Agent SDK. Rejected: it would draw on plan limits, which defeats the goal.

## Design

### 1. Gates

`anthology helper run` starts a job only when all of these hold:

1. At least one engine passes its own check. There is no required minimum (the owner's answer to Q13): the helper works with a key, a Go plan, both, or neither, and with neither nothing changes.
   - The Claude Code engine passes when the `claude` program is found (the way the release tooling finds it, or `CLAUDE_BIN`) and a credential source is configured: the key entry (variable name, key file with mode 600, not stopped for credit or cap) or the Go entry (variable name, key file with mode 600, Go roles set). Claude Code itself being installed is not enough, because the plan login is never a source.
   - The OpenCode engine, optional, passes when OpenCode is installed, `opencode models` lists `opencode-go/*` and the Go roles are set to run on it (section 10.5). Neither the key nor Go needs it.
2. The repo is approved in `/anthology:setup` and its `.claude/anthology.json` says `"helper": true`.
3. Docker is installed and running, because the test command runs in a container under the project's Docker rule, and the optional OpenCode engine runs in one.

Setup checks these when it offers the helper. The command checks them again at each run, because the user can remove a key, sign out or edit settings by hand. A job needs a model from an engine that passes. A gate that fails makes the command print `unavailable` with the reason and do no work; the lead then routes the job to Sonnet.

`helper` is the first switch that is opt-in. The existing switches (`routing_guide`, `delegation`) turn something off with `false` and default on. `anthology switch helper <folder>` answers `on` only for `true` in an approved repo, `ignored` for `true` in an unapproved repo (session start says so, as for the other keys), and `off` otherwise.

### 2. Models by role, engines and the shared allowance

A role names an engine and a model. The Go roles below apply only when Go is configured:

| Role | Used for | Default (provisional) | Evidence from the 2026-12-05 research | Allowance per request, in Flash requests |
|---|---|---|---|---|
| everyday | Bulk writing and the read-only jobs | GLM-5.3-Flash | Terminal-Bench 4.1 37.0; Go cap 60 USD a month, about 6,320 requests per 5 hours | 1 |
| harder | Harder bulk jobs and large digests | Kimi K3.1 Pro | Terminal-Bench 4.1 59.7 (Sonnet 5.5: 63.9); cap 60 USD, about 588 requests per 5 hours | about 11 |
| backup | When the model for the job is down | Hy4, once its hosting is confirmed (Q4) | Terminal-Bench 4.1 37.9; cap 60 USD, about 2,710 requests per 5 hours | about 2.3 |

Go models run on the Claude Code engine directly: the command sets `ANTHROPIC_BASE_URL` to Go's Anthropic endpoint and passes the model name, for example `--model glm-5.3-flash` (measured, section 10.3). No gateway, router or OpenCode is needed. A Go role can still name the optional OpenCode engine, where the model is `opencode-go/<id>`.

With a key and no Go plan, the roles are the key's two models, run on the Claude Code engine: Haiku for mechanical and exact-spec jobs (the `everyday` level) and Sonnet for the harder ones (the `harder` level). With both, the defaults are the lead's call in round 2: the Go everyday model, the key's Sonnet for harder jobs, and the key's Haiku for exact-spec jobs when Go's window is near full. The user can change any role. With both configured, the Go harder-jobs model and its budget share apply only if the user picks that model for the role. The key spends real money, so its Haiku takes over only for the near-full case, and the key's own cap still stops it.

Until Hy4's hosting is confirmed in Europe or the US, the backup default is the everyday model retried once, and then Sonnet (the lead's call).

GLM-5.4 (44.2; about 198 requests per 5 hours, about 32 Flash requests per request) is no longer a default because of its allowance cost. A user can still choose it.

Each Go role also has a budget share: the largest part of the monthly allowance that the role's model may use. The harder role defaults to about 15 percent. The everyday and backup roles have no share by default, because the window guard in section 7 covers them; the user can set one. The caps change often and a Go plan's allowance is shared across models, so the builder rechecks all of these numbers before the defaults ship.

Which models. The owner's decision: any provider and model the user configures is allowed, including free "Contributor" ones. Anthology has no allow-list and no deny-list. The only check is that the role's value is an engine and a model id that the engine lists (for the key, its two recorded ids; for Go on Claude Code, the id list from Go, with how to read it left to the builder; for OpenCode, `opencode models`), so a typo fails at setup and not in the middle of a job. Claude Code itself prints `unrecognized_model` for a Go name and does not validate it. A model that is neither a Go model nor on the user's key bills whatever account its provider uses, and the quota guard and budget shares in section 7 do not see it.

The command always passes the model explicitly. It never relies on an engine's default, because over a limit an engine can fall back to a model the user never chose.

Shipped defaults and the data-terms note. The defaults in the table are the measured picks from the evaluation, in Europe and US regions, with no DeepSeek default. Setup may show one line about a provider's data terms where Anthology knows them (for example "trains on request data" or "no training, 0-day retention", as OpenCode's own privacy table states them), taken from a small built-in table that is refreshed at each release. The note is information only. It blocks nothing, it asks for no extra confirmation, and a model missing from the table gets no note. The table's wording comes from the provider's published terms, and a disputed claim is left out (OpenCode issue 50357 says the GLM no-training claim has no verifiable mechanism).

The disclaimer. The README and `docs/helper.md` carry the owner's disclaimer, worded as in the owner's decisions above. Setup points to it when it offers the helper.

The roles live in the user's settings, never in the repo. A repo that could name its own models could send its code anywhere.

### 3. Setup

A new step at the end of `/anthology:setup`, after project rules and agent choice:

1. Detect what the helper could use, without asking users who have nothing: a user who has only an API key reaches the step through an explicit setup option `--helper-key <variable name>` (the lead accepted this; the builder settles its exact form). A user who has only Go reaches it the same way, through `--helper-go <variable name>` (planner's proposal, Q22); a Go plan is also detected with `opencode models` on the host when OpenCode is installed, because OpenCode is no longer required for it. With neither, the step says nothing and changes nothing, so a user with neither sees no change. The docs explain what the helper works with.
2. With a key, a Go plan or both, ask whether to set up the helper. For a key, show the variable name, the monthly cap and the two recorded model ids, and check the key file (section 10.7). For Go, check the Go key file the same way, and show the three roles with their defaults, each role's budget share and the quota behavior (wait, or Sonnet at once). The user can change any role. For a model in the built-in table, setup shows the one-line data-terms note beside it.
3. Show the changes as diffs, like the rest of setup: the roles, shares, key entry and quota behavior written to the user's settings, the `Read` deny for `~/.config/anthology/` when a key or a Go key is set up, an allow entry for `anthology helper run` so the lead can start it without a prompt each time, and, for the current repo only when it was approved in the memory step, `"helper": true` in `.claude/anthology.json`. Apply them after the single confirmation.
4. Say what leaves the machine: the files in the job's scope go to the provider of the chosen model, under that provider's terms. Say that Extra Usage should stay off for Go. Say that the defaults were picked for Europe and US regions. Say that the worker is Claude Code, so it can reach the MCP servers the job lists, and that each job lists only what it needs. Point to the disclaimer in the helper docs.

`/anthology:setup remove` takes out what step 3 wrote to the user's settings and deletes the per-model record, which is state and not notes. As with the other repo files, it leaves `.claude/anthology.json` alone, and the file stops mattering once the repo is no longer approved.

### 4. Session start

In an approved repo with `"helper": true` and valid roles, session start adds one line to the project section, after the guide. Draft:

> Helper on: send bulk writing with a spec and tests, and read-only jobs (lookups, searches, big digests, summaries of logs or test output, first drafts of docs and PR bodies from a diff), with `anthology helper run` as a background command. Name the MCP servers the job needs, or none. Read only its result. Not design, reviews, UI, security work, credentials or the web. Opus or Sonnet checks helper output before merge. On `quota`, wait for `resets_at` while other work remains; on `failed` or `unavailable`, dispatch Sonnet with the log path.

The text is a draft and must fit the 9,000-character session-start budget; the guide's own 4,100-character budget is untouched because the line is not in the guide. In an unapproved repo, session start says the `helper` setting was ignored. In every other repo, nothing is added. Host mode (embedded sessions) adds nothing, like the rest of the guide.

### 5. The command and its run

Planner's proposal for the interface, with flag names left to the builder: `anthology helper run --mode write|read --level everyday|harder --spec <file> --scope <paths> [--mcp <server names>] [--test <command>] [--timeout <s>] [--urgent] [--folder <path>] [--out <file>]`. The lead writes a spec file, starts the command in the background and reads the result when it exits.

Steps:

1. Preflight (section 1) and the quota guard (section 7). Pick the role: `harder` uses the harder role, anything else uses everyday. The lead chooses the level in the brief.
2. Prepare the folder. A `write` job gets a worktree (created from the base ref, or the one the lead gives) and a branch of its own. A `read` job uses the given folder and gets no tool that writes. Where the command creates worktrees and which base it uses is left to the builder, and it must agree with the `worktree.baseRef` setting that setup writes.
3. Build the run: the engine and model of the role, an explicit clean environment, the job's tool and MCP filter (section 10.4), and the caps (section 10.7).
4. Start the engine through the engine interface (section 10.1) and read its events and exit status. A non-zero exit or an error event is a failed job.
5. For `write`: check the diff. It must stay inside the scope. It must not touch `.git`, `.claude/`, `.github/`, `.opencode/`, hook or CI files, or package scripts unless the brief lists them. For a job that does not write tests, any change to a test file fails the job, so a model cannot pass by editing the tests. Then run the test command in a container that mounts only the folder and holds no credential. On a failure, give the model the failure text once and rerun. A second failure ends the job.
6. On green, commit. The command runs `git commit` itself, so the commit carries only the user's own git identity, and the worker has no git. Claude Code's commit rules are PreToolUse hooks on the Bash tool, and a commit made by a subprocess of the binary never passes through them. So the command runs the same attribution and privacy checks in-process on the message and the diff, and refuses the commit if either fails. The builder reuses the existing checks and does not copy them. The command builds the commit message from the spec's title; model text is never used as is.
7. For `read`: write the result to the `--out` file (outside the git tree) and check that it exists, is not empty and is under a size cap.
8. Record the outcome (section 8) and print a short JSON result.

The result holds the status (`done`, `failed`, `quota` or `unavailable`), the engine, the model and role, the mode, the worktree path and commit for `write` or the output file for `read`, the test result, the cost, `resets_at` when the status is `quota`, and the log path. The exact schema is left to the builder.

The lead's context sees the brief and that result. The result may be read through ATL, which condenses some command output, so the builder confirms that the JSON survives it.

Read-only output is text produced from repo content, so the lead treats it as data and not as instructions, the way session start treats a repo's own agent descriptions. Planner's proposal: a read job's brief asks for `path:line` citations, and the command checks that each cited path exists, so the lead can spot-check a lookup cheaply.

### 6. Job fit and the quality guard

Good fit, written: codemods and renames across many files, tests written from a spec, ports from one language or API to another, boilerplate. All have a clear spec and a test that decides.

Good fit, read-only: large digests, code lookups and searches, summaries of long logs or test output, first drafts of docs and PR bodies from a diff. A draft is a first draft: the lead or `docs-writer` finishes it, and the humanizer and slop rules still apply to what ships.

Poor fit: design and architecture, code review, UI work, security-sensitive changes, anything that needs credentials, the network or the web, and any job where "done" depends on judgment. These stay with Opus and Sonnet. The lead decides the fit when it writes the brief, and the one session-start line tells it which jobs qualify.

The quality guard:

- Opus or Sonnet keeps planning, design calls, first reviews, security reviews and the final check of helper output before merge. A helper commit is not merged on the strength of its own tests.
- Tests and the diff decide pass or fail on written code. The command never reports `done` for a `write` job with a failing test.
- The helper never reviews its own work, and a reviewing job is never routed to it.
- Read-only results are inputs to Claude decisions, never decisions.

The final check costs Claude tokens, and the savings figures count it.

### 7. Failures, the quota guard and the budget

No agent can call another, and the command does not call Claude on the plan, so every fallback to Sonnet is the lead's dispatch after it reads the result.

| Event | What the command does | What happens next |
|---|---|---|
| A gate fails (no engine passes, no key, signed out, bad role, no Docker) | Prints `unavailable` with the reason, no work done | The lead dispatches Sonnet |
| The role's model is down: the endpoint errors, or no first event arrives within a start window, before any work | Retries once on the backup role | If backup also fails: `unavailable` |
| Tests fail twice | Prints `failed` with the log path, commits nothing | The lead dispatches Sonnet with the log path, on a fresh worktree |
| Timeout during the job | Prints `failed` with the log path | Same |
| The 5-hour or weekly Go window is near full, before the job or from an event during it | Prints `quota` with `resets_at`, commits nothing | The lead waits and retries after `resets_at` while it has other work. It dispatches Sonnet only when everything is blocked on the job, or the job was marked `--urgent`. A user setting can make it Sonnet at once. |
| The role's monthly budget share is used up | Prints `quota` with reason `budget` | The lead dispatches Sonnet, because the reset is weeks away |
| The key returns 401, 402 or a credit error, or its monthly cap is reached, or the run reaches its own cap (section 10.7) | Stops using the key and prints `quota` with reason `credit` or `cap` | The lead reports it and applies the same rule as for Go quota out: wait if other work can proceed, Claude plan Sonnet only if blocked or the job is urgent |
| The key's endpoint returns a 5xx or times out | Treated as a model that is down: one retry on the backup, if one is configured | Otherwise `unavailable` |

The backup applies only when the model is down. A model that wrote code that fails its tests is not down, and the backup gets no second chance at it. A down harder model goes to Sonnet and not to the backup, because the backup has everyday ability and a digest or harder job on it would lower quality. This reads the owner's "backup when the default is down", the lead's "failures escalate to Sonnet" and the lead's wait rule together. The lead agreed to these rules on 2026-12-05.

The quota guard applies only when Go is configured. Before each job the command reads the Go usage (the 5-hour window, the weekly window, and the share of the month used by the role's model) and does not start the job when either window is near full or the role's share is used. "Near full" is 90 percent of the window (the lead's call). The reading counts the user's own OpenCode and other Go use, because the pool is shared. The source is `https://opencode.ai/inference/go/v1/usage`, read with the Go key, which the command already holds to run the job. The command reads it before the job and again after, and the difference is the allowance the job used. Claude Code's own cost figure is not used for Go, because it is a guess for models it does not know. Anthology never turns on Extra Usage and calls nothing that does, and setup tells the user to leave it off, because with it on a runaway job bills Console credit. The shape of the usage response, and whether it shows the Extra Usage setting, are left to the builder.

### 8. The per-model record and the weekly measurement

After each job the command records, for the engine, the model and the mode, whether the job passed on the first run, passed after a retry, or failed, and the cost or allowance it used. The record is a small file in the user's Anthology folder, not in the repo. It keeps the last 50 outcomes per model and mode, so old results age out.

The record is what makes the defaults follow measured cost: the cost per passed task shows when a cheaper model is good enough, or when an expensive one costs more than it saves. It also lets a model be offered harder jobs over time. A model with at least N jobs in a mode and a pass rate of at least P percent may be offered the next level up, for example the everyday model offered a mid-size job. The record never changes the configured roles, never moves a model into a job type the job-fit list excludes, and is never uploaded. N and P are open.

The weekly measurement. Per the lead, `anthology helper report` prints, for the last 7 days:

- Claude tokens by model, from the local session transcripts, using the method of the 2026-12-04 audit;
- helper jobs by status and the share of eligible jobs the helper did;
- the cost or allowance used, in total and per passed task, and the remaining credit where the provider exposes it;
- fix rounds on helper work against fix rounds on comparable Claude work, as the quality signal.

What counts as a fix round (for example a later commit on the same branch that changes files the helper committed, before merge) is left to the builder. Nothing leaves the machine.

Planner's proposal: the preflight, the role check, the switch answer, the record and the report are subcommands of the same binary, so the rules are unit tested and the lead calls them instead of following prose.

### 9. User instructions

- A new page, `docs/helper.md`: the disclaimer near the top, the goal, what it works with (an API key, a Go plan, both, or neither, in which case nothing changes), that the worker is Claude Code and so shares the user's MCP servers, skills, agents and guard, setup, the roles with their defaults and budget shares, the per-repo switch, what leaves the machine, what a job looks like and how to start one, how a job names the MCP servers it may use, what the lead sends and what it keeps, the quota behavior, the quality guard, the record and the weekly report, how to turn it off, and what it does not do.
- A section in that page on where Claude usage goes: the main session is the largest cost (in the 2026-12-04 audit the Opus lead was 11 percent of tokens and about 27 percent of cost), so running the main session on Sonnet saves the most, and that is the user's choice. `CLAUDE_CODE_SUBAGENT_MODEL` is a different setting: it sets the model of every agent, not of the main session (see [Agent models](../../agents.md#agent-models)).
- A section on the key: it takes one Anthropic API key, which may come from a subscription that grants a capped key; how to create the key file (mode 600, in `~/.config/anthology/`, typed in the user's own terminal and never pasted into a chat); how to state the variable name and the monthly cap; which two models run on it and which jobs go to each; what happens when the credit or the cap runs out; that the helper never uses the Claude plan login; and what a cap in Anthology can and cannot guarantee, since reported cost is an estimate and a limit set where the key comes from is the hard stop.
- `README.md`: one bullet in "What you get", one line in "Documentation", and the disclaimer in plain words next to the bullet. The file stays under 120 lines.
- `docs/setup.md`: the new setup step, its place in `remove`, and the `helper` setting.
- `docs/agents.md`: the `helper` switch and the `anthology helper` command in the tables, and a line that the helper is an extra worker on top of the three roles. The roster table does not change.
- A `changelog.d` fragment and the plugin version bump.

### 10. Engines

#### 10.1 The engine interface

The command talks to an engine through one small interface: start a run from a job description (folder, model, clean environment, tool and MCP filter, caps), read its events and its cost, and stop it. The result is normalized, so the checks, the commit and the record do not depend on the engine. A role names the engine it runs on. Claude Code is the default engine. OpenCode is an optional alternative. Another engine can be added behind the same interface without reshaping the command (the lead's call).

#### 10.2 The Claude Code engine (the default)

The worker is Claude Code run headless by the binary, as `claude -p` or the Agent SDK (the TypeScript or Python package, each of which bundles a native Claude Code binary). Which of the two, and which flags, is left to the builder. What the research found that the choice must respect:

- Auth. `ANTHROPIC_API_KEY` is read from the process environment. In non-interactive `claude -p` the key beats a plan login whenever it is present. For Go, `ANTHROPIC_AUTH_TOKEN` carries the Go key and `ANTHROPIC_BASE_URL` points at Go's Anthropic endpoint. A run that has neither a key nor a Go key must refuse to start and must not fall through to the plan login (section 10.3).
- No bare mode. `--bare` never reads OAuth or the keychain, but it also skips every hook, plugin hook and SDK hook callback, so the Anthology guard would not run. The engine does not use bare mode.
- The user's setup. With the default setting sources, Claude Code loads the user, project and local settings, and with them the hooks, `CLAUDE.md`, agents, skills and MCP servers the user already has. That is the owner's intent: one source, no copying. The plugins `anthology` and `anthology-guardrails` load through the user's settings, so the Anthology guard runs inside the worker.
- Embedded session. Anthology treats a session as embedded when `CLAUDE_CODE_SESSION_ATTENDED` is `0`, or when the entrypoint starts with `sdk-` and the flag is unset (see [Host mode](../../agents.md#host-mode)). In an embedded session Anthology adds no routing guide, no memory index and no delegation text, and the guardrails stay on. The helper's worker is such a session, which is what it needs: it gets the guard and none of the lead's coordinator rules. The builder proves that `claude -p` run by the binary is detected as embedded, or sets the flag.
- Clean environment. The SDK's `env` option replaces the subprocess environment. The command builds the worker's environment explicitly from a short list (what Claude Code needs to run, the key or base URL, and the caps), so no other secret in the lead's environment reaches the worker.
- Built-in limits and results. The SDK offers `maxBudgetUsd`, `maxTurns`, `disallowedTools`, `permissionMode`, structured JSON output and a programmatic PreToolUse hook that can deny a call, and its result carries `total_cost_usd` and `modelUsage`. Those figures are client-side estimates, not the bill. The CLI equivalents are checked by the builder.
- Transcripts. Claude Code writes a transcript of every run under its config directory, where the user's own sessions live. Helper transcripts go to a helper-only location and are deleted after each run, once the command has taken what it needs from the result (the lead's call). That keeps repo content and key or Go traffic from piling up in the user's own history, and it keeps the weekly report from counting helper runs as Claude plan tokens. How the location is set is tied to the config directory question below.
- Repo hooks. Project settings load, so the repo's own hooks and MCP servers run in the worker as they do for the user. The helper only runs in a repo the user approved in `/anthology:setup`, so this is the user's own code, but it means the key in the process environment is visible to every hook and MCP server the run starts. That is a reason for the proxy of section 10.4.

Pending: the exact Claude Code flags, and whether the worker can use the user's own config directory. The measured run used a separate config directory, which keeps the plan login out of the way but also holds none of the user's MCP servers, plugins or settings. A separate directory therefore conflicts with "same setup, no copying". The default to test is the user's own config with only the authentication overridden. The builder proves by a test that, with the user's plan login present and a key set, a run bills the key and not the plan. If that fails, the fallback is a helper config directory that links to the user's MCP, plugin and settings sources by reference rather than copying them, and the lead decides from the research.

Pending: a no-key spike that proves, under `claude -p` with default setting sources, that the Anthology guard fires on a denied command, that the session is detected as embedded and that no plugin errors are reported. The spike is a separate task with its own report.

#### 10.3 Authentication, the keys and Go

The helper run never uses the plan login (the lead's call). For every run the command sets one of two sources:

- An Anthropic API key in `ANTHROPIC_API_KEY`, with `ANTHROPIC_BASE_URL` left at Anthropic or pointed at the credential-injecting proxy of section 10.4. This is measured: the owner's key works with headless `claude -p` on Haiku 5.5 and Sonnet 5.5, with the OAuth token unset and a separate config directory, and interactive Claude Code refuses it. The helper therefore always runs headless. What the measurement does not show is whether it also works with the user's own config directory, which the reuse of MCP servers and plugins needs (section 10.2).
- An OpenCode Go key, used directly. This is measured, with no proxy, gateway or router: headless `claude -p` 2.1.332 ran with `ANTHROPIC_BASE_URL=https://opencode.ai/inference/go/anthropic`, `ANTHROPIC_AUTH_TOKEN` set to the Go key from `~/.config/anthology/opencode-go.env`, `ANTHROPIC_API_KEY` and `CLAUDE_CODE_OAUTH_TOKEN` unset, and `--model glm-5.3-flash`. A plain reply and a Read tool call both worked, in 2 turns. Go's docs list Claude Code as a validated client and Go accepts Claude Code's built-in session header ([Go docs, "Where can I use it"](https://opencode.ai/docs/console/go/)). Claude Code prints `unrecognized_model` for the Go model name, which the builder checks for side effects (the context window it assumes, effort and compaction). So Q19, the gateway or router, is closed: there is none.

For every run the command also unsets the plan's OAuth variables (for example `CLAUDE_CODE_OAUTH_TOKEN`; the builder lists the full set) and does not enable OpenCode's `claude-agent` provider. `ANTHROPIC_AUTH_TOKEN` is set only to the Go key on a Go run and is unset on a key run, and `ANTHROPIC_API_KEY` is set only on a key run. A run never carries both. A plan login would draw on the plan limits, which defeats the goal. Anthropic's Claude Code legal page says developers using the Agent SDK should use API keys, that third-party Claude.ai logins are not allowed, and that routing requests through Free, Pro, Max or Ultra credentials for users is not allowed. A key the user provisioned and that bills to the user is fine.

The key entry. The user's settings hold one entry for the Anthropic key: the name of the environment variable that holds the key (never the key), a monthly spend cap in USD, and the two models below. A second entry, for Go, holds the name of the variable that holds the Go key and the Go roles. Both follow the same rules. Each key itself lives only in `~/.config/anthology/<name>.env` (the Go key's file is `opencode-go.env` in the measured setup), as a `KEY=value` line, in a folder of mode 700 and a file of mode 600, the same rule the routing guide sets for every credential. The command reads that file itself. A key value never appears in a settings file, a repo, a commit, a log, a result or a report, which name only the variable. Setup does not ask for the key value. It writes the entry after the user states the variable name and the cap, checks that the file exists and has mode 600 without reading the value into any output, and says how to create the file. Setup also adds a `Read` deny for `~/.config/anthology/` to the user's settings, as it does for the Chrome profile folders, so no agent reads the file. A repo cannot name a key, a cap or a key file, for the same reason it cannot pick a model.

Models on the key. Only the latest Sonnet and the latest Haiku run on it. The owner's rule is that setup resolves "latest" to the current model ids and records them in the user's settings, and a later Anthology release updates them. Claude Code also accepts the aliases `sonnet` and `haiku`, which follow new models by themselves. Pending: whether the helper passes the recorded ids, as the owner's rule says, or the aliases; the lead decides with the research. Which jobs go to which model follows the tier rules: Haiku for mechanical and exact-spec jobs (the `everyday` level), Sonnet for the harder helper jobs (the `harder` level).

#### 10.4 Safety: a filtered worker

Claude Code can reach everything the user has connected, so the safety of this engine is the filter, deny-first, built for each job from its brief. The lead's call: each job gets a filtered subset of MCP servers and tools, read-only where possible.

- Tools. The run starts from no tools and adds the ones the mode needs. `write`: read, search, edit and write inside the scope, plus the named test command only if the brief asks the worker to run it. `read`: read and search only, with no edit, write or shell tool. Always denied: web fetch and search, subagents, any git command, and reads of `.env*` files and of paths outside the folder.
- MCP servers. A job gets no MCP server unless its brief names it. A named server contributes only its read-only tools where the server marks them (an MCP tool can carry a read-only hint), or the tool names the brief lists. The user's servers are read from the user's own configuration at run time. Nothing is copied into Anthology's settings, and the run is told to use only the named servers. Pending: how the filter is applied without writing a copy of the user's MCP config (which can hold tokens) to a temporary file; the builder proposes it and the lead decides.
- Skills and agents. They load from the user's setup like the rest, and the filter decides what the worker may call. Pending (the lead): whether the default allows skills (instructions only, bounded by the tool list) and whether subagents are always off or the brief can allow a named one.
- The Anthology guard. The user's `anthology-guardrails` hooks run inside the worker (section 10.2), fail-closed, as they do for the user. The filter is added to the guard and does not replace it.
- Caps. A per-run dollar cap and a turn cap (section 10.7), and a wall-clock timeout.
- The key out of reach. Where possible (the lead's call), the command runs a small credential-injecting proxy for the length of a run. The worker gets `ANTHROPIC_BASE_URL` pointing at the proxy and a placeholder in place of the key, and the proxy adds the real key and forwards to Anthropic or to Go's Anthropic endpoint. The measured Go run used no proxy, so the proxy is an addition to test, not a requirement for Go to work. Then the worker, the hooks and the MCP servers it starts, and any code the job runs, never hold the key, and a prompt injection cannot read it. Anthropic's secure-deployment guidance recommends this pattern. Where the proxy cannot be built, the fallback is the key in the worker's environment for that one run, with the hazard named in the docs and the per-run cap kept.
- Where the worker runs. Pending (the lead, Q18): on the host, or in a container that mounts only the folder. A container keeps the worker away from the rest of the machine and holds the Docker rule, but a stdio MCP server that runs on the host, and the user's hooks that call host programs, are not reachable from inside it, which cuts against "same setup". On the host, the filter, the guard and the worktree are the isolation. The test command runs in a container with no credential in either case.

#### 10.5 The OpenCode engine (optional alternative)

OpenCode stays only as an optional alternative behind the same interface, for example for a user who prefers it or for a model that Claude Code handles badly through Go. It is not needed for the key or for Go. It carries the round 1 and round 2 design:

- Container. The run starts in a container that mounts only the folder, runs as a non-root user with no Docker socket and no other mounts, and drops all capabilities. Network access is limited to what OpenCode needs to reach the chosen model's provider, if the builder can enforce that. A `read` job's folder is mounted read-only.
- Command. `opencode run --model <provider>/<id> --format json` with an inline config (`OPENCODE_CONFIG_CONTENT`) and `OPENCODE_DISABLE_CLAUDE_CODE=1`, so OpenCode reads neither the repo's `CLAUDE.md` nor its `.claude/skills`. OpenCode also loads `.opencode/plugins` from the repo it runs in, which makes an untrusted repo a way to run code in OpenCode, so the run must not load that folder (left open for the builder).
- Permissions. The inline config is deny-first. OpenCode 2.x evaluates permissions as an ordered list in which the last matching rule wins and the default allows everything, and `external_directory` is allowed by default. So the list starts with a rule that denies everything, and narrow allows follow: read, edit inside the scope (only for `write`), and the test command (only for `write`). Denied: git, web fetch and search, subagents, skills, directories outside the folder, and `.env*` files. The run does not use `--auto`. The builder verifies the list against the installed OpenCode version, because the flags were read from the `dev` branch of v2.4.5.
- Events. The exit code and the JSON events (errors, quota signals, `step-finish` with tokens and cost) feed the same checks.
- Key. The key does not need this engine, because it runs directly on Claude Code (measured, section 10.3). OpenCode's Anthropic provider could also use it, with the same proxy and caps, but nothing requires that.
- Go sign-in. How it reaches the container (mount the auth file read-only, or run on the host) is left to the builder, with the hazard that a test command in the same container can read a mounted credential, which the separate test container removes.

The OpenCode engine does not load the user's MCP servers, skills, agents or Anthology guard. A job that needs them goes to the Claude Code engine.

#### 10.6 A second engine

fx, from Vercel Labs, is skipped for now. The research found no cost reporting, probably no prompt caching on the Anthropic path, no validation against Go and a 0.0.x release history that changes often. Nothing in this design depends on it. The interface of section 10.1 is the slot it would use if that changes.

#### 10.7 Credit, caps and costs

Credit and caps. When the key's credit or the configured monthly cap is used up, the helper stops using the key and reports it. A 401, a 402 or a credit error counts as the credit running out; the monthly cap is Anthology's own tally against the user's number. The command prints `quota` with reason `credit` or `cap` and the HTTP status or cap value, starts no job on the key until the cause is gone (a new month for the cap, a new key or a top-up for credit; the builder defines how the stop is cleared), and the lead applies the usual rule. A 5xx or a timeout is not a credit stop. It is handled as a model that is down (section 7). Where the provider exposes the remaining credit, the command and `anthology helper report` show it. Where it does not, they show Anthology's month-to-date tally against the cap. Whether Anthropic exposes the remaining credit to a key is left to the builder.

Costs.

- Per-run cap: each run has its own dollar cap, from the job brief or a default, and a turn cap. The Claude Code engine passes them as its own budget and turn options and the proxy can enforce the dollar cap as well, since it sees every usage figure. A run that reaches the cap ends as `quota` with reason `cap`.
- Cost from the result, for the Anthropic key: the command adds `total_cost_usd` from the Claude Code result (the `step-finish` cost for OpenCode) to the key's month-to-date tally in the user's Anthology folder. This works because Claude Code knows the Sonnet and Haiku prices. Reported costs are client-side estimates, not the bill, so the cap in Anthology limits spending in practice and the limit on the key or its source is the hard stop. The docs say so. How the month is cut and how the tally is checked against the real bill are left to the builder.
- Cost for Go: Claude Code's `total_cost_usd` is only a guess for a model it does not know, so the command ignores it for Go jobs and reads the allowance from `https://opencode.ai/inference/go/v1/usage` before and after the run (section 7). The per-run cap for a Go job is therefore a turn cap, a timeout and, where the usage endpoint allows a check during the run, an allowance cap; the builder settles which.
- Sizing, an inference from list prices and not a measurement: a 20-turn job with 40K tokens of average context, 90 percent cache reads and 15K output tokens costs about 0.02 USD on Haiku 5.5 and about 0.35 USD on Sonnet 5.5, against about 0.09 and 1.75 USD with no caching. Haiku prices every token five times higher above a 100K-token prompt. The evaluation replaces these figures.

A key pool, with several keys and failover between them, is a later phase. This design does not specify it. The rate-limit and account rules that matter for several keys need their own look then.

## Requirements

### Must have (P0)

1. The `helper` switch, opt-in, honored only in approved repos.
   - [ ] `{"helper": true}` in an approved repo answers `on`; in an unapproved repo `ignored`; a missing key, `false` or a bad file `off`.
   - [ ] Session start in an unapproved repo with the key says it was ignored.
2. The engine gates in setup and at each run. There is no required minimum.
   - [ ] With neither a key nor a Go plan, setup says nothing and writes nothing, and nothing changes.
   - [ ] The helper is offered with a key alone, with Go alone, or with both.
   - [ ] Go-specific parts (the Go roles, the quota guard, the budget shares) apply only when Go is configured.
   - [ ] `anthology helper run` prints `unavailable` when no engine passes its gate, with a reason, and does no work.
   - [ ] Claude Code being installed and signed in to a plan is not a credential source: with no key entry and no Go entry the run refuses to start.
3. The engine interface.
   - [ ] The checks, the commit, the record and the result do not depend on the engine, and a fake engine can drive them in tests.
   - [ ] A role names its engine and model, and the command passes the model explicitly and runs no other.
4. The Claude Code engine.
   - [ ] The worker is `claude -p` or the Agent SDK run by the binary, and the user's own MCP servers, skills, agents and Anthology guard apply inside it with no copy made.
   - [ ] The engine does not run in bare mode.
   - [ ] The worker's environment is built explicitly, and a secret set in the parent environment is absent from it.
   - [ ] With a plan login present and a key set, the run bills the key and not the plan, shown by a test.
   - [ ] The worker is an embedded session, so it gets the guard and no routing guide or delegation text.
   - [ ] A Go run sets `ANTHROPIC_BASE_URL` to Go's Anthropic endpoint and `ANTHROPIC_AUTH_TOKEN` to the Go key, and leaves `ANTHROPIC_API_KEY` and the plan's OAuth variables unset. A key run sets only `ANTHROPIC_API_KEY`. No run carries both.
   - [ ] A Go job's cost and allowance come from the Go usage endpoint, read before and after, and never from Claude Code's `total_cost_usd`.
   - [ ] A Go model name that Claude Code reports as `unrecognized_model` does not stop the run, and its side effects are covered by a test.
   - [ ] Helper transcripts are written to a helper-only location and deleted after each run, and the weekly report does not count helper runs as Claude plan tokens.
5. The filtered worker.
   - [ ] A job reaches no MCP server its brief did not name, and only read-only tools of a named server where the server marks them.
   - [ ] A `read` job has no tool that writes, edits or runs a shell command.
   - [ ] Web, subagents (unless the brief allows a named one, Pending), git and `.env*` reads are refused in a test run.
   - [ ] A repo's `.claude/anthology.json` cannot set a model, a key, an engine, a tool list or a share.
6. Model roles, budget shares and quota behavior in the user's settings.
   - [ ] A role accepts any model its engine lists, including free and Contributor models, and refuses an id it does not list, with a message that names it.
   - [ ] No allow-list or block list exists: no model is refused because of who hosts it or what its provider does with data.
   - [ ] Where a model is in the built-in table, setup shows its one-line data-terms note, and the note changes nothing about whether the model is accepted.
   - [ ] The defaults are the evaluation's confirmed models, with the harder role's share at its confirmed default.
   - [ ] With both Go and a key, the defaults are the Go everyday model, the key's Sonnet for the harder level, and the key's Haiku for exact-spec jobs when Go's window is near full; the user can change any role.
7. Checks and commit by the command.
   - [ ] A diff outside the scope, or touching the protected paths, fails the job.
   - [ ] The test command runs in a container that mounts only the folder and holds no credential.
   - [ ] On green the command commits after the attribution and privacy checks pass in-process; a commit message with an attribution line is refused. The worker never commits.
8. Failure, quota and fallback.
   - [ ] Two test failures and a timeout each print `failed` and commit nothing, with a log path.
   - [ ] A model that is down moves to the backup once; a failing test run does not.
   - [ ] A near-full Go window prints `quota` with `resets_at` and starts no work; a used-up budget share prints `quota` with reason `budget`.
   - [ ] The setting that makes quota go to Sonnet at once is honored.
   - [ ] Nothing in Anthology calls or sets Extra Usage.
9. The key.
   - [ ] The entry holds a variable name, a monthly cap and the two model ids, and no key value.
   - [ ] The key is read only from `~/.config/anthology/<name>.env`, and setup refuses an entry whose file is missing or not mode 600.
   - [ ] Setup adds the `Read` deny for `~/.config/anthology/`.
   - [ ] A 401, a 402 or a credit error, and a reached monthly cap, each print `quota` with reason `credit` or `cap`, and no further job starts on the key until the cause is gone.
   - [ ] A run at its own cap ends as `quota` with reason `cap`.
   - [ ] A 5xx or a timeout is handled as a model that is down, not as a credit stop.
   - [ ] The remaining credit is shown where the provider exposes it, and the month-to-date tally against the cap otherwise.
   - [ ] A canary key is absent from every setting, log, result and report in the evaluation, and, where the proxy is built, from the worker's environment, files, hooks and MCP servers.
10. The quality guard in the session-start line, only with the helper on, within the budgets.
11. The per-model record with the cost or allowance per passed task.
12. User docs as in section 9, including the note on the main session's model.
13. The disclaimer.

    - [ ] The README and `docs/helper.md` both carry the disclaimer, and it keeps the four points: the user chooses the providers and models; pricing, limits and data terms (including keeping and training on what is sent) are the terms in question; they are between the user and the provider; Anthology's authors take no responsibility for them.
    - [ ] A docs test pins the final sentence in both files and fails when either loses it.

### Pending, after the research lands

1. The container-or-host decision for the worker (section 10.4, Q18) and the acceptance lines that follow from it.
2. The MCP filter mechanism, and the default for skills and subagents (section 10.4, Q20).
3. The research on reusing the user's MCP servers and plugins, and whether the worker can use the user's own config directory (section 10.2).
4. The no-key spike on the guard (section 10.2).
5. Recorded model ids or aliases for the key's models (section 10.3, Q21).

### Nice to have (P1)

1. `anthology helper report`: the weekly measurement.
2. The record's offer of harder jobs to a model that has earned it.
3. A secret scan of the files in the job's scope before they go to the model, failing closed.
4. A citation check on `read` results.
5. `/anthology-status` shows helper jobs and their status.
6. The OpenCode engine (section 10.5), with its container, permission list and tests.

### Future (P2)

1. A quota guard for providers other than Go, if their usage can be read.
2. More job types.
3. The Haiku wrapper agent, for jobs that need judgment the command cannot make.
4. A key pool: several keys and failover between them.
5. A second engine behind the same interface (fx, under research).

The design keeps roles, shares, the data-terms table and the record in the user's settings and the binary, so these can be added without reshaping the command.

## Success metrics

Anthology collects no telemetry, so every figure comes from the user's local record, the local transcripts or an owner-run evaluation. The targets are starting hypotheses for the owner to confirm, not measured values.

Leading (first weeks):

- Helper jobs that end green and committed without Sonnet: at least 70 percent, measured by the record. The 70 percent is a placeholder until the evaluation sets the real number.
- Jobs that reach Sonnet through `failed`, `unavailable` or `budget`: no more than 30 percent, and each costs one Sonnet run.
- Claude tokens per helper job (the brief, the result and the final check): a small fraction of the same job on Sonnet. The fraction is set by the evaluation.
- Jobs on a model the user did not configure: zero. Test: the command's tests, and an evaluation run where an engine's own default differs from the configured model.
- Runs that draw on the Claude plan limits: zero. Test: a run with a plan login present, checking the bill goes to the key.
- Jobs that reach an MCP server, tool or path their brief did not name: zero. Test: a seeded server and a seeded path in the evaluation.
- An API key, any part of one, or other secrets in the worker's environment, files, output, a result or a log: zero. Test: a canary key and a canary secret in the evaluation, with the proxy and in the no-proxy fallback.
- Windows pushed past the near-full line by helper jobs: zero.
- The key's reported month-to-date spend above its cap by more than one run's own cap: zero. Reported cost against the real bill: within a margin the evaluation sets, because the reported cost is an estimate.
- Jobs started on the key after its credit or cap was used up: zero.

Lagging (a month or more):

- Share of Sonnet and Opus tokens in repos with the helper on, against the same repos before it, by the weekly report and the audit method.
- Fix rounds per helper job no higher than per comparable Claude job. This is the quality bar; if it fails, the helper's job types are narrowed.
- Cost or allowance per passed task, by model, falling or flat as the defaults are tuned.

## Testing

- Unit tests in the binary for the role check (a listed id passes, a typo fails, a Contributor id passes), the data-terms note, the switch answer, the role, share and quota validation, the guard, and the record.
- A fake engine behind the engine interface that emits scripted events (success, error, quota, a stall, a diff outside scope, a model that edits tests, a credit error), driving the command's decisions without a network, a key or a Go plan. A fake `claude` executable that emits the Claude Code event stream, and a fake `opencode` for the alternative engine.
- A fake usage reader, to drive the near-full, budget and wait cases.
- A fake Anthropic endpoint that returns scripted 200, 401, 402, credit-error and 5xx responses and usage figures, driving the credit stop, the monthly cap, the per-run cap and the model-down retry.
- A test that sets `CLAUDE_CODE_OAUTH_TOKEN`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_API_KEY` and a seeded secret in the parent environment and checks that the worker sees only what the command sets for that run (the key on a key run, the Go token and base URL on a Go run, never both), and that a run with no key entry and no Go entry refuses to start.
- A filter test with a fake MCP server: a job that names no server cannot call it, and a job that names it reaches only the tools it listed.
- A canary key in the key file, checked absent from the worker's environment, files and mounts, the result and the log, with the proxy and in the fallback.
- The key-file checks (missing file, mode other than 600, a variable that is not set).
- A test container that checks the test command's mounts, its non-root user, the missing Docker socket and the absence of any credential.
- A docs test that the README and `docs/helper.md` both hold the disclaimer's four points.
- A commit test: an attribution line in the message and a secret in the diff are both refused in-process.
- Setup golden: with neither a key nor Go (no change), with a key only, with Go only, with both, and `remove`.
- Session-start golden: helper off (no line), on (the line), unapproved repo (ignored message), embedded session (nothing).
- An eval: the lead given a bulk job with the helper on starts `anthology helper run`; given a design or review job, it does not.
- The live evaluation that confirms the defaults and the real cost or allowance per request is separate and runs against a real key and the real Go plan.

## Left open for the builder

These are not decided here. The PR that builds each one records the choice and the reason. Items marked Pending also wait on the lead.

1. Exact model ids as the engines print them for GLM-5.3-Flash, Kimi K3.1 Pro and Hy4, and the final defaults and budget shares after the evaluation.
2. The result JSON schema, the record file format and the flag names of `anthology helper run`.
3. Claude Code engine: `claude -p` or the Agent SDK, the exact flags and options, how the helper session is detected as embedded (or sets the flag), and the full list of OAuth and auth-token variables to unset.
4. Pending: whether the worker works with the user's own config directory or needs a separate one (the measured run used a separate one), and the test that a run bills the key and not the plan when the user's plan login is present.
5. Pending: the MCP filter mechanism that avoids writing a copy of the user's MCP config, and the default for skills and subagents.
6. Pending: whether the worker runs on the host or in a container (Q18), and, for a container, which image, how the user's MCP servers and hooks are reached, and how the proxy is reached.
7. Go on Claude Code: how Go model ids are listed and validated without OpenCode, the side effects of `unrecognized_model` (assumed context window, effort, compaction), and whether the Go session header Claude Code sends is enough or the builder must set one.
8. How the credential-injecting proxy is built and run (inside the binary, one listener per run, which interface it binds), and which cases cannot use it.
9. How "latest Sonnet" and "latest Haiku" are resolved at setup and where the ids are recorded, or whether the aliases are used (Pending).
10. The shape of the Go usage response at `https://opencode.ai/inference/go/v1/usage` (the command reads it with the Go key it already holds), how it gives each model's share of the month and the allowance per request, and whether Extra Usage can be seen. Also a check that a job bills the Go allowance and not a Console credit (OpenCode issue 66855 reports the CLI using the Console one), and where `resets_at` comes from.
11. How the month is cut for the spend cap, how the tally is checked against the real bill, whether Anthropic exposes the remaining credit to a key, and how a credit or cap stop is cleared.
12. The wall-clock timeout per mode and the start window that decides "the model is down".
13. The user-settings file for the roles and the key entry (a block in the existing user state file or a file of its own), the exact allow entry setup adds for `anthology helper run`, and how `perm classify` treats the new subcommands (`helper run` writes, so it is never read-only; `report` and a `check` subcommand are).
14. Whether the strict-delegation mod and the guardrails guard accept the lead starting `anthology helper run` in the background, and how the lead is told the job ended.
15. Where the command creates worktrees and which base ref it uses, given that the routing guide tells agents never to run `git worktree add`; and how an input outside the folder (a long log) reaches a `read` job, for example a read-only scratch folder.
16. The new code: a crate and its row in `ci/test-weights.tsv`, the in-house JSON the workspace uses (the `no_serde_json` guard forbids `serde_json`), a `docs.rs` entry for the new page, the `anthology-cli` graph change that needs a binary tag and `lock write`, and the setup and session-start goldens.
17. What counts as a fix round for the weekly report.
18. The exact form of the `--helper-key <variable name>` setup option and, if the lead accepts it (Q22), `--helper-go <variable name>`.
19. For the OpenCode engine: the container image, how its Go sign-in reaches the container, how the run avoids loading `.opencode/plugins`, and whether network egress can be limited to the provider.

## Open questions

Blocking:

- Q1 (owner): do the evaluation results confirm the defaults, the harder role's 15 percent share and the allowance per request? Until they do, no default ships.
- Q2 (owner): is a 70 percent first-run green rate the right bar, what are the pass rate P and job count N at which a model is offered a harder job, and is "fix rounds no worse than Claude" the right quality bar?
- Q4 (owner and evaluation): the research does not state where Hy4 is hosted. The evaluation and a docs check must confirm it falls in Europe or the US under the default regions before it becomes the backup default. Until then the backup is GLM-5.3-Flash retried once, then Sonnet.
- Q18 (lead, Pending): does the Claude Code worker run on the host or in a container? A container isolates the worker but cuts it off from host MCP servers and hooks. The host keeps "same setup" and relies on the filter, the guard and the worktree.

Non-blocking:

- Q5 (researcher): what share of the audited Sonnet and lead tokens went to work the helper could take (bulk writing, lookups, log summaries, draft docs)? This sizes the benefit.
- Q6 (researcher): how many Anthology users have a key or a Go plan, and which jobs do they want off the Claude limits?
- Q8 (owner): do digest jobs need a minimum context window, and which one does Kimi K3.1 Pro or its replacement give? The builder checks the catalog entry.
- Q9 (owner): should the record also be kept per repo, so a model that does well on one codebase is offered more there?
- Q10 (lead): should the final check of helper output always be a Sonnet review, or may the lead check small diffs itself? The savings depend on it.
- Q20 (lead, Pending): the worker's defaults for skills and subagents, and the MCP filter mechanism (section 10.4).
- Q21 (lead, Pending): the recorded model ids or the aliases `sonnet` and `haiku` for the key's models.
- Q22 (lead): confirm `--helper-go <variable name>` as the way a user without OpenCode reaches the Go step, parallel to `--helper-key`.

Closed:

- Q3 (owner): no allow-list and no deny-list. Any provider and model the user configures is allowed. The built-in table only feeds a one-line data-terms note.
- Q7 (lead): the readings in section 7 are agreed.
- Q11 (owner): the earlier "never models that train on data" rule is dropped. The user's choice stands, with the disclaimer in the README and the helper page.
- Q12 (owner): the Regions ruling (Europe and US, no DeepSeek) governs only the defaults Anthology ships.
- Q13 (owner): no required minimum. The helper works with a key, Go, both or neither.
- Q14 and Q15 (owner): no organization logic and no plan-credit linking. It is just an Anthropic API key.
- Q16 (lead): a credit or cap stop only reports. The lead then applies the same rule as for Go quota out: wait if other work can proceed, Claude plan Sonnet only if blocked or urgent.
- Q17 (lead): the both-configured defaults of section 2.
- Q19 (owner): the gateway or router for Go. Closed by measurement: Claude Code reaches Go directly, so there is none.
- The engine (owner): Claude Code itself, headless, with the user's own MCP servers, skills, agents and Anthology guard. One engine serves both the Anthropic key and Go. OpenCode is the optional alternative, and fx is skipped for now.

## Phasing

0. Evaluation, already running: confirms the defaults, the cost or allowance per request and the 70 percent bar on real jobs. Nothing ships before it reports.
1. The no-key spike on the Claude Code engine (section 10.2), a separate task. It settles whether the guard fires in the headless worker.
2. The binary: the switch key, the engine interface, role validation, the data-terms table, the preflight, the guard and `helper run` with the Claude Code engine on the Anthropic key and on Go, with the filter, the proxy, the caps and the usage reads. Then the setup step, the session-start line and the docs. The docs ship with the feature, not after it. The order inside this phase follows the research on the worker's placement (Q18) and on reusing the user's MCP servers and plugins.
3. The OpenCode engine, optional, with its container and permission list. It waits for a reason to build it and is not on the path to shipping.
4. P1: the weekly report, the record's offers, the secret scan and the status pane.

Release steps once built, from the project map: a change to the `anthology-cli` graph needs a bin tag and `lock write`; the plugin folder change needs a `plugin.json` bump above its latest tag and a changelog fragment; the setup and session-start goldens are re-blessed; the new page goes in `DOC_PAGES` and the docs guard; the PR body carries the map line for the new subcommand and the new switch. No agent is added, so the roster, `BUDGET` and routing-guide checks stay as they are.
