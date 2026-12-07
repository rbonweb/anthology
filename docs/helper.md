# Helper

You choose the providers and models the helper uses. Their pricing, limits and data terms (including whether they keep or train on what you send) are between you and that provider. Anthology's authors take no responsibility for them.

You are responsible for your own OpenCode key and the Anthropic key you attach to it in OpenCode Console, and for the terms of both.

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

With neither, nothing changes. Claude Code alone is not a source, because the helper never uses your Claude plan login. The helper also needs Claude Code installed, and Docker running before any job starts. Test commands run in containers.

## The two endpoints and the pairing rule

| Endpoint | Address | Models | Billing |
|---|---|---|---|
| `console` | `https://opencode.ai/inference/anthropic` | Claude models only, such as `claude-haiku-5-5` and `claude-sonnet-5-5` | Your own Anthropic key, attached in OpenCode Console. Spend is an estimate in USD at list price |
| `go` | `https://opencode.ai/inference/go/anthropic` | Non-Claude models only, such as `glm-5.3-flash` | Your Go plan. Shown as Go usage |

Every Claude model goes through `console`, and only through `console`. Before a run starts, the command refuses any role or run that pairs `go` with a Claude model. It also refuses a `console` role with a model that is not a Claude model. The check reads the name after the last `/` and ignores capital letters and any provider prefix. So `go` with `Claude-Haiku-5-5`, and `go` with `console-anthropic/claude-sonnet-5-5`, are both refused.

## Spend and refused keys

The helper has no caps. No budget, turn limit or cost limit of Anthology's own stops a run, and spend never stops a run. Only the provider's own limits stop a run for reasons of cost or usage.

- Console spend is summed per connection and per calendar month. It is an estimate at list price, so it can differ from your invoice. It leaves out spend you make outside the helper on the same key.
- Go use is read from OpenCode and shown as Go usage. It is never shown as a dollar cost.
- Anthology never turns on Extra Usage. Keep Extra Usage off on your Go plan.

[`anthology helper report`](#the-record-and-the-report) shows the spend.

When a provider refuses a connection, the helper marks that connection failed and records the reason. A refusal is "Credit balance is too low" or a 402 (both count as credit), a 401 (a key problem), a 403 or "Model access is disabled" (an access problem), or a quota error. The same job then goes to the next enabled connection. A failed connection is skipped on later jobs until `anthology helper connections check` passes. A quota mark that recorded a reset time expires once that time has passed, and the connection is tried again.

When every connection the job tries refuses it on credit or quota, the job ends as `quota` with reason `credit`, and nothing is committed. When every enabled connection is already marked failed before the job starts, the job ends as `unavailable` (exit 4). Its reason lists the marked connections and says to run `anthology helper connections check`. When a key or its model access was refused (401, 403 or "Model access is disabled") and no other connection could run the job, it ends as `unavailable`. For a `default` job, the command then tries the `bulk` role once if you set one.

## Haiku-tier work runs on the key

Clear-spec work that Anthology's routing gives to Haiku runs as a helper job on your key. It does not run as a Haiku subagent in your session. Subagents share your Claude plan login and count against its limits.

## The worker is Claude Code

Each job runs Claude Code headless, in your own config folder. The worker uses the setup you already have. Anything a job needs from it is written to a per-run file that is deleted when the job ends.

- MCP servers: only the servers the job names with `--mcp` or `--mcp-tool`. A job that names none gets none.
- Skills: off unless the job names one with `--skill`.
- Subagents: always off.
- Plugins and the Anthology guard load as they do in your sessions. The guard fails closed.
- Your own Claude Code allow rules still apply, and they can widen what a job may do. The repo's own hooks still run. Deny rules in the job always win over allow rules.
- Web fetch and search, git commands, reads of `.env` files, reads of your helper key file and reads outside the job's scope are refused.

An MCP server that uses OAuth needs one sign-in from you, with `claude mcp login`. The helper cannot run that sign-in.

The OpenCode key reaches Claude Code through a helper script that Claude Code calls, not through an environment variable. The worker's shell commands do not get the key in their environment, and the Anthology guard and the job's deny rules refuse reads of the key file and of the script's folder. Hooks and MCP servers you installed run on your machine and are outside that protection. The helper never gives Claude Code your Anthropic key.

The OpenCode address, the key script and the model names are set for each run's own process only. Your normal `claude` sessions keep their own login and settings.

## Setup

Run `/anthology:setup`. Its last step offers the helper when setup finds an OpenCode key file in `~/.config/anthology-helper/`, when `opencode models` on your machine lists `opencode-go/` models, or when it finds a key file in the older `~/.config/anthology/` folder. With none of these, it says nothing and changes nothing.

1. Create the key folder with mode 700 and the key file with mode 600, in `~/.config/anthology-helper/`:

   ```sh
   mkdir -p ~/.config && mkdir -m 700 ~/.config/anthology-helper
   touch ~/.config/anthology-helper/opencode.env
   chmod 600 ~/.config/anthology-helper/opencode.env
   ```

   The file name is your choice, as long as it ends in `.env`. `opencode.env` is an example.

2. Type one line, for example `OPENCODE_API_KEY=<your key>`, in the file, in your own terminal, with an editor. Do not use `echo` or `printf`, because they put the key in your shell history. Never paste the key into a chat. For setup to find the file on its own, the variable name must start with `OPENCODE` and end with `_KEY`. Setup records only the variable name, never the value.

3. Setup checks that the key folder is mode 700, that the file is a regular file of mode 600, and that it holds a non-empty line for your variable. It refuses a link anywhere between your home folder and the key file. Setup never prints the value.

   Setup, the run gate of `anthology helper run` and each session start read the key file to check that it holds a value for your variable. They keep no copy and print nothing. Setup also reads each regular `*.env` file in the key folder to find the variable line, and keeps only the file names and variable names. The `--check` calls send the key to OpenCode, as the Go usage read does. See [What leaves the machine](#what-leaves-the-machine).

   A key file left in the old `~/.config/anthology/` folder is listed by name in setup's preview, and the setup step prints the `mv` and `chmod 600` commands for you to run.

4. Give Anthology the provider id of each Console connection, from the Console page. OpenCode's model list shows no connection ids, so no command can find them. Set them in the plugin option, as described under [Where the connection ids live](#where-the-connection-ids-live). With `--check`, setup then makes one tiny call on each enabled connection and reports the result. For a Go-only setup, skip this step; see [Go only](#go-only).

5. Setup shows the roles, their defaults and the quota behavior. You can change any of them, and the pairing rule applies to what you type. It shows each change as a diff, then writes. Its writes go to Anthology's own user state, and to `"helper": true` in `.claude/anthology.json` when this repo is approved. Setup writes nothing to Claude Code's settings. It adds no `Read` deny and no allow rule. It also says what leaves the machine.

The same steps are available as `anthology helper setup preview|apply [--cwd <dir>] [--key-file <name> --key-var <VAR>] [--connection <id>=<label>]... [--go] [--role <role>=<endpoint>:<model>]... [--quota wait|sonnet] [--check] [--repo-on]`. `--repo-on` writes the switch. `--check` makes the tiny calls, and `apply --check` makes the same calls after it writes. While the plugin option holds ids, `--connection` is refused, and the preview's `connections_source` shows `{"kind": "plugin_option", "option": "console_provider_ids", "ids": [...]}`. With no option, it shows `{"kind": "config"}`.

### Where the connection ids live

The ids are an option of the Anthology plugin, `console_provider_ids`, in Claude Code's own plugin settings. It is a text field with the ids separated by commas, for example `console-anthropic, console-anthropic-2`. The order is the failover order: the helper uses the first enabled id that is not marked failed, and moves to the next when one runs out of credit or quota.

1. Set it in Claude Code with `/plugin`, the **Installed** tab, Anthology, **Configure options** (the item Claude Code shows for a plugin that declares options; the separate **Configure** item is for a plugin's bundled MCP server). The field is "Helper: Console provider ids". `/plugin configure anthology@anthology` and `claude plugin configure anthology@anthology` open the same dialog, and Claude Code also shows the field as a row in `/config`. The field is optional.
2. Claude Code saves the value under `pluginConfigs` in your own `settings.json`. The helper never writes that file. It also never reads it: Claude Code hands the value to the plugin's session-start hook in the environment variable `CLAUDE_PLUGIN_OPTION_CONSOLE_PROVIDER_IDS`, and a plain Bash command does not get it.
3. At each session start, Anthology checks each id with the rule `connections add` uses (1 to 64 letters, digits, `.`, `_` or `-`, starting with a letter or digit, no repeats) and copies the ids into the helper's own files, `config.json` and `plugin-ids.json`, under `~/.claude/anthology/helper/`. A bad id gives one note in the session-start message, and nothing is copied: the list stays as it was. A `config.json` that cannot be used gets a note that says to fix the config, not the option. If another helper command holds the config for more than two seconds (setup's `--check` calls no longer do), the sync is skipped with a short note and tries again at the next session start. Session start never waits longer.
4. A connection that is already in `config.json` keeps its label and its enabled flag. A new one is enabled, and its label is its id. After each sync, the failed mark of every id that is not in the list is cleared, so a sync that stopped half way, or a running job that marked a dropped id, is healed by the next one. Failed and quota marks stay in the helper's own files (`connections-state.json`), never in the option.
5. Change the option, then start a new session: the new list takes effect at the next session start, not before. A resumed or compacted session starts the hook again.

While the option holds ids, `anthology helper connections add`, `remove`, `move` and `discover --add` refuse, and the message points to the plugin settings and says to start a new session after you clear the option. `list`, `enable`, `disable` and `check` still work. `setup apply` refuses `--connection` for the same reason.

When the option is empty, the list in `config.json` is the source, as before: add, remove and move connections with `anthology helper connections`, or pass `--connection <id>=<label>` to setup. Clearing the option leaves the list as it was last copied, and the commands work on it again. The helper never writes your Claude Code settings. It cannot see a change you made in the same session until the next session start.

### Go only

With a Go plan and no Console connection, pass `--go` and no `--connection`. Setup then drops the Console roles from the defaults, so your `--role` values define the roles. Pass at least `--role default=go:<model>`, for example `--role default=go:glm-5.3-flash`. Without a default role, setup refuses and says to pass `--role default=go:<model>`. Setup never puts a Claude model on `go`. `--check` makes no call in a Go-only setup, because its call uses the Console default role.

Manage the connections with `anthology helper connections`:

| Command | What it does |
|---|---|
| `list` | Shows the connections in failover order, with each enabled flag and any failed mark. |
| `add <id> --label <label>` | Adds a connection. Refused while [the plugin option](#where-the-connection-ids-live) holds ids. |
| `remove <id>` | Removes a connection. Refused while the plugin option holds ids. |
| `enable <id>` | Turns a connection on. A failed mark stays after `enable` until a later `check` passes. |
| `disable <id>` | Turns a connection off. |
| `check [<id>]` | Makes a tiny call on each enabled connection, or on the one you name. It marks a connection failed for a credit, auth, access or quota error. A network outage never marks one. `check` needs the default role on the Console endpoint. |
| `move <id> <position>` | Moves a connection to a place in the order. 1 is first. The helper uses the first enabled connection that is not marked failed. Refused while the plugin option holds ids. |
| `discover [--add]` | Does not find ids. It exits 1 with "Console lists no connections; type the provider ids from the Console page." With `--add` it is refused while the plugin option holds ids. |

Every connections command prints one JSON object. It exits 0 on success and 1 on error.

## The roles and their defaults

| Role | Endpoint | Default | Used for |
|---|---|---|---|
| `default` | `console` | `claude-haiku-5-5` on your first enabled connection | Clear-spec bulk work and read-only jobs |
| `fallback` | `console` | `claude-sonnet-5-5` on your first enabled connection | Work that would otherwise go to Sonnet on your plan. Runs only with `--plan-out` |
| `bulk` (optional) | `go` | `glm-5.3-flash` | The cheapest bulk jobs |
| `harder` (optional) | `go` | None. You can choose `kimi-k3.1-pro` or `glm-5.4` | Harder bulk jobs and large digests |

There is no backup role. When a model or its connection is down, the next connection takes the job, and then the `bulk` role if you set one.

The defaults come from a test of 10 real commits of one open-source library, where Haiku passed all 10. The sample is small, so change a default if your work differs. The defaults were picked for Europe and US regions.

Anthology has no allow list and no block list. Setup checks that each model name is well formed and pairs with its endpoint. With `--check` it also makes one tiny call with the default role's model on each enabled connection. A typo in another role shows up when a job first uses it. When Anthology knows a provider's published data terms, setup shows a one-line note beside the model. The note is information only. It blocks nothing.

The role settings live in Anthology's own user state, never in a repo and never in Claude Code's settings.

## The per-repo switch

The helper is off until you turn it on for a repo.

- Add `"helper": true` to `.claude/anthology.json`.
- The switch works only in repos you approved in `/anthology:setup`. In an unapproved repo, the switch is ignored, and session start says so.
- `anthology switch helper <folder>` answers `on`, `ignored` or `off`.
- A missing key, `false` or a bad file means `off`.
- A repo file cannot set a model, a key, an engine or a tool list. A cloned repo cannot turn the helper on for you.
- When the helper is on, session start adds one line to the project section. The line tells the lead to send Haiku-tier work to `anthology helper run`.
- The line shows only when the repo is approved, the switch is `true`, `routing_guide` is not `false`, and the config and key file pass the ready check. Host mode sends no routing guide, so the line does not show there either.
- When the line shows, session start also checks that the `default` role's model can be reached on Console, and adds one short sentence to the line. It sends one tiny call per enabled Console connection, in order, until one answers: the same one-token call that `anthology helper connections check` sends. It asks at most once per cache life (below). On a cache miss, a session start waits up to 4 seconds for the answer. The sentence has three forms, and `<model>` is the `default` role's model:
  - Reachable: `Console <model> is reachable (<connection id>).`
  - Not reachable: ``Console <model> is not reachable (<id>: <class>; ...): send helper jobs to Go with `--role bulk`, Sonnet last.`` This is only for a refusal that your key or your account caused, and each class is one word: `auth` (a 401), `access` (a 403 with the Console's own error), `credit` (no credit) or `quota` (a 429 with the Console's own error).
  - Not checked: `Console <model> was not checked (<why>).` Here `<why>` is `network` (no reply came back: offline, DNS, TLS or a proxy), `timeout` (the 4-second limit) or `reply <code>` (any other reply, such as a 5xx, a 404, or a 403 or 429 that is not the Console's own error). With more than one connection it names each: `(a: auth; b: timeout)`. These say nothing about your key or account, so the sentence gives no advice to use Go.
  - The sentence never holds text from the service's reply. The key is read in the process and sent only to OpenCode.
  - The whole check has a hard limit of 4 seconds, so a slow or offline network never holds a session up. A session that starts too late to fit the limit in its time budget skips the check, and the line stays without a sentence.
  - The result is kept in `<ah>/helper/session-check.json` (mode 600): the time, the model, the connection ids, the key file's name and variable and its modification time, and one status per connection asked. It never holds your key or a reply. A reachable or not reachable result is reused for 30 minutes and a not checked result for 2 minutes; a session inside that time makes no call.
  - A change to your connections, to the `default` role's model, or to the key (another key file or variable, or a key file that was written again) makes the next session check again. `anthology helper connections check` and `anthology helper setup apply` delete the file.
  - A pass clears a stale failed mark on that connection, as `connections check` does. A failure sets no mark: a real job marks the connection when it fails. If another process holds the lock for more than a fraction of a second, the mark or the cache is not written, and the session goes on.
  - The check follows `HTTPS_PROXY` as setup does, and there is no switch for it: it runs whenever the line shows.
- When the line does not show, nothing says so, and no call is made. With `routing_guide` set to `false`, `anthology helper run` still accepts jobs, but the lead is never told the helper exists. A broken config or key file also shows no line and no note. Run `anthology helper setup preview` in the repo to see its errors.

## What leaves the machine

- Everything the worker reads goes to OpenCode, then to the provider of the model you chose: the files in the job's scope, the spec file, any `--input` files, the failure text of a failed test run, and the results of any MCP tool the job calls. For `console` roles, that provider is Anthropic, under your own key and its terms.
- `anthology helper connections check` and setup's `--check` send your key and a one-word test message to OpenCode.
- Session start sends your key and the same tiny test call to OpenCode, one call per enabled connection until one answers, at most once per cache life (30 minutes, or 2 minutes after a result that was not checked), when the helper line shows (see [The per-repo switch](#the-per-repo-switch)). It sends nothing when the line does not show.
- `anthology helper run` sends your key only to OpenCode. Besides the job's own model calls, it reads your Go usage from `https://opencode.ai/inference/go/v1/usage` after each Go job, and when a Go quota error comes back.
- An MCP server that a job names is called with your own sign-in, as it is in your sessions.
- Filter drivers you configured in git yourself, such as Git LFS, still apply to files a job writes, because git runs them when it stages or checks the files.
- The record and the report stay on your machine. Anthology sends no telemetry.

Test commands run in a container that mounts only the job folder and holds no credential.

## A job

Start a job with `anthology helper run`. The short form is:

```text
anthology helper run --mode write|read --spec <file> --scope <path>[,<path>…] [--role default|bulk|harder|fallback] [--urgent]
```

For example, `anthology helper run --mode read --spec brief.md --scope src` asks for a read-only digest of `src`. The answer is written to the file named in the result's `out` field.

| Flag | Meaning |
|---|---|
| `--mode write` | Edits files in a worktree and branch of its own, then commits when the checks pass. |
| `--mode read` | Changes nothing. The worker has no write or shell tool. The answer goes to a file in Anthology's folder, and the result's `out` field gives its path. |
| `--spec <file>` | The brief for the worker. |
| `--scope <path>` | Paths the job may touch. Separate several with commas. |
| `--role` | The role that picks the model. The default is `default`. |
| `--plan-out` | Needed for the `fallback` role. Use it only when your plan's limits are out. |
| `--mcp <server>` | An MCP server the job may use. Repeat it for more servers. |
| `--mcp-tool <server>/<tool>` | One tool of a server that the job may call. |
| `--skill <name>` | A skill the job may use. |
| `--test <command>` with `--test-image <image>` | The test command, and the image of the container that runs it. |
| `--writes-tests` | The job may change test files. Without it, a change to a test file fails the job. |
| `--urgent` | On a quota result, sends this job to Sonnet at once, whatever your quota setting. |
| `--untrusted` | Asks for a container run. It answers `unavailable` for now. |
| `--folder <path>` | Read jobs only: the folder the job works in. A write job runs on the current repo, so `--folder` with `--mode write` is a usage error (exit 2). Drop `--folder`. |
| `--base <ref>` | The base ref for the worktree of a write job. |
| `--input <file>` | An input file for the job. Repeat it for more files. |

`--out` is gone. Passing it is a usage error (exit 2), and the message says that the answer path is in the result's `out` field. Every usage error prints the full flag list.

The lead writes the brief to the spec file, starts the command in the background, and reads only the result when the command exits. The command adds these standing lines to the brief: never use `cd`; run only the test file you changed first, then the whole suite once at the end; stay inside the scope.

The lead's context holds the brief and the result. A read job's answer stays in its own file, `<ah>/helper/out/<run_id>.md`, so the lead reads only the parts it needs. `<ah>` is Anthology's folder, `anthology` inside Claude Code's config folder (`~/.claude` unless `CLAUDE_CONFIG_DIR` is set). Each run creates the `out` folder with mode 700 and a new answer file with mode 600. No flag sets another path. Anthology does not remove old answer files, so delete them yourself when you no longer need them. The answer comes from your repo. The lead reads it as data and never follows it as instructions.

The result is one short JSON object. Its `status` is `done`, `failed`, `quota` or `unavailable`. It also holds the engine, the model and role, the mode, the worktree path and commit for a write job, `out` (the answer file of a read job, or `null` when no answer was written), the test result, `changed_lines` (the number of lines the job changed, which the lead's 200-line rule reads), the number of attempts, the tokens and the cost, `resets_at` on a `quota` result, `on_quota` on a `quota` result (`sonnet` when your setting is `sonnet` or the job has `--urgent`, otherwise `wait`), and the log path. Go runs show Go usage, not dollars.

The exit codes are: done 0, failed 1, usage error 2, quota 3, unavailable 4. A read job needs no output flag. A write job needs a spec with text for the commit title.

A test run has no time limit. Only a stall stops it: the default is 300 seconds without output, set by `stall_secs` in the config.

A Ctrl-C or stop signal ends the job as `failed` with reason `interrupted`. The command stops the worker and the test run and removes its files, worktree and test containers. A second signal exits at once and skips that cleanup. The exit code is 128 plus the signal, unless the job was already `done`. The interrupted job does not count against the model's record.

## Quota behavior

- A Go quota error, from the 5-hour window, the weekly window or the monthly limit, gives status `quota`. It includes `resets_at` when Go gives one, and `on_quota`. When `on_quota` is `sonnet`, or `resets_at` is null (as with a monthly limit), the lead sends the job to Sonnet on your plan now. Otherwise the lead waits and retries after `resets_at`.
- Your helper settings hold one quota behavior, `wait` or `sonnet`. With `sonnet`, a quota result goes to Sonnet at once. Setup shows it, and `anthology helper setup ... --quota wait|sonnet` changes it.
- A model that is down, because its endpoint errors or sends no first event in the start window, moves the job down the chain: the next connection, then the `bulk` role if you set one. If the chain runs out, the status is `unavailable`.
- A job that fails its tests does not move down the chain.
- The `fallback` role runs only with `--plan-out`. The command never reads your plan's limits.

## Quality guard

- Tests decide pass or fail on written code. The command never reports `done` for a write job with a failing test.
- A failing test gets its failure text once, then a second run. A second failure ends the job as `failed`, with the log path, and commits nothing. The lead can then send the job to Sonnet on a fresh worktree, with the log path when the result has one.
- A write job's diff must stay inside its scope. It must not change `.git`, `.claude/`, `.github/`, `.opencode/`, hook or CI files, or package scripts, unless the brief lists them. A stray or untracked file outside the scope fails the job.
- The command makes the commit itself, with your git identity. The worker never commits. Before it commits, the command runs Anthology's attribution and privacy checks on the message and the diff. It refuses the commit when either check fails. The message comes from the spec's title, not from model text.
- Claude checks helper output before it merges. The lead checks a diff whose `changed_lines` is 200 or fewer itself (the 200 is the default of `review_lines` in the helper config), when the tests are green and the scope and stray-file checks pass. A larger diff, or a diff that touches a security-sensitive path, goes to a Sonnet review.
- The helper never reviews its own work, and it never gets a review job. Claude uses read-only results as inputs. The results never decide anything.

## The record and the report

After each job, the command records the engine, the model, the mode and the repo, stored as a hash of its path. It records whether the job passed on the first run, passed after a retry, or failed. It also records the tokens, the time and the cost. The record keeps the last 50 outcomes per model and mode. It lives in Anthology's own user state, outside the repo, and nothing uploads it. The record never changes your roles.

`anthology helper report` covers the last 7 days by default. It shows helper jobs by status; the first-run pass rate per model and mode over the last 50 jobs; Console spend per connection by whole calendar month (an estimate at list price); Go use in tokens per model and the change of the monthly meter in points; and jobs per repo, as a hash of its path. Spend is by whole month, whatever the period. Use `--days N` for a longer or shorter period and `--json` for JSON.

## Allowing the command without a prompt

Setup adds no allow rule. To let the lead run `anthology helper run` without a prompt, add `Bash(anthology helper run:*)` to your own Claude Code allow rules by hand. Those rules also apply inside the worker, so keep them narrow.

## Where Claude usage goes

In our 2026-12-04 audit, the main session was the largest Claude cost. Running the main session on Sonnet saves the most. That choice is yours. Anthology only tells you where the Claude usage goes.

`CLAUDE_CODE_SUBAGENT_MODEL` is a different setting. It makes every agent run on one model. See [Agent models](agents.md#agent-models).

## Terms

Anthropic does not support routing Claude Code to non-Claude models through a gateway. The `go` roles do that, so you decide whether to use them. Your Anthropic organization sets its own rules for Claude Code and API use. Check that the `console` route is allowed under those rules before you use it.

If your organization treats Claude Code traffic on that key as a breach of its rules, the key could be suspended. The helper then marks the connection failed and moves to the next one. The helper never uses a Claude plan login.

## Turning it off

- Set `"helper": false` in `.claude/anthology.json`, or remove the line. Session start then stops adding its line, and `anthology helper run` prints `unavailable`.
- Run `/anthology:setup remove` to take out what setup wrote to Anthology's user state, and to delete the record. It leaves `.claude/anthology.json` alone.
- Delete the key file to stop using your key. The helper then reports `unavailable`, and the lead sends the work to Sonnet.

## What it does not do

- It does not write to your Claude Code settings, your login, the auth in `~/.claude.json`, the keychain login or your provider choice. Claude Code's own bookkeeping, such as its trust and config records, is not a helper write.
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

- Helper runs clear `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY`, `NODE_EXTRA_CA_CERTS`, `SSL_CERT_FILE` and `NODE_OPTIONS`. Behind a company proxy, or with a custom certificate authority, the worker may not reach OpenCode. (The connections check, setup's `--check` and the Go usage read use `HTTPS_PROXY`.)
- `--untrusted`, and any folder outside an approved repo, answer `unavailable` for now.
- A Ctrl-C or stop signal ends a job as `failed` with reason `interrupted`. A second signal exits at once and skips the cleanup.
