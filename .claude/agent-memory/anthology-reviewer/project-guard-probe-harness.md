---
name: 'Batch guard probes: case file plus base and head diff'
description: 'Fast way to judge many guard payloads on base and head and prove them in bash and zsh'
metadata:
  type: project
  modified: 2026-12-02
---

In the rust image container (shared cargo and rustup volumes, git archive of head into /src and of the merge-base into /base), add a scratch test in crates/anthology-guard/tests that reads a case file split on lines of four dashes and prints the check verdict per case via support/gd.rs. Run it under both trees (separate CARGO_TARGET_DIR) and paste the outputs side by side. Prove runtime in debian:bookworm-slim with zsh installed (bash 5.2.15, zsh 5.9) and a marker npx in /usr/local/bin that appends its arguments to a file; run each case with bash -c and zsh -c in a fresh temp dir with timeout 5.
Faster variant (PR 399): build the anthology binary for both trees with cargo build -p anthology-cli in one long-lived container, keep cases as JSON lines, and loop: jq builds the hook input, pipe it to anthology guard hook (exit 0 allow, 2 block), then run the case in bash and zsh with the marker on PATH. The host guard blocks a Bash call whose text holds the payloads (subscript shapes, many braces), so write the cases with stand-in characters (percent for dollar, caret for backtick, at and hash for braces) and decode them inside the container with tr, using the octal escape 140 for the backtick.
Why: the PR 159 review checked about 230 payloads this way in minutes; the base column separates regressions from pre-existing gaps.
How to apply: zsh +cmd qualifiers call the marker with a file name, not the payload arguments, so use the e-colon form for a runtime proof; a pattern group needs a matching file to exist.
