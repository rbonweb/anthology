---
name: 'Memory index union-merge rule: where it lives and what git needs'
description: 'Union rule is in the repo info/attributes (common git dir), written by save and reindex; root lines from setup approve(); unapproved repos get agent-memory in info/exclude'
metadata:
  type: project
  modified: 2026-12-04
---

Since audit2-K the per-folder .gitattributes is gone: save and reindex call approve::settle_union_rule, which appends the two UNION_LINES to the path from git rev-parse --git-path info/attributes (common dir, so every linked worktree reads it, nothing in the tree, nothing to commit) and then, only if that worked, removes the old MEMORY.md merge=union line from the folder .gitattributes (file deleted if empty; symlinks untouched). Root lines still come from setup approve(). The session-start union hint (sync.rs, union_rule_in_head) stays quiet when info_union_rule is true. Tests: crates/anthology-memory/tests/union_merge.rs (linked-worktree merge test proves it). Unapproved repos: anthology-mem save --agent adds a marked pair of lines (/.claude/agent-memory/) to info/exclude and warns; approve() lifts only the marked pair; save --repo and reindex --repo|--all refuse; an approved repo with a git-ignored folder gets a warning (index.rs commit_warning, refuse_unapproved_repo). memory.sync golden holds the agent folder tree after save, so changes there need a bless (scripts/remote-build.sh run, base64 back). Why: agents deleted the per-folder file 15 times, and notes shipped in a public package.
