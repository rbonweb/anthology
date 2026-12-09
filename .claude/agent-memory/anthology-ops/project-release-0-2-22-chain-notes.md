---
name: 'Release chain bin 0.2.22, plugin 0.6.10, guardrails 0.2.28'
description: 'Lock PR needs plugin.json bumps and a guardrails fragment; lock write flags; check-fresh failure before tag is expected'
metadata:
  type: project
  modified: 2026-12-07
---

Chain ran clean in about 3 hours of wall time, mostly CI waits. Order: bump PR 484, tag anthology-bin--v0.2.22 (run 47763133593 passed), lock PR 486, local release.sh anthology 0.6.10 then anthology-guardrails 0.2.28 from detached origin/build, one atomic push of HEAD to build plus both tags, sync PR 488 build to main (the full CI took about 25 min). Details: (1) scripts/dev.sh lock check-fresh fails before the tag, listing the changed shipped files and saying release a new binary; that is the signal to tag, not an error to fix. (2) lock write needs --tag, --checksums and --release-json; get them with gh release download into target/rel and gh release view <tag> --json assets > target/rel/release.json, then pass repo-relative paths. (3) The lock PR touches plugins/, so the version-bump CI job needs plugin.json versions above the latest tags: bump both to the release versions in the same PR (release.sh accepts equal when the tag does not exist yet), and add the guardrails changelog fragment there. (4) cargo metadata --locked output is large JSON and the background file stays empty until exit; wait on the task notification. (5) gh attestation verify prints nothing on success; read the exit code. Why: avoids three false starts on the next bin release.
