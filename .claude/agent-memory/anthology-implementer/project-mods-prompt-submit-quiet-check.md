---
name: 'prompt.submit mods: quiet check drop, owner-ask nudge, and how they were proved'
description: 'The shared prompt.submit hook in index.ts, the marker gate, what a drop proves on a real host, and the session-start hint splice'
metadata:
  type: project
  modified: 2026-12-04
---

index.ts registers prompt.submit once: quietcheck.ts then nudge.ts nudgePrompt. A drop needs origin scheduled-trigger AND the exact token [anthology:quiet-check] (QUIET_CHECK_MARKER; the large-builds bullet and repo-tests quiet_check_marker.rs pin it); no phrase is read. Same fingerprint (busy agents, gh pr list incl. updatedAt and isDraft, newest ledger line) drops the check unless 45 minutes passed since the last check that entered. Fails open: no gh, gh error or any throw lets the prompt through. Report reminders (ledger and ledger-less) stop after 3 per session; the owner-ask reminder is uncapped. The test kit takes origin in $.prompt.submit. Real-host proofs: (1) a throwaway plugin whose mod returns { drop } run with claude -p --plugin-dir gives num_turns 0 ("Prompt dropped by a hook"), no login needed, origin is sdk there; (2) the real quietcheck.ts copied into a throwaway plugin ran real gh on the Mac (keyring auth): $.process.run env is set over the host env, so HOME survives. Traps: a module cannot import outside its plugin folder, and $.state is owned by the plugin name, so the copy must rename the state plugin; a mod that fails to load lets the prompt reach the model (costs tokens). session-start.sh reads stdin once (cat plus a printf x sentinel) and splices a re-invoke hint into additionalContext for source compact or resume; the binary writes the key as "additionalContext": " with a space. Why: so the next change does not redo the spike.
