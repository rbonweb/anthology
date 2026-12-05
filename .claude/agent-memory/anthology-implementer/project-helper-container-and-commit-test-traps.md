---
name: 'Helper tests: fake docker once, secret fixtures, gitlink filter fixture, lint order'
description: 'Traps in anthology-helper container, worktree and commit tests'
metadata:
  type: project
  modified: 2026-12-06
---

Write the fake docker script once (OnceLock) before any test spawns a program: a script still open for writing while another test thread forks fails with ETXTBSY. Drive pass, fail, silent and noisy runs by env vars passed in the Env, not by more scripts.
A secret fixture on a line like token = <value> also matches credential-assignment, so use a line like see <value> when only the token label is wanted. An allow-file line must hold the whole matched path (home path plus the rest), not just the home folder. exempt_email lets reserved domains (example.test) through, so an email-scan test needs a real-looking domain.
To show git add runs a filter in a nested repo of a submodule entry: clone the sub at the recorded sha, add filter.x.clean to its .git/config and * filter=x to .git/info/attributes, and rewrite a tracked file with the SAME SIZE (a size change is seen by stat alone and the filter never runs). Prove a test bites by breaking the guard once and watching the marker appear.
Local scripts/rust-test.sh works and is quicker than the queued remote host; the hulk rsync copy hung once, ANTHOLOGY_REMOTE_SYNC=tar worked. Test runs stop at the first failing test binary unless --no-fail-fast; lint stops at the first fmt diff before clippy, so apply the diffs from the log and rerun. pgrep -f on a wait loop must use the [x]xx bracket trick or it matches itself.
Why: found building the helper worktree, container and commit tasks.
