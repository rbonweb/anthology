---
name: 'Messaging default (PR 437) review findings'
description: 'Head 5fd09a8c: absent-only logic, revert guard, redaction and goldens hold; CHANGES for stale SECURITY.md, stale PR body, thin partial-revert tests'
metadata:
  type: project
  modified: 2026-12-05
---

PR 437 into build, head 5fd09a8c (commits 04aa671c crossSessionInbound, 5fd09a8c model and advisorModel). Verdict: CHANGES (no Critical, 1 Important, several Minor).

What holds (verified by reading ops.rs, plan.rs, reconcile.rs, revert.rs, setup.rs at the head):
- absent_key_op returns None for any present top-level key (string, other value, null, empty string). Ops are built from the settings text read at plan time; apply re-plans under the sha256 check, so preview and write agree.
- The three ops stay out of setup_ops, so ops_version and the session-start pending check (session_start.rs:914 plans setup_ops only) do not move. Side effect, by design: existing users get no nudge to re-run setup; only the changelog tells them.
- Re-run keeps the stored record: reconcile only treats tagged replaceable ops as stale, every other previous op stays in the record, and a record whose key the user took out and setup re-added is replaced by the new one. Pinned by test_apply_writes_..._a_later_run_keeps_the_record in both runtime modules.
- Revert guard: revert_op for a set op acts only when the key still reads the value in the record (py_eq on load_raw), then takes the key out when previous.present is false. A value changed since setup stays. A value the user had before (even the same sonnet or accept) never gets a record, so it is never taken out.
- Redaction: SHOWN_PATHS gained exactly three top-level paths; matching is exact path length, so env.*, hooks, mcp headers, apiKeyHelper stay redacted. Compared old and new settings golden: 1392 cases, 27 changed, every change is a value under top-level model now shown (opus, x, fuzz strings), plus header gains today 2026-11-22 (the legacy day, harmless bless side effect). Cases whose redacted output still holds fixture secrets (hunter2, a fixture sk- key, Bearer abc.def, XYZSECRET) are the same 11 ids with identical context on both sides: they sit under shown permissions arrays, pre-existing. Setup golden: 1134 cases, 503 changed, 0 case inputs changed, zcat grep for sk-, Bearer, AUTH, token, gateway, secret, apiKeyHelper finds only the token-layer tag; new content is the crossSessionInbound, model, advisorModel lines.
- Docs match code: step 4 numbering, anchors, three values (accept, hold, refuse), 2.1.224 and socket claims match research.md lines 89-93, SendMessage text matches the measured tool reply. /advisor and /advisor off and advisorModel exist in the installed Claude Code binary.

Important
I1. SECURITY.md:39 and :56 not updated. Line 39 is the list of what setup writes to ~/.claude/settings.json and stops at worktree.baseRef; line 56 (remove) names only baseRef. crossSessionInbound accept is a security-relevant default (other local sessions can message this one; research.md line 105: the guard does not block SendMessage). Fix: add the three keys to line 39 with a one-line risk note for accept and how to turn it off, and say in line 56 that each goes only while it still reads the value setup wrote. DECISIONS.md has an entry for the baseRef and subagent-model ops; consider one here.

Minor
M1. PR title and body describe only commit 1. Body omits model and advisorModel, the 27 re-blessed settings golden cases and their reason (CONTRIBUTING: say why in the PR), and the map line covers only crossSessionInbound. Map line should also name model_op and advisor_model_op.
M2. Tests: no case where exactly one of model, advisorModel (or the three) was changed since setup and the others are still setup values, to prove the others are taken out while the changed one stays. Both revert-since tests change every key at once. No end-to-end case for a missing settings.json (fresh machine: apply creates the file with the keys, remove restores the empty state and settings_created). Existing flows cover it for baseRef, so risk is low.
M3. Docs claim the Opus advisor can be silently off behind an LLM gateway (ANTHROPIC_BASE_URL) and that the session then runs on Sonnet with nothing saying so. No measurement or source in the repo or research notes. The binary gates the advisor on API provider plus a feature flag (tengu_sage_compass2) and a model rank check, so it can be off for other reasons too. Hedge the cause or cite a measurement.
M4. No per-key decline: model sonnet changes the default model of every session and is bundled in the single confirm, unlike the subagent-model removal which has its own question. Matches the spec; flag to the owner. Setup SKILL line for model does not mention the gateway caveat that docs/setup.md has.
M5. SKILL.md remove section does not say the three keys are taken out only while they still read the value setup wrote (docs/setup.md and the changelog do).
M6. Privacy residue, low: when setup appends keys after the last key of a user file, that last line shows in the diff on both sides; if it is a user model value it shows unredacted. SHOWN_PATHS entries are subtree-wide, so an object-valued model would show everything under it (not a real Claude Code shape). Both are accepted tradeoffs of the shown-path design and match the SKILL warning.
M7. Memory notes (.claude/agent-memory/anthology-implementer) ride in the feature commits; CONTRIBUTING wants chore(memory) commits.
M8. The crates change reaches users only with a binary release and new anthology.lock; plugin docs and SKILL ship with the plugin. SKILL text is conditional (if the diff adds the key), so an old binary is safe, but docs/setup.md states setup does it. Say so in the PR body. plugin.json not bumped: PR body says 0.6.5 is already above the last tag; CI version-bump job decides.
