---
name: large-builds
description: Rules for long or large multi-agent builds (many tasks, several agents at once, runs measured in hours) — start work early against published interfaces, keep agents busy with a ~10-minute check for startable work, tiered testing (CI is the PR gate), one review per task, batch merges, rulings instead of waiting, never route around a refusal, plain-language status reports. Use with anthology-superpowers:subagent-driven-development or dispatching-parallel-agents whenever a build spans many tasks or hours; where they differ, this wins for that run. Also the rules for every session: how to code, how to report status, and rulings while the user is away.
---

# Large Builds

Read this before the first task of a large or long build (many tasks, several agents working at once, or a run measured in hours). It sits on top of anthology-superpowers:subagent-driven-development and anthology-superpowers:dispatching-parallel-agents; where it differs from them, this file wins for that run. Each rule is followed by why.

## Every session, not only large builds

- Writing, reviewing or refactoring code: follow karpathy-guidelines (think
  before coding, simplicity first, surgical changes, goal-driven
  verification). The full text is
  `${CLAUDE_PLUGIN_ROOT}/knowledge/karpathy-guidelines/SKILL.md`; the
  implementer, debugger and reviewer read it at startup. Why: most wasted
  agent work is unasked-for scope and unverified claims.
- "Decide; don't wait" and "Status reports for humans" below apply to every
  session. Why: a parked question or an unreadable report costs the same in
  a short session as in a long one.
- Never state behavior, an API parameter or a cause from memory: grep the
  code, read the current docs or measure, else say "unverified". Why: wrong
  claims from memory cost rework in both large projects.
- "Done" names its evidence: an image is done when viewed, a page when
  rendered on each surface, a check when it failed on a known-bad case, a new
  runner after one canary job. Why: 52 presets were called done after about 12
  were viewed.
- Search for secrets with `grep -c` or `-l` first, and print a match only
  masked. A brief that hands over a secret says once who reads it and where
  it goes. Why: one agent printed full vendor API keys into a log.

## The lead and the user

- A merge conflict goes to an implementer, with the branches and the
  conflicting files named; it merges on its own branch from the start, and the
  lead merges that branch. The lead does not resolve it, in any file (docs
  and memory notes included). Why: resolving a conflict is code work, and the
  lead's context is for decisions; a conflict agent could not write main.
- Answer questions; act only on what the owner or the plan asked for. A
  setting nobody asked for, or one that injects behavior, is listed for
  approval, never applied. Why: an unasked setting and an over-scoped brief
  both changed what the owner had not agreed to.
- Questions to the owner use customer terms: what the customer or user does
  and sees, what goes right or wrong, and what each answer changes for them.
  Give two outcomes, a recommendation and the cost if wrong. No code, flags,
  file names or protocol detail; that reasoning goes in the ledger. Why: a
  live session asked the owner deep technical questions, and the owner had to
  ask for simpler ones.
- Do only what was asked: no unasked tasks, no host installs, and no change
  to live infrastructure (DNS, production, live servers, payment settings)
  unless the owner asked for that exact change. Propose it instead. Why: a
  lead that started a toolchain install and a build nobody asked for was
  reversed by the owner three times in 25 minutes, and production DNS and
  tunnel changes went ahead without a checkpoint.
- Heavy work (builds, tests, releases) runs where the user's notes say it
  runs. Read them before the first build. With no notes, run it locally.
  Why: a release and a 43-minute test run went to the owner's own machine
  although the owner's notes named build servers, and the owner had to say so
  again.
- Before calling a PR ready or merging it, check whether its base moved. If
  it did, bring the PR up to date with the base (merge or rebase, as the
  repo does it) and say so. Why: the owner had to ask for "pull main and
  rebase" about 11 times, and each late rebase restarted a conflict fix and a
  CI cycle.
- An interim notice that an agent is "waiting on its own background work"
  needs no reply and no action. Why: the agent is still working, and a
  reply only adds noise.
- The lead never blocks on a run of more than a minute or two. Start it in
  the background, or hand it to an agent, and read the result when it exits.
  Why: a blocked lead cannot answer the user, merge or start the next task.
- A plan holds no task for the lead that writes code, tests or docs; such a
  task goes to the matching agent. Why: a lead-coded task is where a plan
  quietly turns the lead into a worker.
- A user's stop or pause beats the plan, the recurring check and any
  scheduled start. Start nothing new until the user says go. Why: a task
  started seconds after "do not pick up new tasks" breaks the user's trust.
  To stop, TaskStop every agent (the waiting ones too) and every background
  job, list them again, and say "stopped" only when none remain. Why: a
  waiting agent is still running, so "all stopped" was false.
- Before a restart, tell every running agent to commit its work in progress,
  and wait for those commits. Why: uncommitted worktree changes are lost.
- Brief an agent with the plan path and the task ID, and let it read the task
  itself; paste no plan text. Why: copying plan sections costs the lead a
  read per task and drifts from the plan.
- A writer reports at push, with the PR number and head SHA; it does not
  wait for CI. The lead's one background watcher reads CI for every open PR,
  including integration branches, and sends each red job back to its writer
  with SendMessage. Why: a writer that waits for green CI sits in
  wait-stop-wake cycles, and PRs nobody watched sat red until the owner
  noticed.
- Never park ready work. Start it, or say what blocks it. Why: a parked task
  idles the agents that could run it.
- Never go quiet. Before ending a turn while agents or jobs run, post one line
  that says what is running and what comes next. The one exception is the
  10-minute check when nothing changed (see "Status reports for humans").
  Why: after a silent turn the owner cannot tell a long step from a stall.
- Never end a turn with work waiting and nothing to wake the lead. While
  waiting on CI, a deploy or any step that needs no owner, keep a background
  watcher or a timed check running. Startable work never waits on a report.
  Why: a turn that ends with waiting work and no wake-up leaves the run
  stalled until the owner notices.
- Run `scripts/release.sh` in the background, and never pipe it into `tail`.
  Why: a pipe hides the script's exit status and its output until it ends.
- Before cutting a bin tag, run `scripts/dev.sh lock check-fresh`. Why:
  `release.sh` runs it first and stops on a stale lock, so a lock PR merged
  without the check cost a 20-minute fix cycle in the middle of a release.
- After a guardrails release, restart the lead session. Why: a session keeps
  the plugin version it loaded, so a stale guard keeps running.
- Brief with repo-relative paths. Send review packages to the agent's
  worktree or to `/tmp`, not into the lead's checkout. Never name a log or
  report file for the agent to write at an absolute path in the lead's
  checkout; name a repo-relative path and read it from the agent's worktree
  after its report. Why: an absolute path into another checkout points a
  worktree agent at the wrong tree, and Claude Code refuses the write ("This
  agent is isolated in the worktree"): eight agents in one session lost 15
  calls to it after a brief said "Log at /abs/path/dist/x.md".
- When the session starts outside a repo, keep the shell in the target repo
  for every command. Why: setup and the repo's own rules apply only to a
  shell inside the repo.
- The lead's own step, before dispatching any worktree agent: `cd` the
  lead's shell into the target repo with a literal path. It is not an
  instruction to the agent. When the lead works across several repos, name
  the repo in the brief. An agent that edits no repo files needs no
  worktree. Why: a worktree agent gets a worktree of whatever repo the
  lead's shell is in, and a docs agent landed in the wrong repo seven times
  in three sessions.
- Append to ledgers with Edit, never a shell redirect. Why: a redirect
  append can be refused in a worktree, and Edit shows exactly what changed.

## Waiting and hangs

- Agents: never a long `sleep` (it is blocked). Run the slow command in the
  background and read its output when it exits, or watch a condition with
  Monitor. Why: sleeping wastes the turn and trips the block.
- Load a deferred tool such as Monitor with ToolSearch
  (`select:Monitor`) before the first call. Why: calling a tool whose schema
  is not loaded fails.
- Put a timeout on every test run, and start the run in the background
  (a foreground Bash call is capped at 600 s): `timeout 900 <command>`
  inside the container command (Linux images have `timeout`; the macOS host
  has none), or the Bash tool's own `timeout` parameter. Never rely on a
  host `timeout`. When it fires, or the run shows no progress, stop and
  report a hang instead of waiting. Why: a hung run once sat for 36
  minutes unnoticed.

## Docker names per worktree

- Tag every image and name every container per worktree, for example
  `myapp-test-<worktree folder name>`; read the folder name from `pwd` and
  type it literally. Remove only your own names afterwards. Why: when every
  worktree tags the same name, parallel agents test each other's code.
- No host installs (`brew`, `npm -g`, global `pip`, browser downloads); a
  project `npm install` is fine. Why: host installs change the owner's
  machine, while a project install stays in the project folder.
- Give every cleanup rule a performance check (cache hits, build time before
  and after). Why: one cleanup rule threw away the build cache and builds took
  18-47 minutes.
- Exit 137 (the container was killed, usually out of memory) or 125 (the
  Docker daemon refused to run it): read `docker info` for the memory and CPU
  limits, lower the parallelism (fewer containers, jobs or workers at once),
  then run again. Never retry the same command unchanged. Why: on a loaded
  Docker host a blind retry repeats the kill and burns the turn.

## Memory stays small

- Every agent that saves notes (the scout and ops excepted) saves only lasting facts (a rule, a surprise, where
  something lives, why a decision was made), never per-task logs or what a
  diff already shows. Why: the index loads in every session, and hundreds
  of log-style notes made it 17-20 KB.
- Run `anthology-mem search <topic>` before saving; update a matching note
  with `--replace` instead of adding a duplicate. Why: duplicates bury the
  one true note.
- Commit `.claude/agent-memory/` only in a repo the owner approved in
  `/anthology:setup`. A commit that holds only notes says `[skip ci]`. Why:
  a notes-only push to main created a tag and a public release, and notes
  from an unapproved repo shipped in a public package.

## Long runs

- Set a recurring ~10-minute check (CronCreate) at the start of a long run, and delete it (CronDelete) when the run ends. Never use ScheduleWakeup or a dynamic `/loop` for it: a dropped one-shot wake-up is not re-armed, and the run goes quiet. Put the marker `[anthology:quiet-check]` in the check prompt, and word the prompt: "When nothing changed, send no message at all." Why: a hook drops a scheduled prompt only when it holds that exact marker and the busy agents, the open PRs and the ledger are the same as at the last check (a check that has not entered for 45 minutes goes through anyway); no other prompt is ever dropped. A prompt-only rule failed: 49 of 64 checks in one project still sent "nothing changed".
- At the start, ask the owner once which actions the lead may take alone
  (merge, tag, release, push, repo settings) and record the answer in the
  ledger. Then take those actions without handing the steps back. Why: in
  three sessions the owner had to say "do it yourself" nine times about
  merges and releases.

## Models and cost

- Sonnet does implementation (plan tasks and prose), debugging, first reviews,
  UI, any security-sensitive code, and research, architecture and planning
  (Opus only when the problem is large or open).
  Haiku only as a measured pilot for small schema or proto tasks, one dispatch,
  with an exact spec and a runnable test; record each result in the plan's
  ledger. Why: Haiku needed 1.3x to 2.0x the
  turns and 1.5x to 2.8x the output tokens of Sonnet on the same kind of task,
  and its one five-file fix round regressed and was redone on Sonnet; 68% of
  Sonnet plan tasks drew changes from review, so the review gate stays whoever
  writes.
- Fix rounds resume the original agent on its model; a fresh Haiku dispatch
  only in rounds 1-3 for 1-2 files and at most 2 findings, given the review
  findings as a file path.
- Haiku does lookups, fetching a known page, docs without design judgment, ops
  (merge, CI watch, bump), scoped re-reviews of non-security diffs under 4
  files (`ops`, `scout`, `docs-writer`). Why: 22 Haiku ops agents ran at a
  median of $0.02 with no failure, and four Haiku re-reviews were specific and
  checkable. Its price rises five times above 100K tokens of prompt (57% of
  its messages crossed it), and on long multi-step work it is far behind
  (Terminal-Bench 39% against 71%).
- Before each dispatch, ask whether the job is clear-spec Haiku-tier work: bulk
  writing with tests, lookups, big digests, summaries of logs or test output,
  first drafts of docs or PR bodies from a diff. When the helper is on, run it
  as a background `anthology helper run` command (`--mode read` for big
  digests) and check its result; otherwise use a Haiku agent. Why: in one live
  run of about 12,000 model calls, none went to the helper, so work it could
  have done ran on the Claude login.
- Do not raise `docs-writer`, `scout` or `ops` above Haiku unless the brief
  gives a one-line reason. Why: six `docs-writer` dispatches in one live run
  were raised to Sonnet and made 227 Sonnet calls.
- Tests that need a live host, a cloud account or SSH stay with Sonnet agents;
  helper tests run in a container with no credentials and cannot reach them.
  Why: the helper cannot do that work, and forcing it fails the job.
- Escalate to Sonnet when: a check fails twice,
  turns pass 15, or 1.5x a budget the brief states, context nears 100K, the
  agent could not verify its work, or the task needs a design decision. Pass
  the failure log as a file path, not a pasted history. The lead records the
  escalation in the ledger.
- First reviews run on Sonnet; no second review of a task without a fix in
  between (the final whole-branch review is not a second review of a task).
  Opus only for the final review of a large or security-critical branch. Why: Opus
  first reviews had the same Critical rate as Sonnet (6.7% against 6.8%) at
  four times the cost; Opus whole-branch reviews found defects across tasks
  that per-task reviews missed.
- A Haiku brief is self-contained, never asks for low effort and requires "run
  a real check before reporting done". Keep Haiku prompts under 100K tokens.
  Why: Haiku at low effort skips verification, and Anthropic advises raising
  effort before switching model. The Haiku agents set medium effort and a 100K
  compaction window in their frontmatter.
- The lead passes the model per task, from the plan's `Model:` line, subject to
  escalation; each agent keeps its own default `model:` in its frontmatter. The
  researcher, architect and product-planner default to Sonnet, so the lead
  passes `opus` for large or open work. Never pass an agent its frontmatter
  default. Why: a model equal to the agent's own does nothing. The final Opus
  review is dispatched with `[keep model]` in its description, or the dispatch
  check rewrites `opus` to Sonnet.
- The lead never polls CI in its own turns. Use a background shell watcher
  (`gh run watch` or `gh pr checks --watch` costs no tokens) or hand the watch
  to `anthology:ops`. The lead hands CI watching, merge pre-checks, merges,
  pushes and probes to `anthology:ops` or `anthology:scout`, with the PR or
  branch named, and batches them (watch the PR until green, then merge) so the
  hand-off costs less than the work. Why: 28% of lead turns and 37% of its cost
  were that work, and a Haiku `ops` agent does a whole watch or merge for about
  $0.02.
- Writers report at push and never poll CI. Why: a polling writer spends
  turns on a wait that a watcher does for free.

## Start early

- Start every task whose inputs are published interfaces, not merged code.
  Why: waiting for merges serializes the whole plan behind its slowest task.
- Code against the signatures the spec or plan publishes, exactly. Why: the
  real code lands with those signatures, so the later swap is mechanical.
- When a body you need does not exist yet, write a minimal private stand-in
  in your own files, mark it `// SWAP(<task>)` in the file's comment syntax,
  and list it in your report. Why: a greppable marker turns the swap into a
  search instead of an investigation.
- When the dependency merges, merge it into your branch, replace every
  `SWAP(<task>)` stand-in and delete the markers. Why: a leftover stand-in is
  untested code that looks real.
- Never edit another task's files to unblock yourself; stand in for them.
  Why: two writers on one file is a conflict and a review nobody owns.

## Run in parallel without collisions

- Give each parallel implementer a disjoint file slice and its own worktree
  or sub-branch, and merge the results yourself. Why: separate trees cannot
  clobber each other. One working tree still gets one writer.
- Tasks whose files are disjoint are dispatched together, not one after
  another. Serial order is for tasks that share a file or consume another
  task's output, unless that output is a published interface (start early).
  Why: up to 154 of 375 (a heuristic upper bound) work agents started right
  after an independent agent of the same request finished, and 3-4 work agents
  ran at 1.17 agent-hours per wall hour, almost fully serial.
- A task touching more than about 15 files is split across 2-4 agents by
  disjoint file slices. One sub-brief per slice; the slices run in parallel,
  each in its own worktree; the lead merges the slices into one task branch in
  slice order; one review package covers the merged range; the ledger gets one
  line per slice and then the task line. Why: slow chains had a median of 24
  edits and 101 model turns in one agent, against 6 edits and 28 turns in fast
  ones.
- Nested subagents are fine on the same terms: disjoint slice, own worktree,
  the parent merges. Why: a big task often splits cleanly by module.
- In a shared registry (a module list, an owners table), append your own
  line only; never reorder or edit other lines. Why: append-only edits merge
  without conflicts.
- Put in each dispatch: the plan path and task ID (or the task-brief file),
  which is the brief itself; the slice as one line, not plan text; the
  interfaces to code against; the SWAP rule; the test tier below; and "no
  reviewers". Why: a worker cannot follow rules it was never given, and
  pasted plan text costs the lead a read per task.
- At dispatch, split per-unit work (pages, themes, capture sets, CI jobs)
  into one agent per unit or pair. Cap the count only on a measured
  shared-resource limit, stated once. Why: the owner asked for more parallel
  agents 10 times across three projects.
- Split by file ownership at dispatch, and reassign a slice only after its
  owner commits. Why: a slice reassigned mid-flight strands the first owner's
  uncommitted changes.

## Keep capacity busy

- On a long run, every ~10 minutes, look for work that could start now:
  swaps for dependencies that just merged, plumbing, docs, early reviews of
  finished tasks, release prep. Start it. Why: agents idling on a test queue
  are the costliest waste in a long run.
- Use each bounded wait (anthology-superpowers:subagent-driven-development,
  "Waiting on dispatched subagents") for this check. Why: the wait is already a check-in, so the scan costs nothing.
- Never park an agent on a shared queue (a build server, a slow job) while
  other work exists. Why: queue time is wall-clock time the whole build pays.
- Treat machine or server load as temporary. If you throttle (fewer jobs,
  avoid a server, serialize work) because something is busy, re-check after
  5–10 minutes and lift the limit once the load is gone; never let a
  momentary limit become a standing rule. Why: a 5-minute spike turned into
  a permanent throttle costs hours of build time.
- Keep one named container and one dependency volume per worktree for the
  whole task and run each command with `docker exec`. When the task ends,
  before the final report, remove your container, your volume, and the images
  you built only for this worktree (tagged per worktree). Keep pulled base images and shared caches (toolchains, cargo,
  sccache, npm, pnpm and pip stores, build caches): later runs reuse them.
  Prune a kept cache only under disk pressure (disk over 85% full, or a cache
  over 40 GB), least recently used first. Touch only your own: other projects
  share the same Docker. Why: leftover build volumes fill the disk fast
  (hundreds of GB in one day). Why keep the rest: a deleted image or cache is
  downloaded or rebuilt on every run, which costs minutes each time.

## Test at the cheapest level that catches the bug, once

- While coding: only the tests for the part you changed (the test file,
  module or package), plus its formatter and linter. Never run the full
  suite during development, not even on a fast server. When the project has
  CI, the writer never runs the whole suite: CI runs it. With no CI, the
  writer runs the whole suite once, at the end, before the final report. Why:
  repeated full runs take far longer than they're worth and hold shared
  capacity.
- Before opening or updating a PR: the same, nothing more. CI is the PR
  gate; never repeat its full matrix locally. Why: a duplicate run holds
  capacity and finds nothing CI would miss.
- After a batch merge: one integration run on the merged result. Why:
  integration bugs exist only once branches meet.
- At release: the full run of everything, once. Why: that is the one point
  where every platform and suite must agree.
- A known flaky test gets one re-run, not an investigation; a second failure
  is real. Why: chasing a known flake burns hours and changes nothing.
- Slow or secondary platforms do not block a merge; fix their failures
  forward. Why: one slow runner should not hold every branch hostage.
- On red CI, read every failed job of the run, fix them in one push and
  cancel superseded queued runs. Before switching runner or image, diff it
  against the hosted runner and dry-run once. Why: one failure per push made
  serial fix cycles, and runner gaps surfaced one per run.

## Write timing tests that survive shared runners

- To assert linear time, bound the growth ratio, not the absolute time: run
  sizes n and 4n and require t(4n) < 10 × t(n). Why: linear growth gives
  about 4x and quadratic about 16x, so 10x separates them on any machine.
- Give the baseline a floor: compare against max(t(n), a few tens of
  milliseconds), or repeat the small run until it reaches that. Why: a tiny
  baseline jitters on a shared CI runner and makes any ratio meaningless.

## Review budget

- One independent review per task. Why: a second review mostly re-finds the
  first one's points.
- Fix every Critical and Important finding. List the Minors in the ledger
  and the report, with no fix loop. Why: Minors rarely pay for another round.
- No re-review after the fixes, except after a Critical finding in security
  code (authentication, permission or command guards, sandboxing, secrets,
  privacy): there, one scoped re-review. Why: that is where an unverified fix
  costs most. This replaces the fix-loop's rounds for the run.
- Docs-only, test-only and mechanical changes (renames, stand-in swaps,
  regenerated files) get no review; CI covers them. Why: a reviewer adds
  nothing a passing build has not already shown.

## Design and UI work

- Before the first UI task, collect the logo and colors, light or dark,
  fonts, one to three sites the owner likes, the focus style and the public
  identity (name, contact channels, which legal names may appear). Ask once
  for any identity or legal fact shown publicly; never default one. Owner
  away: leave public identity and legal facts out, and record a Ruling for
  the other gaps; ask about all of them first on return. Why: direction that
  came after the build reworked the same files about four times, and a
  Ruling on a phone number or legal entity is a default.
- A clone or like-X brief starts with the reference capture (BrowserOS, 1440
  and 390). Why: a checkout built from memory was rebuilt.
- Keep a banned-names list (owner, legal entity, upstream brands) in a `user`
  note (personal memory), one `- name` per line. The default is one note per
  project, `user-banned-names--<repo>.md`. Write `user-banned-names.md`, which
  applies to every repo, only when the owner asks for a list for all repos.
  Paste the list into every UI brief and review. The commit check reads these
  notes and refuses a commit that holds a name. Why: forks and stores leaked
  upstream and owner names, and project memory is committed; the owner said the
  banned names are not for all projects.
- A UI task's one review is ui-reviewer on the PR head, rendered, while CI
  runs, before merge. When the owner wants less review, shrink it to the
  measured pass, never skip it; only an explicit owner "skip review" skips
  it. Why: in three projects UI merged unreviewed, and the owner found the
  faults.
- A review or QA brief names the build or URL. Why: one audit round ran on
  the older live site.
- Check the first capture by eye before running the batch, and take product
  screenshots only from merged main or a deployed build. Why: about 20 shots
  were unusable and had to be retaken.

## Merge in batches

- Merge green branches together, then run one integration test on the batch.
  Why: one run per batch instead of one per branch.
- If the batch run fails, find the branch that broke it, take it out of the
  batch and merge the rest. Why: one bad branch should not hold up the
  green ones.
- Merge, never rebase, a branch that already has a PR. Why: a rebase
  rewrites the commits the reviewer saw.
- When an integration branch merges part PRs, close those part PRs with a
  comment that points to the integration PR. Why: only PRs that will really
  merge should stay open, or the PR list shows red PRs nobody will fix.

## Decide; don't wait

- When the human is away, decide and record
  `Ruling: <what> — <why> — <cost if wrong>` in the ledger and the report.
  Why: a wrong ruling costs visible, undoable rework; a parked question
  costs the whole day.
- Still stop for what anthology-superpowers:subagent-driven-development lists: irreversible, security-sensitive and
  outward-facing actions (outside the worktree: a merge, a push to a shared
  branch, a publish). Why: those cannot be undone by rework.
- Never call AskUserQuestion while agents run. Pick a default, record a
  Ruling, and put the question in the next report. Why: an open question
  dialog froze every agent's file tools in VS Code, and nine agents lost about
  51 minutes each.

## Permissions

- When a safety check, hook or permission prompt refuses one agent's action,
  no other agent may do it on that agent's behalf. Why: routing around a
  refusal defeats the check and hides it from the human.
- Never edit permission settings, hooks or agent configuration to get past
  a refusal. Why: the same reason.
- Take it to the human with the one exact command that fixes it and what
  that command changes. Example: git keeps using a stale saved credential;
  the fix is `gh auth setup-git`, which makes git use the GitHub CLI's
  login. Why: one command is a quick yes or no; a vague report stalls.
- When the owner already approved the refused action in plain words (for
  example "raise the PR") or at kickoff, and the host still refused it, ask
  once for the allow rule or the permission to add, and name it. Keep
  everything else moving. Never hand the owner a list of steps the lead was
  allowed to do, and never sit idle waiting for the answer. Why: a lead that
  stopped to ask about a push the owner had already ordered idled for 48
  minutes, and a second one for 70.

## Status reports for humans

- Write for a non-technical owner, in feature terms ("search now works
  offline"), not task ids, branches or file names. Why: the owner decides
  on features, not on plumbing.
- Lead with what is done, then what is running, then what is blocked and
  who must act. Why: done is what the owner can use or check today.
- Report only on a merge, a finished or failed task, a decision, or a
  10-minute check that found news. Send one block, and never repeat a line
  that has not changed. When only CI is pending, say so once. Why: repeated
  status lines bury the news.
- A 10-minute check that finds nothing changed sends no message at all: not
  "no change", not "nothing changed", not a status block. Why: 59 of 90
  checks in one project sent the owner "no change", which is noise and says
  nothing about what a long step is doing.
- Give a time estimate only from durations you measured (timestamps you
  read); otherwise write "unknown". Say what it depends on. Why: a guessed
  estimate that slips costs more trust than an honest "unknown".
- Report a start only after the dispatch call returns. Why: a start announced
  before the dispatch is false when the call fails.

```text
Done: <features that now work>.
Running: <feature>: <what is happening>, about <time or unknown>.
Blocked: <feature>: needs <who, what>.
Remaining: about <time or unknown>, if <assumption>.
```
