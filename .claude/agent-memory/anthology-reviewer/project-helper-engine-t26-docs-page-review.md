---
name: 'Helper engine task 26 (docs/helper.md) review findings'
description: 'Head 654184b0: disclaimer and terms hold; gaps are false setup-reads-no-value claim, report list beyond what T23 built, what-leaves list too narrow'
metadata:
  type: project
  modified: 2026-12-06
---

Head 654184b0, branch feat/helper-t26 (docs only; code is not on that branch, read it from 30f1c4a1 run.rs, 70286d66 connections.rs, 7e0e2929 setup.rs, feat/helper-t23 report.rs, 9f57b983 failover.rs/http.rs/config.rs).
Held: four-point disclaimer and the responsibility line, pairing rule text, Terms wording, no claim that the helper edits Claude Code settings or login, flags of run match run.rs.
Gaps found: (1) page says setup does not read the key value, but keyfile::check_key_file reads the file for the VAR line and setup --check reads and sends the key; (2) page says worker commands cannot read the key, spec admits user hooks or MCP stdio servers could know the script path; (3) what-leaves lists only scope files, but the spec file, --input files, test output and MCP results also reach the model; (4) report list claims Claude tokens, eligible share, Go per passed job and fix rounds, T23 report.rs builds only jobs by status, first-run rate per model, Console spend by month, Go tokens and meter points, repo hash, with --days and --json; (5) all connections failed gives unavailable when auth or access refused, quota/credit only otherwise (run.rs go()); (6) quota behavior is one global wait|sonnet setting, not per role; (7) runner skips connections marked failed, a never-checked one still runs, so first enabled that passed its last check is wrong; (8) setup does not validate a typo in a non-default model id; (9) setup offers when OpenCode Go models are listed even with no key file; (10) result JSON has changed_lines, page omitted it; (11) a second signal skips cleanup; (12) run settings also empty NODE_EXTRA_CA_CERTS, SSL_CERT_FILE, NODE_OPTIONS besides proxy variables; (13) key var must match OPENCODE*_KEY for setup to find it, file name must end in .env.
Why it matters: docs claims about secrets and data flow must match the code; check them against keyfile.rs and run.rs, not the spec alone.
