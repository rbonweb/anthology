---
name: 'Guard path_candidates: hidden readings are strict-only and brace-aware'
description: 'The @, <, glued and bundled short flag, quote and comma readings in paths.rs path_candidates, why they are strict only and split commas outside braces, and which tests pin it'
metadata:
  type: project
  modified: 2026-12-06
---

path_candidates(token, strict) in crates/anthology-guard/src/paths.rs adds candidates (peel, hidden_paths, three rounds) after a leading <, after the first @ (also n@FILE), after a glued short option, from the first @ / ~ $ of bundled short flags (-sd@P, -xzfP), per comma piece with its key=value value, with quotes trimmed from each piece; all only when strict. words_hit_with also reads each brace-expanded alternative the same way (curl -d {@P,x}). Why strict only: check_bounds braces_python_drops_are_expanded compares against check_without_d8 (Python parity), and the frozen guard.check golden holds a/{b,.config/chromium}/c as allowed. Why commas are cut outside brace groups only (commas_outside_braces): a flat split gave the fragment .config/chromium}/c, a false G3 hit on that golden case; an unclosed brace falls back to a flat split. The early skips (may_name_key, text_may_name_key) stay valid because every new candidate is a substring of the word. Tests: crates/anthology-guard/tests/path_candidates.rs (G3 and G7 refuse, must-allow, growth ratios with distinct pieces) and the paths.rs unit tests. Check with SURFACES=guard.check,guard.hook ci/jobs/rust-test-linux.sh plain replay (about 80 s).
