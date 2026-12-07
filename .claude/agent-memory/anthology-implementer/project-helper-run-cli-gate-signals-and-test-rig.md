---
name: 'anthology helper run: gate, signal stop and the CLI test rig'
description: 'cmd/helper/run.rs wraps the engine so a signal ends the worker; tests link the fakes as symlinks'
metadata:
  type: project
  modified: 2026-12-05
---

crates/anthology-cli/src/cmd/helper/run.rs fills GateInputs and calls anthology_helper::gate::gate (switch, config, key file, claude, Docker, in that order). SIGTERM/SIGINT/SIGHUP: sys::catch_termination feeds a thread that records the signal; an Interruptible engine wrapper slices next() into 100 ms waits, stops the inner run when a signal is recorded and refuses new starts; the exit code is 128 plus the signal and the thread exits the process after 20 s if the job has not ended. Why a wrapper: pgid::groups_below(own pid) also matches the whole terminal session, so never call it on the helper itself. A Docker test run is not stopped by the wrapper. tests/helper_run.rs links tests/data/helper/fake-claude.sh and fake-docker.sh as symlinks named claude and docker in a per-test bin folder: nothing is written at test time, so there is no ETXTBSY race. The fakes read their mode from the brief (MODE:edit, MODE:hang) and from files next to the symlink (docker-down). commands.rs probes need helper run, not helper alone: helper with an unknown flag reports unknown command.
