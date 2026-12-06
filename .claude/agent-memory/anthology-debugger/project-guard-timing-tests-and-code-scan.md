---
name: 'Guard and shell timing tests bound growth; G3 and G7 share one code scan'
description: 'Why guard and shell timing tests bound the 4x growth ratio, how to size them, and how code_hits avoids a second scan per rule'
metadata:
  type: project
  modified: 2026-12-06
---

Guard timing tests (crates/anthology-guard/tests) use assert_grows_slowly in tests/support/gd.rs: cost at 4n must be under 10 times cost at n, with the small run repeated to 50 ms. Why: an absolute bound (8 s floor) failed on the aarch64 musl release job at 8.2 to 8.3 s, and it could not catch a 2x regression either. CI musl aarch64 runs this workload about 2.4 times slower than the local rust-test.sh container (3.4 s local, 8.3 s CI), so measure a regression locally with ratios, before and after, in the same session (machine noise is about 10 percent).
The shell crate has the same helper in crates/anthology-shell/tests/support/growth.rs (measure_growth, assert_grows_slowly; included with a path attribute). It repeats both sizes to 50 ms and times the large size up to 3 times. Sizing rule for budget tests (analyze work budget is 24 per char plus 200k, Rust-only budget 128 per byte plus 4M): pick n so both n and 4n are already past the budget and the result is incomplete, because below the budget the work is truly quadratic and the ratio fails for a good reason. Wrapper chains and parallel inputs are capped near 64, so their n is 5 to 16.
In crates/anthology-guard/src/paths.rs, code_hits reads each code text once for every rule: scan_code keeps the last candidate set (G3 then G7 read the same entry.code). A new rule that reads code candidates must go through code_hits, and give it a whole-text test (text_may_name_key) so a large script is not filtered word by word. Slice 1 (G7) doubled the cost of a 200k-word script (1.8 s to 3.4 s) because it scanned the code again. A unit test counts scans (candidate_scans, test only).
