---
name: 'check-repo security reviews (rounds 1-3, last at build 40e4cbc2)'
description: 'Round 3 at 40e4cbc2: FW8 items hold on their own tests; open: task shell prefix and relative interpreter word drop reach, URL-mode link chains, var-prefixed direct-run hooks'
metadata:
  type: project
  modified: 2026-11-29
---

Why: these are the recurring weak spots of the check-repo scanner; re-check them on any later round instead of rediscovering them.
Round 1 (build a62b3d81): lossy decode, silent caps and parse failures, path-mode .git redirections, setsid orphans, JSON fields outside markers. Closed by FW1-FW7 at 3ae13d7f.
Round 2 (build 3ae13d7f): N1-N16 and 7 false-alarm classes, see .superpowers/sdd/2026-11-28-check-repo/fw8-brief.md. Fixed by FW8a-f (PRs 371, 373-377).
Round 3 (build 40e4cbc2; Zorin test -p anthology-scan: 626 unit, 75 attacks, 23 benign pass). Open after FW8:
1. Regression: VS Code task options.shell is prepended to the command (autorun.rs shell_prefix and command_of), so bash -c node x.js reaches no file; any task can drop its own reach with one option.
2. Regression: shape.rs command_files returns only a relative first word (is_relative_path), so .venv/bin/python x.py or a repo wrapper bin/sh x.sh no longer reaches x.py or x.sh.
3. N2 in URL mode: core.symlinks=false placeholders are resolved one hop only (tree.rs surface_link); .claude -> tools/a -> b reads the placeholder text as a file, no finding.
4. N3: strip_project_vars runs after files_run, so a direct-run hook "$CLAUDE_PROJECT_DIR"/.claude/hooks/x.py (not .sh) reaches nothing; npm test and npm start are not expanded.
5. N5: a run file that starts with a binary magic then a newline is skipped (scan.rs analyze and raise_file_findings), though bash still runs its lines.
6. Lead rulings to keep: PYTHONPATH and LD_LIBRARY_PATH style keys are MEDIUM; Build plus FetchExec is HIGH; husky v4 and simple-git-hooks stubs LOW; git include HIGH.
How to check quickly: read command_files in shape.rs, command_of in autorun.rs, surface_link in tree.rs, Reach in scan.rs; exfil raise_reached keys on RAISE_NOTE in the why text.
