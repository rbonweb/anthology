---
name: 'A path-named program can be a shell builtin (macOS and Fedora /usr/bin wrappers)'
description: 'macOS ships /usr/bin/read, getopts, cd, command, hash, ulimit and others as sh scripts that run the builtin, so a path does not prove an external program'
metadata:
  type: project
  modified: 2026-12-02
---

This Mac has /usr/bin/read, getopts, cd, hash, ulimit, command, fc, wait, type and more: each is a sh script that runs the builtin of its own name with the arguments, and /bin/sh is bash (private/var/select/sh points to /bin/bash). Fedora and RHEL ship the same files. PR 404 (audit C2) treated any path-named program as external and non-evaluating; read with a subscript-shaped name argument then evaluated an exported variable and ran its payload (base G0, head Allow).
Why: any guard rule that relaxes checks for "external programs" by looking for a slash in the program word is unsound on the owner platform.
How to apply: in reviews of guard carve-outs keyed on program kind, probe /usr/bin/read and /usr/bin/getopts with an exported payload variable; in a Linux probe container copy the macOS wrapper (shebang, then builtin plus the program name and the arguments) into /usr/bin.
