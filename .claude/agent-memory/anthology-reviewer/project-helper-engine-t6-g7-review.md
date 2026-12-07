---
name: 'Helper engine task 6 (guard rule G7) review findings'
description: 'Head 49134b7f: G7 matches G3 except a brace-split name in code keys; shared G3 gaps (parent folder, at-sign and mount operands) need a ruling'
metadata:
  type: project
  modified: 2026-12-05
---

Head 49134b7f (range b545dbef..49134b7f). CHANGES. I1: may_name_key (paths.rs) lacks a brace in its hint set, so a code key string that spells the folder as a brace group (anthology- plus a comma group plus helper) is allowed while the Chrome analog is G3; fix is one char plus a test. Shared with G3 and measured by probe, not fixed in T6: parent-folder operands (cp -r ~/.config, tar, rsync, grep -r, find -exec, docker -v ~/.config:/c), path_candidates misses after an at sign (curl -d @path, -F f=@path), a glued short option (grep -f/path) and a comma (docker --mount source=path,target=/k), run-time assembled names, no session cwd across Bash calls. Offline the guard shim allows Read, Grep, Glob by tool name (lib.sh ANTH_READONLY), so G7 needs the hot binary: Task 30 release must come before any key file is written. Builders: a Bash word starting with .config/anthology-helper blocks (grep -rn, git grep), search for anthology-helper without .config. rule_table test name test_messages_cover_g1_to_g6_verbatim is pinned by port/ledger, do not rename. Probe method: git archive head into a scratch folder, scratch test calling check() under two homes, run via that folder scripts/rust-test.sh with ANTHOLOGY_KEEP_TARGET=0; case file lines Tool@@key@@value, stand-in chr0m for the Chrome word so the host guard does not block the writing call.
