---
name: 'ATL pipe rewrite: producer stays raw before head or tail'
description: 'Why SAFE_PIPE_CONSUMERS holds only cat, which pipe shapes are rewritten, and how to probe them'
metadata:
  type: project
  modified: 2026-12-02
---

atl/src/discover/registry.rs SAFE_PIPE_CONSUMERS decides when the producer of a pipeline is rewritten (upstream #3171). It held cat, head and non-following tail; head and tail pick lines by position, and atl caps, groups and reformats output (atl ls caps at 50 entries plus a (N more) marker and a recall line; atl git log caps at 10 commits), so ls DIR | tail -5 returned old entries as the newest (audit G, PR 396, atl 1.2.1-anthology.10). Now only cat. A final-stage grep or rg is still rewritten (its output reaches the reader whole); redirects to a file, tee, wc, sort, substitutions, |& and grouped consumers were already raw.
Why: a rewrite must never change what a consumer that selects lines sees. Do not re-add head or tail on an upstream sync.
How to apply: probe shapes without building with the installed binary, atl bypass atl rewrite followed by the quoted command (prints the rewrite or nothing). The gate tests only accept a counted head or tail as a plain shape, not cat, so a read-only gate example with a pipe now uses no pipe. Run atl tests on Zorin with remote-build.sh run sh -c and cd atl; the rust-test container lacks jq, so hook_decision_protocol_test affirmative_allow_hooks_ignore_an_inherited_host fails there only (CI atl-test.sh installs jq).
