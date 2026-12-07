---
name: 'Helper engine task 4 (pairing guard, config) review findings'
description: 'Head b1fe8462: pairing rule matches spec; gaps are whitespace and slash in model names, load not validating, console roles without a connection'
metadata:
  type: project
  modified: 2026-12-05
---

Task-gate review of helper-t4 (b545dbef..b1fe8462). Spec met; CHANGES for fail-open model strings. Why it matters: the pairing rule is an owner hard rule and Task 16 config_ready (load + validate + key file) is the real gate, so validate must fail closed.
Findings: (1) is_claude does not trim, so a model like " claude-sonnet-5-5" passes check_pair on go and validate; no charset check on RoleSpec.model. (2) check_pair accepts an empty model name on go (validate adds the empty-name line, check_pair alone does not). (3) validate allows "/" in RoleSpec.model although it is documented as bare; console then sends <id>/<x>/<model>. (4) defaults(go=true, no connections) gives console default and fallback roles that validate accepts because a go role counts as a source. (5) load and save do not call validate by design; callers must. (6) MAX_CONFIG_BYTES 1 MiB read cap vs the no-caps rule; read_regular truncates at the cap.
Held: to_ascii_lowercase is safe for the claude- prefix (no non-ASCII char lowercases to c, l, a, u, d, e); atomic_write goes through mkstemp (0600) then chmod then rename; the -p anthology-helper release workflow edit is required by anthology_lock.rs the_test_step_runs_exactly_the_shipped_graph; Cargo.lock hand edit is in sorted order; no provider id in src.
