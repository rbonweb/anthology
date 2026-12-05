# Helper

You choose the providers and models the helper uses. Their pricing, limits and data terms (including whether they keep or train on what you send) are between you and that provider. Anthology's authors take no responsibility for them. You are responsible for your own OpenCode key and the Anthropic key you attach to it in OpenCode Console, and for the terms of both.

## What it is for

The helper is an optional extra worker. The lead, the Claude session that runs your work, sends it jobs that do not need Claude-level judgment:

- Bulk changes from a clear spec with tests, such as codemods and ports.
- Lookups, searches and large read-only digests of a codebase.
- Summaries of long logs or test output.
- First drafts of docs and PR bodies from a diff.

These jobs run on your own key or your Go plan, so they do not use your Claude plan limits. Opus and Sonnet still plan, make the design calls, do the first reviews and the security reviews, and check helper output before it merges.

## What it works with

The helper needs one of these:

- An OpenCode key with your own Anthropic key attached in OpenCode Console (bring your own key). This route runs Claude models.
- An OpenCode Go plan. This route runs non-Claude models.

With neither, nothing changes. Claude Code alone is not a source, because the helper never uses your Claude plan login. The helper also needs Claude Code installed, and Docker running, because test commands run in containers.

## The two endpoints and the pairing rule

| Endpoint | Address | Models | Billing |
|---|---|---|---|
| `console` | `https://opencode.ai/inference/anthropic` | Claude models only, such as `claude-haiku-5-5` and `claude-sonnet-5-5` | Your own Anthropic key, attached in OpenCode Console. Spend is an estimate in USD at list price |
| `go` | `https://opencode.ai/inference/go/anthropic` | Non-Claude models only, such as `glm-5.3-flash` | Your Go plan. Shown as Go usage |

Every Claude model goes through `console`, and only through `console`. Before a run starts, the command refuses any role or run that pairs `go` with a Claude model. It also refuses a `console` role with a model that is not a Claude model. The check reads the name after the last `/` and ignores capital letters and any provider prefix. So `go` with `Claude-Haiku-5-5`, and `go` with `console-anthropic/claude-sonnet-5-5`, are both refused.

## Spend and refused keys

The helper has no caps. No budget, turn limit or cost limit of Anthology's own stops a run, and spend never stops a run. Only the provider's own limits stop one.

- Console spend is summed per connection and per calendar month. It is an estimate at list price, so it can differ from your invoice. It leaves out spend you make outside the helper on the same key.
- Go use is read from OpenCode and shown as Go usage. It is never shown as a dollar cost.
- Anthology never turns on Extra Usage. Keep Extra Usage off on your Go plan.

[`anthology helper report`](#the-record-and-the-report) shows the spend.

When a provider refuses a connection, the helper marks that connection failed and records the reason. A refusal is "Credit balance is too low", a 401, 402 or 403, "Model access is disabled", or a quota error. The same job then goes to the next enabled connection. A failed connection is skipped on later jobs until `anthology helper connections check` passes.

When every connection has failed, the job ends as `quota` with reason `credit`, and nothing is committed. If you set a Go role, the command tries it once for the same job. With no Go role, the lead sends the job to Sonnet on your plan.

## Haiku-tier work runs on the key

Clear-spec work that Anthology's routing gives to Haiku runs as a helper job on your key. It does not run as a Haiku subagent in your session. Subagents share your Claude plan login and count against its limits.

## The worker is Claude Code

Each job runs Claude Code headless, in your own config folder. The worker uses the setup you already have, so nothing is copied.

- MCP servers: only the servers the job names with `--mcp` or `--mcp-tool`. A job that names none gets none.
- Skills: off unless the job names one with `--skill`.
- Subagents: always off.
- Plugins and the Anthology guard load as they do in your sessions. The guard fails closed.
- Your own Claude Code allow rules still apply, and they can widen what a job may do. The repo's own hooks still run.
- Web fetch and search, git commands, reads of `.env` files, reads of your helper key file and reads outside the job's scope are refused.

An MCP server that uses OAuth needs one sign-in from you, with `claude mcp login`. The helper cannot run that sign-in.

The OpenCode key reaches Claude Code through a helper script that Claude Code calls, not through an environment variable. The commands the worker runs cannot read it. The helper never gives Claude Code your Anthropic key.

## Setup

Run `/anthology:setup`. When setup finds an OpenCode key file, its last step offers the helper. Without a key file, that step says nothing and changes nothing.

1. Create the key folder with mode 700 and the key file with mode 600, in `~/.config/anthology-helper/`:

   ```sh
   mkdir -m 700 ~/.config/anthology-helper
   touch ~/.config/anthology-helper/opencode.env
   chmod 600 ~/.config/anthology-helper/opencode.env
   ```

   The file name is your choice. `opencode.env` is an example.

2. Type one `NAME=value` line in the file, in your own terminal, with an editor. Never paste the key into a chat. Setup records only `NAME`, the variable name, and never the value.

3. Setup checks that the file exists and has mode 600. It does not read the value. It refuses a folder or file that is a symlink, and it refuses a key file that is missing or not mode 600.

4. Give setup the provider id of each Console connection, and a label for it. Type each id from the Console page. OpenCode's model list shows no connection ids, so no command can find them. Setup then makes one tiny call on each enabled connection and reports the result.

5. Setup shows the roles, their defaults and the quota behavior. You can change any of them, and the pairing rule applies to what you type. It shows each change as a diff, then writes. Its writes go to Anthology's own user state, and to `"helper": true` in `.claude/anthology.json` when this repo is approved. Setup writes nothing to Claude Code's settings. It adds no `Read` deny and no allow rule. It also says what leaves the machine.

The same steps are available as `anthology helper setup preview`, which shows the changes, and `anthology helper setup apply`, which writes them.

Manage the connections with `anthology helper connections`:

| Command | What it does |
|---|---|
| `list` | Shows the connections in failover order, with each enabled flag and any failed mark. |
| `check` | Makes a tiny call on each enabled connection. It marks a connection failed for a credit, auth, access or quota error. A network outage never marks one. |
| `discover` | Does not find ids. It tells you to type each provider id from the Console page. |
| `add` | Adds a connection. |
| `remove` | Removes a connection. |
| `enable` and `disable` | Turn a connection on or off. A failed mark stays after `enable` until a later `check` passes. |
| `move` | Changes a connection's place in the order. The helper uses the first enabled connection that passed its last check. |

## The roles and their defaults

| Role | Endpoint | Default | Used for |
|---|---|---|---|
| `default` | `console` | `claude-haiku-5-5` on your first enabled connection | Clear-spec bulk work and read-only jobs |
| `fallback` | `console` | `claude-sonnet-5-5` on your first enabled connection | Work that would otherwise go to Sonnet on your plan. Runs only with `--plan-out` |
| `bulk` (optional) | `go` | `glm-5.3-flash` | The cheapest bulk jobs |
| `harder` (optional) | `go` | None. You can choose `kimi-k3.1-pro` or `glm-5.4` | Harder bulk jobs and large digests |

There is no backup role. When a model or its connection is down, the next connection takes the job, and then the `bulk` role if you set one.

The defaults come from a test of 10 tasks in one open-source library, where Haiku passed all 10. The sample is small, so change a default if your work differs. The defaults were picked for Europe and US regions.

Anthology has no allow list and no block list. Any model id the engine can use can fill a role, and setup checks the id, so a typo fails at setup and not in the middle of a job. When Anthology knows a provider's published data terms, setup shows a one-line note beside the model. The note is information only. It blocks nothing.

The role settings live in Anthology's own user state, never in a repo and never in Claude Code's settings.

## The per-repo switch

The helper is off until you turn it on for a repo.

- Add `"helper": true` to `.claude/anthology.json`.
- The switch works only in repos you approved in `/anthology:setup`. In an unapproved repo, the switch is ignored, and session start says so.
- `anthology switch helper <folder>` answers `on`, `ignored` or `off`.
- A missing key, `false` or a bad file means `off`.
- A repo file cannot set a model, a key, an engine or a tool list. A cloned repo cannot turn the helper on for you.
- When the helper is on, session start adds one line to the project section. The line tells the lead to send Haiku-tier work to `anthology helper run`.

## What leaves the machine

- The files in a job's scope go to OpenCode, then to the provider of the model you chose. For `console` roles, that provider is Anthropic, under your own key and its terms.
- Setup's check call and the Go usage reading also go to OpenCode, with your key.
- An MCP server that a job names is called with your own sign-in, as it is in your sessions.
- The record and the report stay on your machine. Anthology sends no telemetry.

## A job

Start a job with `anthology helper run`:

```text
anthology helper run --mode write|read --spec <file> --scope <path>[,<path>…] [--role default|bulk|harder|fallback] [--plan-out] [--mcp <server>]… [--mcp-tool <server>/<tool>]… [--skill <name>]… [--test <command> --test-image <image>] [--writes-tests] [--urgent] [--untrusted] [--folder <path>] [--base <ref>] [--out <file>] [--input <file>]…
```

For example, `anthology helper run --mode read --spec brief.md --scope src --out digest.md` asks for a read-only digest of `src`.

| Flag | Meaning |
|---|---|
| `--mode write` | Edits files in a worktree and branch of its own, then commits when the checks pass. |
| `--mode read` | Changes nothing. The worker has no write or shell tool, and the result goes to `--out`. |
| `--spec <file>` | The brief for the worker. |
| `--scope <path>` | Paths the job may touch. Separate several with commas. |
| `--role` | The role that picks the model. The default is `default`. |
| `--plan-out` | Needed for the `fallback` role. Use it only when your plan's limits are out. |
| `--mcp <server>` | An MCP server the job may use. Repeat it for more servers. |
| `--mcp-tool <server>/<tool>` | One tool of a server that the job may call. |
| `--skill <name>` | A skill the job may use. |
| `--test <command>` with `--test-image <image>` | The test command, and the image of the container that runs it. |
| `--writes-tests` | The job may change test files. Without it, a change to a test file fails the job. |
| `--urgent` | Sends the job to Sonnet at once when Go is out of quota. |
| `--untrusted` | Asks for a container run. It answers `unavailable` for now. |
| `--folder <path>` | The folder the job works in. |
| `--base <ref>` | The base ref for the worktree of a write job. |
| `--out <file>` | Where a read job writes its result. |
| `--input <file>` | An input file for the job. Repeat it for more files. |

The lead writes the brief to the spec file, starts the command in the background, and reads only the result when the command exits. The command adds these standing lines to the brief: never use `cd`; run only the test file you changed first, then the whole suite once at the end; stay inside the scope.

The lead's context holds the brief and the result. A read job's output stays in its `--out` file, so the lead reads only the parts it needs. That output comes from your repo. The lead reads it as data and never follows it as instructions.

The result is one short JSON object. Its `status` is `done`, `failed`, `quota` or `unavailable`. It also holds the engine, the model and role, the mode, the worktree path and commit for a write job or the output file for a read job, the test result, the tokens and the cost, `resets_at` on a `quota` result, and the log path. Go runs show Go usage, not dollars.

A test run has no time limit. Only a stall stops it: no output for 300 seconds by default.

A Ctrl-C or stop signal ends the job as `failed` with reason `interrupted`. The command cleans up everything, and the interrupted job does not count against the model's record.

## Quota behavior

- A Go quota error, from the 5-hour window, the weekly window or the monthly limit, gives status `quota`. It includes `resets_at` when Go gives one. While other work remains, the lead waits and retries after `resets_at`. It sends the job to Sonnet on your plan only when everything waits on that job, or when you passed `--urgent`. With no `resets_at`, as with a monthly limit, the lead sends the job to Sonnet.
- Your helper settings hold the quota behavior for each role. A setting can send quota jobs to Sonnet at once.
- A model that is down, because its endpoint errors or sends no first event in the start window, moves the job down the chain: the next connection, then the `bulk` role if you set one. If the chain runs out, the status is `unavailable`.
- A job that fails its tests does not move down the chain.
- The `fallback` role runs only with `--plan-out`. The command never reads your plan's limits.

## Quality guard

- Tests decide pass or fail on written code. The command never reports `done` for a write job with a failing test.
- A failing test gets its failure text once, then a second run. A second failure ends the job as `failed`, with the log path, and commits nothing. The lead can then send the job to Sonnet on a fresh worktree.
- A write job's diff must stay inside its scope. It must not change `.git`, `.claude/`, `.github/`, `.opencode/`, hook or CI files, or package scripts, unless the brief lists them. A stray or untracked file outside the scope fails the job.
- The command makes the commit itself, with your git identity. The worker never commits. Before it commits, the command runs Anthology's attribution and privacy checks on the message and the diff. It refuses the commit when either check fails. The message comes from the spec's title, not from model text.
- Claude checks helper output before it merges. The lead checks a diff of 200 changed lines or fewer itself, when the tests are green and the scope and stray-file checks pass. A larger diff, or a diff that touches a security-sensitive path, goes to a Sonnet review.
- The helper never reviews its own work, and it never gets a review job. Claude uses read-only results as inputs. The results never decide anything.

## The record and the report

After each job, the command records the engine, the model, the mode and the repo, stored as a hash of its path. It records whether the job passed on the first run, passed after a retry, or failed. It also records the tokens, the time and the cost. The record keeps the last 50 outcomes per model and mode. It lives in Anthology's own user state, outside the repo, and nothing uploads it. The record never changes your roles.

`anthology helper report` covers the last 7 days by default. It shows:

- Claude tokens by model, from your local session transcripts. Helper runs write no transcript, so they do not count as plan tokens.
- Helper jobs by status, and the share of eligible jobs the helper took.
- Go usage, in total and per passed job.
- Spend per connection.
- Fix rounds on helper work, next to fix rounds on comparable Claude work. This is the quality signal.

## Allowing the command without a prompt

Setup adds no allow rule. To let the lead run `anthology helper run` without a prompt, add `Bash(anthology helper run:*)` to your own Claude Code allow rules by hand. Those rules also apply inside the worker, so keep them narrow.

## Where Claude usage goes

The main session is the largest Claude cost. Running the main session on Sonnet saves the most. That choice is yours. Anthology only tells you where the Claude usage goes.

`CLAUDE_CODE_SUBAGENT_MODEL` is a different setting. It makes every agent run on one model. See [Agent models](agents.md#agent-models).

## Terms

Anthropic does not support routing Claude Code to non-Claude models through a gateway. The `go` roles do that, so you decide whether to use them. Your Anthropic organization sets its own rules for Claude Code and API use. Check that the `console` route is allowed under those rules before you use it.

## Turning it off

- Set `"helper": false` in `.claude/anthology.json`, or remove the line. Session start then stops adding its line, and `anthology helper run` prints `unavailable`.
- Run `/anthology:setup remove` to take out what setup wrote to Anthology's user state, and to delete the record. It leaves `.claude/anthology.json` alone.
- Delete the key file to stop using your key. The helper then reports `unavailable`, and the lead sends the work to Sonnet.

## What it does not do

- It does not write to your Claude Code settings, your login, the auth in `~/.claude.json`, the keychain login or your provider choice.
- It does not use your Claude plan login. It does not give your Anthropic key to Claude Code or to Anthology.
- It does not run Claude models through `go`.
- It does not judge providers or models. There is no allow list and no block list.
- It does not cap spend, and it does not stop a run because of spend.
- It does not turn on Extra Usage.
- It does not do design work, reviews, UI work, security-sensitive work, work that needs credentials or the web, or any job where "done" depends on judgment.
- It does not keep transcripts. A helper run writes no session file.
- It does not send telemetry.
- It does not install Claude Code or OpenCode, and it does not sign you in to either.

Known limits:

- Helper runs clear the proxy variables. Behind a company proxy, the worker cannot reach OpenCode yet.
- `--untrusted`, and any folder outside an approved repo, answer `unavailable` for now.
- A test run has no time limit. Only a stall stops it: no output for 300 seconds by default.
- A Ctrl-C or stop signal ends a job as `failed` with reason `interrupted`.
