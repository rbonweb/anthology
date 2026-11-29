---
name: 'Scan attack-test pins that changed with the rules'
description: 'Which finding fields the attacks tests may pin, and the FW9 changes to them'
metadata:
  type: project
  modified: 2026-11-29
---

autorun.vscode-program: seen is only the target path; the settings key is in why (FW9a). Tests in crates/anthology-scan/tests/attacks.rs should pin seen by suffix, never as key = value. files.case-twin is HIGH only when a twin is a surface, instruction or reached path, else MEDIUM (FW9b), so a case-twin attack test needs a postinstall that runs one of the pair. Why: these were the changes that broke or reshaped pinned tests in fix wave FW9.
