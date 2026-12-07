---
name: 'Owner inbox: where the code lives and why it is gated'
description: 'Inbox CLI, store and hook sit in anthology-runtime/src/inbox; the hook speaks only for approved repos; prompt delivery is a mod.'
metadata:
  type: project
  modified: 2026-12-07
---

The inbox is crates/anthology-runtime/src/inbox (item.rs format, store.rs folder and atomic writes, hook.rs text, tests.rs) with the CLI in crates/anthology-cli/src/cmd/inbox.rs. Session start appends the notice in session_start.rs repo_extras, inside the approved-repo branch. Why: a cloned repo could commit .anthology/inbox files and forge an owner answer, so injection follows the same approval gate as project rules. Per-prompt delivery has no shell hook: plugins/anthology/hooks/mods/inbox.ts joins the shared prompt.submit in index.ts and runs anthology inbox hook --cwd ROOT. Why a mod: a new UserPromptSubmit hook in hooks.json would need the pins in repo-tests shims statics.rs, cutover_hooks.rs and atl_install.rs updated. Secrets are refused with anthology_guard::mask::mask_secrets. A new item is linked into place with hard_link so two adds never share an id.
