---
name: 'Helper engine tasks 20 and 21 signal and git re-review'
description: 'T20 C1 partly fixed: scope.rs git status still unpinned and follows gitlinks; T21 C1 fixed for first signal, gaps on second and tty signals'
metadata:
  type: project
  modified: 2026-12-06
---

Heads 056b3f07 (T20) and 30f1c4a1 (T21). The pointer check in crates/anthology-helper/src/run.rs covers only the folder .git file. scope::changes runs plain git status in the worker folder: when the base commit tracks a gitlink, the worker or the test container can populate that folder with its own repo, and status spawns git status in it, which runs the nested repo filter.X.clean (verified by experiment). RealGit adds -c core.fsmonitor=false, which propagates to that child and blocks fsmonitor; --ignore-submodules=all blocks the filter. Untracked nested repos spawn nothing. git add and git commit with --git-dir and --work-tree spawned nothing. Cancel: Watched polls 100 ms, DockerTests 50 ms; interrupted flag skips the record entry. Gaps: second or duplicate signal calls process::exit with no cleanup; tty Ctrl-C reaches TimedGit children (no new_session) so an in-flight git dies and the job fails with a git reason and a record entry, not interrupted; kill_test_containers errors are only noted and the job goes on to run git in the folder; a docker run client that exits early leaves the container with no rm -f. Why it matters: do not accept a pointer check as the whole defense for host git in a worker-writable folder.
