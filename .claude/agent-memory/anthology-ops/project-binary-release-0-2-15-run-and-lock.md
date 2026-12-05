---
name: 'Binary 0.2.15 release run timing, check-fresh exit code and lock PR merge route'
description: 'anthology-bin 0.2.15 release run took about 11 minutes; check-fresh exits 1 when the shipped set changed; attestation verify is silent on success'
metadata:
  type: project
  modified: 2026-12-05
---

Release run anthology-release.yml for anthology-bin--v0.2.15 took about 11 minutes from queue (17:17:50Z) to publish (17:28:53Z); all jobs passed. scripts/dev.sh lock check-fresh exits with code 1 and prints the changed set when the shipped set changed since the last lock tag; that is the expected answer before a lock PR, not a failure. gh attestation verify prints nothing on success in plain mode; add --format json to get evidence (the signed subjects, the tag ref and the commit). Lock PR 442 was merged with the commit-tree route (merge-tree, commit-tree, push sha:build); GitHub then marked it MERGED with merge commit faa1fe2f.
