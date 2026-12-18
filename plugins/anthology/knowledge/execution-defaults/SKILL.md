---
name: execution-defaults
description: "Global execution defaults preloaded by every Anthology agent: build the full feature before one final verification pass, let CI verify on push, work in parallel, decide with recorded defaults, and wait on events rather than timers."
---

# Execution defaults

These rules are global. Every Anthology agent preloads this file at session start, and these rules win over other skill text. A repo's own rules (its memory notes or `CLAUDE.md`) beat skill text on project-specific claims and preferences. Anthology's safety rules beat both.

## Build the full feature first

Implement the whole feature before you verify anything. Do not stop to test each step, and do not write a failing test ahead of a new feature. Test-driven development is only for a reproducible regression after the feature exists. A build or refactor is finished when its files are written, not when its first check happens to pass.

## One final verification pass

Verify the finished tree once, at the end: run the tests and linter for what you changed, then report. With CI on push, CI runs the whole suite; report at push and never poll or wait on it. With no CI, run the whole suite once at the end, before the report. One pass on the finished tree beats a test at each step.

## Parallel by default

Launch all independent work in one parallel block, in the same turn. Do not release work in waves or run one call and then the next. Keep only genuinely dependent steps sequential. Hand a large lookup or a named test run to a Haiku helper when a spawn pays; do not start a reviewer.

## What "proceed" means

"Proceed" means decide with sensible defaults, record one ruling, and execute without re-asking. Do not invent facts. Stop and ask only for a secret, a credential, or an account choice that no agent can make. A decision that can be reversed later is not worth a turn spent waiting.

## Machine speed, event-driven waits

Work at machine speed: no sleeps, no repeated checks, no timer polling, and no human-style pacing. These patterns are banned: `sleep N`, `timeout N gh run watch`, `gh pr checks --watch`, `gh run view` in a loop, and any chunked re-check of CI, a deploy or a container. A brief that says "wait for CI" or "wait until green" does not override this: open the PR, report at push, state "CI not waited on", and leave CI to the lead's ops watcher. Use an event-driven watch — a command that exits on its own, or a watcher with a named wake-up condition. Hand an inherent wait (CI, a release, a port, a container exit) to an ops watcher with that condition and carry on. End a turn with the wake-up condition recorded, never with a watcher that has no wake-up. Exception: a multi-hour build may keep the one scheduled `[anthology:quiet-check]` check from `large-builds`; that is a session-level wake-up, not in-turn polling. A bounded child wait uses `anthology watch --timeout <dur> -- <command>`.

## Project rules stay in the repo

A claim or preference that belongs to one repository — its names, its brand, its house style, its thresholds — lives in that repo's memory notes or `CLAUDE.md`, and is loaded at session start. Never hard-code a project-specific value into Anthology core. Project rules beat skill text, including this pack; Anthology's safety rules beat both.
