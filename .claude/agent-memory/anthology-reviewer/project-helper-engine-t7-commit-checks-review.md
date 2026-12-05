---
name: 'Helper engine task 7 (commit checks) review findings'
description: 'Head 7b8f10c7: attribution_found diverges from no-attribution.sh on tab, VT, FF because the hook sees JSON escapes; added_secret_labels skips lines starting ++'
metadata:
  type: project
  modified: 2026-12-05
---

Task-gate review of helper-t7 (b545dbef..7b8f10c7). The hook text_re runs on the JSON-escaped command, so a tab in a message reaches it as the two characters backslash t, and [[:space:]] matches a plain space only. attribution_found trims space, tab, VT and FF after "generated with", so it denies a tab-separated line the hook allows (checked by running the script). Fix: space only, and add tab and CR cases to crates/repo-tests/tests/attribution_parity.rs (the corpus goes through json::dumps, so a real tab in the message is what the hook sees). Also: added_secret_labels drops added lines whose text starts with ++ (they appear as +++); it joins added lines of all files, so adjacent-line patterns such as credential-assignment (\s* crosses newlines) can pair lines that were never adjacent. The privacy.findings golden was not run by the writer; privacy.rs in anthology-memory is untouched.
