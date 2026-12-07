---
name: 'version-bump fails when plugins/anthology content changes without a version bump'
description: 'version-bump job prints FAIL plugins/anthology changed without a version bump (still X); a PR touching plugin content needs the lead release bump'
metadata:
  type: project
  modified: 2026-12-06
---

On 2026-12-06 PR 465 (caveman vendor NOTICE under plugins/anthology/knowledge) and PR 468 (plugins/anthology/skills/large-builds/SKILL.md) both went red on version-bump with the line FAIL plugins/anthology changed without a version bump (still 0.6.7). Read the failed job log with gh api --allow-escape-sequences repos/<owner>/<repo>/actions/jobs/<id>/logs and grep FAIL or ##[error]. Why: the check compares plugin content with the plugin version, so a content-only PR is red until the lead bumps the version; it is not a flake, so do not re-run it.
