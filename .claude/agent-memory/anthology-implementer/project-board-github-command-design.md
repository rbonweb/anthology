---
name: 'board github command: file layout, plugin root and test seams'
description: 'Where the command lives, how it finds assets and gh/git, and how its tests fake gh'
metadata:
  type: project
  modified: 2026-12-07
---

anthology board github preview|apply is crates/anthology-cli/src/cmd/board.rs (one file, tests inline). It reads assets from <plugin root>/board/github/ (--plugin-root, else CLAUDE_PLUGIN_ROOT, else the folder above the running binary bin/). Why the flag: the installed binary lives under the anthology home, not the plugin, and the bin/anthology shim does not export CLAUDE_PLUGIN_ROOT, so a skill must pass --plugin-root.
labels.json is a JSON list of name, color, description (a labels key holding the list is also read); color may start with #. Workflow source is workflows/<name>.yml or workflows/anthology-board-<name>.yml; all scripts/*.sh are copied when any workflow is chosen.
git runs through anthology_core::git::RealGit (10 s default, the command uses 120 s); gh is found on the absolute PATH entries and run with its own timeout. Tests use a real temp git repo plus a fake gh sh script in a bin folder on the Env PATH that logs its arguments and answers from files (repo view with defaultBranchRef reads the default file, else the repo file); run them in the container (needs git).
Preview exits 0 and lists apply blockers; apply refuses with exit 1 before any label is created. A commit failure rolls the branch and files back.
Apply names the commit subject and PR title from Asset.kind of the files it adds (label list / labels and templates / labels, templates and workflows), and takes the PR --base from gh repo view <repo> --json defaultBranchRef, falling back to the start branch with a warning. Why: the first real run printed the branch the user was on and a subject that named templates it had not written.
