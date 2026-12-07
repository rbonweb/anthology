---
name: 'VS Code inbox extension: build, package and repo-test facts'
description: 'extensions/vscode-inbox needs an extensions/ scope row, git-tracked files for ci_scope, and a file path for vsce --out'
metadata:
  type: project
  modified: 2026-12-07
---

extensions/vscode-inbox is TypeScript with its own package.json. Unit tests (node --test on tsc output) run in a node container with a named volume on its node_modules. Package with npm run package: vsce --out needs a file path (dist/anthology-inbox.vsix), not a folder; a folder path fails with ENOTDIR and leaves a stray dist file. ci/scope-rules.tsv needs the row extensions/* (pkg:repo-tests); ci_scope.rs checks rules against git-tracked files, so git add the new folder before running it or it reports no tracked file matches. The core modules in src/core never import vscode, so tests need no editor. The inbox folder is the git top-level of the workspace folder; the Answer text: value may run over lines indented by two spaces (the CLI contract).
