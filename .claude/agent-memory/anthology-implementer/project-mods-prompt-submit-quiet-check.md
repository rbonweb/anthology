---
name: 'prompt.submit mods: quiet check drop, owner-ask nudge, and how they were proved'
description: 'The shared prompt.submit hook in index.ts, what a drop proves on a real host, and the session-start hint splice'
metadata:
  type: project
  modified: 2026-12-04
---

index.ts registers prompt.submit once: quietcheck.ts (drop a scheduled-trigger check prompt worded nothing changed + no message when the fingerprint of busy agents, gh pr list and the newest ledger line is unchanged) then nudge.ts nudgePrompt (adds context when the owner asks for more agents). Fails open: no gh, gh error or any throw lets the prompt through. The test kit takes origin in $.prompt.submit (the engine call), so tests set scheduled-trigger. Real-host proof of a drop: a throwaway plugin whose mod returns { drop } run with claude -p --plugin-dir gives num_turns 0 and duration_api_ms 0 ("Prompt dropped by a hook"), needs no login; in -p the origin is sdk. Mods cannot read background shell jobs, so they are not in the fingerprint. session-start.sh reads stdin once (cat plus a printf x sentinel) and splices a re-invoke hint into additionalContext for source compact or resume; the binary writes the key as "additionalContext": " with a space. Why: so the next change to either does not redo the spike.
