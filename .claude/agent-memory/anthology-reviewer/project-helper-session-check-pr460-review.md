---
name: 'Helper session-start check (PR 460) review findings'
description: 'Head aa14e0c3: rulings 1,3,5,6,7 hold; network error says not reachable not not checked, cache keys miss key file, class mapping false for 4xx'
metadata:
  type: project
  modified: 2026-12-06
---

Review of feat/helper-session-check at aa14e0c3 (crates/anthology-helper/src/session_check.rs, hook call in crates/anthology-runtime/src/session_start.rs repo_extras). Holds: one worker thread plus recv_timeout on one deadline, so DNS, TLS, proxy connect, several connections and a slow body cannot pass 4 s on the main thread; cache write goes through store::update_json (O_NOFOLLOW lock, is_real_dir, mkstemp O_EXCL plus rename, mode 600) so a symlinked cache is replaced, never followed; key only in Arc<Secret>, sentence and cache hold ids and class words only; debug override is cfg(debug_assertions) in setup.rs and release has no debug-assertions. Findings: class_of maps Failure::Down to network, and Down covers transport errors, every other 4xx and 5xx, so offline says not reachable plus send to Go (Go shares opencode.ai) against the lead ruling that a network error says not checked; cache key lacks key file, key var and proxy and caches timeout and network for 30 min; connections check and setup apply do not drop the cache; docs say at most once every 30 minutes and never holds a session up, both loose; update_json flock has no timeout and nothing skips the check near DEADLINE 50 s (hook timeout 60 s); thread::spawn panic inside the repo_extras step drops the whole extras block (agents, map line, helper line). Why it matters: when judging a later round, check that transport errors are told apart from HTTP replies in CheckResult, and that the cache invalidates on key change.
