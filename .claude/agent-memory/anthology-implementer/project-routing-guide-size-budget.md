---
name: 'Routing guide size budget'
description: 'guide_test caps routing-guide.md at 7000 chars; most lines are pinned, the Global execution defaults bullets were not'
metadata:
  type: project
  modified: 2026-12-22
---

guide_test::test_size_and_shape in crates/anthology-runtime/tests/session_start.rs caps plugins/anthology/templates/routing-guide.md at 7000 characters (chars count, wc -m agrees). The project map and older notes quote smaller caps; the test is the truth. The guide was 6913 before the qa, code-simplifier and editor rows and 6987 after, so about 13 characters are free. Room was made by tightening the Global execution defaults bullets and the writer-brief line, which no test pins; most other lines are pinned by needles in session_start.rs or repo-tests roster.rs.
Why: the lead decides the cap, so a writer pays for new lines by trimming unpinned words.
