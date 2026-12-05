---
name: 'Helper engine task 20 round 3 (N1 gitlink status pin, N2 fail-closed cleanup, N4) re-review'
description: 'Head 22446fb6: N1 fixed (verified by experiment); open minors are docker spawn errors all counted as NotStarted, user-configured filter drivers still run, kill failure on an exited container fails the job'
metadata:
  type: project
  modified: 2026-12-06
---

Head 22446fb6 (range 34dfd432..22446fb6). scope::changes now runs SAFE_CONFIG, git_env, --git-dir, --work-tree, --ignore-submodules=all, plus run_git adds -c core.fsmonitor=false and strips GIT_DIR. Verified on git 2.54 in a scratch repo: old call ran the nested clean filter (marker file), pinned call ran nothing with a populated gitlink, a nested .git dir under a tracked folder, a worker .gitattributes and a worker .gitmodules with ignore=none; git worktree remove --force spawned nothing (GIT_TRACE). The test with cp -R of an evil repo into the gitlink folder fires the filter on the old call, so it is real. Every Command::new git site in crates/anthology-helper/src goes through SAFE_CONFIG, git_env and an explicit git-dir (commit.rs GitRun, run.rs changed_lines, worktree.rs git, scope.rs). Open minors: DockerError::NotStarted wraps every spawn error (EAGAIN, EMFILE too), so only NotFound and PermissionDenied should mean no container; a user-configured filter driver (git-lfs) still runs on worker content because the worker cannot define a driver but can name one in .gitattributes; docker kill exits 1 when a listed container already exited, which fails the job without a relist; Go quota reset-time feature bundled in a security commit. Why: do not accept ignore-submodules as the whole story; the config-named driver path stays a user-trust decision.
