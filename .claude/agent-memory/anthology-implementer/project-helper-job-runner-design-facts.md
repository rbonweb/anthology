---
name: 'Helper job runner (run_job): layout, cleanup and how its tests are steered'
description: 'run.rs Run struct, run folder and inputs layout, Cleanup guard, TestRunner::run_capped wall cap, scripted-engine test rig'
metadata:
  type: project
  modified: 2026-12-05
---

crates/anthology-helper/src/run.rs holds run_job. A Run struct carries the job; each step returns Result<_, Stop> and finish turns it into a JobResult. Only a done write job keeps its worktree: every other end discards it, and a failed discard is logged and named in the result reason. Run folder: <ah>/helper/runs/<run_id>/ (0700, created with a non-recursive DirBuilder so a taken run id is detected and redrawn). It keeps brief.md and log.jsonl; the key helper, settings.json, mcp.json and run-tests are deleted by the Cleanup guard (Drop), so a panic cleans too. Inputs are copied to <ah>/helper/inputs/<run_id>/ (outside the run folder, which the filter denies to Read and Edit). The wall-clock cap on a test run is TestRunner::run_capped (default method, DockerTests overrides it): a trait with only run() cannot stop a test that loops while printing, because the stall timer resets on each chunk. Tests: tests/run.rs wraps support/fake_engine.rs in a ScriptEngine that writes files into the job folder at start; a locked worktree (git worktree lock) makes discard fail on purpose; a broken .git file in the worktree makes git status fail. The wall test is its own binary (tests/container_wall.rs) so writing the fake docker script never races another spawn (ETXTBSY). The record is appended only when an engine started; Go runs ignore Claude Code cost and append one go-usage.jsonl snapshot (ts, model, tokens, three percent figures).
