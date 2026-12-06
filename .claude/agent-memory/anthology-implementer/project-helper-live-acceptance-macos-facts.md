---
name: 'Helper live runs on macOS: traps found in the acceptance run'
description: 'Scratch repo group, repo approval, bogus connection marking, setup check leftovers, guard false match on enable'
metadata:
  type: project
  modified: 2026-12-06
---

A scratch repo under /tmp has group wheel (gid 0), and container.rs check_gid refuses it, so a write job with --test fails twice with no hint in the result. chgrp the scratch folder to staff first. helper setup --repo-on only writes the switch for a repo that is already approved; the only approval path is anthology setup apply, which also writes user settings, so approve a scratch repo with one path: entry in approved-repos.json and remove it after. A connection with an unknown provider id answers HTTP 400 Model is unavailable: the job moves on but the connection is not marked failed (docs mark only credit, 401, 403, quota). setup apply --check leaves an empty projects/<cwd key>/memory folder. The worktree guard refuses any command holding the word enable (false match on the shell builtin), so connections enable cannot run in a worktree agent; the owner runs it. Run a job in a scratch repo with env -C <dir> anthology helper run, since cd is not allowed. Why: saves the next live run from rediscovering each of these.
