---
name: 'Helper engine task 20 (job runner) review findings'
description: 'Head 7654ecb9: spec holds except mcp.json reuse after engine reap; CHANGES for unpinned git on worker-writable .git, inputs not checked against key folder, test artifacts fail retry check'
metadata:
  type: project
  modified: 2026-12-05
---

Review of crates/anthology-helper/src/run.rs, brief.rs, result.rs at head 7654ecb9 (base 13dc7dba). The Claude engine (claude.rs reap) deletes the run settings.json AND job.mcp_config (mcp.json) after every attempt, but run_job writes mcp.json once in prepare, so a retry or the next candidate passes a missing --mcp-config file; the fake engine in tests/run.rs never deletes, so no test sees it. Fix is to write the subset per attempt (the brief says per candidate). Git still runs in the worker-writable worktree with no pinned git dir or expected head (SWAP markers); the test container mounts the folder read-write, so worker test code can rewrite the .git file. copy_inputs and read_spec do not refuse paths under the key folder or helper dir, so a lead command can copy the key file into the worker-readable inputs folder (guard G7 is the only barrier). After a failed test run the retry loop re-runs scope::changes, so untracked test artifacts that the repo does not gitignore show as Stray and fail the job. TEST_WALL 30 min is a wall-clock cap that the plan global constraints forbid; it is not in pins.md R1-R9. Why: repeat these checks when the CLI task (24) or later runner changes are reviewed.
