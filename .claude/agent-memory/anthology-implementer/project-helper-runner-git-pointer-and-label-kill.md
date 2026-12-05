---
name: 'Helper runner: .git file check and docker label kill'
description: 'Why run.rs compares the worktree .git file before host git calls, and how the label kill and its tests work'
metadata:
  type: project
  modified: 2026-12-06
---

The worker and the test container can write the worktree .git file, and git run in the folder follows it to a git directory the worker made (core.fsmonitor, a clean filter, hooks run on the host). Task 15 pins commit and discard (--git-dir, no hooks), but scope::changes (Task 11) still runs git in the folder, so run.rs saves the bytes git wrote (worktree::create) and fails the job when the file differs, before each scope::changes and before commit. Remove that check and the two tests named rewrites_the_git_file go red (the fake test runner leaves a crafted pointer through FakeTests.leaving). changed_lines uses --git-dir plus SAFE_CONFIG and git_env. Test containers started by the worker through run-tests carry the label anthology-helper-run=<run_id>; run.rs lists them with docker ps -q --filter label=... and kills them after every worker stop and on Drop, with env cleared to PATH, HOME, DOCKER_HOST and DOCKER_CONTEXT from the caller Env. Tests use the committed tests/data/fake-docker.sh (it logs to HOME/fake-docker.log), not a script written at run time, so no ETXTBSY race. Discard failure in tests: git checkout --detach in the folder (Task 15 discard now removes locked or broken worktrees itself, so a lock no longer makes it fail).
