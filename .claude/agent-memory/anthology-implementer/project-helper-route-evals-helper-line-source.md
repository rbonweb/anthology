---
name: 'Helper route evals: how the layout test pins the helper line'
description: 'repo-tests cannot import HELPER_LINE, so evals_layout reads it from the runtime source; the two helper route cases are Bash-exempt'
metadata:
  type: project
  modified: 2026-12-05
---

The route-helper-bulk and route-helper-design cases carry the exact HELPER_LINE text of crates/anthology-runtime/src/session_start.rs in their prompts. crates/repo-tests does not depend on anthology-runtime, so evals_layout.rs reads the constant from that source file with a regex (helper_case_tests) instead of importing it. Both cases hold Bash for `anthology helper run`, so they are listed in BASH_PROMPT_EXEMPT. A `max: 0` tool_used grader needs `min: 0`, or check_grader_shape fails.
