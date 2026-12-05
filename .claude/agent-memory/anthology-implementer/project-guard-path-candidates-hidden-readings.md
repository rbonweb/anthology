---
name: 'Guard path_candidates: hidden readings are strict-only and brace-aware'
description: 'The @, glued short option and comma readings in paths.rs path_candidates, why they are strict only and split commas outside braces, and which tests pin it'
metadata:
  type: project
  modified: 2026-12-06
---

path_candidates(token, strict) in crates/anthology-guard/src/paths.rs adds candidates after a leading @, after a glued short option (-fPATH) and per comma piece with its key=value value (hidden_paths, three rounds) only when strict. Why strict only: check_bounds braces_python_drops_are_expanded compares against check_without_d8 (Python parity), and the frozen guard.check golden holds a/{b,.config/chromium}/c as allowed. Why commas are cut outside brace groups only (commas_outside_braces): a flat split gave the fragment .config/chromium}/c, a false G3 hit on that golden case; an unclosed brace falls back to a flat split. The early skips (may_name_key, text_may_name_key) stay valid because every new candidate is a substring of the word. Tests: crates/anthology-guard/tests/path_candidates.rs (G3 and G7 refuse, must-allow, growth ratio) and the paths.rs unit tests. Check with SURFACES=guard.check,guard.hook ci/jobs/rust-test-linux.sh plain replay (about 80 s).
