# Helper: an optional extra worker on Claude Code, through OpenCode

Status: approved direction (owner, 2026-12-05); design for planning. Choices marked "lead's call" were made by the lead and are open to the owner's veto. Items marked "planner's proposal" are this document's own suggestions and need a yes. Parts marked "Pending" wait on a decision or on research, and the builder does not start on them.

The file name still says OpenCode because the first design used OpenCode as the engine. The owner then made Claude Code itself the engine. It reaches models through one OpenCode key on two endpoints: the Console endpoint, where the owner's own Anthropic key is attached (bring your own key), and the Go endpoint. OpenCode stays an optional alternative engine.

## The goal

This is the owner's goal for the feature, and every choice below answers to it. The user is on a Claude plan with usage limits. The helper exists to keep those limits for work that needs Claude, without lowering the quality of what ships. Work that does not need Claude-level judgment goes to a helper that runs on the user's own key (Haiku 5.5 by default) or, for the cheapest bulk jobs, on models in the user's OpenCode Go plan, so none of it draws on the Claude plan login. Claude (Opus and Sonnet) still plans, makes the design calls, does the first reviews and the security reviews, and checks helper output before it merges.

## Why

Claude usage is the scarce resource in an Anthology session. The session audit of 2026-12-01 to 2026-12-04 (four projects, 12.2 billion tokens) put 78 percent of the tokens on Sonnet, mostly its builder agents, and 21 percent on Opus. The lead is always Opus: 11 percent of tokens and about 27 percent of cost. Cache reads were 97 percent of all tokens, so each long turn re-reads a large context. About 35 percent of the lead's messages ran only mechanical commands. Haiku held 0.6 percent of tokens, and the scout agent was spawned twice in 620 lead spawns.

Several kinds of work in that usage do not need Claude-level judgment:

- Bulk changes from a clear spec with tests: codemods, tests written from a spec, ports, boilerplate.
- Large read-only digests of a codebase, code lookups and searches.
- Summaries of long logs or test output.
- First drafts of docs and PR bodies from a diff.

Some of this is Sonnet work that could move. Some is the lead reading bulk text in its own context, which is the most expensive place to read it. Because Haiku was 0.6 percent of tokens in the audit, the saving in the Haiku-level kinds comes from keeping bulk text out of the lead's context, not from replacing Haiku runs. In-session Haiku subagents share the Claude plan login and count against its limits, which is the reason the owner wants Haiku-tier work run as a helper job on the user's own key (see the owner's latest decision).

Some users have an OpenCode key with their own Anthropic key attached in OpenCode Console (bring your own key), and some also pay for an OpenCode Go plan, which has its own allowance and a set of open-weight models. The feature lets the Claude Code lead hand these jobs to a worker that is itself Claude Code, run headless on the key's Console endpoint or on Go. Because the worker is Claude Code, it uses the same MCP servers (with their sign-ins), plugins, skills, agents and Anthology guard as the user's own setup, so there is one source of connections and nothing to copy. Opus, Sonnet and Haiku keep their roles.

### The model evidence is mixed

On Terminal-Bench 4.1 (Snorkel leaderboard, error bars about 3 to 4 points) Sonnet 5.5 scores 63.9, Kimi K3.1 Pro 59.7, GLM-5.4 44.2, Haiku 5.5 40.0, Hy4 37.9 and GLM-5.3-Flash 37.0. At list price Haiku 5.5 costs 0.10 USD per million input tokens, so an everyday open-weight helper model is no better and no cheaper per token than Haiku. What the helper adds is spend that does not draw on the Claude plan limits: the user's own key for Haiku 5.5 (the default), and the Go plan for the cheapest bulk jobs and, for the harder-jobs model, quality close to Sonnet on bulk work. If the running evaluation does not support the Go part, that part does not ship; the Haiku-on-key part rests on the measurements below.

### The Go allowance is one shared pool

The models do not draw on it equally. Each model's monthly figure on the Go page is what a month buys if you use only that model, so an expensive model burns the pool much faster. From the plan's estimated requests per 5 hours (GLM-5.3-Flash 6,320, Hy4 2,710, Kimi K3.1 Pro 588, GLM-5.4 198), one Hy4 request costs about 2.3 Flash requests, one Kimi K3.1 Pro request about 11 and one GLM-5.4 request about 32. The windows are 20 percent of the month for 5 hours and 50 percent for a week. The model choice is therefore also a budget choice. A helper that used the strongest model for everything would empty the pool in days and leave nothing for the user's own work on Go. These ratios come from estimates, so the evaluation measures the real allowance per request before the defaults are final.

### Who it is for and the jobs

- A developer on a Claude plan who has an OpenCode key with their own Anthropic key attached (and, optionally, an OpenCode Go plan) and wants Haiku-tier and bulk, spec-driven work off the Claude plan's limits, so Opus and Sonnet stay available for design and review.
- The same developer, who needs a lookup, a digest or a summary of a long log and does not want that reading to fill the lead's context.
- A developer whose repo work needs the MCP servers, skills and agents already set up in Claude Code, and who does not want to configure them a second time for a helper.

Users with neither an OpenCode key on the Console endpoint nor a Go plan are not served and see no change.

### Evidence we have and evidence we lack

We have the cost audit above, the OpenCode Go plan and model research of 2026-12-05, the OpenCode V2 headless-flag research of the same day, the research on Anthropic API keys as a helper engine, the research on Claude Code as the helper engine (MCP and OAuth reuse, Go direct, writes and containers, measured on `claude` 2.1.332), the research on fx and the Claude 5.5 tier evidence. We have no user research. The requests for the researcher are under Open questions: how much of the audited usage was work the helper could take, and whether users with a Go plan want this.

One fact is measured: headless `claude -p` 2.1.332 reaches OpenCode Go directly, with no proxy and no gateway. The run used `ANTHROPIC_BASE_URL` set to `https://opencode.ai/inference/go/anthropic`, `ANTHROPIC_AUTH_TOKEN` set to the OpenCode key, `ANTHROPIC_API_KEY` and `CLAUDE_CODE_OAUTH_TOKEN` unset, and `--model glm-5.3-flash`. A plain reply and a Read tool call both worked, in 2 turns. Go's docs list Claude Code as a validated client, and Go accepts Claude Code's built-in session header ([Go docs, "Where can I use it"](https://opencode.ai/docs/console/go/)). Claude Code prints `unrecognized_model` for a Go model name, and its `total_cost_usd` is only a guess for a model it does not know, so the real Go cost is read from `https://opencode.ai/inference/go/v1/usage`. Go also serves a native Anthropic Messages path for some models and translates the rest, so the Anthropic-style endpoint works for the GLM models used here.

A second measurement, from direct calls to the OpenCode API with the owner's Anthropic key attached to OpenCode Console (bring your own key):

- `https://opencode.ai/inference/anthropic/v1/messages` serves `claude-haiku-5-5` and `claude-sonnet-5-5` (the second is also accepted as `console-anthropic/claude-sonnet-5-5`), and the response carries `usage.opencode.billing_source` of `byok`.
- Headless `claude -p --model claude-haiku-5-5` worked with `ANTHROPIC_BASE_URL` set to `https://opencode.ai/inference/anthropic` and `ANTHROPIC_AUTH_TOKEN` set to the OpenCode key, from a clean config directory. That was before the owner added a second key connection.
- With two key connections, measured later the same day on the same endpoint: `console-anthropic/claude-haiku-5-5`, `console-anthropic-icloud/claude-haiku-5-5` and `console-anthropic-icloud/claude-sonnet-5-5` all answer with billing `byok`. The unprefixed `claude-haiku-5-5` now returns 403 "Model access is disabled", so the provider prefix is required once a second connection exists.
- `claude -p --model console-anthropic/claude-haiku-5-5` works with `ANTHROPIC_SMALL_FAST_MODEL` set to the same prefixed id and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`. The same run on `console-anthropic-icloud/...` fails with "Credit balance is too low", while a 6k-token curl on that id works, so the cause is probably that key account's credit or limits. The response's `usage.opencode.list_cost` is the cost figure, and Console marks it `estimated: true`.
- The Go address `/inference/go` refuses Sonnet ("isn't included in OpenCode Go"). Go's own `claude-haiku-5-5` bills the Go allowance at 4 times list (list 0.0000037 USD, allowance 0.0000148 USD for a call of 17 tokens in and 4 out).
- The owner's own-key setting in OpenCode does not change what the Go endpoint bills.

The owner ruled that no Claude model is used through Go, so Go's Haiku is measured and not used. Sections 2 and 10.3 use these facts.

One earlier measurement was wrong and stays withdrawn: that the owner's Anthropic API key works with headless `claude -p` using the key itself. That run went through an inherited gateway base URL and token. Retested with a clean config directory and no gateway, the init event shows `apiKeySource` of `none` and the run ends "Not logged in", because the key's organization blocks Claude Code. What works is different: the key is attached in OpenCode Console, and Claude Code calls OpenCode's Console endpoint with an OpenCode key, never with the Anthropic key. The owner approved that use (decisions log).

## Decisions

This log is kept in order. Where a later decision replaces an earlier one, the earlier line says so and stays.

### The owner's decisions (2026-12-05)

- Opus, Sonnet and Haiku stay. The helper is an extra worker the Claude Code lead hands suitable jobs. (The first version said the worker is OpenCode; superseded by the engine decision below.)
- First ruling: it requires the OpenCode Go plan at minimum, checked with `opencode models` listing `opencode-go/*`. Superseded later the same day by the Q13 answer below.
- No single hard-coded model. The user configures a set of models by role: everyday jobs, harder jobs and large read-only digests, and a backup for when the default model is down. Defaults, to be confirmed by the running evaluation: GLM-5.3-Flash, Kimi K3.1 Pro, GLM-5.4 (the lead has since changed the backup default; see the lead's calls).
- Regions stay Europe and US. DeepSeek is out for now (the lead's ruling, on the owner's behalf). See the later decision below: this now governs only the defaults Anthology ships.
- A per-repo switch, off by default: `"helper": true` in `.claude/anthology.json`, honored only in repos approved in `/anthology:setup`. The model roles live in Anthology's own user state, written by setup (never in Claude Code's settings).
- The README and the docs give users setup and usage instructions.
- All Go models draw from one shared allowance, and each model's credit is what a month buys if only that model is used, so expensive models burn the shared pool much faster. One GLM-5.4 request is about 32 GLM-5.3-Flash requests, and one Kimi request about 11. The design has to account for that.
- The main session is the largest Claude cost, and running it on Sonnet saves the most. That is the user's choice; the docs say so.
- Changed later the same day: the owner dropped the rule that models that train on user data are never allowed, and with it any allow-list or block. Any provider and model the user configures is allowed, including free "Contributor" ones. Anthology's shipped defaults stay the measured picks from the evaluation. Setup may show a one-line note of a provider's data terms where they are known, and it blocks nothing.
- The README and the helper docs page must carry a disclaimer in plain words, for example: "You choose the providers and models the helper uses. Their pricing, limits and data terms (including whether they keep or train on what you send) are between you and that provider; Anthology's authors take no responsibility for them." The builder may reword it, but the text must keep all four points: the user chooses, the terms in question are pricing, limits and data terms including keeping and training, they are between the user and the provider, and Anthology's authors take no responsibility.
- Q13, answered by the owner: there is no required minimum. The helper is optional and works with whatever the user configures, and with nothing configured nothing changes. "Go required" no longer applies as a rule; the helper simply needs a source: an OpenCode key on the Console endpoint (the owner's own Anthropic key attached) or a Go plan (see the latest owner decisions below).
- Superseded: the owner asked for the helper to run on official Anthropic API keys too (one key, no pool, the latest Sonnet and Haiku, a stop when credit or cap runs out, no organization logic or plan-credit linking per Q14 and Q15). The owner later dropped the whole key path, below.
- The engine decision (latest): the helper engine is Claude Code itself, run headless as `claude -p` or the Agent SDK. The helper then uses the same MCP servers, skills, agents and Anthology guard as the user's Claude setup: one source of connections, no copying. The owner left the how to the lead.
- The Anthropic key and Claude Code (the owner's statement, confirmed by the correction above): the key's organization blocks Claude Code. The lead's ruling follows: no workaround, so no `apiKeyHelper` and no passing the Anthropic key to Claude Code as an auth token, because that would route around a block. (The owner's later approval of the OpenCode Console route below is a different path: the Anthropic key stays attached in OpenCode Console, and Claude Code authenticates with an OpenCode key.)
- Superseded by the next two lines: the key path is dropped, and the helper is OpenCode Go only, through Claude Code. (`--helper-key`, the key run mode and the key's model ids and aliases stay gone: the key is now reached through OpenCode Console, not by a run mode of our own.)
- Owner decision, replacing "Go only": the owner attached their Anthropic key to OpenCode Console with bring-your-own-key ($200 a month on that key) and approved using it from the helper. They do not want Haiku from the Claude plan login. Measured the same day with the same OpenCode key: the Console endpoint `https://opencode.ai/inference/anthropic` serves `claude-haiku-5-5` and `claude-sonnet-5-5`, billed as `byok`, and headless `claude -p --model claude-haiku-5-5` works against it from a clean config directory (Evidence). The Anthropic key itself is still never passed to Claude Code.
- Owner decision (hard rule): no Claude model is ever used through OpenCode Go. Every Claude model the helper uses (Haiku, Sonnet, any future one) goes only through the Console bring-your-own-key address `https://opencode.ai/inference/anthropic` (billing `byok`). The Go endpoint serves only non-Claude models. A helper run that pairs the Go endpoint with a `claude-*` model id is refused before launch, and a test covers it. Go's own Haiku (billed at 4 times list to the Go allowance) is not used.
- Owner decision, the helper becomes the Haiku tier: clear-spec work that the tier rules give to Haiku runs as a helper job on the key, not as an in-session Haiku subagent, because in-session subagents share the plan login. Until the helper ships, nothing changes.
- Owner decision, endpoints: two endpoints, one OpenCode key. "console" (`/inference/anthropic`, the owner's own key or keys): the default helper model is Haiku 5.5 (`claude-haiku-5-5`, run as `<provider id>/claude-haiku-5-5`), and `claude-sonnet-5-5` is a fallback used only when the Claude plan's limits are out (the cap on it was removed by the no-budgets ruling below). "go" (`/inference/go/anthropic`): Go models are optional, for the cheapest bulk jobs, with defaults from the evaluation.
- Owner decision, responsibility: the README's responsibility line covers the user's own key and its terms.
- Owner decision, key connections are settings (latest): bring-your-own-key provider ids are settings and never hardcoded, because the owner now has two Console key connections and the ids change when keys are added.
  - The config holds an ordered list of key connections. Each entry has a provider id (for example `console-anthropic`), a label and an enabled flag (the monthly cap in USD this entry first had was removed by the no-budgets ruling below). Model settings are written as role to model name, and the helper builds `<provider id>/<model>` at run time.
  - Every run sets `--model`, `ANTHROPIC_SMALL_FAST_MODEL` and the `ANTHROPIC_DEFAULT_*_MODEL` aliases to the prefixed id, plus `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, so no side call goes out unprefixed.
  - Setup runs a tiny check call per connection. On "Credit balance is too low", a 401 or 403 or "Model access is disabled", the helper moves to the next connection in the list, records the failure, and finally falls back to Go (non-Claude models) and then the plan. The same mechanism covers a later key pool.
  - A setup command lists or refreshes the provider ids: read from Console if it has an endpoint that lists connections, otherwise the user types the id. The docs say where Console shows the id.
  - Per-connection spend is kept in Anthology's own state, from `usage.opencode.list_cost`, which Console marks as an estimate. Since the no-budgets ruling it is for reporting only.
- Owner decision, no budgets (latest, replaces the caps and the budget guard): budgets cause failures in the middle of work. Removed: the per-connection monthly caps (the 90 percent, 180 USD default), the Sonnet sub-cap, any `--max-budget-usd`, and any `--max-turns` cap on helper runs. The only stops are the provider's own limits. On "Credit balance is too low", a 401 or 403, or a quota error, the helper fails over to the next connection, then Go (non-Claude models), then the plan. Per-connection spend tracking stays, for reporting only, and never stops a run. Q26 (the cap default) is superseded by this ruling.
- The add-on rule (owner, latest): the helper is an add-on and must never change the user's own Claude Code setup or login. It writes nothing to user or project settings, `~/.claude.json` auth, the keychain login or the provider choice. All OpenCode wiring (either endpoint) is per run, held for that process alone. The user's normal `claude` sessions keep their own login and settings untouched. `npx @opencode/console setup claude-code` is never used (see Approaches considered).

### The lead's design calls (2026-12-05)

Round 1:

1. The helper is a deterministic subcommand of the Rust binary, `anthology helper run`, not an agent. It creates the worktree (or uses the one it is given), runs the engine with the role's model, parses the events, checks that the diff stays in scope, runs the stated test command, commits through git so Anthology's commit rules apply, records cost and pass or fail, and prints a short JSON result. The lead starts it as a background shell command and reads only the result, so a job costs close to no Claude tokens. This replaces the first version of the design, a small Haiku wrapper agent (`anthology:helper`), which stays as an alternative for a job that needs a judgment the command cannot make. (Round 1 also named OpenCode as the engine and a container as the run place; later rounds change both.)
2. This differs from the approach the owner rejected, where the lead ran raw `opencode run` and trimmed its output. The command owns isolation, checks and the commit. The lead sees none of the engine's output.
3. Job types: bulk writing from a spec with tests, and read-only work. Read-only work covers large digests, code lookups and searches, summaries of long logs or test output, and first drafts of docs and PR bodies from a diff. Not: design, reviews, UI, security-sensitive work, anything with credentials or the web.
4. Quality guard: Claude (Opus or Sonnet) keeps planning, design calls, first reviews, security reviews and the final check of helper output before it merges. Tests decide pass or fail on written code. The helper never reviews its own work.
5. Routing: the routing guide gains one line only when the helper is on. Session start adds it, so users without the helper pay nothing.
6. Each role defaults to the cheapest model that can do its jobs. Everyday stays GLM-5.3-Flash. The backup for a down default becomes Hy4 (similar ability to Flash, about 2.3 times the allowance per request, a different vendor), not GLM-5.4.
7. Superseded (no budgets, Q28): the harder-jobs model (Kimi K3.1 Pro) gets a hard budget share, by default about 15 percent of the monthly allowance. After that, its jobs go to Sonnet.
8. Superseded (no budgets, Q28): before each job the command reads Go usage. When the 5-hour window (20 percent of the month) or the weekly window (50 percent) is near full, it does not start the job.
9. When the Go allowance is out, the default is to wait for the window reset if the lead has other work. Sonnet takes the job only when everything is blocked on it or the job is marked urgent. The user can configure this.
10. The user's helper settings (Anthology's own state) hold, for each role, the model and the quota behavior (the budget share was removed, Q28).
11. A per-model record stores pass or fail and the allowance used per passed task, so a model can be offered harder jobs over time and the defaults follow measured cost.
12. A weekly measurement: Claude tokens by model, the share of jobs the helper did, and fix-round counts as a quality signal.
13. The quota guard never enables Extra Usage.
14. Every default stays provisional until the evaluation measures the real allowance per request.

Round 1, answering the review of the design:

15. Commit checks: the command runs the same attribution and privacy checks in-process before it commits, by reusing the binary's existing guard code and not a copy, and refuses to commit when a check fails.
16. The lead first called for a built-in allow-list of models that OpenCode's privacy table marks "no training, 0-day retention". The owner superseded that: there is no allow-list and no block. Any provider and model the user configures runs. The shipped defaults are the evaluation's measured picks, and setup may show a one-line data-terms note from a built-in table, refreshed at each release (section 2).
17. Hy4 hosting stays a blocking question. The evaluation and a docs check settle it. If it is unconfirmed, the backup default is GLM-5.3-Flash retried once, then Sonnet.
18. The fallback rules of section 7 are agreed as written, and "near full" meant 90 percent of a window (superseded: the near-full check was removed, Q28).
19. The 70 percent first-run green target is a placeholder. The evaluation sets the real number.
20. `anthology helper report` is in, as the weekly measurement.

Round 2, answering the owner's request for Anthropic API keys. The key path was dropped later (owner), so most of this round is superseded; the safety calls 23 to 25 still apply to the OpenCode key:

21. Superseded: the API key engine was an `anthropic-api` provider path through OpenCode.
22. OpenClaw was considered and rejected: it is a chat assistant with a gateway daemon, not a repo worker.
23. The helper never uses a Claude plan login.
24. Safety: a credential-injecting proxy where possible, so the worker never sees the key; a per-run budget cap; and cost read from a trusted source.
25. Keys live only in `~/.config/anthology/<name>.env`, mode 600, and Anthology's own guard refuses reads of the helper key path (superseded: setup no longer adds a `Read` deny to Claude Code's settings, see the lead's ruling in round 7).
26. Superseded: show remaining credit for the key. (Go's own usage is read instead, section 7.)
27. Superseded: the both-configured defaults for a key and Go, and the key-only defaults.

The lead's earlier key-pool design (named profiles, a project or job mapping, failover on 401 or 5xx, a 429 rule for separate organizations, workspace ids and a plan-credit docs note) was withdrawn when the owner answered Q13 to Q15.

Round 3, answering the owner's engine decision:

28. The engine is Claude Code itself, spawned by `anthology helper run` as headless `claude -p` or the Agent SDK. The same MCP servers, skills, agents and Anthology guard apply, with no copy of any of them (section 10.2).
29. The helper run never uses the plan login (section 10.3).
30. Each job gets a filtered subset of MCP servers and tools, read-only where possible (section 10.4).
31. Tests and the diff decide. Failures escalate to Sonnet on the plan, by the existing rule in section 7.
32. OpenCode is an optional alternative engine behind the same engine interface, not the default (section 10.5).
33. A second engine, fx from Vercel Labs, was under research and is skipped for now: no cost reporting, probably no prompt caching on the Anthropic path, Go not validated against it, a 0.0.x release history that changes often, and its own MCP file and OAuth login, which would mean a second sign-in. The engine slot stays pluggable (section 10.6).

Round 4, after the measurement that Claude Code reaches Go directly:

34. One engine, Claude Code, reaches Go directly. The gateway or router question (Q19) is closed: there is none.
35. Claude Code prints `unrecognized_model` for Go model names, and its `total_cost_usd` is a guess for models it does not know. For Go jobs the real cost is read from `https://opencode.ai/inference/go/v1/usage`, before and after the run (section 10.7).
36. Helper transcripts are not kept. The run uses `--no-session-persistence`, so none are written (section 10.2).
37. The OpenCode key lives in `~/.config/anthology/<name>.env`, mode 600, and Anthology's guard refuses reads of it. (Superseded in part: the explicit `--helper-go <variable name>` option, planner's proposal Q22, is closed as moot. Setup finds the Go step from the OpenCode key file, section 3.)

Round 5, the correction and the engine research:

38. The earlier result that the Anthropic key works with `claude -p` is withdrawn (see Evidence). The ruling is no workaround: no `apiKeyHelper`, and no passing the key as an auth token.
39. (Widened in round 8: Go is one of two endpoints.) The Claude Code helper engine uses OpenCode Go, reached directly with `ANTHROPIC_BASE_URL=https://opencode.ai/inference/go/anthropic` and `ANTHROPIC_AUTH_TOKEN` set to the OpenCode key. Both are applied through `--settings` env and never through the shell environment, because the user's settings env overrides the shell env (section 10.3).
40. The Anthropic-key path was put to the owner as one question (Q23). The owner first dropped it, then (round 8) approved it through OpenCode Console bring-your-own-key, so Q23 is closed and the key path is back on the Console endpoint.
41. From the engine research, the worker runs in the user's default config directory so MCP sign-ins, plugins and guard hooks load. It uses `--strict-mcp-config --mcp-config <subset>` and `--allowedTools mcp__<server>__<tool>` per job, never `--bare` and never `--setting-sources project,local`. It uses `--permission-mode dontAsk`, `--no-session-persistence` and `ENABLE_TOOL_SEARCH=true` (and, after the no-budgets ruling, no `--max-turns`), and aborts when the init event's `apiKeySource` or `model` is unexpected (section 10.2 and 10.4).
42. The worker runs on the host for jobs that need OAuth MCP servers, and in a container for untrusted repos (section 10.4).

Round 6, after the owner's rulings on the key and the add-on rule:

43. The helper never changes the user's own Claude Code setup or login (the add-on rule, section 10.3). Go wiring lives in the run's `--settings` env, for that process only. No write to user or project settings, `~/.claude.json` auth, the keychain login or the provider choice. After a run those are unchanged, and a test shows it.
44. `npx @opencode/console setup claude-code` is rejected as a way to wire Go: it rewrites the whole Claude Code config to a Console workspace and adds policy hooks (Approaches considered, 11).
45. Q21 and Q22 are closed as moot, and Q23 as decided.
46. Superseded in round 8: Haiku 5.5 on Go was to be selectable at about 4 times list. The owner ruled no Claude model goes through Go; Haiku and Sonnet run only on the Console endpoint.

Round 7, the lead's ruling on setup and Claude Code's permissions:

47. Ruling (lead): setup writes no `Read` deny and no allow entry into Claude Code's permission settings, even as confirmed diffs. Why: the owner said nothing in their Claude Code setup changes. Cost if wrong: a user who wants the lead to start `anthology helper run` with no permission prompt must add the allow entry by hand (or the guard's own permission classifier must allow it, a builder item), and a Claude Code `Read` deny would have been a second layer over the key file that the guard alone now provides. Instead, Anthology's own guard (`guard.sh` and `anthology guard`) refuses reads of the helper key path, and the helper run's own allow and deny rules go in its per-run `--settings` JSON.

Round 8, the design changes that follow the owner's key and endpoint decisions (the owner's decisions are in the owner's list above):

48. Two endpoints, one OpenCode key, named in the user's helper settings: `console` (`https://opencode.ai/inference/anthropic`, the owner's own Anthropic key attached in OpenCode Console, billing `byok`) and `go` (`https://opencode.ai/inference/go/anthropic`, the Go plan, billing the Go allowance). Every role names an endpoint and a model (section 2).
49. A pairing guard in the command: a role's endpoint and model must agree. `go` with a `claude-*` model id, and `console` with a model id that is not a Claude one, are refused before launch (section 5, step 3), and tests cover both.
50. The default helper model is `claude-haiku-5-5` on `console`. `claude-sonnet-5-5` on `console` is a fallback used only when the Claude plan's limits are out, never ahead of the plan otherwise. Go models are optional, for the cheapest bulk jobs, with defaults from the evaluation.
51. The helper is the Haiku tier. The tier rules and the one session-start line send clear-spec work that the tiers give to Haiku to `anthology helper run` on the key, not to an in-session Haiku subagent, because those share the plan login. The Haiku agent stays in the roster for users without the helper, and no agent is added. Until the helper ships, nothing changes.
52. Superseded by the owner's no-budgets ruling: the budget guard on key spend (a monthly cap per connection, 90 percent of the stated amount, and the Sonnet sub-cap, Q26) is gone. What stays is spend tracking for reporting: the command sums the `usage.opencode.list_cost` of each run per connection in Anthology's own user state (an estimate, as Console marks it), or reads a Console usage endpoint if one exists. A connection that the provider refuses is skipped, the helper moves to the next enabled connection, and when all fail the order is Go, then the plan (section 7).
53. Setup, the add-on rule and the guard-based key-file protection stay as ruled (rounds 6 and 7). The Anthropic key never reaches Claude Code or Anthology: only the OpenCode key does, in the same key file.
54. Terms risk, settled by the owner (Q25, decided 2026-12-05): the key's organization blocks Claude Code directly. The route here calls OpenCode's endpoint with an OpenCode key, and the owner approved it knowing that, and said provider terms are the user's responsibility (the README line). The risk stays on record: the organization could still treat Claude Code traffic on that key as a breach. Cost if wrong: the key could be suspended, and the helper falls back to the next connection, then Go, then the plan.

Round 9, the design that follows the owner's decision on key connections:

55. Provider ids are data. No provider id, label or `console-anthropic` string appears in the command's code or the shipped defaults. The shipped default for a role's model is the bare name (`claude-haiku-5-5`), and the prefix comes from the connection the command is using. A test greps the code for a hardcoded provider id.
56. The ordered list is the failover order. The command uses the first enabled connection that passes its last check, and a failure moves it to the next. A connection with a failure is marked in Anthology's state until the user re-checks it, so the command does not retry a dead connection on every job.
57. Why every run pins the prefixed id on the side models too: `ANTHROPIC_SMALL_FAST_MODEL` and the `ANTHROPIC_DEFAULT_*_MODEL` aliases are what Claude Code uses for its background calls, and an unprefixed id returns 403 once a second connection exists. `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1` removes calls the helper does not need. Cost if wrong: a single unprefixed side call fails the run or bills the wrong connection.
58. The setup check call is a tiny request (a one-token reply) per enabled connection, so it costs almost nothing. It is the only call setup makes with the key.

## Goals

- A user with an OpenCode key (the Console route, with their own Anthropic key attached) or a Go plan can turn the helper on for one repo with one setup run and use it without changing how they work with the lead.
- Haiku-tier work runs as a helper job on the user's own key, not as an in-session Haiku subagent on the plan login, and a run is never stopped by a budget of ours: only the provider's own limits stop it, and the helper then fails over to the next connection, Go and the plan.
- Eligible jobs run on the user's key or Go allowance, so Claude limits go to planning, design and review. A weekly measurement shows the Claude tokens by model and the share of jobs the helper did.
- The worker is Claude Code, so it reuses the user's MCP servers and their sign-ins, plugins, skills, agents and Anthology guard, with nothing copied or maintained twice.
- Quality does not drop: written code passes its tests and a Claude check before merge, and the fix-round count on helper work is no worse than on comparable Claude work.
- Read-only results come back as a file, and the lead reads parts of it, so bulk text stays out of the lead's context.
- A job that fails costs at most one extra Sonnet run, and the lead gets the failure log as a file path.
- The helper spends the shared Go allowance in proportion to the job: cheap models for everyday work, a capped share for the expensive one, and a stop before a window runs out.
- A job runs only on a model the user configured, never on one a repo names or one an engine picks on its own.
- A job reaches only the MCP servers and tools its brief names, and the OpenCode key never reaches the model, the repo, a log or a report.
- The helper is an add-on: the user's own Claude Code setup and login stay exactly as they were, and the user's normal `claude` sessions keep their own login and settings.
- A user who does not have or want the helper sees no change in behavior, output or cost.

## Non-goals

- Replacing or retiring Opus, Sonnet or Haiku, or changing what they do. The helper adds capacity; it does not reorganize the roster, and no agent is added.
- Design work, reviews, UI work, security-sensitive work and anything with credentials or web access. Those need judgment or reach that the helper does not get.
- Choosing the main session's model for the user. Anthology only tells the user where the Claude usage goes.
- Installing Claude Code or OpenCode, or signing the user in to anything. Anthology only detects them.
- Copying the user's MCP servers, plugins, skills or agents into an Anthology config. The worker reads the user's own setup.
- Handing the Anthropic key itself to Claude Code or to Anthology. The key's organization blocks Claude Code, so no `--helper-key`, no `apiKeyHelper` and no Anthropic key passed as an auth token. The key stays attached in OpenCode Console, and the helper only holds an OpenCode key.
- Any Claude model through OpenCode Go. Claude models run only on the Console endpoint (the owner's rule).
- Changing the user's own Claude Code setup, login or provider choice. The helper is an add-on (the add-on rule below and section 10.3).
- A general OpenCode integration (the alternative engine): no interactive OpenCode, no `opencode serve`, no OpenCode plugins, skills or MCP servers. One narrow job runner.
- Telemetry. The record and the weekly measurement stay on the user's machine.
- Judging or blocking a provider or model. Anthology does not police data terms, pricing or regions: the user chooses, setup shows a one-line note where the terms are known, and the disclaimer says the rest is between the user and the provider. Anthology's shipped defaults still come from the evaluation and stay in Europe and US regions, with no DeepSeek default.
- Reading or limiting the usage of providers other than OpenCode. Spend on the OpenCode key and the Go allowance is reported, never limited.
- Using a Claude plan login, a plan's OAuth token or a setup token anywhere in the helper, even when it would be cheaper.
- Any minimum the user must have beyond one configured source. The helper is optional.

## Anti-goals (a failure even if it works)

- A job running on a model the user did not configure, including a silent fallback by an engine to another model or a free one.
- Spending beyond the Go allowance: Extra Usage turned on, or Console credit billed.
- A run stopped in the middle of work by a budget, turn cap or cost cap of Anthology's own. Only the provider's limits may stop a run.
- A Console bill the user cannot see: spend per connection is tracked and reported (as an estimate), though it never stops a run.
- A run that pairs the Go endpoint with a `claude-*` model, or sends a Claude model anywhere but the Console endpoint.
- A Haiku-tier job running as an in-session Haiku subagent on the plan login while the helper is on and able to take it.
- The user not being told, in the README and the helper page, that provider terms are theirs to check.
- Any helper path that draws on a Claude plan's limits or signs in with a plan.
- The helper changing the user's own Claude Code setup or login, even once or by accident: a write to user or project settings, `~/.claude.json` auth, the keychain login or the provider choice, a leftover OpenCode base URL or token in a settings file, or a user's normal `claude` session that starts talking to OpenCode after a helper run.
- The OpenCode key visible to the worker model, to code a job runs, to a hook or MCP server the run starts, to the repo, to a log, a result or a report, wherever the proxy can be built, or visible in a process listing.
- A run whose init event shows an unexpected `apiKeySource` or model, and continues anyway.
- A run cut off by a check of ours in the middle of a window or month. (The earlier anti-goal about helper jobs draining the shared Go pool is dropped with the budgets; the provider's own limits are the stop, Q28.)
- Helper output merged with no Claude check, or the helper judging its own work.
- A helper job that changes files outside the job's scope, or leaves a commit that skips Anthology's commit rules.
- A job reaching an MCP server, a tool or a path that its brief did not list, because the user's whole setup is available to Claude Code, including servers from the repo's own `.mcp.json`.
- Secrets, `.env` files or credentials reaching the model.
- A cloned repo turning the helper on, picking models, engines or tool lists.
- Prompt text, setup questions or session-start lines for a user who has no helper.

## User stories

- As a developer on a Claude plan with usage limits, I want Haiku-tier and routine bulk work to run on my own key or my Go allowance, so that my Claude limits last for the work that needs Claude.
- As a developer, I want a run never to be cut off by a budget of the helper's own, and a move to my next connection, then Go, then the plan when the provider refuses one (out of credit, 401 or 403, a quota error), so that a dead key does not stop work. I want a report of what each connection spent.
- As a developer who adds or replaces a key connection in Console, I want to list or refresh the provider ids in a command, so that I do not edit files and no id is baked into the helper.
- As a developer with an OpenCode key or a Go plan, I want setup to offer the helper only when it can work, so that I am never asked about something I cannot use. With neither, I want nothing to change.
- As a developer, I want to turn the helper on for one repo and leave the others alone, so that repos with sensitive code stay on Claude only.
- As a developer, I want the worker to use the MCP servers (with their sign-ins), skills and agents I already set up in Claude Code, so that I configure my connections once.
- As a developer, I want each job to get only the MCP servers and tools it needs, read-only where possible, so that a bulk job cannot reach everything I have connected.
- As a developer, I want to pick which models fill each role, and how much of my Go allowance and my key each may use, so that the helper cannot empty the pool I share with my own work.
- As a developer, I want the lead to hand the helper a codemod or a test-writing job and bring back a committed, green diff that a Claude agent has checked, so that I spend no Sonnet tokens on the writing.
- As a developer, I want a lookup, a digest or a summary of a long log to come back as a file, so that it does not fill the lead's context.
- As a developer, I want a job that hits the Go limit to wait for the reset when other work remains, and to move to Sonnet on the plan when I am blocked, so that I neither stall nor burn Claude limits by default.
- As a developer, I want the helper to run only models I configured and never to bill past my Go allowance, and I want the docs to say plainly that a provider's pricing, limits and data terms are mine to check.
- As a developer, I want the OpenCode key kept out of the worker's reach and out of process listings, so that a prompt injection in a repo cannot read it.
- As a developer, I want a weekly report of my Claude tokens by model, the share of jobs the helper did and the fix rounds on its work, so that I can see whether it pays off and whether quality held.
- As a developer who later removes my OpenCode key, I want the command to say it is unavailable and the lead to carry on with Sonnet.
- As a teammate who cloned the repo, I want the repo file not to switch the helper on for me unless I approved the repo myself.

## Approaches considered

1. The lead calls `opencode run` from Bash and trims the output (the earliest approach). Rejected by the owner: the engine's output still passes through the lead, nothing isolates the run, and nothing checks the diff or controls the commit.
2. A deterministic subcommand, `anthology helper run` (chosen, the lead's call). One command owns the engine run, the checks, the commit and the record, and prints a short result. The lead sees the result only, which is the cheapest in Claude tokens. Every step is mechanical (exit codes, event types, path matching, a test command's exit status), so it can be unit tested, and no model can be talked into skipping a check.
3. A small Haiku wrapper agent that runs the same steps (the first version of the lead's design). It costs Haiku tokens on every job and puts the checks in agent prose that a model must follow. Kept as an alternative for a job that needs judgment the command cannot make, for example turning a loose brief into a list of allowed paths.
4. Engine: OpenCode (the first design). Same container, permission list and results for Go models. A second tool with its own config and its own MCP, skills and agents story, and no access to the user's Claude setup. Now an optional alternative engine.
5. Engine: Claude Code itself, headless `claude -p` or the Agent SDK, reached on Go (chosen, the owner's decision). The worker is the same program as the lead, so it brings the user's MCP servers and their sign-ins, plugins, skills, agents and the Anthology guard, and the turn and permission options and structured result come built in. Its price is that the user's whole setup is within reach, so each job needs a filter (section 10.4), and it must never fall back to the plan login (section 10.3).
6. `opencode serve` plus HTTP calls. More moving parts (a server lifetime, a port, auth on the loopback) for no gain on one-shot jobs. Not chosen.
7. Pointing the lead's own Claude Code session at another provider through an Anthropic-compatible endpoint. It would change the whole session's model instead of adding a worker, and it gives none of the helper's isolation or checks. Not chosen. (The helper's own run does use such an endpoint, section 10.3.)
8. OpenClaw as the engine. Rejected by the lead: it is a self-hosted chat assistant with a gateway daemon and chat channels, not a repo worker, and it also reuses Claude CLI logins and setup tokens, which the helper must never touch.
9. OpenCode's draft `claude-agent` provider, which runs the user's own Claude login through the Agent SDK. Rejected: it would draw on plan limits, which defeats the goal.
10. The Anthropic API key as a helper source. Claude Code is blocked for the owner's key (see Evidence), and the lead ruled out workarounds. The owner dropped the key path.
11. `npx @opencode/console setup claude-code`, which would wire Claude Code to Go for good. Rejected: it rewrites the whole Claude Code config to a Console workspace and adds policy hooks, which changes the user's own setup. The helper wires Go per run with `--settings` env instead (section 10.3).

## Design

### 1. Gates

`anthology helper run` starts a job only when all of these hold:

1. At least one engine passes its own check. There is no required minimum beyond one configured source (the owner's answer to Q13), and with none configured nothing changes.
   - The Claude Code engine passes when the `claude` program is found (the way the release tooling finds it, or `CLAUDE_BIN`) and the OpenCode entry is configured: the name of the variable that holds the OpenCode key, a key file with mode 600, and at least one role set whose endpoint and model pass the pairing guard (section 2). Claude Code being installed is not enough, because the plan login is never a source.
   - The OpenCode engine, optional, passes when OpenCode is installed, `opencode models` lists the roles' models and the roles are set to run on it (section 10.5).
2. The repo is approved in `/anthology:setup` and its `.claude/anthology.json` says `"helper": true`.
3. Docker is installed and running, because the test command runs in a container under the project's Docker rule, and the container worker and the optional OpenCode engine run in one.

Setup checks these when it offers the helper. The command checks them again at each run, because the user can remove a key or edit settings by hand. A gate that fails makes the command print `unavailable` with the reason and do no work; the lead then routes the job to Sonnet.

`helper` is the first switch that is opt-in. The existing switches (`routing_guide`, `delegation`) turn something off with `false` and default on. `anthology switch helper <folder>` answers `on` only for `true` in an approved repo, `ignored` for `true` in an unapproved repo (session start says so, as for the other keys), and `off` otherwise.

### 2. Models by role and the shared allowance

A role names an endpoint (`console` or `go`), an engine and a model. Both endpoints take the same OpenCode key. The roles:

| Role | Endpoint | Used for | Default | Billing and evidence |
|---|---|---|---|---|
| default | console | Haiku-tier work: clear-spec bulk writing, and the read-only jobs | `claude-haiku-5-5` | The user's own key connection (billing `byok`) at list price, no budget of ours (only the provider's limits stop it). Terminal-Bench 4.1 40.0 |
| fallback | console | The work that would go to Sonnet on the plan, when the plan's limits are out | `claude-sonnet-5-5` | The same connections, at list price, which is many times Haiku's (an earlier estimate put a 20-turn job near 0.35 USD on Sonnet against 0.02 USD on Haiku, from list prices). Terminal-Bench 4.1 63.9. Used only when the plan is out, with no cap of ours (the cost is why the lead passes `--plan-out` deliberately) |
| bulk (optional) | go | The cheapest bulk jobs | GLM-5.3-Flash (provisional) | Go allowance. Terminal-Bench 4.1 37.0; Go cap 60 USD a month, about 6,320 requests per 5 hours. 1 Flash request |
| harder (optional) | go | Harder bulk jobs and large digests | Kimi K3.1 Pro (provisional) | Go allowance, about 11 Flash requests. Terminal-Bench 4.1 59.7; cap 60 USD, about 588 requests per 5 hours |
| backup (optional) | go | When the model for the job is down | Hy4, once its hosting is confirmed (Q4) | Go allowance, about 2.3 Flash requests. Terminal-Bench 4.1 37.9; about 2,710 requests per 5 hours |

The Go defaults stay provisional until the evaluation. They come from the evaluation and the user's plan, not from this design, and the Haiku and Sonnet roles are the owner's choice.

The model settings hold a bare model name per role (`claude-haiku-5-5`, `claude-sonnet-5-5`, `glm-5.3-flash`). For a console role the command builds the model id it sends as `<provider id>/<model>`, using the key connection it is running on (section 2, "Key connections", below). For a go role it passes the bare name. The Claude Code engine runs every role directly: the command sets `ANTHROPIC_BASE_URL` to the role's endpoint and passes that id, for example `--model console-anthropic/claude-haiku-5-5` on `console` or `--model glm-5.3-flash` on `go` (both measured, section 10.3). A role can still name the optional OpenCode engine, where the model is `opencode-go/<id>` or the Console equivalent.

Key connections (the owner's decision). The owner has two Console key connections now, and the ids change when keys are added, so no provider id is hardcoded. The config holds an ordered list. Each entry has a provider id (for example `console-anthropic`), a label and an enabled flag (no cap, per the no-budgets ruling). The helper uses the first enabled entry that passed its last check. On "Credit balance is too low", a 401 or 403, or "Model access is disabled", it moves to the next entry, records the failure, and with none left falls to the Go roles and then the plan (section 7). Measured: an unprefixed id stopped working with a 403 once the second connection existed, so the prefix is always required, and the second connection (`console-anthropic-icloud`) failed a `claude -p` run with "Credit balance is too low" while a curl worked, so the check call at setup is a tiny real call and a cheap one.

The pairing rule (the owner's hard rule). Every Claude model goes only through the Console endpoint `https://opencode.ai/inference/anthropic` (billing `byok`), and the Go endpoint serves only non-Claude models. The command refuses before launch any role or run that pairs `go` with a Claude model, and it refuses a `console` role whose model is not a Claude model, because the Console route here exists for the user's own Anthropic key. The match is on the model name, which is the part after the last `/` of the id (so `console-anthropic/claude-sonnet-5-5` and `console-anthropic-icloud/claude-haiku-5-5` both count as Claude, with any provider prefix), and it is case-insensitive and tests a `claude-` prefix, so a prefix, capital letters or a future Claude id cannot slip past it. Sonnet's Go refusal ("isn't included in OpenCode Go") and Go's Haiku at 4 times list are measured, and neither is used. This guard runs at setup, at each run and at a role change, and a test covers each case.

The default role. Haiku 5.5 on `console` is the default helper model. It takes the work the tier rules give to Haiku that has a clear spec, which now runs as a helper job on the key and not as an in-session Haiku subagent (round 8, item 51). Sonnet 5.5 on `console` is the fallback. It runs only when the Claude plan's limits are out, and the lead says so with a flag on the command (planner's proposal: `--plan-out`), because the command never reads the plan's limits. Without the flag the command refuses the fallback role, so no job reaches Sonnet on the key while the plan can take it.

Go roles. A role on `go` is optional and picks the cheapest bulk jobs. Until Hy4's hosting is confirmed in Europe or the US, the backup default is the bulk model retried once. GLM-5.4 (44.2; about 198 requests per 5 hours, about 32 Flash requests per request) is not a default because of its allowance cost. A user can still choose it.

Budgets. The owner ruled no budgets: no cap per connection, no Sonnet sub-cap, no per-run cost ceiling and no turn cap, because a budget stops work in the middle. The lead ruled the same for Go (Q28): no budget share for the harder role and no near-full check before a Go job. The two console roles draw on whichever connection is in use, and only the provider's own limits stop a run, Go's windows and monthly limit included. On a quota error the helper fails over as for connections. Because Go's allowance is shared across models and a model like Kimi K3.1 Pro burns it about 11 times faster than Flash, the Go defaults still come from the evaluation, and the builder rechecks the numbers before they ship.

Which models. The owner's decision: any provider and model the user configures is allowed, including free "Contributor" ones, subject to the pairing rule above. Anthology has no allow-list and no deny-list. The only checks are the pairing rule and that the role's value is a model id the engine can use (for the Console endpoint, a model its Anthropic path serves; for Go on Claude Code, an id from Go's own list; for OpenCode, `opencode models`), so a typo fails at setup and not in the middle of a job. How the ids are listed and checked without OpenCode is left to the builder. Claude Code itself prints `unrecognized_model` for a Go name and does not validate it. A model that is on neither endpoint bills whatever account its provider uses, and the spend reporting and the quota failover in section 7 do not see it.

The command always passes the model explicitly. It never relies on an engine's default, because over a limit an engine can fall back to a model the user never chose.

Shipped defaults and the data-terms note. The defaults in the table are the measured picks from the evaluation, in Europe and US regions, with no DeepSeek default. Setup may show one line about a provider's data terms where Anthology knows them (for example "trains on request data" or "no training, 0-day retention", as OpenCode's own privacy table states them), taken from a small built-in table that is refreshed at each release. The note is information only. It blocks nothing, it asks for no extra confirmation, and a model missing from the table gets no note. The table's wording comes from the provider's published terms, and a disputed claim is left out (OpenCode issue 50357 says the GLM no-training claim has no verifiable mechanism).

The disclaimer. The README and `docs/helper.md` carry the owner's disclaimer, worded as in the owner's decisions above. Setup points to it when it offers the helper.

The roles live in Anthology's own user state, never in the repo and never in Claude Code's settings. A repo that could name its own models could send its code anywhere.

### 3. Setup

A new step at the end of `/anthology:setup`, after project rules and agent choice:

1. Detect what the helper could use, without asking users who have nothing. The step starts when an OpenCode key file exists in `~/.config/anthology/`, or when `opencode models` on the host lists OpenCode models. There is no separate setup option for it (the `--helper-go` proposal, Q22, is closed as moot). With neither, the step says nothing and changes nothing, so a user without an OpenCode key sees no change. The docs explain what the helper works with, how a user without OpenCode creates the key file, and that the user attaches their own Anthropic key in OpenCode Console themselves (Anthology never sees that key).
2. With a key present, ask whether to set up the helper. Check the OpenCode key file (it exists and has mode 600, without reading the value into any output), and build the list of key connections (below), then show the roles with their endpoints and defaults, and the quota behavior (wait, or Sonnet at once). The user can change any role, and the pairing rule applies to what they type. For a model in the built-in table, setup shows the one-line data-terms note beside it.
   - Key connections. Setup gets the provider ids from Console if Console has an endpoint that lists the connections (builder item); otherwise the user types each id, in order, with a label and enabled on. The docs say where Console shows the id. A command lists or refreshes the ids later (planner's proposal: `anthology helper connections`, with `list`, `refresh` and `check`), so a key added in Console later joins the list without editing files.
   - The check call. For each enabled connection setup sends a tiny request (one token out) on `<provider id>/<model>` for the default role's model. A "Credit balance is too low", a 401 or 403 or "Model access is disabled" marks that connection failed with the reason, and setup says so and still lets the user keep it in the list, disabled or enabled. A failed connection is skipped at run time until `check` passes.
3. Show the changes as diffs, like the rest of setup: the roles, shares and quota behavior written to Anthology's own user state (not to Claude Code's settings), and, for the current repo only when it was approved in the memory step, `"helper": true` in `.claude/anthology.json`. Apply them after the single confirmation. These are the only writes. Setup adds no `Read` deny and no allow entry to Claude Code's permission settings (round 7 ruling): the key file is protected by Anthology's own guard, and the helper run's allow and deny rules travel in its per-run `--settings`. Setup never writes an OpenCode base URL or token, a login, an `env` block or a provider choice anywhere in Claude Code's settings (the add-on rule, section 10.3).
4. Say what leaves the machine: the files in the job's scope go to OpenCode and then to the provider of the chosen model (Anthropic for the Console roles, under the user's own key and its terms), under their terms. Say that the helper sets no budget of its own on the key: only the provider's limits stop a run, spend per connection is reported (from the response's estimated list cost, so it can differ from the invoice), and Extra Usage on Go should stay off. Say that Haiku-tier work now runs on the key and not in an in-session Haiku subagent. Say that the defaults were picked for Europe and US regions. Say that the worker is Claude Code, so it can reach the MCP servers a job lists, and that each job lists only what it needs. Say that Anthropic does not support routing Claude Code to non-Claude models through a gateway (section 10.3). Point to the disclaimer in the helper docs.

`/anthology:setup remove` takes out what step 3 wrote to Anthology's user state and deletes the per-model record, which is state and not notes. As with the other repo files, it leaves `.claude/anthology.json` alone, and the file stops mattering once the repo is no longer approved.

### 4. Session start

In an approved repo with `"helper": true` and valid roles, session start adds one line to the project section, after the guide. Draft:

> Helper on: send Haiku-tier work (clear-spec bulk writing with tests; lookups, searches, big digests, summaries of logs or test output, first drafts of docs and PR bodies from a diff) to `anthology helper run` as a background command, not to a Haiku subagent. Name the MCP servers the job needs, or none. Read only its result. Not design, reviews, UI, security work, credentials or the web. Opus or Sonnet checks helper output before merge. On `quota`, wait for `resets_at` while other work remains; on `failed` or `unavailable`, dispatch Sonnet with the log path.

The text is a draft and must fit the 9,000-character session-start budget; the guide's own 4,100-character budget is untouched because the line is not in the guide. In an unapproved repo, session start says the `helper` setting was ignored. In every other repo, nothing is added. Host mode (embedded sessions) adds nothing, like the rest of the guide.

### 5. The command and its run

Planner's proposal for the interface, with flag names left to the builder: `anthology helper run --mode write|read --role default|bulk|harder|fallback [--plan-out] --spec <file> --scope <paths> [--mcp <server names>] [--test <command>] [--timeout <s>] [--urgent] [--folder <path>] [--out <file>]`. The lead writes a spec file, starts the command in the background and reads the result when it exits.

Steps:

1. Preflight (section 1), the pairing guard (section 2) and the budget guards (section 7). Pick the role: `default` (Haiku on the key) unless the lead names `bulk` or `harder` on Go; `fallback` (Sonnet on the key) only with `--plan-out`. The lead chooses the role in the brief.
2. Prepare the folder. A `write` job gets a worktree (created from the base ref, or the one the lead gives) and a branch of its own. A `read` job uses the given folder and gets no tool that writes. Where the command creates worktrees and which base it uses is left to the builder, and it must agree with the `worktree.baseRef` setting that setup writes.
3. Build the run: the engine and model of the role, an explicit environment, a settings file that carries the role's endpoint URL and the OpenCode token (section 10.3), and a check that the endpoint and the model agree (the pairing rule, refused before launch if not), the job's tool and MCP filter (section 10.4), and the caps (section 10.7).
4. Start the engine through the engine interface (section 10.1). Read its first event, the init event, and abort the run before any request if `apiKeySource` or the model is not what the command expects. Then read its events and exit status. A non-zero exit or an error event is a failed job.
5. For `write`: check the diff. It must stay inside the scope. It must not touch `.git`, `.claude/`, `.github/`, `.opencode/`, hook or CI files, or package scripts unless the brief lists them. For a job that does not write tests, any change to a test file fails the job, so a model cannot pass by editing the tests. Then run the test command in a container that mounts only the folder and holds no credential. On a failure, give the model the failure text once and rerun. A second failure ends the job.
6. On green, commit. The command runs `git commit` itself, so the commit carries only the user's own git identity, and the worker has no git. Claude Code's commit rules are PreToolUse hooks on the Bash tool, and a commit made by a subprocess of the binary never passes through them. So the command runs the same attribution and privacy checks in-process on the message and the diff, and refuses the commit if either fails. The builder reuses the existing checks and does not copy them. The command builds the commit message from the spec's title; model text is never used as is.
7. For `read`: write the result to the `--out` file (outside the git tree) and check that it exists, is not empty and is under a size cap.
8. Delete the run's settings file and any MCP subset file, record the outcome (section 8) and print a short JSON result.

The result holds the status (`done`, `failed`, `quota` or `unavailable`), the engine, the model and role, the mode, the worktree path and commit for `write` or the output file for `read`, the test result, the allowance used, `resets_at` when the status is `quota`, and the log path. The exact schema is left to the builder.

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
| A gate fails (no engine passes, no OpenCode key, bad role, no Docker), or the init event shows an unexpected `apiKeySource` or model | Prints `unavailable` with the reason, no work done | The lead dispatches Sonnet |
| A key connection fails: "Credit balance is too low", a 401, 402 or 403, "Model access is disabled", or a quota error | Marks that connection failed (with the reason) in Anthology's state and moves to the next enabled connection in the list, with the same job | When every connection has failed: prints `quota` with reason `credit`, commits nothing. The command then falls to a Go role if one is configured and in budget (one try on it, a Go model for the same job); with none, the lead dispatches Sonnet on the plan |
| The plan's limits are out and the lead names the `fallback` role with `--plan-out` | Runs Sonnet 5.5 on the first usable connection, with no cap of ours | If every connection fails: `quota`, and the lead waits for the reset |
| A pairing rule violation: the `go` endpoint with a `claude-*` model | Prints `unavailable` with the reason, before launch, no request sent | The lead fixes the role, or dispatches Sonnet |
| The role's model is down: the endpoint errors, or no first event arrives within a start window, before any work | Retries once on the backup role (a Go role), or on the bulk role when no backup is set | If that also fails: `unavailable` |
| Tests fail twice | Prints `failed` with the log path, commits nothing | The lead dispatches Sonnet with the log path, on a fresh worktree |
| Stall detection: no event for the stall time (a hung worker), during the job | Stops the worker, prints `failed` with the log path | Same |
| The provider refuses a Go job with a quota error (the 5-hour or weekly window, or the monthly limit), before any work or from an event during it | Prints `quota` with `resets_at` when the error gives one, commits nothing | The lead waits and retries after `resets_at` while it has other work. It dispatches Sonnet only when everything is blocked on the job, or the job was marked `--urgent`. A user setting can make it Sonnet at once. With no `resets_at` (a monthly limit) it dispatches Sonnet. |

The backup applies only when the model is down. A model that wrote code that fails its tests is not down, and the backup gets no second chance at it. A down harder model goes to Sonnet and not to the backup, because the backup has everyday ability and a digest or harder job on it would lower quality. This reads the owner's "backup when the default is down", the lead's "failures escalate to Sonnet" and the lead's wait rule together. The lead agreed to these rules on 2026-12-05.

No budgets on the key (the owner's ruling). The helper sets no monthly cap, no Sonnet sub-cap, no `--max-budget-usd` and no `--max-turns` on a Console run, because a budget makes a run fail in the middle of work. Only the provider's own limits stop a run. On "Credit balance is too low", a 401 or 403, or a quota error, the command fails over to the next enabled connection, then to a configured Go role (non-Claude), then the lead dispatches Sonnet on the plan. Spend tracking stays, for reporting only: the command sums `usage.opencode.list_cost` of each run in Anthology's own user state, per connection and keyed by calendar month (or reads a Console usage endpoint if one exists), and `anthology helper report` shows it. Console marks that figure `estimated: true`, so the sum can differ from the invoice, and it misses spend the user makes outside the helper on the same key. The figure never stops a run.

Go limits (Q28, decided by the lead under the owner's no-budgets rule). There is no budget share for the harder role and no near-full check before a Go job. Go's own 5-hour window, weekly window and monthly limit are the provider's stop, and a quota error from Go fails over as for connections (the table above). The command still reads the Go usage at `https://opencode.ai/inference/go/v1/usage`, with the OpenCode key it already holds, before the job and again after, so the allowance used is recorded per passed task and reported; that figure never starts or stops a job. Claude Code's own cost figure is not used, because it is a guess for models it does not know. Anthology never turns on Extra Usage and calls nothing that does, and setup tells the user to leave it off, because with it on a runaway job bills Console credit. The shape of the usage response, and whether it shows the Extra Usage setting, are left to the builder.

### 8. The per-model record and the weekly measurement

After each job the command records, for the engine, the model and the mode, whether the job passed on the first run, passed after a retry, or failed, and the allowance it used. The record is a small file in the user's Anthology folder, not in the repo. It keeps the last 50 outcomes per model and mode, so old results age out.

The record is what makes the defaults follow measured cost: the allowance per passed task shows when a cheaper model is good enough, or when an expensive one costs more than it saves. It also lets a model be offered harder jobs over time. A model with at least N jobs in a mode and a pass rate of at least P percent may be offered the next level up, for example the everyday model offered a mid-size job. The record never changes the configured roles, never moves a model into a job type the job-fit list excludes, and is never uploaded. N and P are open.

The weekly measurement. Per the lead, `anthology helper report` prints, for the last 7 days:

- Claude tokens by model, from the local session transcripts, using the method of the 2026-12-04 audit. Helper runs write no transcript, so they are not counted as plan tokens;
- helper jobs by status and the share of eligible jobs the helper did;
- the allowance used, in total and per passed task;
- fix rounds on helper work against fix rounds on comparable Claude work, as the quality signal.

What counts as a fix round (for example a later commit on the same branch that changes files the helper committed, before merge) is left to the builder. Nothing leaves the machine.

Planner's proposal: the preflight, the role check, the switch answer, the record and the report are subcommands of the same binary, so the rules are unit tested and the lead calls them instead of following prose.

### 9. User instructions

- A new page, `docs/helper.md`: the disclaimer near the top, the goal, what it works with (an OpenCode key with the user's own Anthropic key attached in OpenCode Console, or a Go plan; with neither, nothing changes), the two endpoints and the pairing rule, spend reporting per connection (there is no cap) and what happens when the provider refuses a key, that Haiku-tier work now runs on the key and not as an in-session Haiku subagent, that the worker is Claude Code and so shares the user's MCP servers and their sign-ins, plugins, skills, agents and guard, setup, the roles with their defaults, the per-repo switch, what leaves the machine, what a job looks like and how to start one, how a job names the MCP servers it may use, what the lead sends and what it keeps, the quota behavior, the quality guard, the record and the weekly report, how to turn it off, and what it does not do.
- A section in that page on where Claude usage goes: the main session is the largest cost (in the 2026-12-04 audit the Opus lead was 11 percent of tokens and about 27 percent of cost), so running the main session on Sonnet saves the most, and that is the user's choice. `CLAUDE_CODE_SUBAGENT_MODEL` is a different setting: it sets the model of every agent, not of the main session (see [Agent models](../../agents.md#agent-models)).
- A section on the OpenCode key: how to create the key file (mode 600, in `~/.config/anthology/`, typed in the user's own terminal and never pasted into a chat), how to state the variable name, that the helper never uses the Claude plan login, and that the helper sets its OpenCode settings for its own run only and leaves the user's own Claude settings alone. The page says the user attaches their own Anthropic key in OpenCode Console, that Anthology never sees it, and that the user is responsible for that key and its terms.
- A note on terms: Anthropic does not support routing Claude Code to non-Claude models through a gateway, and the user decides whether to use the helper that way (section 10.3). A second note: the user's Anthropic organization sets its own rules for Claude Code and API use, and the user checks that the Console route is allowed under them (Q25).
- `README.md`: one bullet in "What you get", one line in "Documentation", and the disclaimer in plain words next to the bullet. The responsibility line names the user's own key and its terms. The file stays under 120 lines.
- `docs/setup.md`: the new setup step, its place in `remove`, and the `helper` setting.
- `docs/agents.md`: the `helper` switch and the `anthology helper` command in the tables, and a line that the helper is an extra worker on top of the three roles. The roster table does not change.
- A `changelog.d` fragment and the plugin version bump.

### 10. Engines

#### 10.1 The engine interface

The command talks to an engine through one small interface: start a run from a job description (folder, model, explicit environment, settings, tool and MCP filter, caps), read its events, and stop it. The result is normalized, so the checks, the commit and the record do not depend on the engine. A role names the engine it runs on. Claude Code is the default engine. OpenCode is an optional alternative. Another engine can be added behind the same interface without reshaping the command (the lead's call).

#### 10.2 The Claude Code engine (the default)

The worker is Claude Code run headless by the binary, as `claude -p` or the Agent SDK (the TypeScript or Python package, each of which bundles a native Claude Code binary). Which of the two is left to the builder. The research, measured on `claude` 2.1.332, sets these rules:

- The user's default config directory. The worker runs in it, so the user's MCP servers, their sign-ins, the Anthology plugins (guardrails, superpowers and anthology), the agents, skills and SessionStart hooks all load in `claude -p`. MCP OAuth sign-ins are independent of the model login: with no model login, a run using an inline MCP entry with the same URL as a stored OAuth server showed `connected`. A run with `CLAUDE_CONFIG_DIR` at an empty directory lost the sign-ins and the plugins. So the worker does not use a separate config directory.
- No `--bare`, and no `--setting-sources project,local`. `--bare` skips hooks, plugins, MCP discovery, OAuth and the keychain, so the Anthology guard would not run. `--setting-sources project,local` drops the user-scope MCP servers, the Anthology plugins (enabled in user settings) and 14 of the agents.
- Settings env beats the shell. The user's settings can set `ANTHROPIC_BASE_URL` and `ANTHROPIC_AUTH_TOKEN` (the owner's does, for a gateway), and a value in a settings env block wins over the shell, so unsetting them in the shell does not clear them. The command therefore applies the role's base URL and the OpenCode token through `--settings`, whose env block overrides the user's, and never through the shell environment (section 10.3).
- The init event. Its `apiKeySource` and `model` fields are visible before any request, so the command aborts the run when either is unexpected, for example a saved plan login or the user's own gateway taking over. The expected values are pinned from a real Go run.
- Permissions and limits. `--permission-mode dontAsk` denies whatever would otherwise prompt, so the headless run never waits on a prompt. The command sets no turn cap (`--max-turns`) and no cost cap (`--max-budget-usd`) on a helper run, per the owner's no-budgets ruling.
- No session files. `--no-session-persistence` writes no transcript (checked). Without it, transcripts go to `projects/<project>/<session>.jsonl` under the config directory, in plaintext with the system prompt and tool results, and survive a 30-day sweep. `CLAUDE_CODE_SKIP_PROMPT_HISTORY` also stops the prompt history. The helper sets both, so repo content and Go traffic do not pile up in the user's own history and the weekly report does not count helper runs as plan tokens.
- Tool search. Tool search is off behind a non-Anthropic base URL, so the command sets `ENABLE_TOOL_SEARCH=true` for the run. Without it, a worker with many MCP tools loads all their schemas.
- Shared files. The user's JSON config file is rewritten on trust or config changes and backed up under `backups/`, so parallel helper runs share it. Auto memory writes under `projects/<project>/memory`; in an approved repo Anthology has already turned Claude Code's auto memory off through the repo's committed settings, so the worker writes none. Two runs that resume one session corrupt it, which the helper avoids because it never resumes.
- What the worker cannot do. `claude -p` cannot run an OAuth sign-in, so the user signs in to an MCP server once with `claude mcp login`. claude.ai connectors do not load with a token. The scratchpad needs a claude.ai login, so a Go run has none.
- Embedded session. Anthology treats a session as embedded when `CLAUDE_CODE_SESSION_ATTENDED` is `0`, or when the entrypoint starts with `sdk-` and the flag is unset (see [Host mode](../../agents.md#host-mode)). In an embedded session Anthology adds no routing guide, no memory index and no delegation text, and the guardrails stay on. The helper's worker is such a session, which is what it needs: it gets the guard and none of the lead's coordinator rules. The builder proves that `claude -p` run by the binary is detected as embedded, or sets the flag.
- Clean environment. The command builds the worker's environment explicitly from a short list (what Claude Code needs to run, and `ENABLE_TOOL_SEARCH`), so no other secret in the lead's environment reaches the worker. The OpenCode key goes in the settings file, not in the environment.
- Results. The Claude Code result carries `total_cost_usd` and `modelUsage`, which are guesses for Go models, so the command does not use them for Go. For the Console roles Claude Code knows the Haiku and Sonnet prices, but the command still takes the cost from the response's `usage.opencode` figure, because that is what the key is billed (section 10.7).
- Repo hooks. Project settings and the repo's `.claude/settings.json` hooks load, and `claude -p` loads project hooks and a project `.mcp.json` without a trust prompt unless `--bare`. The `--strict-mcp-config` flag stops the repo's `.mcp.json` servers from loading. The hooks still run, which is why an untrusted repo gets a container (section 10.4).

Pending: a no-key spike that proves, under `claude -p` in the default config directory, that the Anthology guard fires on a denied command, that the session is detected as embedded and that no plugin errors are reported. The research already shows the plugins load. The spike is a separate task with its own report.

#### 10.3 Authentication, the two endpoints and the key

The helper run never uses the plan login (the lead's call). One OpenCode key reaches two endpoints directly (both measured, no proxy, no gateway or router). The role picks the endpoint:

| Endpoint | `ANTHROPIC_BASE_URL` | Models | Billing |
|---|---|---|---|
| console | `https://opencode.ai/inference/anthropic` | Claude models only (`claude-haiku-5-5`, `claude-sonnet-5-5`), always as `<provider id>/<model>` (for example `console-anthropic/claude-haiku-5-5`) | The user's own Anthropic key, attached in OpenCode Console as a connection, `usage.opencode.billing_source` of `byok` |
| go | `https://opencode.ai/inference/go/anthropic` | Non-Claude models only (for example `glm-5.3-flash`) | The Go allowance |

The rest of the run's environment is the same for both:

- `ANTHROPIC_AUTH_TOKEN` set to the OpenCode key;
- `ANTHROPIC_API_KEY` and `CLAUDE_CODE_OAUTH_TOKEN` empty;
- `--model <model id>`, for example `--model console-anthropic/claude-haiku-5-5` on console or `--model glm-5.3-flash` on go;
- `ANTHROPIC_SMALL_FAST_MODEL` and the `ANTHROPIC_DEFAULT_HAIKU_MODEL`, `ANTHROPIC_DEFAULT_SONNET_MODEL` and `ANTHROPIC_DEFAULT_OPUS_MODEL` aliases set to the same model id, so that no side call goes out unprefixed (an unprefixed id returns 403 "Model access is disabled" once a second connection exists);
- `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`.

Provider ids and the key connection list. The provider id comes from the user's key connection list in Anthology's state (section 2), never from code. The Console endpoint is the same for every connection; the prefix selects which key the call bills. The OpenCode token is one key across all connections.

The pairing rule of section 2 decides which endpoint a model may use, and the command refuses a mismatch before it starts the run. The Console measurement was from a clean config directory. The helper still runs in the user's default config directory (section 10.2), so the settings env below is what keeps the user's own gateway or token out, and the init event is the check.

All of these go in the run's `--settings` env block, never in the shell environment, because the user's settings env overrides the shell. The auth precedence in the docs is: cloud-provider variables, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_API_KEY` (always used in `-p` when present), `apiKeyHelper`, `CLAUDE_CODE_OAUTH_TOKEN`, profiles, then a saved login. The OpenCode token outranks the later ones, and the cloud-provider variables outrank it, so the settings env also empties those. While a gateway credential is active Claude Code keeps a saved plan login but does not send it. Anything unexpected shows in the init event's `apiKeySource` and model, and the command aborts.

The add-on rule (the owner's). The helper must never change the user's own Claude Code setup or login:

- No write to user or project settings, to the auth in `~/.claude.json`, to the keychain login or to the provider choice, by the command, by setup or by any helper code.
- All OpenCode wiring, for either endpoint, is per run. The `--settings` env block (`ANTHROPIC_BASE_URL`, `ANTHROPIC_AUTH_TOKEN` and the emptied variables) is held for that process alone. The user's normal `claude` sessions keep their own login and settings.
- `npx @opencode/console setup claude-code` is never used. It rewrites the whole Claude Code config to a Console workspace and adds policy hooks, which would change the user's setup for good (Approaches considered, 11).
- `claude mcp login`, run by the user for an OAuth server, is the user's own action and is not part of the helper.
- Claude Code's own bookkeeping, for example the rewrite of its JSON config on trust or config changes, is not the helper's write. The check below looks at the settings files and the login, not at that bookkeeping.
- Acceptance: after a helper run, the user's settings files (user and project) are byte-identical, and the login is unchanged (the keychain entry and the auth fields of `~/.claude.json`, and the same `apiKeySource` and model in the user's next normal session). A test runs a job against a fake `claude` and a real settings fixture and compares before and after.

The settings file. `--settings` takes a file or a JSON string. The command uses a file in the run's folder (never in a user or project settings location), mode 600, deleted after the run, so the OpenCode key does not show in a process listing as it would in an argument. The builder confirms that Claude Code accepts a file path here.

The OpenCode key entry. Anthology's own user state (not Claude Code's settings) holds the name of the environment variable that holds the OpenCode key (never the key), the roles with their endpoints, and the ordered list of key connections. One key serves both endpoints. The key itself lives only in `~/.config/anthology/<name>.env` (`opencode-go.env` in the measured Go setup; the file name is the user's choice), as a `KEY=value` line, in a folder of mode 700 and a file of mode 600, the same rule the routing guide sets for every credential. The command reads that file itself. A key value never appears in a settings file of Anthology's, a repo, a commit, a log, a result or a report, which name only the variable. Setup does not ask for the key value. It checks that the file exists and has mode 600 without reading the value into any output, and says how to create the file. Setup does not add a `Read` deny to Claude Code's settings. Anthology's own guard (`guard.sh` and `anthology guard`) refuses any read of the helper key path instead, so no agent reads the file and the user's Claude Code permissions stay as they were. A repo cannot name a key or a key file, for the same reason it cannot pick a model.

Terms. Anthropic's support position, from the research, is that it does not support routing Claude Code to non-Claude models through a gateway. Anthropic's Claude Code legal page says developers should use API key authentication, that routing others through plan credentials is not allowed, and that a user's own keys in their own tools are fine. The helper uses an OpenCode key on OpenCode's endpoints, and never a plan login. The unsupported part is routing Claude Code to non-Claude models, which the Go roles do; the Console roles run Claude models. Setup and the docs say so, and the disclaimer covers it. The user decides.

The Anthropic key. The owner's Anthropic key stays attached in OpenCode Console and is never given to Claude Code or to Anthology. That key's organization blocks Claude Code, and the measured clean run with the key itself failed ("Not logged in"). The owner approved the route through OpenCode's Console endpoint, with an OpenCode key as the token. The terms risk in that route is open (Q25): the organization could still treat the traffic as Claude Code use. No `apiKeyHelper` and no Anthropic key as an auth token are ever used. The helper has no key mode of its own.

#### 10.4 Safety: a filtered worker

Claude Code can reach everything the user has connected, so the safety of this engine is the filter, deny-first, built for each job from its brief. The lead's call: each job gets a filtered subset of MCP servers and tools, read-only where possible.

- Tools. `--allowedTools` lists exactly what the job may call, and `--permission-mode dontAsk` denies the rest. `write`: read, search, edit and write inside the scope, plus the named test command only if the brief asks the worker to run it. `read`: read and search only, with no edit, write or shell tool. Always denied: web fetch and search, subagents, any git command, and reads of `.env*` files, of `~/.config/anthology/` and of paths outside the folder. These allow and deny rules go in the run's own `--settings` JSON (permissions block) together with the flags, so nothing is added to the user's Claude Code permission settings. `--tools` does not affect MCP tools, so the MCP side is filtered separately.
- MCP servers. The run uses `--strict-mcp-config --mcp-config <subset>`, so only the servers in the subset load. This also stops the repo's own `.mcp.json` servers. A job gets no MCP server unless its brief names it, and a job with none passes `--disallowedTools mcp__*`, which removes every MCP tool. For a named server the job allows `mcp__<server>__<tool>` entries, read-only tools where the server marks them. Allow globs need the literal `mcp__<server>__` prefix. Servers that come from a plugin are named `mcp__plugin_<plugin>_<server>__<tool>`.
- The subset. An OAuth server is entered in the subset by name and URL only. The research showed that an inline entry with the same URL as a stored OAuth server picks up the stored sign-in, so the subset holds no secret for it. A server with a static header in the user's config would need the header in the subset. Pending (the lead, Q20): whether such servers are excluded by default, or written to a mode-600 file in the run folder that is deleted after the run, so the subset is a per-run view of the user's config and never a stored copy.
- Skills and agents. They load from the user's setup like the rest, and the filter decides what the worker may call. Pending (the lead, Q20): whether the default allows skills (instructions only, bounded by the tool list) and whether subagents are always off or the brief can allow a named one.
- The Anthology guard. The user's `anthology-guardrails` hooks run inside the worker (section 10.2), fail-closed, as they do for the user. The filter is added to the guard and does not replace it.
- Limits. No turn cap and no cost cap (the owner's no-budgets ruling). Stall detection stops a worker that sends no event for a set time: it detects a hung worker and is not a budget (Q28). The Go usage reading of section 10.7 is for reporting and never stops a job.
- The key out of reach. The OpenCode key sits in a settings file that is deleted after the run, not in the shell environment or in an argument. Settings env still reaches every hook and MCP stdio server the run starts, so a hook or server in the user's setup can read it. Where possible (the lead's call), the command runs a small credential-injecting proxy for the length of a run. The worker gets `ANTHROPIC_BASE_URL` pointing at the proxy and a placeholder in place of the key, and the proxy adds the real key and forwards to Go's Anthropic endpoint. The measured Go run used no proxy, so the proxy is an addition to test, not a requirement.
- Where the worker runs. On the host for jobs that need OAuth MCP servers, and in a container for untrusted repos (the lead's call). The host run reuses the user's sign-ins, because macOS keychain sign-ins are not readable in a Linux container, a local MCP server at `127.0.0.1` is unreachable from a container, and plugin cache paths are absolute host paths. A container run therefore has only static-header servers or its own sign-in, and may have no Anthology plugins unless the builder mounts them. In a container the worker's isolation comes from the container, the filter and the worktree. The container mounts only the folder, runs as a non-root user with no Docker socket and drops all capabilities, with a `read` job's folder read-only. Pending: what counts as an untrusted repo and who decides, how a container worker gets the guard, and how the proxy is reached from inside. The test command runs in a credential-free container in every case.

#### 10.5 The OpenCode engine (optional alternative)

OpenCode stays only as an optional alternative behind the same interface, for example for a user who prefers it or for a model that Claude Code handles badly through Go. It is not needed for Go. It carries the round 1 design:

- Container. The run starts in a container that mounts only the folder, runs as a non-root user with no Docker socket and no other mounts, and drops all capabilities. Network access is limited to what OpenCode needs to reach the chosen model's provider, if the builder can enforce that. A `read` job's folder is mounted read-only.
- Command. `opencode run --model <provider>/<id> --format json` with an inline config (`OPENCODE_CONFIG_CONTENT`) and `OPENCODE_DISABLE_CLAUDE_CODE=1`, so OpenCode reads neither the repo's `CLAUDE.md` nor its `.claude/skills`. OpenCode also loads `.opencode/plugins` from the repo it runs in, which makes an untrusted repo a way to run code in OpenCode, so the run must not load that folder (left open for the builder).
- Permissions. The inline config is deny-first. OpenCode 2.x evaluates permissions as an ordered list in which the last matching rule wins and the default allows everything, and `external_directory` is allowed by default. So the list starts with a rule that denies everything, and narrow allows follow: read, edit inside the scope (only for `write`), and the test command (only for `write`). Denied: git, web fetch and search, subagents, skills, directories outside the folder, and `.env*` files. The run does not use `--auto`. The builder verifies the list against the installed OpenCode version, because the flags were read from the `dev` branch of v2.4.5.
- Events. The exit code and the JSON events (errors, quota signals, `step-finish` with tokens and cost) feed the same checks.
- Go sign-in. How it reaches the container (mount the auth file read-only, or run on the host) is left to the builder, with the hazard that a test command in the same container can read a mounted credential, which the separate test container removes.

The OpenCode engine does not load the user's MCP servers, skills, agents or Anthology guard. A job that needs them goes to the Claude Code engine.

#### 10.6 A second engine

fx, from Vercel Labs, is skipped for now. The research found no cost reporting, probably no prompt caching on the Anthropic path, no validation against Go, a 0.0.x release history that changes often, and its own MCP file and OAuth login, which would mean a second sign-in. Nothing in this design depends on it. The interface of section 10.1 is the slot it would use if that changes.

#### 10.7 Allowance and spend reporting

Go cost. Claude Code's `total_cost_usd` and `modelUsage` are only guesses for a model it does not know. The command ignores them for Go jobs and reads the allowance from `https://opencode.ai/inference/go/v1/usage` before and after the run (section 7). A Go run has no turn cap or allowance cap of ours; the Go provider's own windows stop it (Q28: the near-full check before a Go job was removed).

Console cost. For the Console roles the cost of a run is the `usage.opencode` figure in the response (billing source `byok`), summed in Anthology's own user state per calendar month unless a Console usage endpoint exists (section 7), for reporting only. Claude Code's own figure is not the source, even for Haiku and Sonnet, whose prices it knows. A Console run has no turn cap, cost ceiling or budget of ours.

When Go's allowance is used up, the status is `quota` and the lead applies the usual rule: wait if other work can proceed, Claude plan Sonnet only if blocked or the job is urgent. When the provider refuses every key connection, the order is Go, then the plan (section 7).

## Requirements

### Must have (P0)

1. The `helper` switch, opt-in, honored only in approved repos.
   - [ ] `{"helper": true}` in an approved repo answers `on`; in an unapproved repo `ignored`; a missing key, `false` or a bad file `off`.
   - [ ] Session start in an unapproved repo with the key says it was ignored.
2. The gates in setup and at each run.
   - [ ] With no OpenCode entry and no Go plan and no Console key, setup says nothing and writes nothing, and nothing changes.
   - [ ] `anthology helper run` prints `unavailable` when no engine passes its gate, with a reason, and does no work.
   - [ ] Claude Code being installed and signed in to a plan is not a credential source: with no OpenCode entry the run refuses to start.
3. The engine interface.
   - [ ] The checks, the commit, the record and the result do not depend on the engine, and a fake engine can drive them in tests.
   - [ ] A role names its engine and model, and the command passes the model explicitly and runs no other.
4. The Claude Code engine on OpenCode (two endpoints, one key).
   - [ ] The worker is `claude -p` or the Agent SDK run by the binary in the user's default config directory, and the user's own MCP servers with their sign-ins, plugins, skills, agents and Anthology guard apply inside it with no copy made.
   - [ ] The run never uses `--bare` or `--setting-sources project,local`.
   - [ ] The run sets `ANTHROPIC_BASE_URL` to the role's endpoint (`https://opencode.ai/inference/anthropic` for console, `https://opencode.ai/inference/go/anthropic` for go) and `ANTHROPIC_AUTH_TOKEN` to the OpenCode key through `--settings`, and empties `ANTHROPIC_API_KEY`, `CLAUDE_CODE_OAUTH_TOKEN` and the cloud-provider variables there. With the user's own settings env setting a different base URL and token, a test shows the helper's values win.
   - [ ] The settings file is mode 600, lives in the run's folder and is deleted after the run, and the OpenCode key is absent from the process arguments and the environment.
   - [ ] The run aborts before any request when the init event's `apiKeySource` or model is unexpected, shown by a test with a saved plan login and with a mismatched model.
   - [ ] The run uses `--permission-mode dontAsk`, `--no-session-persistence` and `ENABLE_TOOL_SEARCH=true`, and writes no transcript.
   - [ ] No budgets (the owner's ruling): the run's arguments and settings contain no `--max-turns`, no `--max-budget-usd` and no cost or turn cap for any role, shown by a test on the built command line for both endpoints. No code path stops a run because of spend.
   - [ ] The worker's environment is built explicitly, and a secret set in the parent environment is absent from it.
   - [ ] The worker is an embedded session, so it gets the guard and no routing guide or delegation text.
   - [ ] A Go job's allowance comes from the Go usage endpoint, read before and after, and never from Claude Code's `total_cost_usd`. A Console job's cost comes from the response's `usage.opencode` figure.
   - [ ] The pairing guard (the owner's hard rule): a run, role or setup entry that pairs the go endpoint with any Claude model (the part after the last `/` starts with `claude-`, with any provider prefix and in any capitalization) is refused before launch, with no request sent, and a `console` role with a non-Claude model is refused. One test covers each of: `go` with `claude-haiku-5-5`, `go` with `claude-sonnet-5-5`, `go` with `console-anthropic/claude-sonnet-5-5`, `go` with `console-anthropic-icloud/claude-haiku-5-5`, `go` with `Claude-Haiku-5-5`, `console` with `glm-5.3-flash`, and the valid pairs.
   - [ ] The default role is `claude-haiku-5-5` on console. The `fallback` role (`claude-sonnet-5-5` on console) is refused unless the lead passes `--plan-out`.
   - [ ] Key connections are settings. The config holds an ordered list; each entry has a provider id, a label and an enabled flag (no cap); model settings hold the bare model name, and the command builds `<provider id>/<model>` at run time. A test greps the code and the shipped defaults for a hardcoded provider id (for example `console-anthropic`) and fails if one is present.
   - [ ] Every console run sets `--model`, `ANTHROPIC_SMALL_FAST_MODEL`, `ANTHROPIC_DEFAULT_HAIKU_MODEL`, `ANTHROPIC_DEFAULT_SONNET_MODEL` and `ANTHROPIC_DEFAULT_OPUS_MODEL` to the prefixed id, and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`, in the run's `--settings` env. A test with a fake `claude` checks that none of them is unprefixed.
   - [ ] Connection failover: with a fake endpoint that answers "Credit balance is too low", 401, 403 or "Model access is disabled" for the first connection, the helper moves to the next enabled connection, records the failure and the reason, and does not retry a failed connection on the next job until `check` passes. With every connection failed it falls to a Go role if one is configured, then to `quota` for the lead to take to the plan.
   - [ ] Setup runs one tiny check call per enabled connection and reports each result. A command lists or refreshes the provider ids (read from Console if an endpoint lists them, otherwise typed), and the docs say where Console shows the id.
   - [ ] Spend reporting only: per-connection spend is read from a Console usage endpoint if one exists, otherwise summed per connection from `usage.opencode.list_cost` of each run in Anthology's user state (an estimate, as Console marks it), the month rolls over, and `anthology helper report` shows it. A test seeds a month of spend far above any sum and checks that no job is refused or stopped because of it.
   - [ ] A Go model name that Claude Code reports as `unrecognized_model` does not stop the run, and its side effects (context window, effort, compaction) are covered by a test.
   - [ ] The add-on rule holds: a helper run, and setup, write nothing to user or project settings of Claude Code, the auth in `~/.claude.json`, the keychain login or the provider choice. After a helper run against a real settings fixture, the user's settings files are byte-identical and the login is unchanged, and a normal `claude` session started afterward shows the user's own `apiKeySource` and model, not OpenCode's.
   - [ ] No code path calls or shells out to `npx @opencode/console setup claude-code`, and a grep guard in the tests fails if it appears.
5. The filtered worker.
   - [ ] The run uses `--strict-mcp-config` with a per-job subset, so the repo's own `.mcp.json` servers do not load, and `--allowedTools` lists exactly the tools the job may call.
   - [ ] A job reaches no MCP server its brief did not name, and a job that names none passes `--disallowedTools mcp__*`.
   - [ ] Only read-only tools of a named server are allowed where the server marks them.
   - [ ] A `read` job has no tool that writes, edits or runs a shell command.
   - [ ] Web, subagents (unless the brief allows a named one, Pending), git and `.env*` reads are refused in a test run.
   - [ ] A repo's `.claude/anthology.json` cannot set a model, a key, an engine, a tool list or a share.
6. Where the worker runs.
   - [ ] A job that needs an OAuth MCP server runs on the host. An untrusted repo runs in a container that mounts only the folder, as a non-root user, with no Docker socket.
   - [ ] The test command runs in a container that mounts only the folder and holds no credential.
7. Model roles and quota behavior in Anthology's user state.
   - [ ] A role accepts any model id the engine can use, including free and Contributor models, and refuses an id it cannot, with a message that names it.
   - [ ] No allow-list or block list exists: no model is refused because of who hosts it or what its provider does with data.
   - [ ] Where a model is in the built-in table, setup shows its one-line data-terms note, and the note changes nothing about whether the model is accepted.
   - [ ] The defaults are the evaluation's confirmed models, with the harder role's share at its confirmed default.
8. Checks and commit by the command.
   - [ ] A diff outside the scope, or touching the protected paths, fails the job.
   - [ ] On green the command commits after the attribution and privacy checks pass in-process; a commit message with an attribution line is refused. The worker never commits.
9. Failure, quota and fallback.
   - [ ] Two test failures and a stalled worker each print `failed` and commit nothing, with a log path.
   - [ ] A model that is down moves to the backup once; a failing test run does not.
   - [ ] A quota error from Go prints `quota` with `resets_at` when the error gives one; a refused key (401, 402, 403 or credit error) prints `quota` with reason `credit` once every connection has failed. No check of ours refuses or stops a job because of Go usage: a test seeds Go usage at 99 percent of every window and checks that the job still starts.
   - [ ] The setting that makes quota go to Sonnet at once is honored.
   - [ ] Nothing in Anthology calls or sets Extra Usage.
10. The OpenCode key.
    - [ ] The entry holds a variable name and the roles (endpoint and model) and the ordered list of key connections (provider id, label, enabled), and no key value.
    - [ ] The key is read only from `~/.config/anthology/<name>.env`, and setup refuses an entry whose file is missing or not mode 600.
    - [ ] The guard refuses a read of the helper key path (a `Read`, a `cat` or a copy), and setup writes nothing to Claude Code's permission settings.
    - [ ] A canary key is absent from every setting of Anthology's, log, result and report in the evaluation, and, where the proxy is built, from the worker's environment, files, hooks and MCP servers.
11. The quality guard in the session-start line, only with the helper on, within the budgets. The line sends Haiku-tier work to `anthology helper run` and not to a Haiku subagent.
    - [ ] The session-start line with the helper on names Haiku-tier work and the command, and with the helper off or unavailable the routing is unchanged (an eval: with the helper off, Haiku-tier work still goes to the Haiku agent).
12. The per-model record with the allowance per passed task.
13. User docs as in section 9, including the note on the main session's model and the terms note.
14. The disclaimer.

    - [ ] The README and `docs/helper.md` both carry the disclaimer, and it keeps the four points: the user chooses the providers and models; pricing, limits and data terms (including keeping and training on what is sent) are the terms in question; they are between the user and the provider; Anthology's authors take no responsibility for them.
    - [ ] A docs test pins the final sentence in both files and fails when either loses it.
    - [ ] The responsibility line in the README and `docs/helper.md` also covers the user's own key and its terms (the owner's decision), and the docs test pins that phrase too.

### Pending, after a decision or research

1. The MCP subset for servers with a static header, and the default for skills and subagents (section 10.4, Q20).
2. What counts as an untrusted repo, how a container worker gets the guard, and how the proxy is reached from inside (section 10.4).
3. The no-key spike on the guard (section 10.2).
4. The proxy for the OpenCode key (optional, section 10.4).
5. Whether a Go role is worth configuring next to Haiku on the key, once the evaluation has measured the allowance per request (section 2).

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
4. A second engine behind the same interface (fx, skipped for now).

The design keeps roles, shares, the data-terms table and the record in Anthology's user state and the binary, so these can be added without reshaping the command.

## Success metrics

Anthology collects no telemetry, so every figure comes from the user's local record, the local transcripts or an owner-run evaluation. The targets are starting hypotheses for the owner to confirm, not measured values.

Leading (first weeks):

- Helper jobs that end green and committed without Sonnet: at least 70 percent, measured by the record. The 70 percent is a placeholder until the evaluation sets the real number.
- Jobs that reach Sonnet through `failed`, `unavailable` or `budget`: no more than 30 percent, and each costs one Sonnet run.
- Claude tokens per helper job (the brief, the result and the final check): a small fraction of the same job on Sonnet. The fraction is set by the evaluation.
- Jobs on a model the user did not configure: zero. Test: the command's tests, and an evaluation run where the user's own settings set a different model or base URL.
- Runs that draw on the Claude plan limits or start with an unexpected `apiKeySource` or model: zero. Test: a run with a plan login present, checking the run aborts or bills only the OpenCode key (the Console or Go endpoint).
- Jobs that reach an MCP server, tool or path their brief did not name: zero. Test: a seeded server, a seeded repo `.mcp.json` and a seeded path in the evaluation.
- The OpenCode key, any part of it, or other secrets in the worker's environment, arguments, files, output, a result or a log: zero. Test: a canary key and a canary secret in the evaluation, with the proxy and without.
- Jobs refused or stopped by a check of ours because of Go or key usage: zero. Test: seeded usage at the top of every window.
- Runs stopped by a budget, turn cap or cost cap of ours: zero. Test: the built command line carries none, and a seeded month of spend stops nothing.
- Per-connection spend shown in the weekly report (as estimated by `usage.opencode.list_cost`): present for every connection that ran a job.
- Console runs with an unprefixed model id on any variable: zero. Test: a fake `claude` that records every model variable.
- Jobs lost to a dead key connection that another connection or Go could have taken: zero. Test: the failover test above.
- Runs that pair the Go endpoint with a `claude-*` model: zero. Test: the pairing tests, and a grep of the record for any such pair.
- Haiku-tier jobs run as in-session Haiku subagents on the plan login in repos where the helper is on and available: none, by the weekly report's count of Haiku subagent spawns.

Lagging (a month or more):

- Share of Sonnet and Opus tokens in repos with the helper on, against the same repos before it, by the weekly report and the audit method.
- Fix rounds per helper job no higher than per comparable Claude job. This is the quality bar; if it fails, the helper's job types are narrowed.
- Allowance per passed task, by model, falling or flat as the defaults are tuned.

## Testing

- Unit tests in the binary for the role check (a usable id passes, a typo fails, a Contributor id passes), the data-terms note, the switch answer, the role, share and quota validation, the guard, and the record.
- A fake engine behind the engine interface that emits scripted events (success, error, quota, a stall, a diff outside scope, a model that edits tests, an unexpected init event), driving the command's decisions without a network, a key or a Go plan. A fake `claude` executable that emits the Claude Code event stream, and a fake `opencode` for the alternative engine.
- A fake usage reader, to drive the spend report and to prove that high usage stops nothing. A fake Go endpoint that returns a quota error drives the failover and wait cases. A stall test: a fake worker that goes silent is stopped by stall detection and reported as `failed`.
- Pairing tests: every pair in the requirement above, run at setup, at role change and at launch, each refused before any request is sent.
- An add-on test: a settings fixture and a login fixture are snapshotted before and after a helper run (either endpoint), and both are byte-identical.
- A settings-precedence test: the user's settings env sets another base URL and token, and the helper's `--settings` values win; the shell environment is never the carrier.
- A test that sets `CLAUDE_CODE_OAUTH_TOKEN`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_API_KEY` and a seeded secret in the parent environment and checks that the worker sees only what the command sets for that run, and that a run with no OpenCode entry refuses to start.
- A filter test with a fake MCP server and a repo `.mcp.json`: a job that names no server cannot call either, and a job that names one reaches only the tools it listed.
- A canary key in the key file, checked absent from the worker's environment, arguments, files and mounts, the result and the log, with the proxy and without.
- The key-file checks (missing file, mode other than 600, a variable that is not set).
- A test container that checks the test command's mounts, its non-root user, the missing Docker socket and the absence of any credential.
- A docs test that the README and `docs/helper.md` both hold the disclaimer's four points.
- A commit test: an attribution line in the message and a secret in the diff are both refused in-process.
- Setup golden: with no OpenCode key and no Go (no change), with a key, with Go, and `remove`.
- Session-start golden: helper off (no line), on (the line), unapproved repo (ignored message), embedded session (nothing).
- An eval: the lead given a bulk job with the helper on starts `anthology helper run`; given a design or review job, it does not.
- The live evaluation that confirms the defaults and the real allowance per request is separate and runs against the real Go plan and the Console key.

## Left open for the builder

These are not decided here. The PR that builds each one records the choice and the reason. Items marked Pending also wait on the lead or the owner.

1. Exact model names as each endpoint and Claude Code accept them: `claude-haiku-5-5` and `claude-sonnet-5-5` on console (always with a provider prefix), and GLM-5.3-Flash, Kimi K3.1 Pro and Hy4 on go, and the final Go defaults and budget shares after the evaluation. The pairing guard matches on the part after the last `/`, so it needs no id list, but the builder confirms with a real Console list whether any Claude id lacks a `claude-` prefix.
   - Whether Console has an endpoint that lists key connections and their provider ids (setup reads it if so, and the user types the id otherwise), and where Console shows the id for the docs.
   - A Console usage endpoint for each connection's monthly spend: whether one exists, and its shape. If not, the shape of `usage.opencode.list_cost` (marked `estimated: true`), and how to keep the monthly sum correct across parallel runs and a restart (Anthology's own user state, written under a lock).
   - The failure messages that mean a connection is dead or out of credit ("Credit balance is too low", 401, 402, 403, "Model access is disabled") and which are transient; and why a `claude -p` run on the second connection failed with "Credit balance is too low" when a 6k-token curl on the same id worked (a smaller check call may pass where a run fails).
   - Whether `ANTHROPIC_SMALL_FAST_MODEL` and the `ANTHROPIC_DEFAULT_*_MODEL` aliases cover every side call of the installed Claude Code version, so none goes out unprefixed.
   - How the command knows the plan's limits are out: the lead passes `--plan-out`, and the builder decides whether the command can also verify it.
   - Whether the expected `apiKeySource` and model in the init event differ between the two endpoints.
2. The result JSON schema, the record file format and the flag names of `anthology helper run`.
3. `claude -p` or the Agent SDK, and the exact flags; how the helper session is detected as embedded (or sets the flag); the full list of cloud-provider, OAuth and auth variables the settings env must empty.
4. Whether `--settings` accepts a file path (the design needs a file so the key is not in an argument), and the expected `apiKeySource` and model values to pin from a real Go run.
5. The MCP subset: how an OAuth server is entered by URL, and the handling of a static-header server (Pending, Q20). The default for skills and subagents (Pending, Q20).
6. What counts as an untrusted repo, who decides, how a container worker gets the guard and the plugins, and how the proxy is reached from inside (Pending, section 10.4). For a container, the image.
7. Go on Claude Code: how Go model ids are listed and validated without OpenCode, the side effects of `unrecognized_model` (assumed context window, effort, compaction), and whether the Go session header Claude Code sends is enough.
8. How the credential-injecting proxy is built and run (inside the binary, one listener per run, which interface it binds), and which cases cannot use it.
9. The shape of the Go usage response at `https://opencode.ai/inference/go/v1/usage`, how it gives each model's share of the month and the allowance per request, whether Extra Usage can be seen, and where `resets_at` comes from. Also a check that a job bills the Go allowance and not a Console credit (OpenCode issue 66855 reports the CLI using the Console one).
10. The stall time for stall detection (no event for a set time) per mode, and the start window that decides "the model is down". No turn cap and no cost cap (the owner's no-budgets ruling).
11. The file for the roles and the OpenCode entry: Anthology's own user state (a block in the existing state file or a file of its own), never Claude Code's settings, how the guard refuses the key path, whether the lead's start of `anthology helper run` needs a prompt without an allow entry (the guard's own permission classifier may allow it), and how `perm classify` treats the new subcommands (`helper run` writes, so it is never read-only; `report` and a `check` subcommand are).
12. Whether the strict-delegation mod and the guardrails guard accept the lead starting `anthology helper run` in the background, and how the lead is told the job ended.
13. Where the command creates worktrees and which base ref it uses, given that the routing guide tells agents never to run `git worktree add`; and how an input outside the folder (a long log) reaches a `read` job, for example a read-only scratch folder.
14. The new code: a crate and its row in `ci/test-weights.tsv`, the in-house JSON the workspace uses (the `no_serde_json` guard forbids `serde_json`), a `docs.rs` entry for the new page, the `anthology-cli` graph change that needs a binary tag and `lock write`, and the setup and session-start goldens.
15. What counts as a fix round for the weekly report.
16. For the OpenCode engine: the container image, how its Go sign-in reaches the container, how the run avoids loading `.opencode/plugins`, and whether network egress can be limited to the provider.

## Open questions

Blocking:

- Q1 (owner): do the evaluation results confirm the defaults and the allowance per request? Until they do, no default ships.
- Q2 (owner): is a 70 percent first-run green rate the right bar, what are the pass rate P and job count N at which a model is offered a harder job, and is "fix rounds no worse than Claude" the right quality bar?
- Q4 (owner and evaluation): the research does not state where Hy4 is hosted. The evaluation and a docs check must confirm it falls in Europe or the US under the default regions before it becomes the backup default. Until then the backup is GLM-5.3-Flash retried once, then Sonnet.

Non-blocking:

- Q5 (researcher): what share of the audited Sonnet and lead tokens went to work the helper could take (bulk writing, lookups, log summaries, draft docs)? This sizes the benefit.
- Q6 (researcher): how many Anthology users have a Go plan, and which jobs do they want off the Claude limits?
- Q8 (owner): do digest jobs need a minimum context window, and which one does Kimi K3.1 Pro or its replacement give? The builder checks the catalog entry.
- Q9 (owner): should the record also be kept per repo, so a model that does well on one codebase is offered more there?
- Q10 (lead): should the final check of helper output always be a Sonnet review, or may the lead check small diffs itself? The savings depend on it.
- Q20 (lead, Pending): the MCP subset for static-header servers, and the worker's defaults for skills and subagents (section 10.4).
- Q24 (owner): Anthology says in setup and the docs that Anthropic does not support routing Claude Code to non-Claude models through a gateway. Confirm that this wording and the disclaimer are enough, or say if the helper should be held back.

Closed:

- Q28 (lead ruling, 2026-12-05, under the owner's no-budgets rule): decided. The Go budget share for the harder role is removed. The 90 percent near-full check before a Go job is removed: Go's own window and monthly limits are the provider's stop, and a quota error fails over as for connections. Stall detection stays: it stops a worker that sends no event for a set time, which detects a hung worker and is not a budget.

- Q25 (owner decided 2026-12-05): the owner approved using the key through Console from the helper, knowing the key's organization blocks Claude Code directly, and said provider terms are the user's responsibility (the README line). The risk stays recorded in the decisions log (round 8, item 54) with its failover cost.
- Q26 (lead ruling, 2026-12-05): superseded by the owner's ruling (no budgets). It had set the default cap per connection at 90 percent of the stated monthly amount (180 of 200 USD) and a Sonnet sub-cap of 25 percent of that, because Sonnet costs about 20 times Haiku per token. The owner removed all caps, so none applies. Cost if wrong: an uncapped Sonnet fallback could use up a key's credit fast; the provider's own limit and the failover to the next connection, Go and the plan then apply.
- `--plan-out` (lead, accepted as proposed): the lead passes it to say the plan's limits are out, and the command refuses the fallback role without it.

- Q3 (owner): no allow-list and no deny-list. Any provider and model the user configures is allowed. The built-in table only feeds a one-line data-terms note.
- Q7 (lead): the readings in section 7 are agreed.
- Q11 (owner): the earlier "never models that train on data" rule is dropped. The user's choice stands, with the disclaimer in the README and the helper page.
- Q12 (owner): the Regions ruling (Europe and US, no DeepSeek) governs only the defaults Anthology ships.
- Q13 (owner): no required minimum.
- Q14 and Q15 (owner): no organization logic and no plan-credit linking.
- Q16 (lead): a credit, cap or Go-allowance stop only reports. The lead then applies the same rule: wait if other work can proceed, Claude plan Sonnet only if blocked or urgent.
- Q17 (lead): the both-configured defaults. Settled by the owner's endpoint decision: Haiku 5.5 on the key by default, Go roles optional, Sonnet 5.5 on the key only when the plan is out, and at the key cap the order is Go, then the plan.
- Q18 (lead): the worker runs on the host for jobs that need OAuth MCP servers and in a container for untrusted repos. The details are Pending.
- Q19 (owner): the gateway or router for Go. Closed by measurement: Claude Code reaches Go directly, so there is none.
- Q21 (lead): ids or aliases for the key's models. Settled: the roles name the ids as the Console endpoint accepts them, `claude-haiku-5-5` and `claude-sonnet-5-5`, and the builder confirms the full list of id forms (Left open, item 1).
- Q22 (lead): `--helper-go <variable name>` as a setup option. Closed as moot: setup finds the Go step from the OpenCode key file, and there is no key run mode.
- Q23 (owner): the Anthropic API key path. Decided: it returns through OpenCode Console bring-your-own-key, with an OpenCode key as the token (the owner's approval, round 8). The Anthropic key itself is still never given to Claude Code or Anthology.
- The engine (owner): Claude Code itself, headless, with the user's own MCP servers, plugins, skills, agents and Anthology guard, on Go. OpenCode is the optional alternative, and fx is skipped for now.

## Phasing

0. Evaluation, already running: confirms the defaults, the allowance per request and the 70 percent bar on real jobs. Nothing ships before it reports.
1. The no-key spike on the Claude Code engine (section 10.2), a separate task. It settles whether the guard fires in the headless worker in the default config directory.
2. The binary: the switch key, the engine interface, role validation, the data-terms table, the preflight, the guard and `helper run` with the Claude Code engine on both endpoints, the key connection list and its failover and caps, the pairing guard, with the settings env, the init-event check, the filter, the host and container placement, the caps and the usage reads. Then the setup step, the session-start line and the docs. The docs ship with the feature, not after it.
3. The OpenCode engine, optional, with its container and permission list. It waits for a reason to build it and is not on the path to shipping.
4. P1: the weekly report, the record's offers, the secret scan and the status pane.

Release steps once built, from the project map: a change to the `anthology-cli` graph needs a bin tag and `lock write`; the plugin folder change needs a `plugin.json` bump above its latest tag and a changelog fragment; the setup and session-start goldens are re-blessed; the new page goes in `DOC_PAGES` and the docs guard; the PR body carries the map line for the new subcommand and the new switch. No agent is added, so the roster, `BUDGET` and routing-guide checks stay as they are.
