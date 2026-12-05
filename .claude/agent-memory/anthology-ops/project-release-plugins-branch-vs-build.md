---
name: 'release.sh --push lands release commits on the checked-out branch'
description: 'Running release.sh from release-plugins put the release commits on origin/release-plugins, not build; main sync from build then misses them'
metadata:
  type: project
  modified: 2026-12-05
---

scripts/release.sh --push pushes the branch it is run on, plus the new tag. On 2026-12-05 the plugin releases ran from a local release-plugins branch created from origin/build, so three release commits (anthology-guardrails 0.2.24, anthology-superpowers 0.2.5, anthology 0.6.5) went to origin/release-plugins and not to build. Earlier releases (anthology 0.6.4, commit b54c2bf1) are ancestors of build. Why it matters: a main sync taken from build misses those commits. Before a main sync, land the release commits on build, or release from build itself, and check with git log origin/build.
